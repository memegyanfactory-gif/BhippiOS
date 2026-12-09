//! Setting Android up: what is installed, what the vendors offer, and
//! fetching it. Files come only from the vendors' own servers (Google for
//! Android, Adoptium for Java), each checked against the published
//! checksum before anything is unpacked. Nothing is added to the system:
//! everything lives in Bhippi's one folder.

use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sha1::Digest as _;

const REPOSITORY: &str = "https://dl.google.com/android/repository/";
const SDK_INDEX: &str = "repository2-3.xml";
const IMAGE_INDEX: &str = "sys-img/google_apis/sys-img2-3.xml";
const FLUTTER_INDEX: &str =
    "https://storage.googleapis.com/flutter_infra_release/releases/releases_windows.json";
const JAVA_INDEX: &str = "https://api.adoptium.net/v3/assets/latest/17/hotspot?architecture=x64&image_type=jdk&os=windows&vendor=eclipse";
/// The licence Google's index puts on the stable Android packages.
pub const ANDROID_LICENSE: &str = "android-sdk-license";

/// One thing setup can install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    PlatformTools,
    Emulator,
    SystemImage,
    Java,
    /// The Android version apps are compiled against.
    Platform,
    /// The programs that package an Android app.
    BuildTools,
    /// Google's Flutter, for Flutter projects only.
    Flutter,
    /// An Android part a project asked for by name (another platform or
    /// tools version); not one of setup's own rows.
    Extra,
}

impl Item {
    pub const ALL: [Self; 7] = [
        Self::PlatformTools,
        Self::Emulator,
        Self::SystemImage,
        Self::Java,
        Self::Platform,
        Self::BuildTools,
        Self::Flutter,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::PlatformTools => "platform-tools",
            Self::Emulator => "emulator",
            Self::SystemImage => "system-image",
            Self::Java => "java",
            Self::Platform => "platform",
            Self::BuildTools => "build-tools",
            Self::Flutter => "flutter",
            Self::Extra => "extra",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PlatformTools => "Android platform tools (adb)",
            Self::Emulator => "Android Emulator",
            Self::SystemImage => "Android system image",
            Self::Java => "Java 17",
            Self::Platform => "Android platform",
            Self::BuildTools => "Android build tools",
            Self::Flutter => "Flutter",
            Self::Extra => "Android part",
        }
    }

    /// What it is for, in a few words.
    pub fn why(self) -> &'static str {
        match self {
            Self::PlatformTools => "Talks to the phone: installs apps, reads logs",
            Self::Emulator => "Runs the phone on this PC",
            Self::SystemImage => "The Android system the phone runs",
            Self::Java => "Builds native Android, React Native and Flutter apps",
            Self::Platform => "The Android version native apps are compiled against",
            Self::BuildTools => "Packages native Android apps",
            Self::Flutter => "Only for Flutter projects; large",
            Self::Extra => "Asked for by a project",
        }
    }

    /// Needed for the phone to run at all (the rest is only for building
    /// native apps).
    pub fn needed_to_run(self) -> bool {
        matches!(self, Self::PlatformTools | Self::Emulator | Self::SystemImage)
    }

    /// Comes under Google's Android licence, which the user must accept.
    pub fn android(self) -> bool {
        !matches!(self, Self::Java | Self::Flutter)
        // (An extra part is always one of Google's.)
    }

    /// Only some projects need it, so "install what is missing" leaves it
    /// out; it is installed when asked for by name.
    pub fn optional(self) -> bool {
        self == Self::Flutter
    }

    /// Whether it is in `home` already.
    pub fn installed(self, home: &Path) -> bool {
        let sdk = home.join("sdk");
        match self {
            Self::PlatformTools => sdk.join("platform-tools").join(exe("adb")).is_file(),
            Self::Emulator => sdk.join("emulator").join(exe("emulator")).is_file(),
            Self::SystemImage => !installed_images(&sdk).is_empty(),
            Self::Java => home.join("jdk").join("bin").join(exe("java")).is_file(),
            Self::Platform => has_child_with(&sdk.join("platforms"), "android.jar"),
            Self::BuildTools => has_child_with(&sdk.join("build-tools"), &exe("aapt2")),
            Self::Flutter => home.join("flutter").join("bin").join("flutter.bat").is_file(),
            Self::Extra => false,
        }
    }
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

