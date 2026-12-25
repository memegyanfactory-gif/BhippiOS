//! Several accounts per agent: what each CLI supports, how an account becomes
//! a CLI environment, where API keys live, and how the next account is chosen.
//!
//! The routing itself (which account a turn runs on, switching when one runs
//! out) lives in the chat actor in `lib.rs`.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bhippi_protocol::{Account, AccountKind, AgentEvent, ExhaustedReason, SwitchStrategy};
use bhippi_store::StoreError;

/// How long an account is held back when its CLI reports a limit without a
/// reset time (seconds).
pub const DEFAULT_COOLDOWN_SECS: i64 = 60 * 60;

/// The service name API keys are stored under in the OS credential store
/// (user name: the account id).
pub const KEYRING_SERVICE: &str = "BhippiOS";

/// What one agent's CLI offers for extra accounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSupport {
    pub agent_id: String,
    /// The config-directory variable that points the CLI at a profile folder.
    /// `None`: profiles are not supported.
    pub profile_env: Option<&'static str>,
    /// The variable the CLI reads an API key from. `None`: API-key accounts
    /// are not supported.
    pub api_key_env: Option<&'static str>,
    /// How to sign a profile in: run this with the profile's environment in a
    /// terminal. `None` when profiles are not supported.
    pub sign_in: Option<SignInSpec>,
    /// Files written into a fresh profile folder: (relative path, contents).
    pub profile_files: &'static [(&'static str, &'static str)],
    /// More variables set to the profile folder, next to `profile_env`.
    pub profile_dir_aliases: &'static [&'static str],
    /// Variables blanked for a profile's processes: inherited from Bhippi's
    /// own environment they would sign the CLI in as someone else.
    pub profile_cleared: &'static [&'static str],
}

/// The command that signs a CLI in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignInSpec {
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// What the user does once it runs, for the UI to show (e.g. "Type /login").
    pub hint: Option<&'static str>,
}

impl AccountSupport {
    /// The kinds the UI may offer for this agent, `Default` always first.
    pub fn kinds(&self) -> Vec<AccountKind> {
        let mut kinds = vec![AccountKind::Default];
        if self.profile_env.is_some() {
            kinds.push(AccountKind::Profile);
        }
        if self.api_key_env.is_some() {
            kinds.push(AccountKind::ApiKey);
        }
        kinds
    }

    pub fn supports(&self, kind: AccountKind) -> bool {
        self.kinds().contains(&kind)
    }
}

