//! Session pane › Changes › Create PR: pushes the chat's branch to its
//! GitHub `origin` and opens a pull request through the REST API with the
//! token from Settings › Git (GitHub sign-in or a personal access token).
//! Everything runs off the UI thread; the pane shows progress, the link, or
//! what to do.

use std::path::{Path, PathBuf};

use bhippi_core::{KeyringSecrets, SecretStore};
use bhippi_github::{NewPull, RepoRef, UreqHttp, parse_remote, remote};
use gpui::{AppContext as _, Context};

use super::Workspace;

/// A chat's pull request, as far as this run knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrState {
    Working,
    Opened { url: String, number: u64, existed: bool, note: Option<String> },
    Failed(String),
}

/// What the background work needs from the chat.
struct Job {
    folder: PathBuf,
    chat_name: String,
    token: String,
}

impl Workspace {
    pub fn pull_request(&self, chat_id: &str) -> Option<&PrState> {
        self.pull_requests.get(chat_id)
    }

    /// Starts Create PR for a chat (ignored while one is under way).
    pub fn create_pull_request(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if matches!(self.pull_requests.get(chat_id), Some(PrState::Working)) {
            return;
        }
        let token = KeyringSecrets
            .get(bhippi_github::TOKEN_SECRET)
            .ok()
            .flatten()
            .filter(|t| !t.trim().is_empty());
        let Some(token) = token else {
            self.pull_requests.insert(
                chat_id.to_string(),
                PrState::Failed(
                    "Sign in to GitHub first (Settings › Git), or add a personal access token there."
                        .into(),
                ),
            );
            cx.notify();
            return;
        };
        let Some(folder) = self.chat_folder(chat_id) else {
            self.pull_requests.insert(
                chat_id.to_string(),
                PrState::Failed("This chat has no folder yet.".into()),
            );
            cx.notify();
            return;
        };
        let chat_name = self
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .map(|c| c.display_name().to_string())
            .unwrap_or_default();
        let job = Job { folder, chat_name, token };
        self.pull_requests.insert(chat_id.to_string(), PrState::Working);
        cx.notify();
        let chat_id = chat_id.to_string();
        let task = cx.background_spawn(async move { run(&job) });
        cx.spawn(async move |this, cx| {
            let state = task.await;
            this.update(cx, |this, cx| {
                this.pull_requests.insert(chat_id, state);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Forgets a finished or failed attempt (the pane's ×).
    pub fn dismiss_pull_request(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if !matches!(self.pull_requests.get(chat_id), Some(PrState::Working)) {
            self.pull_requests.remove(chat_id);
            cx.notify();
        }
    }
}

/// The base branch: what `origin/HEAD` points at, else `main` or `master`
/// when the remote has them.
fn base_branch(folder: &Path) -> Option<String> {
    if let Ok(Some(base)) = bhippi_git::remote::remote_default_branch(folder, "origin") {
        return Some(base);
    }
    ["main", "master"]
        .into_iter()
        .find(|b| bhippi_git::remote::ref_exists(folder, &format!("origin/{b}")).unwrap_or(false))
        .map(str::to_string)
}

fn run(job: &Job) -> PrState {
    match open(job) {
        Ok(state) => state,
        Err(message) => PrState::Failed(message),
    }
}

fn open(job: &Job) -> Result<PrState, String> {
    use bhippi_git::remote::{commit_subjects, commits_ahead, push_branch, remote_url};
    let folder = &job.folder;
    let branch = bhippi_git::current_branch(folder)
        .map_err(|e| e.to_string())?
        .ok_or("The chat's folder is not on a branch (detached HEAD).")?;
    let url = remote_url(folder, "origin")
        .map_err(|e| e.to_string())?
        .ok_or("This repository has no \"origin\" remote to push to.")?;
    let repo: RepoRef =
        parse_remote(&url).ok_or_else(|| format!("origin ({url}) is not a GitHub repository."))?;
    let base = base_branch(folder).ok_or(
        "Cannot tell the base branch: fetch origin once (git fetch), so its main branch is known.",
    )?;
    if branch == base {
        return Err(format!(
            "This chat works on {base} itself. A pull request needs its own branch: give the \
             chat its own worktree (Settings › Chats › Default workspace)."
        ));
    }
    let base_ref = format!("origin/{base}");
    let ahead = commits_ahead(folder, &base_ref, "HEAD").map_err(|e| e.to_string())?;
    if ahead == 0 {
        return Err(format!(
            "{branch} has no commits that {base} lacks. Commit the changes first (ask the agent \
             to commit them), then Create PR."
        ));
    }
    let uncommitted = bhippi_git::has_uncommitted_changes(folder).unwrap_or(false);
    let env = if remote::is_https_github(&url) { remote::push_env(&job.token) } else { Vec::new() };
    push_branch(folder, "origin", &branch, &env).map_err(|e| format!("Push failed: {e}"))?;

    let subjects = commit_subjects(folder, &base_ref, "HEAD").unwrap_or_default();
    let pull = new_pull(&job.chat_name, &branch, &base, &subjects);
    let http = UreqHttp::default();
    let pr = bhippi_github::api::create_pull(&http, &job.token, &repo, &pull).map_err(|e| {
        format!("{e} (the branch was pushed: {})", remote::compare_url(&repo, &base, &branch))
    })?;
    let note = uncommitted
        .then(|| "Uncommitted changes in the chat's folder are not in the pull request.".into());
    Ok(PrState::Opened { url: pr.html_url, number: pr.number, existed: pr.existed, note })
}

/// The pull request's title and body from the chat and its commits.
pub fn new_pull(chat_name: &str, branch: &str, base: &str, subjects: &[String]) -> NewPull {
    let title = match subjects {
        [one] => one.clone(),
        [first, ..] if !chat_name.is_empty() => {
            format!("{chat_name}: {first} (+{} more)", subjects.len() - 1)
        }
        _ if !chat_name.is_empty() => format!("{chat_name}: changes from {branch}"),
        _ => format!("Changes from {branch}"),
    };
    let mut body = String::new();
    if subjects.len() > 1 {
        body.push_str("Commits:\n");
        for subject in subjects.iter().take(30) {
            body.push_str(&format!("- {subject}\n"));
        }
        body.push('\n');
    }
    if chat_name.is_empty() {
        body.push_str("Opened from Bhippi OS.");
    } else {
        body.push_str(&format!("Opened from Bhippi OS (chat {chat_name})."));
    }
    let title: String = title.chars().take(240).collect();
    NewPull { title, head: branch.to_string(), base: base.to_string(), body, draft: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_bodies() {
        let one = new_pull("Mars", "bhippi/mars", "main", &["Retry flaky requests".into()]);
        assert_eq!(one.title, "Retry flaky requests");
        assert_eq!(one.body, "Opened from Bhippi OS (chat Mars).");
        assert_eq!((one.head.as_str(), one.base.as_str()), ("bhippi/mars", "main"));
        let two = new_pull("Mars", "bhippi/mars", "main", &["A".into(), "B".into()]);
        assert_eq!(two.title, "Mars: A (+1 more)");
        assert!(two.body.starts_with("Commits:\n- A\n- B\n"));
        assert_eq!(new_pull("", "x", "main", &[]).title, "Changes from x");
    }
}