/// Whether a folder inside `parent` holds `file`.
fn has_child_with(parent: &Path, file: &str) -> bool {
    fs::read_dir(parent)
        .map(|entries| entries.flatten().any(|e| e.path().join(file).is_file()))
        .unwrap_or(false)
}

/// The system image folders in an SDK that hold an image.
fn installed_images(sdk: &Path) -> Vec<PathBuf> {
    let dirs = |parent: &Path| -> Vec<PathBuf> {
        fs::read_dir(parent)
            .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
            .unwrap_or_default()
    };
    let mut found = Vec::new();
    for api in dirs(&sdk.join("system-images")) {
        for tag in dirs(&api) {
            let image = tag.join("x86_64");
            if image.join("system.img").is_file() {
                found.push(image);
            }
        }
    }
    found
}

/// What of setup is missing in `home`, in install order.
pub fn missing(home: &Path) -> Vec<Item> {
    Item::ALL.into_iter().filter(|item| !item.installed(home)).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
}

/// One file to fetch and where its contents go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub item: Item,
    pub version: String,
    pub url: String,
    pub size: u64,
    pub checksum: Checksum,
    /// Where the archive's one top folder ends up, relative to the home.
    pub target: PathBuf,
    /// The `package.xml` Android's own tools expect beside an installed
    /// part, saying what it is; without it some parts are not recognised.
    pub manifest: Option<String>,
}

impl Package {
    fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or("download.zip")
    }
}

/// What the vendors offer now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub packages: Vec<Package>,
    /// Google's licence text for the Android packages.
    pub license: String,
}

impl Offer {
    pub fn package(&self, item: Item) -> Option<&Package> {
        self.packages.iter().find(|p| p.item == item)
    }

    /// The download size of `items` together.
    pub fn size_of(&self, items: &[Item]) -> u64 {
        items.iter().filter_map(|item| self.package(*item)).map(|p| p.size).sum()
    }
}

// ---------------------------------------------------------------- indexes

/// The text inside the first `<tag …>…</tag>` of `xml`.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let mut at = 0;
    loop {
        let start = at + xml[at..].find(&open)?;
        let after = &xml[start + open.len()..];
        // `<size>` must not match `<sizes>`.
        if !after.starts_with(['>', ' ', '/']) {
            at = start + open.len();
            continue;
        }
        let body = start + open.len() + after.find('>')? + 1;
        let end = body + xml[body..].find(&format!("</{name}>"))?;
        return Some(&xml[body..end]);
    }
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let at = element.find(&format!("{name}=\""))? + name.len() + 2;
    Some(&element[at..at + element[at..].find('"')?])
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// One `<remotePackage>` of Google's index, for this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Remote {
    path: String,
    revision: (u32, u32, u32),
    stable: bool,
    license: String,
    url: String,
    size: u64,
    sha1: String,
    /// See [`Package::manifest`].
    manifest: Option<String>,
}