/// Per-agent account environment. Sources: docs/cli-spike.md section f per
/// CLI, plus the checks noted on each entry. An agent not listed here
/// (Antigravity, OpenCode, custom agents) has only its default sign-in.
pub fn account_support(agent_id: &str) -> AccountSupport {
    let none = AccountSupport {
        agent_id: agent_id.to_string(),
        profile_env: None,
        api_key_env: None,
        sign_in: None,
        profile_files: &[],
        profile_dir_aliases: &[],
        profile_cleared: &[],
    };
    match agent_id {
        // Verified: the claude adapter's captures were taken with an empty
        // `CLAUDE_CONFIG_DIR`, and its init reports `apiKeySource:
        // "ANTHROPIC_API_KEY"` when the key is set (always used in `-p` mode
        // per the env-vars doc). `claude auth login` checked with
        // `claude auth --help`.
        //
        // Verified in 2.1.332 (`claude auth status --json` with a temporary
        // `CLAUDE_CONFIG_DIR`, and the binary's own code): `.claude.json`
        // moves into the folder, and on Windows the login goes to Credential
        // Manager as `Claude Code-credentials-<sha256(folder)[..8]>`. The
        // folder for that name is `CLAUDE_SECURESTORAGE_CONFIG_DIR` when it is
        // set at all, and an empty one means the *default* login, so it is set
        // to the same folder. A token or key in the environment wins over
        // any stored login, so those are blanked (the CLI treats empty as unset).
        "claude" => AccountSupport {
            profile_env: Some("CLAUDE_CONFIG_DIR"),
            api_key_env: Some("ANTHROPIC_API_KEY"),
            sign_in: Some(SignInSpec { program: "claude", args: &["auth", "login"], hint: None }),
            profile_dir_aliases: &["CLAUDE_SECURESTORAGE_CONFIG_DIR"],
            profile_cleared: &[
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "CLAUDE_CODE_OAUTH_TOKEN",
                "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
                "CLAUDE_CODE_ACCOUNT_UUID",
                "CLAUDE_CODE_USER_EMAIL",
                "CLAUDE_CODE_ORGANIZATION_UUID",
            ],
            ..none
        },
        // Verified with codex-cli 0.172.0: `CODEX_HOME` selects the sign-in
        // (the adapter's captures used an empty one); `codex login` exists.
        // `codex app-server` does NOT pick up `OPENAI_API_KEY` or
        // `CODEX_API_KEY` from its environment (live `account/read` with an
        // empty `CODEX_HOME` stays signed out), so API-key accounts are not
        // supported for Codex. A profile stores its login as a file inside
        // the profile, not in the shared OS keyring.
        "codex" => AccountSupport {
            profile_env: Some("CODEX_HOME"),
            api_key_env: None,
            sign_in: Some(SignInSpec { program: "codex", args: &["login"], hint: None }),
            profile_files: &[("config.toml", "cli_auth_credentials_store = \"file\"\n")],
            profile_cleared: &["OPENAI_API_KEY", "CODEX_API_KEY"],
            ..none
        },
        // From the docs only (UNVERIFIED live): `GEMINI_CLI_HOME` sets the
        // root (the CLI creates `.gemini` inside it); key `GEMINI_API_KEY`.
        // Sign-in: the interactive CLI asks for it on first run (inferred).
        "gemini" => AccountSupport {
            profile_env: Some("GEMINI_CLI_HOME"),
            api_key_env: Some("GEMINI_API_KEY"),
            sign_in: Some(SignInSpec {
                program: "gemini",
                args: &[],
                hint: Some("Choose a sign-in method when asked."),
            }),
            ..none
        },
        // From the docs only (UNVERIFIED live): `KIMI_CODE_HOME` relocates
        // credentials, sessions and config. Kimi does not read API keys from
        // the shell, so no API-key accounts. Sign-in command inferred.
        "kimi" => AccountSupport {
            profile_env: Some("KIMI_CODE_HOME"),
            api_key_env: None,
            sign_in: Some(SignInSpec { program: "kimi", args: &[], hint: Some("Type /login.") }),
            ..none
        },
        // From the docs only (UNVERIFIED that `grok agent stdio` reads it):
        // `XAI_API_KEY`. No config-directory variable is documented.
        "grok" => AccountSupport { api_key_env: Some("XAI_API_KEY"), ..none },
        // Antigravity keeps credentials in the OS keyring and documents no
        // config-directory variable; OpenCode has no single one. Default only.
        _ => none,
    }
}

/// A command for the app to run in a terminal tab, with `env` added to the
/// app's own environment, so the CLI signs in to the account's profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub hint: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("could not save the account: {0}")]
    Store(#[from] StoreError),
    #[error("there is no such account")]
    UnknownAccount(String),
    #[error("{agent_id} accounts cannot be of type {}", kind.as_str())]
    Unsupported { agent_id: String, kind: AccountKind },
    #[error("the API key is empty")]
    EmptyKey,
    #[error("no API key is stored for the account \"{0}\"")]
    MissingKey(String),
    /// Never carries the key itself.
    #[error("the system credential store failed: {0}")]
    Secret(String),
    #[error("could not create the profile folder: {0}")]
    Io(String),
    #[error("the account \"{0}\" has nothing to sign in to")]
    NoSignIn(String),
    /// Carries the account id (a label may be an email address).
    #[error("that account is turned off")]
    Disabled(String),
}

/// Where API keys are kept. The default is Windows Credential Manager;
/// tests use an in-memory one. Errors must never contain the key.
pub trait SecretStore: Send + Sync {
    fn set(&self, account_id: &str, secret: &str) -> Result<(), AccountError>;
    fn get(&self, account_id: &str) -> Result<Option<String>, AccountError>;
    fn delete(&self, account_id: &str) -> Result<(), AccountError>;
}

/// The OS credential store, through the `keyring` crate.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringSecrets;

impl KeyringSecrets {
    fn entry(account_id: &str) -> Result<keyring::Entry, AccountError> {
        keyring::Entry::new(KEYRING_SERVICE, account_id).map_err(secret_error)
    }
}

