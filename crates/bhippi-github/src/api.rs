//! The REST calls Bhippi makes with the user's token: who they are, and
//! pull requests.

use serde::{Deserialize, Serialize};

use crate::GitHubError;
use crate::http::{Http, Reply};
use crate::remote::RepoRef;

pub const API: &str = "https://api.github.com";

/// The signed-in account.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct User {
    pub login: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// A pull request to open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewPull {
    pub title: String,
    /// The branch with the changes (pushed already).
    pub head: String,
    /// The branch to merge into.
    pub base: String,
    pub body: String,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub html_url: String,
    /// True when GitHub already had an open one for the branch.
    #[serde(skip)]
    pub existed: bool,
}

fn headers(auth: &str) -> [(&'static str, &str); 3] {
    [
        ("Authorization", auth),
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
    ]
}

fn status_error(reply: &Reply) -> GitHubError {
    match reply.status {
        401 => GitHubError::TokenRejected,
        403 if reply.body.contains("rate limit") => {
            GitHubError::Refused("GitHub's rate limit was hit; try again later.".into())
        }
        403 => GitHubError::Forbidden,
        404 => GitHubError::Refused(
            "GitHub cannot see that repository with this token (is it private, and does the \
             token have the \"repo\" scope?)."
                .into(),
        ),
        s => GitHubError::Status(s),
    }
}

/// Who the token belongs to (also a check that it works).
pub fn user(http: &dyn Http, token: &str) -> Result<User, GitHubError> {
    let auth = format!("Bearer {}", token.trim());
    let reply = http.send("GET", &format!("{API}/user"), &headers(&auth), None)?;
    if reply.status != 200 {
        return Err(status_error(&reply));
    }
    serde_json::from_str(&reply.body).map_err(|e| GitHubError::Parse(e.to_string()))
}

/// Opens a pull request. When one is already open for the branch, returns
/// that one (`existed`).
pub fn create_pull(
    http: &dyn Http,
    token: &str,
    repo: &RepoRef,
    pull: &NewPull,
) -> Result<PullRequest, GitHubError> {
    let auth = format!("Bearer {}", token.trim());
    let url = format!("{API}/repos/{}/{}/pulls", repo.owner, repo.name);
    let body = serde_json::to_string(pull).map_err(|e| GitHubError::Parse(e.to_string()))?;
    let mut with_type = headers(&auth).to_vec();
    with_type.push(("Content-Type", "application/json"));
    let reply = http.send("POST", &url, &with_type, Some(&body))?;
    match reply.status {
        201 | 200 => {
            serde_json::from_str(&reply.body).map_err(|e| GitHubError::Parse(e.to_string()))
        }
        422 if reply.body.contains("already exists") => {
            existing_pull(http, &auth, repo, &pull.head)?.ok_or_else(|| {
                GitHubError::Refused("GitHub says a pull request already exists.".into())
            })
        }
        422 => Err(GitHubError::Refused(validation_message(&reply.body))),
        _ => Err(status_error(&reply)),
    }
}

/// The open pull request from `head` (a branch in `repo`), if any.
fn existing_pull(
    http: &dyn Http,
    auth: &str,
    repo: &RepoRef,
    head: &str,
) -> Result<Option<PullRequest>, GitHubError> {
    let url = format!(
        "{API}/repos/{}/{}/pulls?state=open&head={}:{}",
        repo.owner,
        repo.name,
        repo.owner,
        crate::device::form(&[("h", head)]).trim_start_matches("h=")
    );
    let reply = http.send("GET", &url, &headers(auth), None)?;
    if reply.status != 200 {
        return Err(status_error(&reply));
    }
    let pulls: Vec<PullRequest> =
        serde_json::from_str(&reply.body).map_err(|e| GitHubError::Parse(e.to_string()))?;
    Ok(pulls.into_iter().next().map(|p| PullRequest { existed: true, ..p }))
}

/// GitHub's 422 explanation in one line.
fn validation_message(body: &str) -> String {
    #[derive(Deserialize)]
    struct Detail {
        #[serde(default)]
        message: Option<String>,
        #[serde(default)]
        code: Option<String>,
        #[serde(default)]
        field: Option<String>,
    }
    #[derive(Deserialize)]
    struct Error {
        message: String,
        #[serde(default)]
        errors: Vec<Detail>,
    }
    let Ok(error) = serde_json::from_str::<Error>(body) else {
        return "GitHub refused the pull request.".into();
    };
    let details: Vec<String> = error
        .errors
        .iter()
        .filter_map(|d| {
            d.message.clone().or_else(|| match (&d.field, &d.code) {
                (Some(field), Some(code)) => Some(format!("{field}: {code}")),
                _ => None,
            })
        })
        .collect();
    if details.is_empty() {
        format!("GitHub: {}", error.message)
    } else {
        format!("GitHub: {}", details.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Fixtures;

    const CREATED: &str = include_str!("../tests/fixtures/pull_created.json");
    const EXISTS: &str = include_str!("../tests/fixtures/pull_exists.json");
    const LIST: &str = include_str!("../tests/fixtures/pulls_list.json");
    const USER: &str = include_str!("../tests/fixtures/user.json");

    fn repo() -> RepoRef {
        RepoRef { owner: "octo".into(), name: "app".into() }
    }

    fn pull() -> NewPull {
        NewPull {
            title: "Mars: retry flaky requests".into(),
            head: "bhippi/mars".into(),
            base: "main".into(),
            body: "From Bhippi".into(),
            draft: false,
        }
    }

    #[test]
    fn opens_a_pull_request() {
        let http = Fixtures::new([(201, CREATED)]);
        let pr = create_pull(&http, "t", &repo(), &pull()).unwrap();
        assert_eq!(pr.number, 42);
        assert_eq!(pr.html_url, "https://github.com/octo/app/pull/42");
        assert!(!pr.existed);
        let asked = http.asked.lock().unwrap();
        assert_eq!(asked[0].0, "POST");
        assert_eq!(asked[0].1, "https://api.github.com/repos/octo/app/pulls");
        let body: serde_json::Value = serde_json::from_str(asked[0].2.as_deref().unwrap()).unwrap();
        assert_eq!(body["head"], "bhippi/mars");
        assert_eq!(body["base"], "main");
    }

    #[test]
    fn an_existing_pull_request_is_returned() {
        let http = Fixtures::new([(422, EXISTS), (200, LIST)]);
        let pr = create_pull(&http, "t", &repo(), &pull()).unwrap();
        assert_eq!(pr.number, 41);
        assert!(pr.existed);
        let asked = http.asked.lock().unwrap();
        assert_eq!(
            asked[1].1,
            "https://api.github.com/repos/octo/app/pulls?state=open&head=octo:bhippi%2Fmars"
        );
    }

    #[test]
    fn errors_say_what_to_do() {
        let http = Fixtures::new([(401, "{}")]);
        assert_eq!(create_pull(&http, "t", &repo(), &pull()), Err(GitHubError::TokenRejected));
        let http = Fixtures::new([(
            422,
            r#"{"message":"Validation Failed","errors":[{"resource":"PullRequest","field":"base","code":"invalid"}]}"#,
        )]);
        assert_eq!(
            create_pull(&http, "t", &repo(), &pull()),
            Err(GitHubError::Refused("GitHub: base: invalid".into()))
        );
        let http = Fixtures::new([(404, "{}")]);
        assert!(matches!(create_pull(&http, "t", &repo(), &pull()), Err(GitHubError::Refused(_))));
    }

    #[test]
    fn reads_the_user() {
        let http = Fixtures::new([(200, USER)]);
        assert_eq!(user(&http, "t").unwrap().login, "octo");
        let http = Fixtures::new([(401, "{}")]);
        assert_eq!(user(&http, "t"), Err(GitHubError::TokenRejected));
    }
}