fn remotes(xml: &str) -> Vec<Remote> {
    // The channel list says which ref is the stable one.
    let stable_ref = xml
        .split("<channel ")
        .skip(1)
        .find(|part| part.split('<').next().is_some_and(|head| head.ends_with(">stable")))
        .and_then(|part| attribute(part, "id"))
        .unwrap_or("channel-0")
        .to_string();
    // The index's own namespaces, and the prefix it gives the common one:
    // an installed part's `package.xml` is written with the same.
    let root = xml.find("-repository ").and_then(|at| {
        let rest = &xml[at + "-repository ".len()..];
        Some(&rest[..rest.find('>')?])
    });
    let common = root.and_then(|attrs| {
        attrs.split_whitespace().find_map(|attr| {
            let (name, value) = attr.split_once('=')?;
            value.contains("/repository/android/common/").then(|| name.strip_prefix("xmlns:"))?
        })
    });
    let mut found = Vec::new();
    for block in xml.split("<remotePackage ").skip(1) {
        let block = block.split("</remotePackage>").next().unwrap_or_default();
        let Some(path) = attribute(block, "path") else { continue };
        let number = |name: &str| {
            tag(block, "revision").and_then(|r| tag(r, name)).and_then(|n| n.trim().parse().ok())
        };
        let Some(major) = number("major") else { continue };
        let channel = block
            .find("<channelRef ")
            .and_then(|at| attribute(&block[at..], "ref"))
            .unwrap_or_default();
        let license = block
            .find("<uses-license ")
            .and_then(|at| attribute(&block[at..], "ref"))
            .unwrap_or_default();
        // The archive for Windows, or the only one (system images run
        // inside the emulator on any PC).
        let archives: Vec<&str> = block.split("<archive>").skip(1).collect();
        let ours = archives
            .iter()
            .find(|a| tag(a, "host-os").is_some_and(|os| os.trim() == "windows"))
            .or_else(|| archives.iter().find(|a| tag(a, "host-os").is_none()));
        let Some(archive) = ours else { continue };
        let (Some(size), Some(sha1), Some(url)) = (
            tag(archive, "size").and_then(|s| s.trim().parse().ok()),
            tag(archive, "checksum"),
            tag(archive, "url"),
        ) else {
            continue;
        };
        // What the part is, in the index's own words (its details,
        // revision and name), wrapped as a local package.
        let manifest = match (root, common) {
            (Some(attrs), Some(prefix)) => {
                let details = block.find("<type-details").and_then(|from| {
                    let rest = &block[from..];
                    let end = rest.find("</type-details>").map(|e| e + "</type-details>".len());
                    let short = rest.find("/>").map(|e| e + 2);
                    // A details element with nothing in it closes itself.
                    let end = match (end, short) {
                        (Some(end), Some(short)) if rest[..short].matches('<').count() == 1 => {
                            short.min(end)
                        }
                        (Some(end), _) => end,
                        (None, short) => short?,
                    };
                    Some(&rest[..end])
                });
                let piece = |name: &str| {
                    let from = block.find(&format!("<{name}>"))?;
                    let end = block[from..].find(&format!("</{name}>"))? + name.len() + 3;
                    Some(&block[from..from + end])
                };
                details.zip(piece("revision")).map(|(details, revision)| {
                    let name = piece("display-name").unwrap_or_default();
                    [
                        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#.to_string(),
                        format!("<{prefix}:repository {attrs}>"),
                        format!(r#"<localPackage path="{path}" obsolete="false">"#),
                        format!("{details}{revision}{name}"),
                        format!(
                            "</localPackage></{prefix}:repository>
"
                        ),
                    ]
                    .concat()
                })
            }
            _ => None,
        };
        found.push(Remote {
            manifest,
            path: path.to_string(),
            revision: (major, number("minor").unwrap_or(0), number("micro").unwrap_or(0)),
            stable: channel == stable_ref,
            license: license.to_string(),
            url: url.trim().to_string(),
            size,
            sha1: sha1.trim().to_lowercase(),
        });
    }
    found
}

fn version((major, minor, micro): (u32, u32, u32)) -> String {
    format!("{major}.{minor}.{micro}")
}

/// The newest stable release of `path` in the tools index.
pub(crate) fn parse_tool(xml: &str, item: Item, path: &str) -> Option<Package> {
    let newest = remotes(xml)
        .into_iter()
        .filter(|r| r.path == path && r.stable && r.license == ANDROID_LICENSE)
        .max_by_key(|r| r.revision)?;
    Some(Package {
        item,
        version: version(newest.revision),
        url: format!("{REPOSITORY}{}", newest.url),
        size: newest.size,
        checksum: Checksum::Sha1(newest.sha1),
        manifest: newest.manifest.clone(),
        target: PathBuf::from("sdk").join(path),
    })
}

/// The newest stable Google APIs image for Intel and AMD PCs.
pub(crate) fn parse_image(xml: &str) -> Option<Package> {
    let api = |r: &Remote| -> Option<u32> {
        let mut parts = r.path.split(';');
        let (kind, api, tag, abi) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        (kind == "system-images" && tag == "google_apis" && abi == "x86_64")
            .then(|| api.strip_prefix("android-")?.parse().ok())
            .flatten()
    };
    let (level, newest) = remotes(xml)
        .into_iter()
        .filter(|r| r.stable && r.license == ANDROID_LICENSE)
        .filter_map(|r| api(&r).map(|level| (level, r)))
        .max_by_key(|(level, r)| (*level, r.revision))?;
    Some(Package {
        item: Item::SystemImage,
        version: format!("Android API {level}, revision {}", newest.revision.0),
        url: format!("{REPOSITORY}sys-img/google_apis/{}", newest.url),
        size: newest.size,
        checksum: Checksum::Sha1(newest.sha1),
        manifest: newest.manifest.clone(),
        target: ["sdk", "system-images", &format!("android-{level}"), "google_apis", "x86_64"]
            .iter()
            .collect(),
    })
}

/// The newest stable Android platform (`platforms;android-36`).
pub(crate) fn parse_platform(xml: &str) -> Option<Package> {
    let (level, newest) = remotes(xml)
        .into_iter()
        .filter(|r| r.stable && r.license == ANDROID_LICENSE)
        .filter_map(|r| {
            let level: u32 = r.path.strip_prefix("platforms;android-")?.parse().ok()?;
            Some((level, r))
        })
        .max_by_key(|(level, r)| (*level, r.revision))?;
    Some(Package {
        item: Item::Platform,
        version: format!("Android API {level}"),
        url: format!("{REPOSITORY}{}", newest.url),
        size: newest.size,
        checksum: Checksum::Sha1(newest.sha1),
        manifest: newest.manifest.clone(),
        target: ["sdk", "platforms", &format!("android-{level}")].iter().collect(),
    })
}

/// The newest stable build tools (`build-tools;36.0.0`; no previews).
pub(crate) fn parse_build_tools(xml: &str) -> Option<Package> {
    let newest = remotes(xml)
        .into_iter()
        .filter(|r| r.stable && r.license == ANDROID_LICENSE)
        .filter(|r| {
            r.path
                .strip_prefix("build-tools;")
                .is_some_and(|version| version.chars().all(|c| c.is_ascii_digit() || c == '.'))
        })
        .max_by_key(|r| r.revision)?;
    let name = newest.path.strip_prefix("build-tools;")?.to_string();
    Some(Package {
        item: Item::BuildTools,
        url: format!("{REPOSITORY}{}", newest.url),
        size: newest.size,
        checksum: Checksum::Sha1(newest.sha1.clone()),
        manifest: newest.manifest.clone(),
        target: ["sdk", "build-tools", &name].iter().collect(),
        version: name,
    })
}

/// The kinds of Android part a build may ask for, and where each goes.
const EXTRA_KINDS: [(&str, &str); 4] = [
    ("platforms;", "platforms"),
    ("build-tools;", "build-tools"),
    ("ndk;", "ndk"),
    ("cmake;", "cmake"),
];

/// The Android parts a failed build said it needs, by their names in
/// Google's list (`platforms;android-34`, `build-tools;34.0.0`).
pub fn missing_packages(output: &[String]) -> Vec<String> {
    let mut wanted: Vec<String> = Vec::new();
    let mut add = |name: String| {
        let fine = name.len() < 60
            && name.matches(';').count() == 1
            && name.chars().all(|c| c.is_ascii_alphanumeric() || ";.-_".contains(c));
        if fine && !wanted.contains(&name) {
            wanted.push(name);
        }
    };
    let quoted = |line: &str, after: &str| -> Option<String> {
        let rest = &line[line.find(after)? + after.len()..];
        Some(
            rest.trim_start_matches(['\'', '"', ' '])
                .split(['\'', '"', ' ', ':'])
                .next()?
                .to_string(),
        )
    };
    for line in output {
        // The ways Android's build tools say it.
        if let Some(target) = quoted(line, "Failed to find target with hash string") {
            add(format!("platforms;{target}"));
        }
        if let Some(version) = quoted(line, "Failed to find Build Tools revision") {
            add(format!("build-tools;{version}"));
        }
        if let Some(version) = quoted(
            line,
            "NDK not configured. Download it with SDK manager. Preferred NDK version is",
        ) {
            add(format!("ndk;{version}"));
        }
        // And the list it prints when it could not install parts itself.
        let telling = line.contains("not been accepted")
            || line.contains("not accepted")
            || line.trim_start().starts_with("platforms;")
            || line.trim_start().starts_with("build-tools;")
            || line.trim_start().starts_with("ndk;")
            || line.trim_start().starts_with("cmake;");
        if telling {
            for (prefix, _) in EXTRA_KINDS {
                let mut rest = line.as_str();
                while let Some(at) = rest.find(prefix) {
                    let name: String = rest[at..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || ";.-_".contains(*c))
                        .collect();
                    rest = &rest[at + prefix.len()..];
                    if name.len() > prefix.len() {
                        add(name.trim_end_matches(['.', ',']).to_string());
                    }
                }
            }
        }
    }
    wanted
}

/// The package for an Android part named as in Google's list.
pub(crate) fn parse_extra(xml: &str, name: &str) -> Option<Package> {
    let (_, folder) = EXTRA_KINDS.iter().find(|(prefix, _)| name.starts_with(prefix))?;
    let version = name.split_once(';')?.1;
    let found = remotes(xml)
        .into_iter()
        .filter(|r| r.path == name)
        .max_by_key(|r| (r.stable, r.revision))?;
    Some(Package {
        item: Item::Extra,
        version: name.to_string(),
        url: format!("{REPOSITORY}{}", found.url),
        size: found.size,
        checksum: Checksum::Sha1(found.sha1),
        manifest: found.manifest,
        target: ["sdk", folder, version].iter().collect(),
    })
}

/// Fetches and installs Android parts by name into `home`, skipping the
/// ones already there. Google's licence applies: call it only once the
/// user has accepted it.
pub fn install_extra(
    home: &Path,
    names: &[String],
    progress: &dyn Fn(&str, Phase),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let tools = fetch_text(&format!("{REPOSITORY}{SDK_INDEX}"))?;
    for name in names {
        let package = parse_extra(&tools, name)
            .ok_or_else(|| format!("Google's list has no Android part called {name}."))?;
        let folder = home.join(&package.target);
        if folder.is_dir() {
            // There already; only its description may be missing.
            if let Some(manifest) =
                package.manifest.as_ref().filter(|_| !folder.join("package.xml").is_file())
            {
                let _ = fs::write(folder.join("package.xml"), manifest);
            }
            continue;
        }
        install(home, &package, &|phase| progress(name, phase), cancel)
            .map_err(|why| format!("{name}: {why}"))?;
    }
    Ok(())
}

/// A licence's text from the tools index.
pub(crate) fn parse_license(xml: &str, id: &str) -> Option<String> {
    let at = xml.find(&format!("<license id=\"{id}\""))?;
    let body = at + xml[at..].find('>')? + 1;
    let end = body + xml[body..].find("</license>")?;
    Some(unescape(xml[body..end].trim()))
}

/// The newest Java 17 from Adoptium's answer.
pub(crate) fn parse_java(json: &str) -> Option<Package> {
    let list: serde_json::Value = serde_json::from_str(json).ok()?;
    let first = list.as_array()?.iter().find(|entry| {
        entry["binary"]["package"]["name"].as_str().is_some_and(|name| name.ends_with(".zip"))
    })?;
    let package = &first["binary"]["package"];
    let url = package["link"].as_str()?;
    // Only Adoptium's own release host is accepted.
    if !url.starts_with("https://github.com/adoptium/") {
        return None;
    }
    Some(Package {
        item: Item::Java,
        version: first["version"]["openjdk_version"].as_str().unwrap_or("17").to_string(),
        url: url.to_string(),
        size: package["size"].as_u64()?,
        checksum: Checksum::Sha256(package["checksum"].as_str()?.to_lowercase()),
        manifest: None,
        target: PathBuf::from("jdk"),
    })
}

/// The current stable Flutter from Google's release list. The list gives
/// no size; `size` is filled in by asking the server.
pub(crate) fn parse_flutter(json: &str) -> Option<Package> {
    let list: serde_json::Value = serde_json::from_str(json).ok()?;
    let base = list["base_url"].as_str()?;
    // Only Google's own storage is accepted.
    if !base.starts_with("https://storage.googleapis.com/flutter_infra_release/") {
        return None;
    }
    let stable = list["current_release"]["stable"].as_str()?;
    let release = list["releases"]
        .as_array()?
        .iter()
        .find(|r| r["hash"].as_str() == Some(stable) && r["channel"].as_str() == Some("stable"))?;
    let archive = release["archive"].as_str()?;
    if !archive.ends_with(".zip") || archive.contains("..") {
        return None;
    }
    Some(Package {
        item: Item::Flutter,
        version: release["version"].as_str()?.to_string(),
        url: format!("{base}/{archive}"),
        size: 0,
        checksum: Checksum::Sha256(release["sha256"].as_str()?.to_lowercase()),
        manifest: None,
        target: PathBuf::from("flutter"),
    })
}

/// How large the file at `url` is, by asking for its headers only.
fn remote_size(url: &str) -> u64 {
    agent()
        .head(url)
        .call()
        .ok()
        .and_then(|response| response.headers().get("content-length")?.to_str().ok()?.parse().ok())
        .unwrap_or(0)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn fetch_text(url: &str) -> Result<String, String> {
    let mut text = String::new();
    agent()
        .get(url)
        .call()
        .map_err(|e| format!("Could not reach {}: {e}", host_of(url)))?
        .into_body()
        .into_reader()
        .take(64 << 20)
        .read_to_string(&mut text)
        .map_err(|e| format!("Could not read from {}: {e}", host_of(url)))?;
    Ok(text)
}

fn host_of(url: &str) -> &str {
    url.split("//").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or(url)
}

/// Asks the vendors what the newest releases of `items` are. Needs the
/// network; downloads only the small index files.
pub fn fetch_offer(items: &[Item]) -> Result<Offer, String> {
    let mut packages = Vec::new();
    let mut license = String::new();
    if items.iter().any(|item| item.android()) {
        let tools = fetch_text(&format!("{REPOSITORY}{SDK_INDEX}"))?;
        license = parse_license(&tools, ANDROID_LICENSE)
            .ok_or("Google's index has no licence text; nothing was downloaded.")?;
        for (item, path) in [(Item::PlatformTools, "platform-tools"), (Item::Emulator, "emulator")]
        {
            if items.contains(&item) {
                packages
                    .push(parse_tool(&tools, item, path).ok_or_else(|| {
                        format!("Google's index does not list {}.", item.label())
                    })?);
            }
        }
        if items.contains(&Item::Platform) {
            packages.push(
                parse_platform(&tools)
                    .ok_or("Google's index does not list an Android platform.")?,
            );
        }
        if items.contains(&Item::BuildTools) {
            packages.push(
                parse_build_tools(&tools).ok_or("Google's index does not list build tools.")?,
            );
        }
        if items.contains(&Item::SystemImage) {
            let images = fetch_text(&format!("{REPOSITORY}{IMAGE_INDEX}"))?;
            packages
                .push(parse_image(&images).ok_or("Google's index does not list a system image.")?);
        }
    }
    if items.contains(&Item::Flutter) {
        let list = fetch_text(FLUTTER_INDEX)?;
        let mut flutter =
            parse_flutter(&list).ok_or("Google's list does not name a stable Flutter.")?;
        flutter.size = remote_size(&flutter.url);
        packages.push(flutter);
    }
    if items.contains(&Item::Java) {
        let java = fetch_text(JAVA_INDEX)?;
        packages.push(parse_java(&java).ok_or("Adoptium's index does not list Java 17.")?);
    }
    Ok(Offer { packages, license })
}

// ---------------------------------------------------------------- install

/// Where an install has got to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Downloading { done: u64, total: u64 },
    Checking,
    Unpacking,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `file` has the published checksum.
fn verify(file: &Path, checksum: &Checksum, cancel: &AtomicBool) -> Result<bool, String> {
    let mut input = File::open(file).map_err(|e| format!("Could not read the download: {e}"))?;
    let (mut sha1, mut sha256) = (sha1::Sha1::new(), sha2::Sha256::new());
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled.".into());
        }
        let read =
            input.read(&mut buffer).map_err(|e| format!("Could not read the download: {e}"))?;
        if read == 0 {
            break;
        }
        match checksum {
            Checksum::Sha1(_) => sha1.update(&buffer[..read]),
            Checksum::Sha256(_) => sha2::Digest::update(&mut sha256, &buffer[..read]),
        }
    }
    Ok(match checksum {
        Checksum::Sha1(want) => hex(&sha1.finalize()) == *want,
        Checksum::Sha256(want) => hex(&sha2::Digest::finalize(sha256)) == *want,
    })
}

