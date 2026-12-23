//! A project's chats as a tree for the sidebar: top-level chats in their
//! order, each followed by its sub-chats (oldest first), depth first. Pure,
//! so the order and the folding are unit-tested; the sidebar draws it with
//! [`bhippi_ui::graph`].

use std::collections::{HashMap, HashSet};

use bhippi_protocol::Chat;
use bhippi_ui::status::Dot;

/// One row of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeRow<'a> {
    pub chat: &'a Chat,
    pub depth: usize,
    /// Sub-chats directly under it (shown or folded).
    pub children: usize,
    /// Every chat below it.
    pub descendants: usize,
}

/// The chats (one project's, in display order) as tree rows. A chat hangs
/// under its parent when it is a sub-chat and the parent is in the list;
/// anything else (a parent that is archived or elsewhere) is top level.
pub fn tree_rows<'a>(chats: &[&'a Chat]) -> Vec<TreeRow<'a>> {
    let ids: HashSet<&str> = chats.iter().map(|c| c.id.as_str()).collect();
    fn parent_of<'c>(c: &'c Chat, ids: &HashSet<&str>) -> Option<&'c str> {
        c.parent_chat_id
            .as_deref()
            .filter(|p| c.origin.is_subchat() && ids.contains(p) && *p != c.id)
    }
    let mut children: HashMap<&str, Vec<&'a Chat>> = HashMap::new();
    let mut roots = Vec::new();
    for chat in chats {
        match parent_of(chat, &ids) {
            Some(parent) => children.entry(parent).or_default().push(chat),
            None => roots.push(*chat),
        }
    }
    for list in children.values_mut() {
        list.sort_by_key(|c| c.created_at);
    }
    let mut rows = Vec::with_capacity(chats.len());
    let mut seen = HashSet::new();
    fn walk<'a>(
        chat: &'a Chat,
        depth: usize,
        children: &HashMap<&str, Vec<&'a Chat>>,
        seen: &mut HashSet<&'a str>,
        rows: &mut Vec<TreeRow<'a>>,
    ) {
        if !seen.insert(chat.id.as_str()) {
            return;
        }
        let ix = rows.len();
        let kids = children.get(chat.id.as_str()).map_or(&[][..], Vec::as_slice);
        rows.push(TreeRow { chat, depth, children: kids.len(), descendants: 0 });
        for kid in kids {
            walk(kid, depth + 1, children, seen, rows);
        }
        rows[ix].descendants = rows.len() - ix - 1;
    }
    // "Keep on top": pinned chats first, each group in its own order.
    roots.sort_by_key(|c| !c.pinned);
    for root in roots {
        walk(root, 0, &children, &mut seen, &mut rows);
    }
    // Chats caught in a parent loop (never expected) still show, flat.
    for chat in chats {
        if !seen.contains(chat.id.as_str()) {
            rows.push(TreeRow { chat, depth: 0, children: 0, descendants: 0 });
        }
    }
    rows
}

/// The rows left after folding: a row whose parent (or any ancestor) is
/// folded shut is dropped. `open(chat_id)` says whether a parent's sub-chats
/// are shown (or still folding).
pub fn visible<'a>(rows: &[TreeRow<'a>], open: impl Fn(&str) -> bool) -> Vec<TreeRow<'a>> {
    let mut out = Vec::with_capacity(rows.len());
    let mut skip_below: Option<usize> = None;
    for row in rows {
        if let Some(depth) = skip_below {
            if row.depth > depth {
                continue;
            }
            skip_below = None;
        }
        out.push(*row);
        if row.children > 0 && !open(&row.chat.id) {
            skip_below = Some(row.depth);
        }
    }
    out
}

