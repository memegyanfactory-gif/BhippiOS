//! Which GitHub repository a git remote points at, and how to push to it
//! with the user's token without putting the token on a command line.

use base64::Engine as _;

/// `owner/name` on github.com.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRef {
    pub owner: String,
    pub name: String,
}

impl RepoRef {
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// Reads `https://github.com/o/r(.git)`, `git@github.com:o/r.git` and
/// `ssh://git@github.com/o/r.git`. Other hosts are `None`.
pub fn parse_remote(url: &str) -> Option<RepoRef> {
    let url = url.trim();
    let path = if let Some(rest) = url.strip_prefix("git@github.com:") {
        rest
    } else {
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .or_else(|| url.strip_prefix("ssh://"))
            .or_else(|| url.strip_prefix("git://"))?;
        // Drop any user (and password) before the host.
        let rest = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
        let rest = rest.strip_prefix("github.com")?;
        let rest = rest.strip_prefix(":443").unwrap_or(rest);
        rest.strip_prefix('/')?
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (ok(owner) && ok(name)).then(|| RepoRef { owner: owner.into(), name: name.into() })
}

/// Whether pushing to `url` goes over https to github.com (then the token
/// is used; ssh remotes use the user's own keys).
pub fn is_https_github(url: &str) -> bool {
    url.trim().starts_with("https://github.com/")
}

/// Environment for `git push` that sends the token as an HTTP header to
/// github.com only (git's `GIT_CONFIG_*` variables, as actions/checkout
/// does), so it never shows in the process list or the repo's config.
pub fn push_env(token: &str) -> Vec<(String, String)> {
    let basic = base64::engine::general_purpose::STANDARD
        .encode(format!("x-access-token:{}", token.trim()));
    vec![
        ("GIT_CONFIG_COUNT".into(), "1".into()),
        ("GIT_CONFIG_KEY_0".into(), "http.https://github.com/.extraheader".into()),
        ("GIT_CONFIG_VALUE_0".into(), format!("AUTHORIZATION: basic {basic}")),
    ]
}

/// The repository's page for a branch's compare view (shown when no PR
/// could be opened through the API).
pub fn compare_url(repo: &RepoRef, base: &str, head: &str) -> String {
    format!("https://github.com/{}/compare/{base}...{head}?expand=1", repo.full_name())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(owner: &str, name: &str) -> Option<RepoRef> {
        Some(RepoRef { owner: owner.into(), name: name.into() })
    }

    #[test]
    fn remote_urls() {
        assert_eq!(parse_remote("https://github.com/octo/app.git"), r("octo", "app"));
        assert_eq!(parse_remote("https://github.com/octo/app"), r("octo", "app"));
        assert_eq!(parse_remote("https://github.com/octo/app/"), r("octo", "app"));
        assert_eq!(parse_remote("git@github.com:octo/my.app.git"), r("octo", "my.app"));
        assert_eq!(parse_remote("ssh://git@github.com/octo/app.git"), r("octo", "app"));
        assert_eq!(parse_remote("https://user@github.com/octo/app.git"), r("octo", "app"));
        assert_eq!(parse_remote("https://gitlab.com/octo/app.git"), None);
        assert_eq!(parse_remote("https://github.com.evil.com/octo/app"), None);
        assert_eq!(parse_remote("https://github.com/octo"), None);
        assert_eq!(parse_remote("D:/Projects/app"), None);
        assert!(is_https_github("https://github.com/octo/app.git"));
        assert!(!is_https_github("git@github.com:octo/app.git"));
    }

    #[test]
    fn push_env_carries_basic_auth_for_github_only() {
        let env = push_env("abc");
        assert_eq!(env[1].1, "http.https://github.com/.extraheader");
        // base64("x-access-token:abc")
        assert_eq!(env[2].1, "AUTHORIZATION: basic eC1hY2Nlc3MtdG9rZW46YWJj");
    }

    #[test]
    fn compare_link() {
        let repo = RepoRef { owner: "octo".into(), name: "app".into() };
        assert_eq!(
            compare_url(&repo, "main", "bhippi/mars"),
            "https://github.com/octo/app/compare/main...bhippi/mars?expand=1"
        );
    }
}
