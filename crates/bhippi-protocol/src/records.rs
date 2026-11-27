use serde::{Deserialize, Serialize};

use crate::{ChatStatus, PermissionMode};

/// A folder registered with Bhippi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// One conversation with one agent inside a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub project_id: String,
    pub planet_name: String,
    /// User-chosen title; the planet name is shown when absent.
    pub title: Option<String>,
    pub agent_id: String,
    /// Model chosen for this chat; `None` uses the agent's default.
    pub model: Option<String>,
    /// Reasoning effort chosen for this chat; `None` uses the model's default.
    pub effort: Option<String>,
    pub mode: PermissionMode,
    pub status: ChatStatus,
    /// Whether the chat works in the project folder or in its own git worktree.
    pub workspace: WorkspaceMode,
    /// The worktree's branch, e.g. `bhippi/sun`. `None` for shared chats.
    pub branch: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// The chat this one was started from (a handoff's source, or the
    /// Orchestrator chat that spawned it).
    pub parent_chat_id: Option<String>,
    /// How the chat came to be.
    pub origin: ChatOrigin,
}

/// Who started a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatOrigin {
    /// The user, from the sidebar or a project.
    #[default]
    User,
    /// A handoff from another chat (`parent_chat_id`).
    Handoff,
    /// The Orchestrator's `chat_spawn` (`parent_chat_id` is its chat).
    Orchestrator,
    /// A sub-chat its parent chat's agent started (`subchat_spawn`); its
    /// results go back to that agent.
    SubChat,
    /// A sub-chat the user started by hand under another chat ("New
    /// sub-chat…" or `/subchat`); the parent gets a result card only.
    SubChatUser,
}

impl ChatOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Handoff => "handoff",
            Self::Orchestrator => "orchestrator",
            Self::SubChat => "subchat",
            Self::SubChatUser => "subchat-user",
        }
    }

    /// A sub-chat (by its parent's agent or by the user): it hangs under its
    /// parent in the sidebar.
    pub const fn is_subchat(self) -> bool {
        matches!(self, Self::SubChat | Self::SubChatUser)
    }

    /// Unknown values read back from storage fall back to `User`.
    pub fn parse(s: &str) -> Self {
        match s {
            "handoff" => Self::Handoff,
            "orchestrator" => Self::Orchestrator,
            "subchat" => Self::SubChat,
            "subchat-user" => Self::SubChatUser,
            _ => Self::User,
        }
    }
}

/// Work passed from one chat to another: the brief the new chat got first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    pub id: String,
    pub from_chat_id: Option<String>,
    pub to_chat_id: Option<String>,
    /// The brief, as sent (markdown).
    pub brief_md: String,
    /// Changed files attached to the brief, relative to the chat's folder.
    pub files: Vec<String>,
    pub status: HandoffStatus,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// Where a handoff stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HandoffStatus {
    /// The brief went to the new chat as its first message.
    #[default]
    Sent,
    /// The new chat finished its first turn on the brief.
    Done,
    /// The new chat could not start on it.
    Failed,
}

impl HandoffStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "done" => Self::Done,
            "failed" => Self::Failed,
            _ => Self::Sent,
        }
    }
}

/// Where a chat's agent edits files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceMode {
    /// The project folder itself, shared with every other shared chat.
    #[default]
    Shared,
    /// A git worktree on its own branch, so parallel agents never overwrite each other.
    Worktree,
}

impl WorkspaceMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }

    /// Unknown values read back from storage fall back to `Shared`.
    pub fn parse(s: &str) -> Self {
        match s {
            "worktree" => Self::Worktree,
            _ => Self::Shared,
        }
    }
}

impl Chat {
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.planet_name)
    }
}

/// How an account signs its agent's CLI in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    /// The CLI's normal sign-in: no environment override at all.
    Default,
    /// An isolated config folder (`profile_dir`) selected through the CLI's
    /// config-directory variable; signed in once in a terminal.
    Profile,
    /// An API key held in the OS credential store (never in the database),
    /// passed to the CLI through its API-key variable.
    ApiKey,
}

impl AccountKind {
    pub const ALL: [Self; 3] = [Self::Default, Self::Profile, Self::ApiKey];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Profile => "profile",
            Self::ApiKey => "api_key",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// One way of signing an agent in. An agent with no accounts uses its CLI's
/// normal sign-in, exactly as if accounts did not exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub agent_id: String,
    pub label: String,
    pub kind: AccountKind,
    /// The isolated config folder, for `Profile` accounts.
    pub profile_dir: Option<std::path::PathBuf>,
    /// The user's order within the agent; lower comes first.
    pub priority: i64,
    pub enabled: bool,
    /// Unix seconds until which the account is used up.
    pub exhausted_until: Option<i64>,
    pub exhausted_reason: Option<crate::ExhaustedReason>,
    /// The sign-in is missing or expired. Cleared only by a successful start
    /// or by the user, never by time.
    pub needs_login: bool,
    /// Unix milliseconds of the last turn that ran on it.
    pub last_used_at: Option<i64>,
    /// Unix milliseconds.
    pub created_at: i64,
    /// Who the account is signed in as, as its CLI last reported it.
    pub identity: Option<AccountIdentity>,
}