/// For each row, the index of the top-level row of its tree.
pub fn roots(rows: &[TreeRow<'_>]) -> Vec<usize> {
    let mut current = 0;
    rows.iter()
        .enumerate()
        .map(|(ix, row)| {
            if row.depth == 0 {
                current = ix;
            }
            current
        })
        .collect()
}

/// Whether anything in each row's tree is working (its lines turn green).
pub fn live_trees(rows: &[TreeRow<'_>], dot: impl Fn(&Chat) -> Dot) -> Vec<bool> {
    let roots = roots(rows);
    let mut live: HashMap<usize, bool> = HashMap::new();
    for (ix, row) in rows.iter().enumerate() {
        if dot(row.chat) == Dot::Working {
            live.insert(roots[ix], true);
        }
    }
    roots.iter().map(|r| live.get(r).copied().unwrap_or(false)).collect()
}

/// The project panel's groups, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatGroup {
    /// Something in the tree is working.
    Active,
    /// Something in the tree waits for the user or failed.
    NeedsYou,
    /// A finished turn nobody has looked at yet.
    Done,
    /// Nothing to report.
    Idle,
}

impl ChatGroup {
    pub const ALL: [Self; 4] = [Self::Active, Self::NeedsYou, Self::Done, Self::Idle];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::NeedsYou => "Needs you",
            Self::Done => "Done",
            Self::Idle => "Idle",
        }
    }

    /// The settings value of a filter ("active", …).
    pub const fn key(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::NeedsYou => "needs-you",
            Self::Done => "done",
            Self::Idle => "idle",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.key() == key)
    }

    /// The group one chat's dot puts it in.
    pub fn of(dot: Dot) -> Self {
        match dot {
            Dot::Working => Self::Active,
            Dot::Waiting | Dot::Failed => Self::NeedsYou,
            Dot::Done => Self::Done,
            Dot::Idle => Self::Idle,
        }
    }

    /// How much a group asks for attention: a tree goes to its chats' most
    /// pressing group.
    const fn urgency(self) -> u8 {
        match self {
            Self::NeedsYou => 3,
            Self::Active => 2,
            Self::Done => 1,
            Self::Idle => 0,
        }
    }
}

/// The rows (a project's whole tree, unfolded) split into the panel's
/// groups: each top-level chat moves with its sub-chats into the most
/// pressing group of any chat in its tree. Returns the non-empty groups in
/// [`ChatGroup::ALL`] order, each with its rows still parents-first.
pub fn grouped<'a>(
    rows: &[TreeRow<'a>],
    dot: impl Fn(&Chat) -> Dot,
) -> Vec<(ChatGroup, Vec<TreeRow<'a>>)> {
    let roots = roots(rows);
    let mut tree_group: HashMap<usize, ChatGroup> = HashMap::new();
    for (ix, row) in rows.iter().enumerate() {
        let group = ChatGroup::of(dot(row.chat));
        let entry = tree_group.entry(roots[ix]).or_insert(group);
        if group.urgency() > entry.urgency() {
            *entry = group;
        }
    }
    ChatGroup::ALL
        .into_iter()
        .filter_map(|group| {
            let members: Vec<TreeRow<'a>> = rows
                .iter()
                .enumerate()
                .filter(|(ix, _)| tree_group.get(&roots[*ix]) == Some(&group))
                .map(|(_, row)| *row)
                .collect();
            (!members.is_empty()).then_some((group, members))
        })
        .collect()
}