/// Downloads `url` to `part`, carrying on from what is already there.
fn download(
    url: &str,
    part: &Path,
    total: u64,
    progress: &dyn Fn(Phase),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have == total && total > 0 {
        return Ok(());
    }
    let mut request = agent().get(url);
    if have > 0 && have < total {
        request = request.header("Range", &format!("bytes={have}-"));
    }
    let response =
        request.call().map_err(|e| format!("Could not download from {}: {e}", host_of(url)))?;
    // 206 carries on; anything else sends the whole file again.
    let resumed = response.status().as_u16() == 206;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(!resumed)
        .open(part)
        .map_err(|e| format!("Could not write the download: {e}"))?;
    let mut done = if resumed { have } else { 0 };
    file.seek(io::SeekFrom::Start(done))
        .map_err(|e| format!("Could not write the download: {e}"))?;
    // A list that gave no size: the server's own count, for the progress.
    let total = if total > 0 {
        total
    } else {
        response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let mut body = response.into_body().into_reader();
    let mut buffer = vec![0u8; 256 << 10];
    loop {
        if cancel.load(Ordering::SeqCst) {
            // What is there stays, for next time.
            return Err("Cancelled.".into());
        }
        let read = body
            .read(&mut buffer)
            .map_err(|e| format!("The download from {} stopped: {e}", host_of(url)))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("Could not write the download: {e}"))?;
        done += read as u64;
        progress(Phase::Downloading { done, total });
    }
    Ok(())
}

