//! The finished models on our website (engine plan G3.56). The program carries
//! what a piece is made from, so it stays small; the finished piece comes from
//! the website when somebody wants it, or is made here, which takes a PC some
//! seconds. The website has a list (`library.json`) that names each model in
//! three sizes with their bytes and sums. What was fetched once stays on this
//! PC and needs no network again.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use bhippi_updater::{http, verify};
use serde::Deserialize;
use ureq::http::Response;

/// The website. A trial names one on this PC in `BHIPPI_PIECES_SITE`.
const SITE: &str = "https://bhippi.com";
const LIST: &str = "library.json";
/// All materials with what each is made of.
const RECIPES: (&str, &str) = ("/materials/recipes.json", "recipes.json");
/// The largest list and the largest model, in bytes.
const MOST: [u64; 2] = [16 << 20, 1 << 30];
/// The largest picture.
const PICTURE: u64 = 4 << 20;
/// The list is asked for again after this long; after a failure, sooner.
const AGAIN: [Duration; 2] = [Duration::from_secs(6 * 3600), Duration::from_secs(300)];

/// A file of the website: where it lies there, how long it is, and its sum.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct File {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// A model of the website. Its ids are those of our library; some pieces are
/// only there.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Online {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub shelf: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub triangles: u64,
    /// Width, height and depth in metres.
    #[serde(default)]
    pub size_m: [f32; 3],
    #[serde(default)]
    pub licence: String,
    /// As it is made: what a project gets.
    pub full: File,
    /// With fewer triangles and pictures of 1024 pixels: for a world.
    pub light: File,
    /// Under two megabytes: to look at it at once.
    pub fast: File,
}

/// Which of the three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Size {
    Full,
    Light,
    Fast,
}

impl Online {
    fn file(&self, size: Size) -> &File {
        match size {
            Size::Full => &self.full,
            Size::Light => &self.light,
            Size::Fast => &self.fast,
        }
    }

    /// Whether its names can be used for files and addresses as they are.
    fn good(&self) -> bool {
        let plain = |s: &str, more: &str| {
            let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || more.contains(c);
            !s.is_empty() && s.chars().all(fits)
        };
        let file = |f: &File| {
            f.path.starts_with("/models/")
                && plain(&f.path, "/-._")
                && !f.path.contains("..")
                && f.bytes <= MOST[1]
                && f.sha256.len() == 64
                && plain(&f.sha256, "")
        };
        plain(&self.id, "-") && [&self.full, &self.light, &self.fast].into_iter().all(file)
    }
}

/// What lies on the website.
#[derive(Debug, Default)]
pub struct List {
    pub items: Vec<Online>,
    by_id: HashMap<String, usize>,
}

impl List {
    fn read(text: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct All {
            items: Vec<serde_json::Value>,
        }
        let all: All = serde_json::from_slice(text).ok()?;
        // One that is not right does not take the others with it.
        let one = |v| serde_json::from_value::<Online>(v).ok().filter(Online::good);
        let items: Vec<Online> = all.items.into_iter().filter_map(one).collect();
        let by_id = items.iter().enumerate().map(|(i, o)| (o.id.clone(), i)).collect();
        (!items.is_empty()).then_some(Self { items, by_id })
    }

    pub fn get(&self, id: &str) -> Option<&Online> {
        self.items.get(*self.by_id.get(id)?)
    }
}

/// Each material's id with its own file, as `bhippi_material` reads it.
pub(crate) type Recipes = Vec<(String, String)>;

fn read_recipes(text: &[u8]) -> Option<Recipes> {
    #[derive(Deserialize)]
    struct All {
        materials: Vec<serde_json::Map<String, serde_json::Value>>,
    }
    let all: All = serde_json::from_slice(text).ok()?;
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let one = |mut m: serde_json::Map<String, serde_json::Value>| {
        let id = m.remove("id")?.as_str()?.to_string();
        let fits = !id.is_empty() && id.len() <= 80 && id.chars().all(good);
        fits.then(|| (id, serde_json::Value::Object(m).to_string()))
    };
    let out: Recipes = all.materials.into_iter().filter_map(one).collect();
    (!out.is_empty()).then_some(out)
}

const SILENT: &str = "The website does not answer. Is this PC online?";

/// The website, and where what came from it is kept.
struct Site {
    /// `None`: nothing may go out.
    address: Option<String>,
    folder: PathBuf,
}

