use std::collections::HashMap;
use std::sync::Mutex;

use super::*;

const LATEST: &str = include_str!("../../tests/fixtures/release_latest.json");
const LIST: &str = include_str!("../../tests/fixtures/releases_list.json");
const SEED: &str = "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb";
const REPO_JSON: &str = r#"{"id":1,"full_name":"memegyanfactory-gif/BhippiOS","private":true}"#;

/// Canned answers by URL, and a log of (url, had Authorization).
#[derive(Default)]
struct FakeHttp {
    routes: HashMap<String, (u16, Option<String>, Vec<u8>)>,
    log: Mutex<Vec<(String, bool)>>,
}

impl FakeHttp {
    fn route(mut self, url: &str, status: u16, body: impl Into<Vec<u8>>) -> Self {
        self.routes.insert(url.to_string(), (status, None, body.into()));
        self
    }

    fn redirect(mut self, url: &str, to: &str) -> Self {
        self.routes.insert(url.to_string(), (302, Some(to.to_string()), Vec::new()));
        self
    }

    fn log(&self) -> Vec<(String, bool)> {
        self.log.lock().unwrap().clone()
    }
}

impl Http for FakeHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, UpdateError> {
        let auth = headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("authorization"));
        self.log.lock().unwrap().push((url.to_string(), auth));
        let (status, location, body) =
            self.routes.get(url).cloned().unwrap_or((404, None, b"{}".to_vec()));
        Ok(Response {
            status,
            location,
            length: Some(body.len() as u64),
            body: Box::new(std::io::Cursor::new(body)),
        })
    }
}

fn repo(rest: &str) -> String {
    format!("{API}/repos/{OWNER}/{REPO}{rest}")
}

#[test]
fn release_json_parses() {
    let release: Release = serde_json::from_str(LATEST).unwrap();
    assert_eq!(release.tag_name, "v0.9.1");
    assert!(!release.draft && !release.prerelease);
    assert_eq!(release.assets.len(), 5);
    let update = update_from_release(&release).unwrap();
    assert_eq!(update.version, Version::new(0, 9, 1));
    assert_eq!(update.exe.name, "bhippi-x64.exe");
    assert!(update.exe.url.ends_with("/releases/assets/300000002"));
    assert_eq!(update.sha256.name, "bhippi-x64.exe.sha256");
    assert_eq!(update.signature.name, "bhippi-x64.exe.sig");
    assert!(update.notes.starts_with("## What's new"));

    let list: Vec<Release> = serde_json::from_str(LIST).unwrap();
    assert_eq!(list.len(), 4);
}

#[test]
fn releases_without_updater_assets_are_refused() {
    let mut release: Release = serde_json::from_str(LATEST).unwrap();
    release.assets.retain(|a| a.name != "bhippi-x64.exe.sig");
    assert_eq!(
        update_from_release(&release),
        Err(UpdateError::MissingAsset("bhippi-x64.exe.sig".into()))
    );
}

#[test]
fn picking_respects_channel_drafts_and_version() {
    let list: Vec<Release> = serde_json::from_str(LIST).unwrap();
    let tag = |r: CheckResult| match r {
        CheckResult::Available(u) => format!("new {}", u.tag),
        CheckResult::UpToDate { latest } => format!("same {}", latest.unwrap_or_default()),
    };
    // Stable skips the pre-release; Beta skips the draft.
    assert_eq!(tag(pick(&list, Channel::Stable, "0.9.1").unwrap()), "new v1.0.0");
    assert_eq!(tag(pick(&list, Channel::Beta, "0.9.1").unwrap()), "new v1.1.0-beta.2");
    assert_eq!(tag(pick(&list, Channel::Stable, "1.0.0").unwrap()), "same v1.0.0");
    assert_eq!(tag(pick(&list, Channel::Beta, "1.1.0").unwrap()), "same v1.1.0-beta.2");
    assert_eq!(tag(pick(&[], Channel::Stable, "1.0.0").unwrap()), "same ");
}

#[test]
fn check_sends_the_token_and_reads_latest() {
    let http = FakeHttp::default().route(&repo("/releases/latest"), 200, LATEST);
    let gh = GitHub::new(&http, "  github_pat_x  ").unwrap();
    match gh.check(Channel::Stable, "0.9.0").unwrap() {
        CheckResult::Available(update) => assert_eq!(update.tag, "v0.9.1"),
        other => panic!("{other:?}"),
    }
    assert_eq!(http.log(), vec![(repo("/releases/latest"), true)]);
    assert_eq!(
        gh.check(Channel::Stable, "0.9.1").unwrap(),
        CheckResult::UpToDate { latest: Some("v0.9.1".into()) }
    );
}