/// `keyring` errors describe the store, not the secret; still, only the
/// variant's description is kept.
fn secret_error(err: keyring::Error) -> AccountError {
    let what = match err {
        keyring::Error::PlatformFailure(_) => "platform failure",
        keyring::Error::NoStorageAccess(_) => "no access to the credential store",
        keyring::Error::NoEntry => "no entry",
        keyring::Error::BadEncoding(_) => "stored value is not text",
        keyring::Error::TooLong(..) => "value too long",
        keyring::Error::Invalid(..) => "invalid entry",
        keyring::Error::Ambiguous(_) => "ambiguous entry",
        _ => "unknown error",
    };
    AccountError::Secret(what.to_string())
}

impl SecretStore for KeyringSecrets {
    fn set(&self, account_id: &str, secret: &str) -> Result<(), AccountError> {
        if bhippi_protocol::hands_tied() {
            return Ok(());
        }
        Self::entry(account_id)?.set_password(secret).map_err(secret_error)
    }

    fn get(&self, account_id: &str) -> Result<Option<String>, AccountError> {
        if bhippi_protocol::hands_tied() {
            return Ok(None);
        }
        match Self::entry(account_id)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(secret_error(err)),
        }
    }

    fn delete(&self, account_id: &str) -> Result<(), AccountError> {
        if bhippi_protocol::hands_tied() {
            return Ok(());
        }
        match Self::entry(account_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(secret_error(err)),
        }
    }
}

pub type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Wall-clock time for exhaustion and resets. Injectable so tests need no
/// real waiting.
pub trait Clock: Send + Sync {
    /// Unix milliseconds.
    fn now_millis(&self) -> i64;
    /// Completes once [`Clock::now_millis`] reaches `unix_secs`.
    fn sleep_until(&self, unix_secs: i64) -> BoxFuture;

    fn now_secs(&self) -> i64 {
        self.now_millis().div_euclid(1000)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_millis(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
    }

    fn sleep_until(&self, unix_secs: i64) -> BoxFuture {
        let wait = unix_secs.saturating_mul(1000).saturating_sub(self.now_millis()).max(0);
        Box::pin(tokio::time::sleep(Duration::from_millis(wait as u64)))
    }
}

/// The environment a session on `account` starts with, reading an API key
/// from the OS credential store.
pub fn account_env(account: &Account) -> Result<Vec<(String, String)>, AccountError> {
    account_env_with(account, &KeyringSecrets)
}

/// [`account_env`] with the key read from `secrets`.
pub fn account_env_with(
    account: &Account,
    secrets: &dyn SecretStore,
) -> Result<Vec<(String, String)>, AccountError> {
    let support = account_support(&account.agent_id);
    let unsupported =
        || AccountError::Unsupported { agent_id: account.agent_id.clone(), kind: account.kind };
    match account.kind {
        AccountKind::Default => Ok(Vec::new()),
        AccountKind::Profile => {
            let var = support.profile_env.ok_or_else(unsupported)?;
            let dir = account.profile_dir.as_ref().ok_or_else(unsupported)?;
            // One spelling of the folder everywhere: the CLI keys its stored
            // login by this exact text.
            let dir = dir.to_string_lossy().into_owned();
            // The config-directory variable stays first (tests key on it).
            let mut env = vec![(var.to_string(), dir.clone())];
            env.extend(support.profile_dir_aliases.iter().map(|v| (v.to_string(), dir.clone())));
            env.extend(support.profile_cleared.iter().map(|v| (v.to_string(), String::new())));
            Ok(env)
        }
        AccountKind::ApiKey => {
            let var = support.api_key_env.ok_or_else(unsupported)?;
            let key = secrets
                .get(&account.id)?
                .filter(|k| !k.is_empty())
                .ok_or_else(|| AccountError::MissingKey(account.label.clone()))?;
            Ok(vec![(var.to_string(), key)])
        }
    }
}

/// The command that signs a profile account in, with its environment.
pub fn sign_in_command(account: &Account) -> Result<SignInCommand, AccountError> {
    let support = account_support(&account.agent_id);
    let spec = support.sign_in.ok_or_else(|| AccountError::NoSignIn(account.label.clone()))?;
    let env = match account.kind {
        AccountKind::Profile => account_env_with(account, &NoSecrets)?,
        AccountKind::Default => Vec::new(),
        AccountKind::ApiKey => return Err(AccountError::NoSignIn(account.label.clone())),
    };
    let mut args: Vec<String> = spec.args.iter().map(|a| a.to_string()).collect();
    // `claude auth login --email <address>` fills the address in on the
    // sign-in page (2.1.332 `--help`), when the account was named by it.
    if account.agent_id == "claude" && looks_like_email(&account.label) {
        args.extend(["--email".to_string(), account.label.trim().to_string()]);
    }
    Ok(SignInCommand {
        program: spec.program.to_string(),
        args,
        env,
        hint: spec.hint.map(str::to_string),
    })
}

fn looks_like_email(text: &str) -> bool {
    let text = text.trim();
    match text.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !text.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

/// Another account of the same agent signed in as the same person, if any:
/// signing in again in the same browser silently reuses its login.
pub fn duplicate_of<'a>(account: &Account, all: &'a [Account]) -> Option<&'a Account> {
    let identity = account.identity.as_ref()?;
    all.iter().find(|other| {
        other.id != account.id
            && other.agent_id == account.agent_id
            && other.identity.as_ref().is_some_and(|o| o.same_as(identity))
    })
}