/// Who an account is signed in as, as its CLI reports it. Every field is
/// optional: an API key has no email, a personal plan has no organization.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountIdentity {
    pub email: Option<String>,
    pub org_id: Option<String>,
    pub org_name: Option<String>,
    /// The plan, already readable ("Max", "Team", "Plus").
    pub plan: Option<String>,
}

impl AccountIdentity {
    /// Whether `other` is the same sign-in: the same email (ignoring case),
    /// unless both name an organization and they differ (one person on a
    /// personal plan and on a team plan has two separate limits).
    pub fn same_as(&self, other: &Self) -> bool {
        let (Some(a), Some(b)) = (&self.email, &other.email) else { return false };
        if !a.trim().eq_ignore_ascii_case(b.trim()) {
            return false;
        }
        match (&self.org_id, &other.org_id) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        }
    }

    /// "a•••@example.com · Team": the masked email and the plan, when known.
    pub fn summary(&self) -> Option<String> {
        let parts: Vec<String> = [self.email.as_deref().map(masked_email), self.plan.clone()]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
    }
}

/// "alice@example.com" → "a•••@example.com": enough to tell accounts apart
/// on screen without showing the whole address.
pub fn masked_email(email: &str) -> String {
    let email = email.trim();
    let (local, domain) = email.split_once('@').unwrap_or((email, ""));
    let first: String = local.chars().take(1).collect();
    if domain.is_empty() {
        format!("{first}\u{2022}\u{2022}\u{2022}")
    } else {
        format!("{first}\u{2022}\u{2022}\u{2022}@{domain}")
    }
}

impl Account {
    /// The name chats show: "Work · w•••@example.com" once its email is known.
    pub fn shown_name(&self) -> String {
        match self.identity.as_ref().and_then(|i| i.email.as_deref()) {
            Some(email) => format!("{} \u{b7} {}", self.label, masked_email(email)),
            None => self.label.clone(),
        }
    }

    /// Whether the account is exhausted at `now` (Unix seconds).
    pub fn is_exhausted(&self, now: i64) -> bool {
        self.exhausted_until.is_some_and(|until| until > now)
    }

    /// Whether a turn may run on it now: enabled, signed in and not exhausted.
    pub fn is_usable(&self, now: i64) -> bool {
        self.enabled && !self.needs_login && !self.is_exhausted(now)
    }
}

/// How the next account is chosen when a chat needs one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwitchStrategy {
    /// The first usable account in the user's order.
    #[default]
    Priority,
    /// The usable account after the one used most recently, in the user's order.
    RoundRobin,
    /// The usable account that has gone longest without a turn.
    LeastRecentlyUsed,
}

impl SwitchStrategy {
    pub const ALL: [Self; 3] = [Self::Priority, Self::RoundRobin, Self::LeastRecentlyUsed];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Priority => "priority",
            Self::RoundRobin => "round-robin",
            Self::LeastRecentlyUsed => "least-recently-used",
        }
    }

    /// Unknown values fall back to `Priority`.
    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|v| v.as_str() == s).unwrap_or_default()
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Priority => "Priority order",
            Self::RoundRobin => "Round robin",
            Self::LeastRecentlyUsed => "Least recently used",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(email: &str, org: Option<&str>) -> AccountIdentity {
        AccountIdentity {
            email: Some(email.into()),
            org_id: org.map(Into::into),
            ..AccountIdentity::default()
        }
    }

    #[test]
    fn identities_match_on_email_unless_their_organizations_differ() {
        assert!(id("A@x.com", None).same_as(&id("a@x.com ", Some("o1"))));
        assert!(id("a@x.com", Some("o1")).same_as(&id("a@x.com", Some("o1"))));
        assert!(!id("a@x.com", Some("o1")).same_as(&id("a@x.com", Some("o2"))));
        assert!(!id("a@x.com", None).same_as(&id("b@x.com", None)));
        assert!(!AccountIdentity::default().same_as(&AccountIdentity::default()));
    }

    #[test]
    fn emails_are_masked() {
        assert_eq!(masked_email("alice@example.com"), "a\u{2022}\u{2022}\u{2022}@example.com");
        assert_eq!(masked_email("bob"), "b\u{2022}\u{2022}\u{2022}");
        let mut identity = id("bob@corp.io", None);
        identity.plan = Some("Team".into());
        assert_eq!(identity.summary().unwrap(), "b\u{2022}\u{2022}\u{2022}@corp.io \u{b7} Team");
        assert_eq!(AccountIdentity::default().summary(), None);
    }
}