/// How many top-level chats (with their sub-chats) are in each group.
pub fn group_count(rows: &[TreeRow<'_>]) -> usize {
    rows.iter().filter(|r| r.depth == 0).count()
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{ChatOrigin, ChatStatus, PermissionMode, WorkspaceMode};

    use super::*;

    fn chat(id: &str, parent: Option<&str>, origin: ChatOrigin, created: i64) -> Chat {
        Chat {
            id: id.into(),
            project_id: "p".into(),
            planet_name: id.into(),
            title: None,
            agent_id: "claude".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Auto,
            status: ChatStatus::Idle,
            workspace: WorkspaceMode::Shared,
            branch: None,
            pinned: false,
            archived: false,
            created_at: created,
            updated_at: created,
            parent_chat_id: parent.map(Into::into),
            origin,
        }
    }

    fn sample() -> Vec<Chat> {
        use ChatOrigin::*;
        vec![
            chat("sun", None, User, 1),
            chat("venus", Some("sun"), SubChat, 3),
            chat("moon", None, User, 2),
            chat("mars", Some("venus"), SubChatUser, 4),
            chat("earth", Some("sun"), SubChat, 2),
            // A handoff is not a sub-chat: it stays top level.
            chat("pluto", Some("sun"), Handoff, 5),
            // Its parent is not in the list (archived): top level.
            chat("ceres", Some("gone"), SubChat, 6),
        ]
    }

    fn shape(rows: &[TreeRow<'_>]) -> Vec<(String, usize, usize, usize)> {
        rows.iter().map(|r| (r.chat.id.clone(), r.depth, r.children, r.descendants)).collect()
    }

    #[test]
    fn chats_kept_on_top_come_first_with_their_sub_chats() {
        let mut chats = sample();
        chats.iter_mut().find(|c| c.id == "moon").unwrap().pinned = true;
        let refs: Vec<&Chat> = chats.iter().collect();
        let order: Vec<String> = tree_rows(&refs).iter().map(|r| r.chat.id.clone()).collect();
        assert_eq!(order, ["moon", "sun", "earth", "venus", "mars", "pluto", "ceres"]);
    }

    #[test]
    fn sub_chats_follow_their_parent_oldest_first() {
        let chats = sample();
        let refs: Vec<&Chat> = chats.iter().collect();
        let rows = tree_rows(&refs);
        let expected = [
            ("sun", 0, 2, 3),
            ("earth", 1, 0, 0),
            ("venus", 1, 1, 1),
            ("mars", 2, 0, 0),
            ("moon", 0, 0, 0),
            ("pluto", 0, 0, 0),
            ("ceres", 0, 0, 0),
        ];
        let expected: Vec<(String, usize, usize, usize)> =
            expected.iter().map(|(id, d, c, n)| (id.to_string(), *d, *c, *n)).collect();
        assert_eq!(shape(&rows), expected);
        let depths: Vec<usize> = rows.iter().map(|r| r.depth).collect();
        let graph = bhippi_ui::graph::layout(&depths);
        assert!(graph[0].rail_down && graph[1].rail_continues && !graph[2].rail_continues);
        assert!(graph[2].rail_down && graph[3].branch);
        assert_eq!(roots(&rows), [0, 0, 0, 0, 4, 5, 6]);
    }

    #[test]
    fn folding_hides_whole_subtrees() {
        let chats = sample();
        let refs: Vec<&Chat> = chats.iter().collect();
        let rows = tree_rows(&refs);
        let names =
            |rows: &[TreeRow<'_>]| rows.iter().map(|r| r.chat.id.clone()).collect::<Vec<_>>();
        assert_eq!(visible(&rows, |_| true).len(), rows.len());
        assert_eq!(
            names(&visible(&rows, |id| id != "venus")),
            ["sun", "earth", "venus", "moon", "pluto", "ceres"]
        );
        assert_eq!(names(&visible(&rows, |id| id != "sun")), ["sun", "moon", "pluto", "ceres"]);
    }

    #[test]
    fn a_tree_is_live_while_any_chat_in_it_works() {
        let mut chats = sample();
        chats[3].status = ChatStatus::Running; // mars, under venus under sun
        let refs: Vec<&Chat> = chats.iter().collect();
        let rows = tree_rows(&refs);
        let live = live_trees(&rows, |c| Dot::of(c.status, false));
        assert_eq!(live, [true, true, true, true, false, false, false]);
    }

    #[test]
    fn trees_join_their_most_pressing_group() {
        let mut chats = sample();
        chats[3].status = ChatStatus::Waiting; // mars, deep under sun
        chats[2].status = ChatStatus::Running; // moon
        chats[6].status = ChatStatus::Done; // ceres
        let refs: Vec<&Chat> = chats.iter().collect();
        let rows = tree_rows(&refs);
        let groups = grouped(&rows, |c| Dot::of(c.status, false));
        let shape: Vec<(ChatGroup, Vec<String>, usize)> = groups
            .iter()
            .map(|(g, rows)| {
                (*g, rows.iter().map(|r| r.chat.id.clone()).collect(), group_count(rows))
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                (ChatGroup::Active, vec!["moon".to_string()], 1),
                (
                    ChatGroup::NeedsYou,
                    ["sun", "earth", "venus", "mars"].map(String::from).to_vec(),
                    1
                ),
                (ChatGroup::Done, vec!["ceres".to_string()], 1),
                (ChatGroup::Idle, vec!["pluto".to_string()], 1),
            ]
        );
        // Empty groups are left out; failed chats need the user too.
        let mut quiet = sample();
        quiet[5].status = ChatStatus::Error;
        let refs: Vec<&Chat> = quiet.iter().collect();
        let rows = tree_rows(&refs);
        let groups: Vec<ChatGroup> =
            grouped(&rows, |c| Dot::of(c.status, false)).into_iter().map(|(g, _)| g).collect();
        assert_eq!(groups, [ChatGroup::NeedsYou, ChatGroup::Idle]);
        for group in ChatGroup::ALL {
            assert_eq!(ChatGroup::from_key(group.key()), Some(group));
        }
    }

    #[test]
    fn parent_loops_do_not_hang_or_lose_chats() {
        use ChatOrigin::*;
        let chats = [chat("a", Some("b"), SubChat, 1), chat("b", Some("a"), SubChat, 2)];
        let refs: Vec<&Chat> = chats.iter().collect();
        let rows = tree_rows(&refs);
        assert_eq!(rows.len(), 2);
    }
}