/// The built-in browser's own profile for signing `account` in: a fresh,
/// empty one per account (no cookies from the user's browsers or from
/// another account), next to its CLI folder.
pub fn sign_in_browser_dir(account: &Account) -> Option<PathBuf> {
    let dir = account.profile_dir.as_ref()?;
    let name = format!("{}-browser", dir.file_name()?.to_string_lossy());
    Some(dir.with_file_name(name))
}

/// Deletes `dir` only when it is the account's own folder (named by its id),
/// never anything else a stored path might point at.
pub(crate) fn remove_account_folder(account: &Account, dir: &Path) {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ours = name == account.id || name == format!("{}-browser", account.id);
    if ours && dir.is_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Reads no key: for environments that never carry one (profiles).
pub(crate) struct NoSecrets;

impl SecretStore for NoSecrets {
    fn set(&self, _: &str, _: &str) -> Result<(), AccountError> {
        Ok(())
    }
    fn get(&self, _: &str) -> Result<Option<String>, AccountError> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), AccountError> {
        Ok(())
    }
}

/// Makes `<root>/<agent>/<account id>` and the agent's starter files in it.
pub(crate) fn create_profile_dir(
    root: &Path,
    agent_id: &str,
    account_id: &str,
) -> Result<PathBuf, AccountError> {
    let dir = root.join(agent_id).join(account_id);
    std::fs::create_dir_all(&dir).map_err(|e| AccountError::Io(e.to_string()))?;
    for (name, contents) in account_support(agent_id).profile_files {
        std::fs::write(dir.join(name), contents).map_err(|e| AccountError::Io(e.to_string()))?;
    }
    Ok(dir)
}

/// The folder a session on `account` keeps its native sessions in, as far as
/// resuming is concerned: `None` is the CLI's own default folder (default
/// and API-key accounts share it).
pub(crate) fn session_home(account: Option<&Account>) -> Option<&Path> {
    account.filter(|a| a.kind == AccountKind::Profile).and_then(|a| a.profile_dir.as_deref())
}

/// The folder an agent keeps its sessions in for `home` (an account's
/// profile folder), or for its default sign-in when `home` is `None`.
fn session_root(agent_id: &str, home: Option<&Path>) -> Option<std::path::PathBuf> {
    let (var, dot, sub) = match agent_id {
        "claude" => ("CLAUDE_CONFIG_DIR", ".claude", "projects"),
        "codex" => ("CODEX_HOME", ".codex", "sessions"),
        _ => return None,
    };
    let base = match home {
        Some(home) => home.to_path_buf(),
        None => match std::env::var_os(var).filter(|v| !v.is_empty()) {
            Some(dir) => dir.into(),
            None => std::path::PathBuf::from(
                std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?,
            )
            .join(dot),
        },
    };
    Some(base.join(sub))
}

