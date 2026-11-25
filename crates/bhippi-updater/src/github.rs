//! GitHub's REST API for the private repo: token test, newest release on a
//! channel, and asset downloads (`Accept: application/octet-stream` on the
//! asset's API URL, which redirects to a short-lived storage URL; the token
//! is only ever sent to the API host).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::http::{Http, Response};
use crate::version::{Channel, is_newer, on_channel, parse_tag};
use crate::{OWNER, REPO, UPDATE_ASSET, UpdateError, verify};

pub const API: &str = "https://api.github.com";

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    /// The API URL (`/repos/{o}/{r}/releases/assets/{id}`), used with the token.
    pub url: String,
    #[serde(default)]
    pub size: u64,
}

/// A newer release the updater can install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub tag: String,
    pub prerelease: bool,
    pub notes: String,
    pub html_url: String,
    pub published_at: Option<String>,
    pub exe: Asset,
    pub sha256: Asset,
    pub signature: Asset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    /// Nothing newer; the newest release on the channel, if any.
    UpToDate {
        latest: Option<String>,
    },
    Available(Box<Update>),
}

fn asset(release: &Release, name: &str) -> Result<Asset, UpdateError> {
    release
        .assets
        .iter()
        .find(|a| a.name == name)
        .cloned()
        .ok_or_else(|| UpdateError::MissingAsset(name.to_string()))
}

/// The update a release offers (its exe, `.sha256` and `.sig` must all be there).
pub fn update_from_release(release: &Release) -> Result<Update, UpdateError> {
    let version = parse_tag(&release.tag_name)
        .ok_or_else(|| UpdateError::Parse(format!("tag {} is not a version", release.tag_name)))?;
    Ok(Update {
        version,
        tag: release.tag_name.clone(),
        prerelease: release.prerelease,
        notes: release.body.clone().unwrap_or_default().trim().to_string(),
        html_url: release.html_url.clone(),
        published_at: release.published_at.clone(),
        exe: asset(release, UPDATE_ASSET)?,
        sha256: asset(release, &format!("{UPDATE_ASSET}.sha256"))?,
        signature: asset(release, &format!("{UPDATE_ASSET}.sig"))?,
    })
}

/// Picks the newest non-draft release on `channel` and says whether it is
/// newer than `current`.
pub fn pick(
    releases: &[Release],
    channel: Channel,
    current: &str,
) -> Result<CheckResult, UpdateError> {
    let newest = releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| parse_tag(&r.tag_name).map(|v| (v, r)))
        .filter(|(v, r)| on_channel(channel, v, r.prerelease))
        .max_by(|(a, _), (b, _)| a.cmp_precedence(b));
    match newest {
        Some((version, release)) if is_newer(current, &version) => {
            Ok(CheckResult::Available(Box::new(update_from_release(release)?)))
        }
        Some((_, release)) => Ok(CheckResult::UpToDate { latest: Some(release.tag_name.clone()) }),
        None => Ok(CheckResult::UpToDate { latest: None }),
    }
}

fn status_error(status: u16) -> UpdateError {
    match status {
        401 => UpdateError::TokenRejected,
        404 => UpdateError::NoAccess,
        403 | 429 => UpdateError::RateLimited,
        other => UpdateError::Status(other),
    }
}

/// The client for one token.
pub struct GitHub<'a> {
    http: &'a dyn Http,
    token: String,
    api: String,
    owner: String,
    repo: String,
}

impl<'a> GitHub<'a> {
    /// For [`OWNER`]/[`REPO`] on api.github.com. An empty token is refused
    /// before any request.
    pub fn new(http: &'a dyn Http, token: &str) -> Result<Self, UpdateError> {
        Self::with_repo(http, token, API, OWNER, REPO)
    }

    pub fn with_repo(
        http: &'a dyn Http,
        token: &str,
        api: &str,
        owner: &str,
        repo: &str,
    ) -> Result<Self, UpdateError> {
        let token = token.trim();
        if token.is_empty() {
            return Err(UpdateError::TokenMissing);
        }
        Ok(Self {
            http,
            token: token.to_string(),
            api: api.trim_end_matches('/').to_string(),
            owner: owner.to_string(),
            repo: repo.to_string(),
        })
    }

    fn repo_url(&self, rest: &str) -> String {
        format!("{}/repos/{}/{}{rest}", self.api, self.owner, self.repo)
    }

