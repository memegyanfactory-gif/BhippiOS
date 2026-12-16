//! What every chat knows about the others (plan U12): a live overview of
//! the user's chats, read from the store at the moment it is asked for;
//! names that resolve however they are typed, with did-you-mean on a miss;
//! and the short standing line each turn carries ("You are Saturn in Page
//! maker. Page maker has 3 chats: …"), so a chat knows the basics without a
//! tool call.
//!
//! The Orchestrator's hidden workspace is left out: its chat is not one of
//! the user's project chats.

use bhippi_protocol::{Chat, ChatOrigin, ChatStatus};

use crate::{Inner, is_settled, lock};

/// One chat as the awareness tools describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenChat {
    pub id: String,
    /// The planet name ("Saturn").
    pub planet: String,
    /// The name the user gave it, shown in the sidebar instead of the planet.
    pub title: Option<String>,
    pub project_id: String,
    pub project: String,
    /// The agent's display name.
    pub agent: String,
    pub model: Option<String>,
    pub status: ChatStatus,
    /// How it came from another chat, in words: "sub-chat of Saturn". Only a
    /// sub-chat says so; its parent alone can manage it with `subchat_*`.
    pub parent: Option<String>,
    pub archived: bool,
    /// The chat that asked.
    pub me: bool,
    /// Shown in one of the projects window's chat panels.
    pub on_screen: bool,
    /// The focused chat.
    pub focused: bool,
    /// What it is doing right now, one line (only while it works).
    pub activity: Option<String>,
    pub updated_at: i64,
}

impl OpenChat {
    /// What the user sees in the sidebar: the title, or the planet name.
    pub fn shown(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.planet)
    }

    /// `"Page fixes" (Saturn)`, or `Saturn` when it has no title.
    pub fn label(&self) -> String {
        match &self.title {
            Some(title) if !title.eq_ignore_ascii_case(&self.planet) => {
                format!("\"{title}\" ({})", self.planet)
            }
            _ => self.planet.clone(),
        }
    }

    pub fn working(&self) -> bool {
        !is_settled(self.status)
    }
}

/// Every chat of the user's projects, archived ones included, as they stand
/// now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overview {
    pub chats: Vec<OpenChat>,
    pub terminals: Vec<crate::app_nav::TerminalInfo>,
    /// The caller's project, when the caller is a project chat.
    pub my_project: Option<String>,
}

impl Overview {
    pub fn me(&self) -> Option<&OpenChat> {
        self.chats.iter().find(|c| c.me)
    }

    /// The chats that are not archived.
    pub fn open(&self) -> impl Iterator<Item = &OpenChat> {
        self.chats.iter().filter(|c| !c.archived)
    }

    /// The caller's project's chats first, then the others; working chats
    /// before idle ones; newest first.
    fn sorted(&self) -> Vec<&OpenChat> {
        let mut chats: Vec<&OpenChat> = self.open().collect();
        chats.sort_by_key(|c| {
            (
                Some(&c.project_id) != self.my_project.as_ref(),
                c.project.to_lowercase(),
                !c.me,
                !c.working(),
                std::cmp::Reverse(c.updated_at),
            )
        });
        chats
    }

    /// `chat_list`'s answer: totals first, then one line per chat grouped by
    /// project, the caller marked "you". `project` keeps one project (by
    /// name, any case).
    pub fn list(&self, project: Option<&str>) -> Result<String, String> {
        self.format_list(project, false)
    }

    pub fn inventory(&self, project: Option<&str>) -> Result<String, String> {
        self.format_list(project, true)
    }