#[test]
fn check_errors_are_specific() {
    assert!(matches!(GitHub::new(&FakeHttp::default(), " "), Err(UpdateError::TokenMissing)));
    let rejected = FakeHttp::default().route(&repo("/releases/latest"), 401, "{}");
    let gh = GitHub::new(&rejected, "t").unwrap();
    assert_eq!(gh.check(Channel::Stable, "0.1.0"), Err(UpdateError::TokenRejected));
    // 404 on both the release and the repo: the token cannot see the repo.
    let hidden = FakeHttp::default();
    let gh = GitHub::new(&hidden, "t").unwrap();
    assert_eq!(gh.check(Channel::Stable, "0.1.0"), Err(UpdateError::NoAccess));
    // 404 on the release but the repo reads: there is no release yet.
    let empty = FakeHttp::default().route(&repo(""), 200, REPO_JSON);
    let gh = GitHub::new(&empty, "t").unwrap();
    assert_eq!(gh.check(Channel::Stable, "0.1.0"), Ok(CheckResult::UpToDate { latest: None }));
    let limited = FakeHttp::default().route(&repo("/releases?per_page=30"), 403, "{}");
    let gh = GitHub::new(&limited, "t").unwrap();
    assert_eq!(gh.check(Channel::Beta, "0.1.0"), Err(UpdateError::RateLimited));
    let garbled = FakeHttp::default().route(&repo("/releases/latest"), 200, "<html>");
    let gh = GitHub::new(&garbled, "t").unwrap();
    assert!(matches!(gh.check(Channel::Stable, "0.1.0"), Err(UpdateError::Parse(_))));
}

#[test]
fn token_test_only_reads_the_repo() {
    let http = FakeHttp::default().route(&repo(""), 200, REPO_JSON);
    let gh = GitHub::new(&http, "t").unwrap();
    assert_eq!(gh.test_token().unwrap(), "memegyanfactory-gif/BhippiOS");
    assert_eq!(http.log(), vec![(repo(""), true)]);
}

/// A release whose assets live behind redirects, as on GitHub.
fn served_release(exe: &[u8], seed: &str) -> (FakeHttp, Update) {
    let release: Release = serde_json::from_str(LATEST).unwrap();
    let update = update_from_release(&release).unwrap();
    let hash = verify::sha256_bytes(exe);
    let sig = verify::sign(seed, "bhippi-x64.exe", &hash).unwrap();
    let storage = "https://objects.githubusercontent.com/github-production-release-asset/";
    let http = FakeHttp::default()
        .redirect(&update.exe.url, &format!("{storage}exe?sig=abc"))
        .route(&format!("{storage}exe?sig=abc"), 200, exe.to_vec())
        .redirect(&update.sha256.url, &format!("{storage}sha"))
        .route(&format!("{storage}sha"), 200, format!("{hash}  bhippi-x64.exe\n"))
        .route(&update.signature.url, 200, sig);
    (http, update)
}

#[test]
fn download_follows_redirects_without_the_token_and_verifies() {
    let dir = tempfile::tempdir().unwrap();
    let (http, update) = served_release(b"new app", SEED);
    let gh = GitHub::new(&http, "t").unwrap();
    let public = verify::public_key_hex(SEED).unwrap();
    let mut seen = Vec::new();
    let path = gh
        .download(&update, dir.path(), &public, &mut |done, total| seen.push((done, total)))
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new app");
    assert_eq!(path.file_name().unwrap(), "bhippi-x64.exe");
    assert!(!dir.path().join("bhippi-x64.exe.part").exists());
    assert_eq!(seen.first(), Some(&(0, Some(7))));
    assert_eq!(seen.last(), Some(&(7, Some(7))));
    // The token went to the API host only, never to storage.
    for (url, auth) in http.log() {
        assert_eq!(auth, url.starts_with(API), "{url}");
    }
}

#[test]
fn bad_signature_or_hash_deletes_the_download() {
    let dir = tempfile::tempdir().unwrap();
    let (http, update) = served_release(b"new app", &"22".repeat(32));
    let gh = GitHub::new(&http, "t").unwrap();
    let public = verify::public_key_hex(SEED).unwrap();
    let result = gh.download(&update, dir.path(), &public, &mut |_, _| {});
    assert_eq!(result, Err(UpdateError::BadSignature));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    // The served bytes differ from the published hash.
    let (mut http, update) = served_release(b"new app", SEED);
    let storage =
        "https://objects.githubusercontent.com/github-production-release-asset/exe?sig=abc";
    http = http.route(storage, 200, b"evil!!!".to_vec());
    let gh = GitHub::new(&http, "t").unwrap();
    let result = gh.download(&update, dir.path(), &public, &mut |_, _| {});
    assert!(matches!(result, Err(UpdateError::Checksum { .. })), "{result:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_token_is_never_sent_off_the_api_host() {
    let http = FakeHttp::default();
    let gh = GitHub::new(&http, "t").unwrap();
    let asset = Asset { name: "x".into(), url: "https://evil.example/asset".into(), size: 1 };
    assert!(gh.open_asset(&asset).is_err());
    assert!(http.log().is_empty());
}

#[test]
fn offline_mode_blocks_the_real_client() {
    // SAFETY: tests in this crate do not read the environment concurrently
    // except through `offline()`, which tolerates either value.
    unsafe { std::env::set_var("BHIPPI_OFFLINE", "1") };
    let before = crate::http::requests_sent();
    let real = crate::UreqHttp::default();
    let gh = GitHub::new(&real, "t").unwrap();
    assert_eq!(gh.check(Channel::Stable, "0.1.0"), Err(UpdateError::Offline));
    assert_eq!(gh.test_token(), Err(UpdateError::Offline));
    assert_eq!(crate::http::requests_sent(), before);
}