/// The session files of `session_id` under `root` (a few folders deep),
/// as paths relative to `root`.
fn session_files(root: &Path, session_id: &str) -> Vec<std::path::PathBuf> {
    fn walk(dir: &Path, rel: &Path, id: &str, depth: usize, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let rel = rel.join(&name);
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth > 0 {
                    walk(&entry.path(), &rel, id, depth - 1, out);
                }
            } else if name.to_string_lossy().contains(id)
                && name.to_string_lossy().ends_with(".jsonl")
            {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    if !session_id.trim().is_empty() {
        walk(root, Path::new(""), session_id, 4, &mut out);
    }
    out
}

/// Copies a native session from the sign-in it ran under (`from`) to the
/// one the chat moves to (`to`), so the new account resumes it with the
/// whole conversation instead of a summary. Claude and Codex keep sessions
/// as plain files per config folder. `true` when the session was copied.
pub(crate) fn carry_session(
    agent_id: &str,
    from: Option<&Path>,
    to: Option<&Path>,
    session_id: &str,
) -> bool {
    let (Some(from), Some(to)) = (session_root(agent_id, from), session_root(agent_id, to)) else {
        return false;
    };
    if from == to {
        return true;
    }
    let files = session_files(&from, session_id);
    if files.is_empty() {
        return false;
    }
    files.iter().all(|rel| {
        let dest = to.join(rel);
        dest.parent().is_none_or(|p| std::fs::create_dir_all(p).is_ok())
            && std::fs::copy(from.join(rel), &dest).is_ok()
    })
}

/// What the UI shows for an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountState {
    Ready,
    /// Used up until `until` (Unix seconds); usable again after it by itself.
    Exhausted {
        until: i64,
        reason: Option<ExhaustedReason>,
    },
    /// Needs the user to sign in again; time does not clear it.
    NeedsLogin,
    Disabled,
}

impl AccountState {
    pub fn of(account: &Account, now_secs: i64) -> Self {
        if !account.enabled {
            Self::Disabled
        } else if account.needs_login {
            Self::NeedsLogin
        } else if let Some(until) = account.exhausted_until.filter(|u| *u > now_secs) {
            Self::Exhausted { until, reason: account.exhausted_reason }
        } else {
            Self::Ready
        }
    }
}

/// An account with its live state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountStatus {
    pub account: Account,
    pub state: AccountState,
}

/// Chooses among `usable` (in the user's order) by `strategy`. `all` is every
/// account of the agent in the user's order, for round robin's position.
pub(crate) fn pick<'a>(
    strategy: SwitchStrategy,
    usable: &[&'a Account],
    all: &[Account],
) -> Option<&'a Account> {
    match strategy {
        SwitchStrategy::Priority => usable.first().copied(),
        SwitchStrategy::LeastRecentlyUsed => {
            usable.iter().copied().min_by_key(|a| (a.last_used_at.unwrap_or(i64::MIN), a.priority))
        }
        SwitchStrategy::RoundRobin => {
            let position = |id: &str| all.iter().position(|a| a.id == id);
            let last =
                all.iter().filter(|a| a.last_used_at.is_some()).max_by_key(|a| a.last_used_at);
            let Some(after) = last.and_then(|a| position(&a.id)) else {
                return usable.first().copied();
            };
            usable
                .iter()
                .copied()
                .find(|a| position(&a.id).is_some_and(|p| p > after))
                .or_else(|| usable.first().copied())
        }
    }
}

/// Exchanges kept in a continuation message, newest last. Large enough that
/// a chat moved to another account keeps the thread of the work (owner,
/// 2026-12-22: "it doesnt keep all the context"); about 15k tokens at most.
const CONTINUATION_TURNS: usize = 24;
const CONTINUATION_USER_CHARS: usize = 6_000;
const CONTINUATION_REPLY_CHARS: usize = 8_000;
const CONTINUATION_TOTAL_CHARS: usize = 60_000;