    fn format_list(&self, project: Option<&str>, detailed: bool) -> Result<String, String> {
        let mut chats = self.sorted();
        let wanted_project = project.map(str::trim).filter(|p| !p.is_empty());
        let terminals: Vec<_> = self
            .terminals
            .iter()
            .filter(|t| {
                wanted_project.is_none_or(|name| {
                    t.project.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(name))
                })
            })
            .collect();
        if let Some(wanted) = wanted_project {
            let known = |c: &&OpenChat| c.project.eq_ignore_ascii_case(wanted);
            if terminals.is_empty()
                && !self.chats.iter().any(|c| c.project.eq_ignore_ascii_case(wanted))
            {
                let mut names: Vec<&str> = self.chats.iter().map(|c| c.project.as_str()).collect();
                names.sort_unstable();
                names.dedup();
                return Err(format!(
                    "There is no project \"{wanted}\" with chats. Projects with chats: {}.",
                    if names.is_empty() { "none".to_string() } else { names.join(", ") }
                ));
            }
            chats.retain(known);
        }
        let mut out = self.totals();
        if let Some(me) = self.me() {
            out.push_str(&format!(" You are {} in {}.", me.label(), me.project));
        }
        let mut project = None;
        for chat in chats {
            if project != Some(&chat.project_id) {
                project = Some(&chat.project_id);
                let count = self.open().filter(|c| c.project_id == chat.project_id).count();
                out.push_str(&format!("\n{} ({count}):", chat.project));
            }
            out.push_str(&format!("\n- {}", line(chat)));
        }
        if detailed {
            for chat in self
                .open()
                .filter(|c| wanted_project.is_none_or(|p| c.project.eq_ignore_ascii_case(p)))
            {
                out.push_str(&format!(
                    "\n{} in {} [chat id {}]",
                    chat.label(),
                    chat.project,
                    chat.id
                ));
            }
        }
        if detailed || !terminals.is_empty() {
            out.push_str(&format!("\nOpen terminal tabs: {}", terminals.len()));
        }
        for terminal in terminals {
            out.push_str(&format!("\n- {}", terminal.line()));
        }
        let archived = self.chats.iter().filter(|c| c.archived).count();
        if archived > 0 {
            out.push_str(&format!(
                "\n({archived} archived chat{} not listed.)",
                if archived == 1 { "" } else { "s" }
            ));
        }
        Ok(out)
    }

    /// "4 chats in 2 projects, 1 working."
    pub fn totals(&self) -> String {
        let open: Vec<&OpenChat> = self.open().collect();
        let mut projects: Vec<&str> = open.iter().map(|c| c.project_id.as_str()).collect();
        projects.sort_unstable();
        projects.dedup();
        let working = open.iter().filter(|c| c.working()).count();
        format!(
            "{} chat{} in {} project{}, {working} working.",
            open.len(),
            if open.len() == 1 { "" } else { "s" },
            projects.len(),
            if projects.len() == 1 { "" } else { "s" },
        )
    }

    /// The chat `query` names: a chat id, or a planet name or title in any
    /// case, the caller's project first, then every project, then archived
    /// chats. A miss lists the chats there are and the closest names.
    pub fn resolve(&self, query: &str) -> Result<&OpenChat, String> {
        let wanted = clean(query);
        if wanted.is_empty() {
            return Err("Name a chat (its name, title or id).".into());
        }
        if let Some(chat) = self.chats.iter().find(|c| c.id == wanted) {
            return Ok(chat);
        }
        let low = wanted.to_lowercase();
        let named = |c: &&OpenChat| {
            c.planet.to_lowercase() == low
                || c.title.as_deref().is_some_and(|t| t.trim().to_lowercase() == low)
                || c.label().to_lowercase() == low
        };
        let mine = |c: &&OpenChat| Some(&c.project_id) == self.my_project.as_ref();
        let tiers: [&dyn Fn(&&OpenChat) -> bool; 3] =
            [&|c| !c.archived && mine(c), &|c| !c.archived, &|c| c.archived];
        for tier in tiers {
            let found: Vec<&OpenChat> = self.chats.iter().filter(|c| named(c) && tier(c)).collect();
            match found.as_slice() {
                [] => {}
                [one] => return Ok(one),
                many => {
                    let which: Vec<String> = many
                        .iter()
                        .map(|c| format!("{} in {} (id {})", c.label(), c.project, c.id))
                        .collect();
                    return Err(format!(
                        "Several chats are called \"{wanted}\": {}. Pass the id.",
                        which.join("; ")
                    ));
                }
            }
        }
        // "Satrun" → Saturn; "page" → "Page fixes".
        let mut close: Vec<(usize, &OpenChat)> = self
            .open()
            .filter_map(|c| {
                let names = [Some(c.planet.as_str()), c.title.as_deref()];
                names
                    .into_iter()
                    .flatten()
                    .map(|n| {
                        let n = n.to_lowercase();
                        if n.contains(&low) || (low.len() >= 4 && low.contains(&n)) {
                            0
                        } else {
                            distance(&n, &low)
                        }
                    })
                    .min()
                    .map(|d| (d, c))
            })
            .filter(|(d, _)| *d <= (low.chars().count() / 3).max(2))
            .collect();
        close.sort_by_key(|(d, c)| (*d, c.updated_at.wrapping_neg()));
        let mut out = format!("No chat is called \"{wanted}\".");
        if !close.is_empty() {
            let names: Vec<String> = close
                .iter()
                .take(3)
                .map(|(_, c)| format!("{} in {}", c.label(), c.project))
                .collect();
            out.push_str(&format!(" Did you mean {}?", names.join(" or ")));
        }
        let open: Vec<String> = self
            .sorted()
            .iter()
            .take(20)
            .map(|c| format!("{} ({})", c.label(), c.project))
            .collect();
        if open.is_empty() {
            out.push_str(" The user has no chats open.");
        } else {
            let more = self.open().count().saturating_sub(open.len());
            out.push_str(&format!(" Chats: {}", open.join(", ")));
            if more > 0 {
                out.push_str(&format!(" and {more} more (see chat_list)"));
            }
            out.push('.');
        }
        Err(out)
    }

    /// The standing line a chat's turn carries: who it is and what is open,
    /// in a few dozen tokens. `None` for a chat outside the user's projects.
    pub fn context_line(&self, tools: bool) -> Option<String> {
        const SHOWN: usize = 8;
        let me = self.me()?;
        let mut out = format!("[Bhippi, live: you are {} in project {}. ", me.label(), me.project);
        let mine: Vec<&OpenChat> = self
            .sorted()
            .into_iter()
            .filter(|c| Some(&c.project_id) == self.my_project.as_ref())
            .collect();
        let names: Vec<String> = mine
            .iter()
            .take(SHOWN)
            .map(|c| {
                let mut tags = Vec::new();
                // Its own status changes every turn and is no news to it.
                if c.me {
                    tags.push("you".to_string());
                } else {
                    tags.push(c.status.as_str().to_string());
                }
                if c.on_screen {
                    tags.push("on screen".into());
                }
                format!("{} ({})", c.label(), tags.join(", "))
            })
            .collect();
        out.push_str(&format!(
            "This project has {} chat{}: {}",
            mine.len(),
            if mine.len() == 1 { "" } else { "s" },
            names.join(", ")
        ));
        if mine.len() > SHOWN {
            out.push_str(&format!(" and {} more", mine.len() - SHOWN));
        }
        out.push('.');
        let others: Vec<&OpenChat> =
            self.open().filter(|c| Some(&c.project_id) != self.my_project.as_ref()).collect();
        if !others.is_empty() {
            let working = others.iter().filter(|c| c.working()).count();
            out.push_str(&format!(
                " Other projects: {} chat{} ({working} working).",
                others.len(),
                if others.len() == 1 { "" } else { "s" }
            ));
        }
        if tools {
            out.push_str(
                " This can be out of date: for questions about chats, call chat_list or \
                 app_state first.",
            );
        }
        let tabs =
            self.terminals.iter().filter(|t| t.project_id.as_ref() == Some(&me.project_id)).count();
        if tabs > 0 {
            out.push_str(&format!(" Project terminal tabs: {tabs}."));
        }
        out.push(']');
        Some(out)
    }
}