    /// An authenticated GET to the API host only.
    fn api_get(&self, url: &str, accept: &str) -> Result<Response, UpdateError> {
        if !url.starts_with(&format!("{}/", self.api)) {
            return Err(UpdateError::Network("refusing to send the token off the API host".into()));
        }
        let auth = format!("Bearer {}", self.token);
        self.http.get(
            url,
            &[("Authorization", &auth), ("Accept", accept), ("X-GitHub-Api-Version", "2022-11-28")],
        )
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, url: &str) -> Result<T, UpdateError> {
        let response = self.api_get(url, "application/vnd.github+json")?;
        if response.status != 200 {
            return Err(status_error(response.status));
        }
        let text = response.text(8 * 1024 * 1024)?;
        serde_json::from_str(&text).map_err(|e| UpdateError::Parse(e.to_string()))
    }

    /// Reads the repo (and nothing else). Returns its `owner/name`.
    pub fn test_token(&self) -> Result<String, UpdateError> {
        #[derive(Deserialize)]
        struct Repo {
            full_name: String,
        }
        let repo: Repo = self.get_json(&self.repo_url(""))?;
        Ok(repo.full_name)
    }

    /// The newest release on `channel` compared with `current`.
    pub fn check(&self, channel: Channel, current: &str) -> Result<CheckResult, UpdateError> {
        match channel {
            Channel::Stable => match self.get_json::<Release>(&self.repo_url("/releases/latest")) {
                Ok(release) => pick(std::slice::from_ref(&release), channel, current),
                // 404 is both "no release yet" and "no access"; the repo itself tells them apart.
                Err(UpdateError::NoAccess) => {
                    self.test_token()?;
                    Ok(CheckResult::UpToDate { latest: None })
                }
                Err(err) => Err(err),
            },
            Channel::Beta => {
                let releases: Vec<Release> =
                    self.get_json(&self.repo_url("/releases?per_page=30"))?;
                pick(&releases, channel, current)
            }
        }
    }

    /// Opens an asset's bytes: the API answers with a redirect to storage,
    /// which is fetched without the token.
    fn open_asset(&self, asset: &Asset) -> Result<Response, UpdateError> {
        let response = self.api_get(&asset.url, "application/octet-stream")?;
        match response.status {
            200 => Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .location
                    .filter(|l| l.starts_with("https://"))
                    .ok_or_else(|| UpdateError::Network("bad redirect for the asset".into()))?;
                let followed =
                    self.http.get(&location, &[("Accept", "application/octet-stream")])?;
                if followed.status == 200 {
                    Ok(followed)
                } else {
                    Err(UpdateError::Status(followed.status))
                }
            }
            other => Err(status_error(other)),
        }
    }

    fn asset_text(&self, asset: &Asset) -> Result<String, UpdateError> {
        self.open_asset(asset)?.text(64 * 1024)
    }

    /// Downloads the update's exe into `dir`, reporting `(done, total)` bytes,
    /// then checks its SHA-256 and signature with `public_key_hex`. A file
    /// that fails is deleted. Returns the verified file.
    pub fn download(
        &self,
        update: &Update,
        dir: &Path,
        public_key_hex: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<PathBuf, UpdateError> {
        fs::create_dir_all(dir)?;
        let name = &update.exe.name;
        let sha_text = self.asset_text(&update.sha256)?;
        let sig_text = self.asset_text(&update.signature)?;
        let expected = verify::parse_sha256_file(&sha_text, name)
            .ok_or_else(|| UpdateError::Parse(format!("no SHA-256 for {name}")))?;

        let partial = dir.join(format!("{name}.part"));
        let target = dir.join(name);
        let response = self.open_asset(&update.exe)?;
        let total = response.length.or((update.exe.size > 0).then_some(update.exe.size));
        let written = copy_hashing(response.body, &partial, total, progress);
        let actual = match written {
            Ok(hash) => hash,
            Err(err) => {
                let _ = fs::remove_file(&partial);
                return Err(err);
            }
        };
        let checked = if actual != expected {
            Err(UpdateError::Checksum { expected, actual: actual.clone() })
        } else {
            verify::verify_signature(public_key_hex, name, &actual, &sig_text)
        };
        if let Err(err) = checked {
            let _ = fs::remove_file(&partial);
            return Err(err);
        }
        let _ = fs::remove_file(&target);
        fs::rename(&partial, &target)?;
        Ok(target)
    }
}

/// Streams `body` into `path` while hashing it.
fn copy_hashing(
    mut body: Box<dyn Read + Send>,
    path: &Path,
    total: Option<u64>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<String, UpdateError> {
    let mut file = File::create(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    progress(0, total);
    loop {
        let n = body.read(&mut buf).map_err(|e| UpdateError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, total);
    }
    file.flush()?;
    if total.is_some_and(|t| t != done) {
        return Err(UpdateError::Network(format!("download stopped at {done} bytes")));
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests;