/// The message a session on a different account starts with: the recent
/// conversation (each user message with the agent's final reply), clearly
/// framed, followed by `request`, the message to continue with. With no
/// history it is just `request`.
pub fn continuation_message(history: &[AgentEvent], request: &str) -> String {
    let mut turns: Vec<(String, Option<String>)> = Vec::new();
    for event in history {
        match event {
            AgentEvent::UserMessage { text, .. } => turns.push((text.clone(), None)),
            AgentEvent::MessageDone { text, .. } => {
                if let Some(last) = turns.last_mut() {
                    last.1 = Some(text.clone());
                }
            }
            _ => {}
        }
    }
    // A retry may already have persisted this exact user message.
    if turns.last().is_some_and(|(text, answer)| text == request && answer.is_none()) {
        turns.pop();
    }
    if turns.is_empty() {
        return request.to_string();
    }

    let mut blocks: Vec<String> = Vec::new();
    let mut used = 0;
    for (user, reply) in turns.iter().rev().take(CONTINUATION_TURNS) {
        let mut block = format!("User:\n{}\n", truncate(user, CONTINUATION_USER_CHARS));
        if let Some(reply) = reply {
            block.push_str(&format!(
                "\nAssistant:\n{}\n",
                truncate(reply, CONTINUATION_REPLY_CHARS)
            ));
        }
        used += block.len();
        if used > CONTINUATION_TOTAL_CHARS && !blocks.is_empty() {
            break;
        }
        blocks.push(block);
    }
    blocks.reverse();
    let omitted = turns.len() - blocks.len();

    let mut message = String::from(
        "[Continuing a conversation started under another account]\n\
         This conversation began in an earlier session that ran under a different account, \
         so that session cannot be resumed here. Below is the recent part of it, for context \
         only: the user's messages and your final replies. Work already done in the project \
         files is still there; check before repeating it.\n\n\
         --- Earlier conversation ---\n",
    );
    if omitted > 0 {
        message.push_str(&format!("({omitted} earlier exchanges left out)\n\n"));
    }
    message.push_str(&blocks.join("\n"));
    message.push_str(
        "--- End of earlier conversation ---\n\n\
         The request below was interrupted when the previous account ran out. \
         Continue with it now:\n\n",
    );
    message.push_str(request);
    message
}