/// How a chat relates to the chat it came from. A handoff is a chat of its
/// own, so it is never called a sub-chat.
fn relation(origin: ChatOrigin, from: &str) -> Option<String> {
    match origin {
        ChatOrigin::SubChat | ChatOrigin::SubChatUser => Some(format!("sub-chat of {from}")),
        ChatOrigin::Handoff => Some(format!("handed off from {from}, not its sub-chat")),
        ChatOrigin::Orchestrator => Some(format!("started by {from}")),
        ChatOrigin::User => None,
    }
}

/// One chat, one line: name, agent, status and where it shows.
fn line(chat: &OpenChat) -> String {
    let mut parts = vec![chat.label()];
    if chat.me {
        parts[0].push_str(" (you)");
    }
    let model = chat.model.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
    parts.push(format!("{}{model}", chat.agent));
    parts.push(chat.status.as_str().to_string());
    if chat.focused {
        parts.push("on screen, focused".into());
    } else if chat.on_screen {
        parts.push("on screen".into());
    }
    if let Some(parent) = &chat.parent {
        parts.push(parent.clone());
    }
    if let Some(activity) = &chat.activity {
        parts.push(format!("\"{activity}\""));
    }
    parts.join(" · ")
}

/// `chat_status`'s answer for one chat.
pub fn status_line(chat: &OpenChat) -> String {
    let mut out = format!("{} — project {}: {}", line(chat), chat.project, state(chat));
    if chat.archived {
        out.push_str(" It is archived.");
    }
    out.push_str(&format!(" [chat id {}]", chat.id));
    out
}

