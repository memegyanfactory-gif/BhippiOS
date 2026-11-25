//! Release tags, version comparison and channels.

use semver::Version;

/// Which releases a PC follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    /// Full releases only (GitHub's "latest release").
    #[default]
    Stable,
    /// Pre-releases too (tags like `v0.3.0-beta.1`).
    Beta,
}

impl Channel {
    pub const ALL: [Self; 2] = [Self::Stable, Self::Beta];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Beta => "Beta",
        }
    }

    /// Anything unknown is Stable.
    pub fn parse(text: &str) -> Self {
        if text.trim().eq_ignore_ascii_case("beta") { Self::Beta } else { Self::Stable }
    }
}

/// `v1.2.3`, `V1.2.3` or `1.2.3` (with optional pre-release and build parts).
pub fn parse_tag(tag: &str) -> Option<Version> {
    let tag = tag.trim();
    let bare = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    Version::parse(bare).ok()
}

/// Whether `candidate` is newer than the running `current` (semver order:
/// `0.2.0-beta.1` < `0.2.0` < `0.2.1`; build metadata is ignored).
pub fn is_newer(current: &str, candidate: &Version) -> bool {
    match parse_tag(current) {
        Some(current) => candidate.cmp_precedence(&current).is_gt(),
        // An unreadable running version takes any release.
        None => true,
    }
}

/// Whether a release with this tag and pre-release flag belongs on `channel`.
/// Stable skips anything marked pre-release on GitHub or carrying a
/// pre-release part in its version.
pub fn on_channel(channel: Channel, version: &Version, prerelease: bool) -> bool {
    match channel {
        Channel::Beta => true,
        Channel::Stable => !prerelease && version.pre.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        parse_tag(text).unwrap()
    }

    #[test]
    fn tags_parse_with_or_without_v() {
        assert_eq!(parse_tag("v0.9.1"), Some(Version::new(0, 9, 1)));
        assert_eq!(parse_tag("0.9.1"), Some(Version::new(0, 9, 1)));
        assert_eq!(parse_tag(" V1.0.0 "), Some(Version::new(1, 0, 0)));
        assert!(parse_tag("v1.0.0-beta.2").is_some_and(|v| !v.pre.is_empty()));
        assert_eq!(parse_tag("release-1"), None);
        assert_eq!(parse_tag("v1.2"), None);
    }

    #[test]
    fn newer_follows_semver() {
        assert!(is_newer("0.9.0", &v("v0.9.1")));
        assert!(is_newer("0.9.9", &v("v0.10.0")), "numeric, not text, order");
        assert!(!is_newer("0.9.1", &v("v0.9.1")));
        assert!(!is_newer("1.0.0", &v("v0.9.9")));
        assert!(is_newer("0.9.0", &v("v0.10.0-beta.1")));
        assert!(!is_newer("0.10.0", &v("v0.10.0-beta.1")), "a beta is older than its release");
        assert!(is_newer("0.10.0-beta.1", &v("v0.10.0-beta.2")));
        assert!(is_newer("0.10.0-beta.2", &v("v0.10.0")));
        assert!(!is_newer("0.9.1+build.5", &v("v0.9.1+build.7")), "build metadata is ignored");
        assert!(is_newer("dev", &v("v0.0.1")));
    }

    #[test]
    fn channels_filter_prereleases() {
        assert!(on_channel(Channel::Stable, &v("v1.0.0"), false));
        assert!(!on_channel(Channel::Stable, &v("v1.0.0"), true));
        assert!(!on_channel(Channel::Stable, &v("v1.1.0-rc.1"), false));
        assert!(on_channel(Channel::Beta, &v("v1.1.0-rc.1"), true));
        assert_eq!(Channel::parse("BETA"), Channel::Beta);
        assert_eq!(Channel::parse("nonsense"), Channel::Stable);
        assert_eq!(Channel::parse(Channel::Beta.as_str()), Channel::Beta);
    }
}