/// At most `max` characters, marking a cut.
fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{} [...]", &text[..cut]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    fn account(id: &str, priority: i64, last_used_at: Option<i64>) -> Account {
        Account {
            id: id.into(),
            agent_id: "claude".into(),
            label: id.into(),
            kind: AccountKind::Profile,
            profile_dir: Some(PathBuf::from(format!(r"C:\p\{id}"))),
            priority,
            enabled: true,
            exhausted_until: None,
            exhausted_reason: None,
            needs_login: false,
            last_used_at,
            created_at: 0,
            identity: None,
        }
    }

    /// The full environment a Claude profile at `dir` runs with.
    fn claude_profile_env(dir: &str) -> Vec<(String, String)> {
        let mut env = vec![
            ("CLAUDE_CONFIG_DIR".to_string(), dir.to_string()),
            ("CLAUDE_SECURESTORAGE_CONFIG_DIR".to_string(), dir.to_string()),
        ];
        for var in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
            "CLAUDE_CODE_ACCOUNT_UUID",
            "CLAUDE_CODE_USER_EMAIL",
            "CLAUDE_CODE_ORGANIZATION_UUID",
        ] {
            env.push((var.to_string(), String::new()));
        }
        env
    }

    #[test]
    fn a_profile_never_falls_back_to_the_default_login() {
        let profile = account("p", 0, None);
        let env = account_env_with(&profile, &NoSecrets).unwrap();
        let get = |k: &str| env.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        // The stored login is keyed by the secure-storage folder: an empty
        // one would mean the default login, so it is the profile's folder.
        assert_eq!(get("CLAUDE_CONFIG_DIR"), Some(r"C:\p\p"));
        assert_eq!(get("CLAUDE_SECURESTORAGE_CONFIG_DIR"), Some(r"C:\p\p"));
        // Tokens inherited from Bhippi's environment would win over it.
        for var in ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_AUTH_TOKEN"] {
            assert_eq!(get(var), Some(""), "{var} is blanked");
        }
        // Sign-in, sessions, the raw CLI and status checks all use this one
        // environment, so they all see the same login.
        assert_eq!(sign_in_command(&profile).unwrap().env, env);

        let mut codex = account("c", 0, None);
        codex.agent_id = "codex".into();
        let env = account_env_with(&codex, &NoSecrets).unwrap();
        assert_eq!(env[0], ("CODEX_HOME".to_string(), r"C:\p\c".to_string()));
        assert!(env.contains(&("OPENAI_API_KEY".to_string(), String::new())));
        assert!(!env.iter().any(|(k, _)| k.starts_with("CLAUDE")));
        let cmd = sign_in_command(&codex).unwrap();
        assert_eq!(
            (cmd.program.as_str(), cmd.args.as_slice()),
            ("codex", &["login".to_string()][..])
        );
        assert_eq!(cmd.env, env);

        // Naming the account by its email fills the address in on the sign-in page.
        let mut named = account("n", 0, None);
        named.label = " b@corp.io ".into();
        let args = sign_in_command(&named).unwrap().args;
        assert_eq!(args, ["auth", "login", "--email", "b@corp.io"]);
        named.label = "Work".into();
        assert_eq!(sign_in_command(&named).unwrap().args, ["auth", "login"]);
        assert!(
            !looks_like_email("a@b") && !looks_like_email("a b@c.d") && !looks_like_email("@c.d")
        );
    }

    #[test]
    fn the_same_person_twice_is_found() {
        let identity = |email: &str| {
            Some(bhippi_protocol::AccountIdentity {
                email: Some(email.into()),
                ..Default::default()
            })
        };
        let mut all = vec![account("a", 0, None), account("b", 1, None), account("c", 2, None)];
        assert_eq!(duplicate_of(&all[1], &all), None, "nothing known yet");
        all[0].identity = identity("one@x.com");
        all[1].identity = identity("ONE@x.com");
        all[2].identity = identity("two@x.com");
        assert_eq!(duplicate_of(&all[1], &all).map(|a| a.id.as_str()), Some("a"));
        assert_eq!(duplicate_of(&all[0], &all).map(|a| a.id.as_str()), Some("b"));
        assert_eq!(duplicate_of(&all[2], &all), None);
        // Another agent's account is never a duplicate.
        all[0].agent_id = "codex".into();
        assert_eq!(duplicate_of(&all[1], &all), None);
    }

    #[test]
    fn the_sign_in_browser_sits_next_to_the_profile() {
        let profile = account("p", 0, None);
        assert_eq!(sign_in_browser_dir(&profile), Some(PathBuf::from(r"C:\p\p-browser")));
        let mut key = account("k", 0, None);
        key.profile_dir = None;
        assert_eq!(sign_in_browser_dir(&key), None);

        let root = std::env::temp_dir().join(format!("bhippi-acct-rm-{}", std::process::id()));
        let mut mine = account("acct-1", 0, None);
        mine.profile_dir = Some(root.join("acct-1"));
        let other = root.join("someone-else");
        std::fs::create_dir_all(root.join("acct-1")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        remove_account_folder(&mine, &other);
        assert!(other.is_dir(), "a folder not named by the account is never removed");
        remove_account_folder(&mine, &root.join("acct-1"));
        assert!(!root.join("acct-1").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn ids(all: &[Account], strategy: SwitchStrategy) -> Option<String> {
        let usable: Vec<&Account> = all.iter().filter(|a| a.is_usable(0)).collect();
        pick(strategy, &usable, all).map(|a| a.id.clone())
    }

    #[test]
    fn strategies_pick_as_documented() {
        let mut all =
            vec![account("a", 0, Some(30)), account("b", 1, Some(10)), account("c", 2, None)];
        assert_eq!(ids(&all, SwitchStrategy::Priority).as_deref(), Some("a"));
        // Never used comes first, then the oldest use.
        assert_eq!(ids(&all, SwitchStrategy::LeastRecentlyUsed).as_deref(), Some("c"));
        // "a" was used last, so the next in order.
        assert_eq!(ids(&all, SwitchStrategy::RoundRobin).as_deref(), Some("b"));

        all[2].last_used_at = Some(40);
        assert_eq!(ids(&all, SwitchStrategy::LeastRecentlyUsed).as_deref(), Some("b"));
        // "c" (last in order) was used last: wrap around.
        assert_eq!(ids(&all, SwitchStrategy::RoundRobin).as_deref(), Some("a"));

        // Unusable accounts are skipped by every strategy.
        all[0].enabled = false;
        all[1].exhausted_until = Some(5);
        for strategy in SwitchStrategy::ALL {
            assert_eq!(ids(&all, strategy).as_deref(), Some("c"));
        }
        all[2].needs_login = true;
        assert_eq!(ids(&all, SwitchStrategy::Priority), None);
    }

    #[test]
    fn env_per_kind_and_agent() {
        struct One;
        impl SecretStore for One {
            fn set(&self, _: &str, _: &str) -> Result<(), AccountError> {
                Ok(())
            }
            fn get(&self, id: &str) -> Result<Option<String>, AccountError> {
                Ok((id == "k").then(|| "sk-secret".to_string()))
            }
            fn delete(&self, _: &str) -> Result<(), AccountError> {
                Ok(())
            }
        }
        let profile = account("p", 0, None);
        assert_eq!(account_env_with(&profile, &One).unwrap(), claude_profile_env(r"C:\p\p"));
        let mut key = account("k", 0, None);
        key.kind = AccountKind::ApiKey;
        assert_eq!(
            account_env_with(&key, &One).unwrap(),
            [("ANTHROPIC_API_KEY".to_string(), "sk-secret".to_string())]
        );
        key.id = "missing".into();
        let err = account_env_with(&key, &One).unwrap_err();
        assert!(matches!(err, AccountError::MissingKey(_)));
        key.agent_id = "codex".into();
        assert!(matches!(account_env_with(&key, &One), Err(AccountError::Unsupported { .. })));
        let mut default = account("d", 0, None);
        default.kind = AccountKind::Default;
        assert!(account_env_with(&default, &One).unwrap().is_empty());

        assert_eq!(account_support("codex").kinds(), [AccountKind::Default, AccountKind::Profile]);
        assert_eq!(account_support("grok").kinds(), [AccountKind::Default, AccountKind::ApiKey]);
        for agent in ["antigravity", "opencode", "custom"] {
            assert_eq!(account_support(agent).kinds(), [AccountKind::Default]);
        }
        assert_eq!(
            account_support("claude").kinds(),
            [AccountKind::Default, AccountKind::Profile, AccountKind::ApiKey]
        );

        let cmd = sign_in_command(&profile).unwrap();
        assert_eq!(
            (cmd.program.as_str(), cmd.args.as_slice()),
            ("claude", &["auth".to_string(), "login".to_string()][..])
        );
        assert_eq!(cmd.env, claude_profile_env(r"C:\p\p"));
    }

    #[test]
    fn retry_sends_the_pending_request_once() {
        let event = AgentEvent::UserMessage {
            message_id: "u".into(),
            text: "pending".into(),
            files: vec![],
        };
        assert_eq!(continuation_message(&[event], "pending"), "pending");
    }

    #[test]
    fn continuation_frames_recent_history_then_the_request() {
        let user = |t: &str| AgentEvent::UserMessage {
            message_id: "u".into(),
            text: t.into(),
            files: Vec::new(),
        };
        let done = |t: &str| AgentEvent::MessageDone { message_id: "m".into(), text: t.into() };
        assert_eq!(continuation_message(&[], "go on"), "go on");

        let long = "x".repeat(10_000);
        let history = vec![
            user("first"),
            done("draft reply"),
            done("final reply"),
            AgentEvent::Status { status: bhippi_protocol::ChatStatus::Idle },
            user(&long),
        ];
        let msg = continuation_message(&history, "go on");
        assert!(msg.starts_with("[Continuing a conversation started under another account]"));
        assert!(msg.contains("first") && msg.contains("final reply"));
        assert!(!msg.contains("draft reply"), "only the final reply of a turn is kept");
        assert!(msg.ends_with("go on"));
        assert!(msg.find("first").unwrap() < msg.find("go on").unwrap());
        assert!(msg.len() < 8_000, "long messages are cut");

        let many: Vec<_> = (0..100).flat_map(|i| [user(&format!("q{i}")), done("a")]).collect();
        let msg = continuation_message(&many, "next");
        assert!(msg.contains("q99") && !msg.contains("q10\n"));
        assert!(msg.contains("earlier exchanges left out"));
    }

    #[test]
    fn a_session_is_carried_to_another_accounts_folder() {
        let base = std::env::temp_dir().join(format!("bhippi-carry-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        let dir = a.join("projects").join("C--work");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("abc-123.jsonl"), "{}\n").unwrap();
        std::fs::write(dir.join("other.jsonl"), "{}\n").unwrap();
        assert!(carry_session("claude", Some(&a), Some(&b), "abc-123"));
        assert!(b.join("projects").join("C--work").join("abc-123.jsonl").is_file());
        assert!(!b.join("projects").join("C--work").join("other.jsonl").exists());
        assert!(!carry_session("claude", Some(&a), Some(&b), "missing"));
        assert!(!carry_session("gemini", Some(&a), Some(&b), "abc-123"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