/// Unpacks `archive` so that its one top folder becomes `target`.
fn unpack(archive: &Path, target: &Path, scratch: &Path) -> Result<(), String> {
    let fail = |what: &str, e: &dyn std::fmt::Display| format!("Could not {what}: {e}");
    let _ = fs::remove_dir_all(scratch);
    fs::create_dir_all(scratch).map_err(|e| fail("make a folder", &e))?;
    let file = File::open(archive).map_err(|e| fail("open the download", &e))?;
    zip::ZipArchive::new(file)
        .and_then(|mut zip| zip.extract(scratch))
        .map_err(|e| fail("unpack the download", &e))?;
    let tops: Vec<PathBuf> = fs::read_dir(scratch)
        .map_err(|e| fail("read the unpacked files", &e))?
        .flatten()
        .map(|e| e.path())
        .collect();
    // Most archives hold one folder, which becomes the target; some (CMake)
    // hold the files themselves, and then the whole unpacked folder does.
    let top: &Path = match tops.as_slice() {
        [] => return Err("The download did not hold what was expected.".into()),
        [one] if one.is_dir() => one,
        _ => scratch,
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| fail("make a folder", &e))?;
    }
    // The old copy is moved aside first, so a failure leaves it in place.
    let old = target.with_extension("old");
    let _ = fs::remove_dir_all(&old);
    let had = target.exists();
    if had {
        fs::rename(target, &old).map_err(|e| fail("replace the old copy (is it in use?)", &e))?;
    }
    if let Err(e) = fs::rename(top, target) {
        if had {
            let _ = fs::rename(&old, target);
        }
        return Err(fail("put the files in place", &e));
    }
    let _ = fs::remove_dir_all(&old);
    let _ = fs::remove_dir_all(scratch);
    Ok(())
}