/// What the status means for whoever asks.
pub fn state(chat: &OpenChat) -> String {
    let name = chat.shown();
    match chat.status {
        ChatStatus::Running | ChatStatus::Queued => format!("{name} is still working."),
        ChatStatus::Waiting => {
            format!("{name} is waiting for the user (an approval or a question).")
        }
        ChatStatus::Error => format!("{name} stopped with an error."),
        ChatStatus::Idle | ChatStatus::Done => format!("{name} has finished its turn."),
    }
}

/// Quotes, "chat " and stray spaces around a typed name taken off.
fn clean(query: &str) -> String {
    let text = query.trim().trim_matches(|c| matches!(c, '"' | '\'' | '`' | '“' | '”'));
    let text = match text.get(..5) {
        Some(head) if head.eq_ignore_ascii_case("chat ") => &text[5..],
        _ => text,
    };
    text.trim().to_string()
}

/// Edit distance between two short names.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(row[j + 1] + 1);
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The overview as `me` (a chat id, or `None`) sees it, read now.
pub(crate) fn overview(inner: &Inner, me: Option<&str>) -> Overview {
    let view = lock(&inner.app_view).clone();
    let (chats, projects, hidden) = {
        let store = lock(&inner.store);
        let chats = store.list_chats().unwrap_or_default();
        let projects = store.list_projects().unwrap_or_default();
        let hidden: Vec<String> = chats
            .iter()
            .map(|c| c.project_id.clone())
            .filter(|p| store.is_hidden_project(p).unwrap_or(false))
            .collect();
        (chats, projects, hidden)
    };
    let live = lock(&inner.live);
    let name_of =
        |id: &str| chats.iter().find(|c| c.id == id).map(|c| c.display_name().to_string());
    let my_project = me
        .and_then(|me| chats.iter().find(|c| c.id == me))
        .map(|c| c.project_id.clone())
        .filter(|p| !hidden.contains(p));
    let listed = chats
        .iter()
        .filter(|c| !hidden.contains(&c.project_id))
        .map(|c: &Chat| OpenChat {
            id: c.id.clone(),
            planet: c.planet_name.clone(),
            title: c.title.clone().filter(|t| !t.trim().is_empty()),
            project_id: c.project_id.clone(),
            project: projects
                .iter()
                .find(|p| p.id == c.project_id)
                .map_or_else(String::new, |p| p.name.clone()),
            agent: inner
                .adapters
                .get(&c.agent_id)
                .map_or_else(|| c.agent_id.clone(), |a| a.display_name().to_string()),
            model: c.model.clone(),
            status: c.status,
            parent: c
                .parent_chat_id
                .as_deref()
                .and_then(name_of)
                .and_then(|from| relation(c.origin, &from)),
            archived: c.archived,
            me: Some(c.id.as_str()) == me,
            on_screen: view.pane_ids.contains(&c.id),
            focused: view.chat_id.as_deref() == Some(c.id.as_str()),
            activity: live.view(&c.id).and_then(|v| v.activity).filter(|_| !is_settled(c.status)),
            updated_at: c.updated_at,
        })
        .collect();
    Overview { chats: listed, my_project, terminals: view.terminals }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(planet: &str, title: Option<&str>, project: &str, status: ChatStatus) -> OpenChat {
        OpenChat {
            id: format!("id-{planet}-{project}"),
            planet: planet.into(),
            title: title.map(String::from),
            project_id: format!("p-{project}"),
            project: project.into(),
            agent: "Claude".into(),
            model: None,
            status,
            parent: None,
            archived: false,
            me: false,
            on_screen: false,
            focused: false,
            activity: None,
            updated_at: 0,
        }
    }

    /// Three chats in Page maker (the caller Saturn, Neptune titled "Login
    /// fix", Sun) and one in Shop.
    fn three() -> Overview {
        let mut saturn = chat("Saturn", None, "Page maker", ChatStatus::Idle);
        saturn.me = true;
        saturn.on_screen = true;
        let mut neptune = chat("Neptune", Some("Login fix"), "Page maker", ChatStatus::Running);
        neptune.on_screen = true;
        neptune.activity = Some("Running the tests".into());
        let sun = chat("Sun", None, "Page maker", ChatStatus::Idle);
        let mercury = chat("Mercury", None, "Shop", ChatStatus::Waiting);
        Overview {
            chats: vec![saturn, neptune, sun, mercury],
            my_project: Some("p-Page maker".into()),
            terminals: vec![],
        }
    }

    #[test]
    fn the_list_counts_every_chat_and_marks_the_caller() {
        let text = three().list(None).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "4 chats in 2 projects, 2 working. You are Saturn in Page maker.");
        assert_eq!(lines[1], "Page maker (3):");
        assert_eq!(lines[2], "- Saturn (you) · Claude · idle · on screen");
        assert_eq!(
            lines[3],
            "- \"Login fix\" (Neptune) · Claude · running · on screen · \"Running the tests\""
        );
        assert_eq!(lines[4], "- Sun · Claude · idle");
        assert_eq!(lines[5], "Shop (1):");
        assert_eq!(lines.len(), 7);
        let shop = three().list(Some("shop")).unwrap();
        assert!(shop.contains("Shop (1):") && !shop.contains("- Sun"), "{shop}");
        assert!(three().list(Some("Nowhere")).unwrap_err().contains("Page maker, Shop"));
    }

    #[test]
    fn names_resolve_in_any_case_by_planet_title_or_id() {
        let o = three();
        assert_eq!(o.resolve("neptune").unwrap().planet, "Neptune");
        assert_eq!(o.resolve("LOGIN FIX").unwrap().planet, "Neptune");
        assert_eq!(o.resolve("\"Login fix\"").unwrap().planet, "Neptune");
        assert_eq!(o.resolve("chat sun").unwrap().planet, "Sun");
        assert_eq!(o.resolve("id-Mercury-Shop").unwrap().planet, "Mercury");
        assert_eq!(o.resolve("mercury").unwrap().project, "Shop", "other projects too");
    }

    #[test]
    fn the_callers_project_wins_and_ties_elsewhere_ask_for_the_id() {
        let mut o = three();
        o.chats.push(chat("Sun", None, "Shop", ChatStatus::Idle));
        assert_eq!(o.resolve("Sun").unwrap().project, "Page maker");
        o.chats.push(chat("Mercury", None, "Blog", ChatStatus::Idle));
        let err = o.resolve("mercury").unwrap_err();
        assert!(err.starts_with("Several chats are called \"mercury\""), "{err}");
        assert!(err.contains("id-Mercury-Blog") && err.contains("id-Mercury-Shop"), "{err}");
    }

    #[test]
    fn a_miss_never_only_says_no_and_suggests_close_names() {
        let o = three();
        let err = o.resolve("Satrun").unwrap_err();
        assert!(
            err.starts_with("No chat is called \"Satrun\". Did you mean Saturn in Page maker?")
        );
        assert!(err.contains("Chats: Saturn (Page maker), \"Login fix\" (Neptune) (Page maker)"));
        let err = o.resolve("login").unwrap_err();
        assert!(err.contains("Did you mean \"Login fix\" (Neptune)"), "{err}");
        let err = o.resolve("Andromeda").unwrap_err();
        assert!(!err.contains("Did you mean") && err.contains("Mercury (Shop)"), "{err}");
    }

    #[test]
    fn archived_chats_are_found_last_and_said_so() {
        let mut o = three();
        let mut old = chat("Pluto", None, "Page maker", ChatStatus::Idle);
        old.archived = true;
        o.chats.push(old);
        let pluto = o.resolve("pluto").unwrap();
        assert!(status_line(pluto).contains("It is archived."));
        assert!(o.list(None).unwrap().ends_with("(1 archived chat not listed.)"));
        assert!(o.totals().starts_with("4 chats"));
    }

    #[test]
    fn the_standing_line_says_who_and_what_is_open() {
        let line = three().context_line(true).unwrap();
        assert_eq!(
            line,
            "[Bhippi, live: you are Saturn in project Page maker. This project has 3 chats: \
             Saturn (you, on screen), \"Login fix\" (Neptune) (running, on screen), Sun \
             (idle). Other projects: 1 chat (1 working). This can be out of date: for questions \
             about chats, call chat_list or app_state first.]"
        );
        assert!(!three().context_line(false).unwrap().contains("chat_list"));
        let mut nobody = three();
        nobody.chats.iter_mut().for_each(|c| c.me = false);
        assert_eq!(nobody.context_line(true), None);
    }

    #[test]
    fn project_terminals_are_independent_of_chat_counts_and_focus() {
        let mut snapshot = three();
        for (id, name) in [(1, "Page maker"), (2, "Terminal only")] {
            snapshot.terminals.push(crate::app_nav::TerminalInfo {
                id,
                project_id: Some(format!("p-{name}")),
                project: Some(name.into()),
                selected: id == 2,
                kind: "shell".into(),
                state: "open".into(),
            });
        }
        let list = snapshot.inventory(Some("page MAKER")).unwrap();
        assert!(list.contains("Terminal #1") && !list.contains("Terminal #2"));
        assert!(list.contains("[chat id "));
        assert!(snapshot.context_line(true).unwrap().contains("Project terminal tabs: 1"));
        let only = snapshot.list(Some("Terminal only")).unwrap();
        assert!(only.contains("Terminal #2 in Terminal only") && only.contains("selected"));
        snapshot.terminals.clear();
        assert!(snapshot.list(Some("Terminal only")).is_err());
    }

    #[test]
    fn only_a_sub_chat_is_called_one() {
        let said = |origin| relation(origin, "Europa").unwrap_or_default();
        assert_eq!(said(ChatOrigin::SubChat), "sub-chat of Europa");
        assert_eq!(said(ChatOrigin::SubChatUser), "sub-chat of Europa");
        assert_eq!(said(ChatOrigin::Handoff), "handed off from Europa, not its sub-chat");
        assert_eq!(said(ChatOrigin::Orchestrator), "started by Europa");
        assert_eq!(said(ChatOrigin::User), "");
        let mut neptune = chat("Neptune", None, "Page maker", ChatStatus::Running);
        neptune.parent = relation(ChatOrigin::Handoff, "Europa");
        assert!(line(&neptune).contains("handed off from Europa"));
    }

    #[test]
    fn edit_distance() {
        assert_eq!(distance("saturn", "satrun"), 2);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("venus", "venus"), 0);
    }
}