impl Site {
    fn ours() -> Option<Self> {
        if cfg!(test) {
            // The tests of other parts ask nobody.
            let name = format!("bhippi-models-{}", std::process::id());
            return Some(Self { address: None, folder: std::env::temp_dir().join(name) });
        }
        // A trial's website is on this PC.
        let own = |a: &String| {
            ["http://127.0.0.1:", "http://localhost:"].iter().any(|b| a.starts_with(b))
        };
        let trial = std::env::var("BHIPPI_PIECES_SITE").ok().filter(own);
        let address = trial.map_or(SITE.to_string(), |a| a.trim_end_matches('/').to_string());
        let folder = crate::tools::tools_dir()?.parent()?.join("models");
        Some(Self { address: (!http::offline()).then_some(address), folder })
    }

    /// Asks for a file; `head` is one more line of the question.
    fn ask(
        &self,
        path: &str,
        head: Option<(&str, String)>,
    ) -> Result<Response<ureq::Body>, String> {
        let address = self.address.as_ref().ok_or(SILENT)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(address.starts_with("https://"))
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            // A large one may take its time, but one that has gone silent is
            // given up: it goes on from there the next time.
            .timeout_recv_body(Some(Duration::from_secs(3600)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .into();
        let mut ask = agent.get(format!("{address}{path}")).header("User-Agent", "library/1");
        if let Some((name, value)) = head {
            ask = ask.header(name, value);
        }
        ask.call().map_err(|e| match e {
            ureq::Error::StatusCode(404) => "The website does not have it.".into(),
            ureq::Error::StatusCode(429 | 503) => {
                "The website is busy. Try again in a moment.".into()
            }
            ureq::Error::StatusCode(n) => format!("The website answers with error {n}."),
            _ => SILENT.into(),
        })
    }

    /// The last good list.
    fn copy(&self) -> Option<List> {
        List::read(&std::fs::read(self.folder.join(LIST)).ok()?)
    }

    /// The last good recipes of the materials.
    fn recipes(&self) -> Option<Recipes> {
        read_recipes(&std::fs::read(self.folder.join(RECIPES.1)).ok()?)
    }

    /// A picture that is here, or comes now.
    fn picture(&self, path: &str, name: &str, wait: bool) -> Option<Vec<u8>> {
        let webp = |b: &Vec<u8>| b.len() > 12 && b.starts_with(b"RIFF") && b[8..12] == *b"WEBP";
        let file = self.folder.join("pictures").join(name);
        if let Some(here) = std::fs::read(&file).ok().filter(webp) {
            return Some(here);
        }
        if !wait {
            return None;
        }
        let mut answer = self.ask(path, None).ok()?;
        let came = answer.body_mut().with_config().limit(PICTURE).read_to_vec().ok()?;
        let came = Some(came).filter(webp)?;
        if std::fs::create_dir_all(self.folder.join("pictures")).is_ok() {
            let _ = super::put(&came, &file);
        }
        Some(came)
    }

    /// Asks for the list. `None`: it is still the one that is here.
    fn refresh(&self) -> Result<Option<List>, String> {
        let wrong = "The website has no list of models yet.";
        self.newer(&format!("/{LIST}"), LIST, self.copy().is_some(), &List::read, wrong)
    }

    /// Asks for a list of the website whose last copy lies here as `name`;
    /// `good`: that copy can be read. `None`: it is still the same.
    fn newer<T>(
        &self,
        path: &str,
        name: &str,
        good: bool,
        read: &dyn Fn(&[u8]) -> Option<T>,
        wrong: &str,
    ) -> Result<Option<T>, String> {
        let file = self.folder.join(name);
        let mark = file.with_extension("etag");
        // A copy that cannot be read, after a power cut say, comes anew. The
        // mark may hold zeros then, which no question can carry.
        let known = std::fs::read_to_string(&mark).ok();
        let fits = |m: &String| !m.is_empty() && m.bytes().all(|b| (32..127).contains(&b));
        let known = known.filter(|m| good && fits(m));
        let mut answer = self.ask(path, known.map(|m| ("If-None-Match", m)))?;
        if answer.status() == 304 {
            return Ok(None);
        }
        let new = answer.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
        let text = answer.body_mut().with_config().limit(MOST[0]).read_to_vec();
        let text = text.map_err(|_| SILENT)?;
        let list = read(&text).ok_or(wrong)?;
        if std::fs::create_dir_all(&self.folder).is_ok() && super::put(&text, &file).is_ok() {
            let _ = std::fs::write(mark, new.unwrap_or_default());
        }
        Ok(Some(list))
    }

    /// Where a file of a model is kept. Another version has another name.
    fn place(&self, of: &Online, size: Size) -> PathBuf {
        let name = format!("{}-{}.glb", of.id, &of.file(size).sha256[..8]);
        self.folder.join(format!("{size:?}").to_lowercase()).join(name)
    }

    /// A model on this PC. It is fetched when it is not here; one that broke
    /// off goes on where it was. `told` hears how many bytes of how many are
    /// here.
    fn get(&self, of: &Online, size: Size, told: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
        // Who asks for the same one meanwhile gets it from the first.
        static AT_IT: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
            LazyLock::new(Default::default);
        let to = self.place(of, size);
        let turn = super::lock(&AT_IT).entry(to.clone()).or_default().clone();
        let _turn = super::lock(&turn);
        if is_whole(&to, of.file(size)) {
            return Ok(to);
        }
        let full = |e: std::io::Error| format!("It cannot be kept on this PC: {e}");
        let folder = to.parent().unwrap_or(&self.folder);
        std::fs::create_dir_all(folder).map_err(full)?;
        let (part, file) = (to.with_extension("glb.part"), of.file(size));
        for _ in 0..2 {
            self.load(file, &part, told)?;
            if verify::sha256_file(&part).map_err(full)? == file.sha256 {
                std::fs::rename(&part, &to).map_err(full)?;
                forget_older(folder, &of.id, &to);
                return Ok(to);
            }
            // What was here belonged to another version, or it was damaged.
            let _ = std::fs::remove_file(&part);
        }
        Err("What came from the website is damaged. Try again later.".into())
    }

    /// Loads what is still missing of a file.
    fn load(&self, of: &File, part: &Path, told: &dyn Fn(u64, u64)) -> Result<(), String> {
        let here = part.metadata().map_or(0, |m| m.len());
        if here >= of.bytes {
            return Ok(());
        }
        let rest = (here > 0).then(|| ("Range", format!("bytes={here}-")));
        let mut answer = self.ask(&of.path, rest)?;
        let goes_on = answer.status() == 206;
        let mut open = std::fs::OpenOptions::new();
        let open = if goes_on { open.append(true) } else { open.write(true).truncate(true) };
        let full = |e: std::io::Error| format!("It cannot be kept on this PC: {e}");
        let mut out = open.create(true).open(part).map_err(full)?;
        let mut done = if goes_on { here } else { 0 };
        told(done, of.bytes);
        let mut body = answer.body_mut().with_config().limit(of.bytes - done + 1).reader();
        let mut bytes = vec![0; 256 << 10];
        while done < of.bytes {
            bhippi_governor::breathe().map_err(|_| "Stopped. It goes on from here next time.")?;
            let n = match body.read(&mut bytes) {
                Ok(n) if n > 0 => n,
                _ => return Err("The download broke off. It goes on from here next time.".into()),
            };
            out.write_all(&bytes[..n]).map_err(full)?;
            done += n as u64;
            told(done.min(of.bytes), of.bytes);
        }
        // On the disk before it gets its name: the PC may lose its power.
        out.sync_all().map_err(full)
    }
}

/// Whether a file is on this PC in its full length.
fn is_whole(at: &Path, of: &File) -> bool {
    at.metadata().is_ok_and(|m| m.is_file() && m.len() == of.bytes)
}

/// Removes the versions of a model that are not this one.
fn forget_older(folder: &Path, id: &str, now: &Path) {
    for old in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        let name = old.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let sum =
            name.strip_prefix(id).and_then(|n| n.strip_prefix('-')).map(|n| &n[..n.len().min(8)]);
        let its = sum.is_some_and(|s| s.len() == 8 && s.chars().all(|c| c.is_ascii_hexdigit()));
        if its && old != now {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// What is known of the website.
struct Known {
    /// The copy on this PC was looked for.
    read: bool,
    list: Option<Arc<List>>,
    recipes: Option<Arc<Recipes>>,
    /// When it was asked last, and what went wrong.
    asked: Option<(Instant, Option<String>)>,
}

static KNOWN: Mutex<Known> =
    Mutex::new(Known { read: false, list: None, recipes: None, asked: None });

/// Asks for the list and keeps what came.
fn learn(site: &Site) -> Result<(), String> {
    let new = site.refresh();
    let mut known = super::lock(&KNOWN);
    known.asked = Some((Instant::now(), new.as_ref().err().cloned()));
    if let Some(list) = new? {
        known.list = Some(Arc::new(list));
    }
    drop(known);
    // Without them the program still has its own.
    let good = site.recipes().is_some();
    if let Ok(Some(new)) = site.newer(RECIPES.0, RECIPES.1, good, &read_recipes, "") {
        super::lock(&KNOWN).recipes = Some(Arc::new(new));
    }
    Ok(())
}

/// The website's models as far as they are known: the last good list, while a
/// newer one is asked for in the background. Never waits.
pub fn known() -> Option<Arc<List>> {
    let site = Site::ours()?;
    let mut known = super::lock(&KNOWN);
    if !known.read {
        known.read = true;
        known.list = site.copy().map(Arc::new);
        known.recipes = site.recipes().map(Arc::new);
    }
    let again = |(when, wrong): &(Instant, Option<String>)| {
        when.elapsed() > AGAIN[usize::from(wrong.is_some())]
    };
    if site.address.is_some() && known.asked.as_ref().is_none_or(again) {
        known.asked = Some((Instant::now(), None));
        let ask = move || learn(&site);
        let _ = std::thread::Builder::new().name("models-list".into()).spawn(ask);
    }
    known.list.clone()
}

/// The website's materials as far as they are known. Never waits.
pub(crate) fn recipes() -> Option<Arc<Recipes>> {
    known();
    super::lock(&KNOWN).recipes.clone()
}

/// Asks the website now what it has, and waits for the answer. True when
/// that is not what was known before.
pub fn newest() -> bool {
    let what = || {
        known();
        let known = super::lock(&KNOWN);
        (known.list.as_ref().map(Arc::as_ptr), known.recipes.as_ref().map(Arc::as_ptr))
    };
    let before = what();
    Site::ours().is_some_and(|site| learn(&site).is_ok() && what() != before)
}

/// The same for who has never heard from the website; else at once.
pub(crate) fn first_known() {
    let asked = |k: &Known| k.asked.as_ref().is_some_and(|a| a.1.is_some());
    if known().is_none()
        && !asked(&super::lock(&KNOWN))
        && let Some(site) = Site::ours()
    {
        let _ = learn(&site);
    }
}

/// Which picture of the website.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// Of a model, for a shelf.
    Small,
    /// Of a model, to look at it.
    Large,
    /// Of a material, on a ball.
    Material,
}

/// A picture as a webp file: from this PC, or with `wait` from the website.
pub fn picture(id: &str, of: Picture, wait: bool) -> Option<Vec<u8>> {
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if id.is_empty() || !id.chars().all(good) {
        return None;
    }
    // Another version of a model has another picture.
    let sum = || Some(known()?.get(id)?.full.sha256[..8].to_string());
    let (path, name) = match of {
        Picture::Small => (format!("/thumbs/s/{id}.webp"), format!("{id}-{}.webp", sum()?)),
        Picture::Large => (format!("/thumbs/{id}.webp"), format!("{id}-{}-large.webp", sum()?)),
        Picture::Material => (format!("/materials/{id}.webp"), format!("material-{id}.webp")),
    };
    Site::ours()?.picture(&path, &name, wait)
}

/// How large the download of a finished model is, in bytes. `None`: the
/// website has none, or it is not known yet. Never waits.
pub fn size(id: &str) -> Option<u64> {
    Some(known()?.get(id)?.full.bytes)
}

/// The same, but the very first time it waits for the website's list: on a
/// thread of its own.
pub fn size_now(id: &str) -> Option<u64> {
    if known().is_none() {
        learn(&Site::ours()?).ok()?;
    }
    size(id)
}

/// The finished model, when it is on this PC already. Never waits.
pub fn here(id: &str) -> Option<PathBuf> {
    let list = known()?;
    let of = list.get(id)?;
    Some(Site::ours()?.place(of, Size::Full)).filter(|p| is_whole(p, &of.full))
}

fn get(id: &str, size: Size, told: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    let site = Site::ours().ok_or("There is no folder to keep it in.")?;
    let list = match known() {
        Some(list) => list,
        None => {
            // A world asks for hundreds: one answer has to do for a while.
            let wrong = super::lock(&KNOWN).asked.as_ref().and_then(|a| a.1.clone());
            if let Some(wrong) = wrong.filter(|_| size == Size::Light) {
                return Err(wrong);
            }
            learn(&site)?;
            super::lock(&KNOWN).list.clone().ok_or(SILENT)?
        }
    };
    let of = list.get(id).ok_or("The website does not have this model.")?;
    site.get(of, size, told)
}

/// The finished model as a `.glb` on this PC: at once when it is here already,
/// else from the website. `told` hears how many bytes of how many are here.
/// Waits: not for the thread that draws. What it says when it fails is meant
/// for people; then the piece can still be made here.
pub fn fetch(id: &str, told: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    get(id, Size::Full, told)
}

/// The small one, to turn and look at while nobody has decided yet. Waits, a
/// second or so.
pub fn quick(id: &str) -> Result<PathBuf, String> {
    get(id, Size::Fast, &|_, _| {})
}

/// The one for a world. None, when doors and lids would not turn about their
/// hinges: a packer that puts the middle of each part in its middle loses them.
pub(super) fn light(id: &str) -> Option<PathBuf> {
    get(id, Size::Light, &|_, _| {}).ok().filter(|f| hinged(f).unwrap_or(false))
}

fn hinged(glb: &Path) -> Option<bool> {
    let bytes = std::fs::read(glb).ok()?;
    let long = u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize;
    let file: serde_json::Value = serde_json::from_slice(bytes.get(20..20 + long)?).ok()?;
    let nodes = file["nodes"].as_array()?;
    let lost = |n: &serde_json::Value| {
        n["extras"]["dynamic"].get("move").is_some()
            && n.get("mesh").is_some()
            && n.get("scale").is_some()
    };
    Some(!nodes.iter().any(lost))
}

#[cfg(test)]
mod tests {
    use super::super::lock;
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A website on this PC that knows parts and marks, and notes what it was
    /// asked.
    struct Web {
        address: String,
        asked: Arc<Mutex<Vec<String>>>,
        gone: Arc<AtomicBool>,
    }

    fn serve(folder: &Path) -> Web {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (asked, gone) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (folder, notes, left) = (folder.to_path_buf(), asked.clone(), gone.clone());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                if left.load(Ordering::Relaxed) {
                    continue;
                }
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let head: Vec<String> =
                    lines.map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
                let name = head[0].split(' ').nth(1).unwrap().to_string();
                let line = |of: &str| {
                    let mut all = head.iter().filter_map(|l| l.split_once(": "));
                    all.find(|(k, _)| k.eq_ignore_ascii_case(of)).map(|(_, v)| v.to_string())
                };
                let from = line("range").map(|r| r["bytes=".len()..r.len() - 1].to_string());
                lock(&notes).push(format!("{name}{}", from.as_deref().unwrap_or("")));
                let body = std::fs::read(folder.join(name.trim_start_matches('/')));
                let (status, body) = match (body, from) {
                    (Ok(_), _) if line("if-none-match").is_some() => ("304 Not Modified", vec![]),
                    (Ok(b), Some(from)) => {
                        ("206 Partial Content", b[from.parse().unwrap()..].to_vec())
                    }
                    (Ok(body), None) => ("200 OK", body),
                    (Err(_), _) => ("404 Not Found", vec![]),
                };
                let long = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nETag: \"one\"\r\nContent-Length: {long}\r\n\
                     Connection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
            }
        });
        Web { address, asked, gone }
    }