/// Fetches, checks and unpacks one package into `home`. A download cut
/// short carries on next time; one that fails its check is deleted.
pub fn install(
    home: &Path,
    package: &Package,
    progress: &dyn Fn(Phase),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let downloads = home.join("downloads");
    fs::create_dir_all(&downloads)
        .map_err(|e| format!("Could not make {}: {e}", home.display()))?;
    let file = downloads.join(package.file_name());
    let part = downloads.join(format!("{}.part", package.file_name()));
    // A finished download from before is used if it still checks out.
    let ready = file.is_file() && {
        progress(Phase::Checking);
        verify(&file, &package.checksum, cancel)?
    };
    if !ready {
        let _ = fs::remove_file(&file);
        progress(Phase::Downloading {
            done: fs::metadata(&part).map(|m| m.len()).unwrap_or(0),
            total: package.size,
        });
        download(&package.url, &part, package.size, progress, cancel)?;
        progress(Phase::Checking);
        if !verify(&part, &package.checksum, cancel)? {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "The download of {} did not match its published checksum and was deleted. \
                 Try again.",
                package.item.label()
            ));
        }
        fs::rename(&part, &file).map_err(|e| format!("Could not keep the download: {e}"))?;
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled.".into());
    }
    progress(Phase::Unpacking);
    let scratch = home.join(format!(".unpack-{}", package.item.key()));
    unpack(&file, &home.join(&package.target), &scratch)?;
    if let Some(manifest) = &package.manifest {
        let _ = fs::write(home.join(&package.target).join("package.xml"), manifest);
    }
    // The emulator expects these beside it, even empty.
    if package.item.android() {
        let _ = fs::create_dir_all(home.join("sdk").join("platforms"));
        let _ = fs::create_dir_all(home.join("avd"));
    }
    let _ = fs::remove_file(&file);
    Ok(())
}

/// A setup in progress, on a thread of its own.
pub struct Setup {
    shared: Arc<Mutex<SetupState>>,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SetupState {
    /// What is being installed now, and where it has got to.
    pub current: Option<(Item, Phase)>,
    pub done: Vec<Item>,
    /// Why it stopped, when it did not finish.
    pub failed: Option<String>,
    pub finished: bool,
}

impl Setup {
    /// Installs `packages` into `home`, one after the other.
    pub fn start(home: PathBuf, packages: Vec<Package>) -> Self {
        let shared = Arc::new(Mutex::new(SetupState::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (state, stop) = (shared.clone(), cancel.clone());
        let worker = move || {
            for package in packages {
                let item = package.item;
                let report = |phase: Phase| {
                    state.lock().unwrap_or_else(PoisonError::into_inner).current =
                        Some((item, phase));
                };
                let result = install(&home, &package, &report, &stop);
                let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
                state.current = None;
                match result {
                    Ok(()) => state.done.push(item),
                    Err(why) => {
                        state.failed = Some(why);
                        break;
                    }
                }
            }
            state.lock().unwrap_or_else(PoisonError::into_inner).finished = true;
        };
        if std::thread::Builder::new().name("bhippi-mobile-setup".into()).spawn(worker).is_err() {
            let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
            state.failed = Some("Could not start setup.".into());
            state.finished = true;
        }
        Self { shared, cancel }
    }

    pub fn state(&self) -> SetupState {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Stops after the current read; what was downloaded stays for next time.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Writes the record Android's build tools look for once the user has
/// accepted Google's licence: the licence text's fingerprint, in the
/// SDK's `licenses` folder. Call it only when the user pressed Accept.
pub fn record_license(home: &Path, license_text: &str) -> io::Result<()> {
    let folder = home.join("sdk").join("licenses");
    fs::create_dir_all(&folder)?;
    // The fingerprint is of the text as published; both the text as it
    // stands and without its outer blank space are written, as tools
    // differ on which they take.
    let print = |text: &str| hex(&sha1::Sha1::digest(text.as_bytes()));
    let body = format!("\n{}\n{}", print(license_text), print(license_text.trim()));
    fs::write(folder.join(ANDROID_LICENSE), body)
}

/// `1.9 GB`, `8 MB`.
pub fn size_text(bytes: u64) -> String {
    const MB: f64 = 1_048_576.;
    let mb = bytes as f64 / MB;
    if mb >= 1000. { format!("{:.1} GB", mb / 1024.) } else { format!("{} MB", mb.round().max(1.)) }
}

/// Whether the emulator can run fast on this PC, in the emulator's own
/// words; `None` when the emulator is not installed.
pub fn acceleration(home: &Path) -> Option<Result<String, String>> {
    let emulator = home.join("sdk").join("emulator").join(exe("emulator"));
    if !emulator.is_file() {
        return None;
    }
    let mut command = std::process::Command::new(emulator);
    command.arg("-accel-check").stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let child = crate::emulator::spawn_guarded(&mut command).ok()?;
    let output = child.wait_with_output().ok()?;
    Some(parse_acceleration(&String::from_utf8_lossy(&output.stdout)))
}

/// The emulator prints `accel:`, a code (0 is usable), a sentence, `accel`.
pub(crate) fn parse_acceleration(text: &str) -> Result<String, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let at = lines.iter().position(|l| *l == "accel:").ok_or("The emulator did not say.")?;
    let code = lines.get(at + 1).copied().unwrap_or_default();
    let said = lines.get(at + 2).copied().unwrap_or_default().to_string();
    if code == "0" { Ok(said) } else { Err(said) }
}

/// Where Android goes when the user has not chosen: a `BhippiMobile`
/// folder at the top of the fixed drive with the most room.
pub fn default_home() -> PathBuf {
    let roomiest = ('C'..='Z')
        .filter_map(|drive| free_space(&format!("{drive}:\\")).map(|free| (free, drive)))
        .max();
    let drive = roomiest.map_or('C', |(_, drive)| drive);
    PathBuf::from(format!("{drive}:\\BhippiMobile"))
}

/// Free bytes on a fixed drive; `None` for anything else.
#[cfg(windows)]
pub fn free_space(root: &str) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
    use windows::core::HSTRING;
    const DRIVE_FIXED: u32 = 3;
    let root = HSTRING::from(root);
    let mut free = 0u64;
    // SAFETY: `root` outlives both calls and `free` is a valid out pointer.
    unsafe {
        if GetDriveTypeW(&root) != DRIVE_FIXED {
            return None;
        }
        GetDiskFreeSpaceExW(&root, Some(&raw mut free), None, None).ok()?;
    }
    Some(free)
}

#[cfg(not(windows))]
pub fn free_space(_: &str) -> Option<u64> {
    None
}

#[cfg(test)]
#[path = "toolchain_tests.rs"]
mod tests;