    #[test]
    fn a_finished_piece_comes_from_the_website_and_only_a_right_one() {
        let dir = std::env::temp_dir().join(format!("bhippi-online-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let web = dir.join("web");
        std::fs::create_dir_all(web.join("models/full")).unwrap();
        let model: Vec<u8> = (0..300_000u32).map(|i| (i.wrapping_mul(i) / 7) as u8).collect();
        let file = web.join("models/full/oak.glb");
        std::fs::write(&file, &model).unwrap();
        let of = |path: &str| json!({ "path": path, "bytes": model.len(), "sha256": verify::sha256_bytes(&model) });
        let item = |id: &str, path: &str| {
            json!({ "id": id, "name": "Oak", "size_m": [1, 2, 3], "full": of(path),
                    "light": of("/models/light/oak.glb"), "fast": of("/models/fast/oak.glb") })
        };
        // Names that would lead out of a folder or to somebody else, and half an item.
        let items = [
            item("oak", "/models/full/oak.glb"),
            item("../oak", "/models/full/oak.glb"),
            item("ash", "/models/../../secret"),
            item("elm", "//other.example/elm.glb"),
            json!({ "id": "birch" }),
        ];
        let text = json!({ "version": 1, "items": items }).to_string();
        std::fs::write(web.join(LIST), text).unwrap();
        let on = serve(&web);
        let site = Site { address: Some(on.address.clone()), folder: dir.join("here") };
        let asked = || std::mem::take(&mut *lock(&on.asked));

        let list = site.refresh().unwrap().expect("a list");
        assert_eq!(list.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["oak"]);
        assert!(site.refresh().unwrap().is_none(), "it is still the same");
        std::fs::write(site.folder.join(LIST), [0; 900]).unwrap();
        assert!(site.refresh().unwrap().is_some(), "a damaged copy comes anew");
        let oak = list.get("oak").unwrap();
        asked();

        // Half of it is here from a download that broke off.
        let to = site.place(oak, Size::Full);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to.with_extension("glb.part"), &model[..100_000]).unwrap();
        let seen = Mutex::new(Vec::new());
        let got = site.get(oak, Size::Full, &|n, all| lock(&seen).push((n, all))).unwrap();
        assert_eq!((got, std::fs::read(&to).unwrap() == model), (to.clone(), true));
        assert_eq!(asked(), ["/models/full/oak.glb100000"]);
        let seen = std::mem::take(&mut *lock(&seen));
        let (first, last) = (seen[0], *seen.last().unwrap());
        assert_eq!((first, last), ((100_000, 300_000), (300_000, 300_000)));
        // Now it is here: nobody is asked.
        site.get(oak, Size::Full, &|_, _| {}).unwrap();
        assert!(asked().is_empty());

        // Half of another one: it is noticed, and all of it comes.
        std::fs::remove_file(&to).unwrap();
        std::fs::write(to.with_extension("glb.part"), vec![7; 100_000]).unwrap();
        site.get(oak, Size::Full, &|_, _| {}).unwrap();
        assert!(std::fs::read(&to).unwrap() == model && asked().len() == 2);
        // One byte is another: nothing of it stays.
        std::fs::remove_file(&to).unwrap();
        let mut other = model.clone();
        other[150_000] ^= 1;
        std::fs::write(&file, other).unwrap();
        assert!(site.get(oak, Size::Full, &|_, _| {}).unwrap_err().contains("damaged"));
        assert_eq!(std::fs::read_dir(to.parent().unwrap()).unwrap().count(), 0);

        let wrong = site.get(oak, Size::Fast, &|_, _| {}).unwrap_err();
        assert_eq!(wrong, "The website does not have it.");
        on.gone.store(true, Ordering::Relaxed);
        assert_eq!(site.get(oak, Size::Full, &|_, _| {}).unwrap_err(), SILENT);
        assert!(site.refresh().is_err());
        assert!(site.copy().unwrap().get("oak").is_some(), "the last good list stays");
        on.gone.store(false, Ordering::Relaxed);

        // Materials, and pictures that are asked for once.
        std::fs::create_dir_all(web.join("materials")).unwrap();
        let all = json!({ "materials": [{ "id": "new-gold", "name": "Gold" }, { "id": "../x" }] });
        std::fs::write(web.join("materials/recipes.json"), all.to_string()).unwrap();
        let ask = |good| site.newer(RECIPES.0, RECIPES.1, good, &read_recipes, "");
        let came = ask(false).unwrap().unwrap();
        assert_eq!(came, [("new-gold".to_string(), r#"{"name":"Gold"}"#.to_string())]);
        assert_eq!(site.recipes().unwrap(), came);
        assert!(ask(true).unwrap().is_none(), "it is still the same");
        std::fs::write(web.join("materials/a.webp"), b"RIFF0000WEBPxxxx").unwrap();
        std::fs::write(web.join("materials/b.webp"), b"<html>no picture</html>").unwrap();
        asked();
        assert!(site.picture("/materials/a.webp", "a.webp", false).is_none());
        assert!(site.picture("/materials/a.webp", "a.webp", true).is_some());
        assert!(site.picture("/materials/a.webp", "a.webp", false).is_some());
        assert!(site.picture("/materials/b.webp", "b.webp", true).is_none());
        assert_eq!(asked(), ["/materials/a.webp", "/materials/b.webp"]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
