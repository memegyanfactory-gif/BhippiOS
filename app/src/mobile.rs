//! The one phone the Mobile pane shows and agents use (docs/mobile-dev-plan.md).
//!
//! The pane and the agents' `mobile_*` tools are two callers of the same
//! [`Mobile`]: what the user sees is what an agent acts on, and the other
//! way round. Nothing slow is done while the device is locked, because the
//! pane takes the same lock thirty times a second to draw.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_mcp::mobile::{MobileOps, MobileShot, Target};
use std::path::{Path, PathBuf};

use bhippi_mobile::{
    Adb, DeviceSpec, DeviceState, EmulatorDevice, Input, Key, MobileHost, Run, RunEnv, RunState,
    Sdk, UiNode, catalog, find, project_in, render_ui,
};

use bhippi_mobile::toolchain::{self, Item, Offer, Phase, Setup};

use crate::prefs;

/// The model shown until the user picks one.
pub const DEFAULT_DEVICE: &str = "pixel-8";
/// The long side of what agents see, in pixels: enough to read a phone
/// screen, a quarter of the data of a full-size one.
const AGENT_SIDE: u32 = 1200;
/// How long quitting waits for a running Android device to save its state.
const QUIT_WAIT: Duration = Duration::from_secs(15);
/// How long `mobile_device start` waits for Android before answering.
const START_WAIT: Duration = Duration::from_secs(100);
/// How long the pane says an agent is using the phone after its last action.
pub const AGENT_SHOWN: Duration = Duration::from_secs(4);
/// The name the pane acts under (its Run button), which no rule holds back.
pub const USER: &str = "You";
/// How long after one chat's action another chat is told to wait.
const OTHER_CHAT: Duration = Duration::from_secs(8);
/// How long `mobile_run start` waits for the app to come up before
/// answering with where it has got to.
const RUN_WAIT: Duration = Duration::from_secs(240);

/// How long `mobile_setup install` waits before answering with progress.
const SETUP_WAIT: Duration = Duration::from_secs(240);

/// One line of the setup checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupRow {
    pub item: Item,
    pub installed: bool,
    /// The release on offer and its download size, once the vendors answered.
    pub offered: Option<(String, u64)>,
    /// Where its install has got to, while it is being installed.
    pub phase: Option<Phase>,
}

/// Setup as the pane, Settings and the tools show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupView {
    /// The folder Android is, or will be, kept in.
    pub home: PathBuf,
    pub rows: Vec<SetupRow>,
    /// The download size of what is missing, once known.
    pub download: Option<u64>,
    /// Google's licence text, once the vendors answered.
    pub license: Option<String>,
    pub license_accepted: bool,
    /// Asking the vendors what is on offer.
    pub asking: bool,
    /// An install is going.
    pub installing: bool,
    /// Why asking or installing stopped.
    pub problem: Option<String>,
    /// Whether the emulator can run fast here, in its own words.
    pub fast: Option<Result<String, String>>,
}

impl SetupView {
    pub fn missing(&self) -> Vec<Item> {
        self.rows.iter().filter(|row| !row.installed).map(|row| row.item).collect()
    }

    /// The phone can run (Java aside, which only building needs).
    #[cfg(test)]
    pub fn can_run(&self) -> bool {
        self.rows.iter().all(|row| row.installed || !row.item.needed_to_run())
    }
}

/// The text a user gives a chat (or any AI tool) to finish setup: written
/// from what is really missing, so it never asks for what is there.
pub fn setup_prompt(view: &SetupView) -> String {
    let missing = view.missing();
    let mut said = format!(
        "Set up Android development for Bhippi's Mobile pane on this PC.\n\nEverything lives in \
         one folder: {}. Do not install anything system-wide and do not change the PATH.\n",
        view.home.display()
    );
    if missing.is_empty() {
        said.push_str(
            "\nEverything Bhippi needs is already installed. Check it with the \
                       mobile_setup tool (action: status) and tell me if anything is wrong.\n",
        );
    } else {
        said.push_str("\nMissing:\n");
        for item in &missing {
            said.push_str(&format!("- {} ({}): {}\n", item.label(), item.key(), item.why()));
        }
        said.push_str(
            "\nUse the mobile_setup tool: action \"status\" to see the state, then action \
             \"install\" with each missing item's key. It downloads from the vendor's own server \
             (Google, Adoptium), checks the published checksum and unpacks into the folder. Do \
             not download these by hand from anywhere else.\n",
        );
        if missing.iter().any(|item| item.android()) && !view.license_accepted {
            said.push_str(
                "\nThe Android packages come under Google's Android SDK licence. Only I can \
                 accept it: ask me to open the Mobile pane's setup and press Accept, then carry \
                 on. Do not accept it for me.\n",
            );
        }
    }
    if let Some(Err(why)) = &view.fast {
        said.push_str(&format!(
            "\nThe emulator cannot run fast yet: {why} Turning on the Windows Hypervisor Platform \
             feature needs an administrator and a restart, which only I can approve: tell me \
             the exact steps.\n"
        ));
    }
    said.push_str(
        "\nWhen done, run mobile_setup status again and report what is installed, then start \
         the phone with mobile_device start.",
    );
    said
}

/// A run as the pane and the tools show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunView {
    /// "Expo", "Web app".
    pub kind: &'static str,
    pub state: RunState,
    /// What a finished run is called: "running", "built", "created".
    pub done: &'static str,
    /// The newest lines of output.
    pub tail: Vec<String>,
}

/// A kind of mobile app New Project can start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Starter {
    /// An Expo app (React Native), from Expo's own generator.
    Expo,
    /// A small web app with a dev server and nothing to install.
    Web,
}

const STARTER_INDEX: &str = "<!doctype html>
<html lang=\"en\">
  <head>
    <meta charset=\"utf-8\" />
    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\" />
    <title>My app</title>
    <link rel=\"stylesheet\" href=\"style.css\" />
  </head>
  <body>
    <header>My app</header>
    <main>
      <p>Edit <code>index.html</code>, save, and reload the phone.</p>
      <button id=\"count\">Tapped 0 times</button>
    </main>
    <script src=\"app.js\"></script>
  </body>
</html>
";

const STARTER_STYLE: &str = "body {
  margin: 0;
  font: 17px/1.5 system-ui, sans-serif;
  background: #f6f6f4;
  color: #1b1b1f;
}
header {
  padding: calc(14px + env(safe-area-inset-top, 0px)) 20px 14px;
  background: #1b1b1f;
  color: #fff;
  font-weight: 600;
}
main {
  padding: 20px;
}
button {
  font: inherit;
  padding: 12px 18px;
  border: 0;
  border-radius: 12px;
  background: #2f6df6;
  color: #fff;
}
";

const STARTER_APP: &str = "let taps = 0;
const button = document.getElementById('count');
button.addEventListener('click', () => {
  taps += 1;
  button.textContent = `Tapped ${taps} time${taps === 1 ? '' : 's'}`;
});
";

/// A dev server in one file: serves the folder, nothing to install.
const STARTER_SERVER: &str = "const http = require('http');
const fs = require('fs');
const path = require('path');

const port = Number(process.env.PORT) || 5173;
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg' };

http.createServer((request, response) => {
  const name = decodeURIComponent(request.url.split('?')[0]);
  const file = path.join(__dirname, path.normalize(name === '/' ? '/index.html' : name));
  if (!file.startsWith(__dirname)) { response.writeHead(403); return response.end(); }
  fs.readFile(file, (error, data) => {
    if (error) { response.writeHead(404); return response.end('Not found'); }
    response.writeHead(200, { 'content-type': types[path.extname(file)] || 'application/octet-stream',
      'cache-control': 'no-store' });
    response.end(data);
  });
}).listen(port, () => console.log(`Local: http://localhost:${port}/`));
";

/// Whether a program can be started by name, the way a terminal finds it.
fn on_path(name: &str) -> bool {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|dir| endings.iter().any(|end| dir.join(format!("{name}{end}")).is_file()))
}

/// The folder a chat works in (its worktree, or the project's folder).
pub(crate) fn chat_dir(store: &SharedStore, chat_id: &str) -> Option<PathBuf> {
    let project = {
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let chat = store.chat(chat_id).ok()??;
        store.project(&chat.project_id).ok()??
    };
    bhippi_core::chat_cwd(store, chat_id, &project).ok()
}

/// A typed size as saved: `800x1280@2`.
pub fn custom_setting(spec: &DeviceSpec) -> String {
    format!("{}x{}@{}", spec.width, spec.height, spec.pixel_ratio)
}

pub fn parse_custom(text: &str) -> Option<DeviceSpec> {
    let (size, ratio) = text.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    custom_from(w, h, ratio)
}

/// The size typed into the three boxes, when every number is in range.
pub fn custom_from(width: &str, height: &str, ratio: &str) -> Option<DeviceSpec> {
    DeviceSpec::custom(
        width.trim().parse().ok()?,
        height.trim().parse().ok()?,
        ratio.trim().parse().ok()?,
    )
}

/// The model to show for the saved choice (an unknown id falls back to the
/// default, so a model dropped from a later catalogue cannot break the pane).
pub fn saved_device(id: Option<&str>, custom: Option<&str>) -> DeviceSpec {
    let default = || find(DEFAULT_DEVICE).unwrap_or(&catalog()[0]).clone();
    match id {
        Some("custom") => custom.and_then(parse_custom).unwrap_or_else(default),
        Some(id) => find(id).cloned().unwrap_or_else(default),
        None => default(),
    }
}

/// Whether `spec` runs as real Android here: the user wants it, Android is
/// set up, and the model is an Android one.
fn runs_android(sdk: Option<&Sdk>, real: bool, spec: &DeviceSpec) -> bool {
    real && sdk.is_some() && !spec.preview_only()
}

/// The built-in browser, for the layout preview. Set once at start-up,
/// before the phone is first asked for; absent when the browser could not
/// start on this PC.
static BROWSER: OnceLock<bhippi_browser::BrowserHost> = OnceLock::new();

pub fn set_browser(host: bhippi_browser::BrowserHost) {
    let _ = BROWSER.set(host);
}

/// Which engine shows a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Real Android in the emulator.
    Android,
    /// The user's own Android phone, connected and mirrored.
    Usb,
    /// A web page at the model's size, in the built-in browser.
    Preview,
    /// The drawn test screen (screenshots, tests, and PCs where the
    /// built-in browser cannot start).
    Test,
}

/// The engine for `spec`: real Android when the user wants it, it is set
/// up and the model is an Android one; otherwise the layout preview.
fn engine_for(sdk: Option<&Sdk>, real: bool, test: bool, spec: &DeviceSpec) -> Engine {
    if test {
        Engine::Test
    } else if runs_android(sdk, real, spec) {
        Engine::Android
    } else if BROWSER.get().is_some() {
        Engine::Preview
    } else {
        Engine::Test
    }
}

/// The device for `spec`. The emulator is off until Start; the others
/// cost little and are on at once.
fn host_for(
    sdk: Option<&Sdk>,
    real: bool,
    test: bool,
    spec: DeviceSpec,
    preview_url: Option<String>,
) -> MobileHost {
    let mut host = match (engine_for(sdk, real, test, &spec), sdk, BROWSER.get()) {
        (Engine::Android, Some(sdk), _) => {
            return MobileHost::with_device(Box::new(EmulatorDevice::new(sdk.clone(), spec)));
        }
        (Engine::Preview, _, Some(browser)) => {
            let home = preview_url.unwrap_or_else(crate::mobile_preview::welcome_page);
            MobileHost::with_device(Box::new(crate::mobile_preview::PreviewDevice::new(
                browser.clone(),
                spec,
                home,
            )))
        }
        _ => MobileHost::fake(spec),
    };
    host.start();
    host
}

pub struct Inner {
    store: SharedStore,
    pub host: MobileHost,
    /// Where Android is installed, if it is.
    sdk: Option<Sdk>,
    /// The user wants real Android where it can run (not the preview).
    real: bool,
    /// The drawn test screen is forced (screenshots and tests).
    test: bool,
    /// Counts up each time the device is replaced, so the pane knows to
    /// forget the old one's picture.
    pub generation: u64,
    /// The last `mobile_ui` answer, for taps by ref.
    last_ui: Vec<UiNode>,
    /// The chat that last acted on the device, and when.
    agent: Option<(String, Instant)>,
    /// The user took the phone from a chat and has not handed it back.
    taken: bool,
    /// Where a chat last touched the screen (device pixels), and when.
    touch: Option<((i32, i32), Instant)>,
    /// The screen recording being made, if one is.
    recording: Option<bhippi_mobile::Recording>,
    /// The project being run on the device, if one is.
    run: Option<Run>,
    /// The folder Android is, or will be, kept in.
    home: PathBuf,
    /// What the vendors offer, once asked; `Err` says why asking failed.
    offer: Option<Result<Offer, String>>,
    asking: bool,
    setup: Option<Setup>,
    /// How the last setup ended, when it did not finish.
    setup_problem: Option<String>,
    fast: Option<Result<String, String>>,
}

impl Inner {
    pub fn engine(&self) -> Engine {
        if self.host.spec().id == "usb" {
            return Engine::Usb;
        }
        engine_for(self.sdk.as_ref(), self.real, self.test, self.host.spec())
    }

    /// A real Android system: the emulator, or the user's own phone.
    pub fn emulating(&self) -> bool {
        matches!(self.engine(), Engine::Android | Engine::Usb)
    }

    /// The user's own phone, which holds their real accounts and data.
    pub fn real_phone(&self) -> bool {
        self.engine() == Engine::Usb
    }

    /// Where `adb` is, when Android is set up.
    pub fn adb_exe(&self) -> Option<PathBuf> {
        self.sdk.as_ref().map(Sdk::adb_exe)
    }

    /// A web page at the model's size.
    pub fn previewing(&self) -> bool {
        self.engine() == Engine::Preview
    }

    /// The address the preview starts on: the one it last showed.
    fn preview_url(&self) -> Option<String> {
        prefs::get(&self.store, prefs::MOBILE_PREVIEW_URL_KEY).filter(|url| !url.is_empty())
    }

    /// Shows the drawn test screen whatever is set up (screenshots, tests).
    pub fn set_test(&mut self, test: bool) {
        if self.test != test {
            self.test = test;
            self.replace(self.host.spec().clone());
        }
    }

    /// Shows a web address in the preview, and remembers it.
    pub fn open_url(&mut self, link: &str) -> Result<String, String> {
        let said = self.host.open(link)?;
        let _ = prefs::set(&self.store, prefs::MOBILE_PREVIEW_URL_KEY, link.trim());
        Ok(said)
    }

    /// Real Android can be chosen for the model shown.
    pub fn can_emulate(&self) -> bool {
        self.sdk.is_some() && !self.host.spec().preview_only()
    }

    pub fn real(&self) -> bool {
        self.real
    }

    /// The chat using the phone right now, if one acted a moment ago.
    pub fn agent(&self) -> Option<&str> {
        self.agent
            .as_ref()
            .filter(|(who, at)| who != USER && at.elapsed() < AGENT_SHOWN)
            .map(|(who, _)| who.as_str())
    }

    fn replace(&mut self, spec: DeviceSpec) {
        // A running Android device shuts down by itself when replaced.
        self.host = host_for(self.sdk.as_ref(), self.real, self.test, spec, self.preview_url());
        self.generation += 1;
        self.last_ui.clear();
        // The run and the recording were of the old device.
        self.run = None;
        self.recording = None;
    }

    /// Shows `spec`; `save` remembers it for next time.
    pub fn select(&mut self, spec: DeviceSpec, save: bool) {
        if save {
            let _ = prefs::set(&self.store, prefs::MOBILE_DEVICE_KEY, spec.id);
            if spec.id == "custom" {
                let _ = prefs::set(&self.store, prefs::MOBILE_CUSTOM_KEY, &custom_setting(&spec));
            }
        }
        self.replace(spec);
    }

    /// Switches between real Android and the test screen.
    pub fn set_real(&mut self, real: bool, save: bool) {
        if save {
            let value = if real { "android" } else { "test" };
            let _ = prefs::set(&self.store, prefs::MOBILE_ENGINE_KEY, value);
        }
        if self.real != real {
            self.real = real;
            self.replace(self.host.spec().clone());
        }
    }

    /// Stops a running Android device and waits a while for it to save.
    /// For when the app quits.
    pub fn shut_down(&mut self) {
        let busy = matches!(self.host.state(), DeviceState::Starting | DeviceState::Running);
        if self.emulating() && busy {
            // Dropping the device asks it to shut down.
            self.host = MobileHost::fake(self.host.spec().clone());
            self.generation += 1;
            bhippi_mobile::emulator::wait_for_exit(QUIT_WAIT);
        }
    }

    /// Agent pixels per device pixel.
    fn agent_scale(&self) -> f32 {
        let screen = self.host.screen();
        (AGENT_SIDE as f32 / screen.width.max(screen.height) as f32).min(1.)
    }

    /// `adb` aimed at the running Android device.
    fn adb(&self) -> Result<Adb, String> {
        let not_android = || {
            if self.emulating() {
                "The phone is not running. Start it with mobile_device.".to_string()
            } else {
                "This needs real Android. The Mobile pane is showing a layout preview (a web \
                 page at the model's size), not a phone."
                    .to_string()
            }
        };
        let sdk = self.sdk.as_ref().ok_or_else(not_android)?;
        let serial = self.host.serial().ok_or_else(not_android)?;
        Ok(Adb { exe: sdk.adb_exe(), serial })
    }

    /// Lets `who` (a chat) act on the phone, or says why not: the user
    /// took over, or another chat is in the middle of using it. The user
    /// ("You") is never refused.
    pub fn claim(&mut self, who: &str) -> Result<(), String> {
        if who != USER {
            if self.taken {
                return Err("The user took over the phone. Do not retry: wait until they hand it back, or ask them in your reply."
                    .into());
            }
            if let Some((other, at)) = &self.agent
                && other != who
                && other != USER
                && at.elapsed() < OTHER_CHAT
            {
                return Err(format!("{other} is using the phone right now. Try again shortly."));
            }
        }
        self.agent = Some((who.to_string(), Instant::now()));
        Ok(())
    }

    /// The user touched the phone, or pressed Stop on the pill: any chat
    /// that was using it is stopped until the user hands it back.
    pub fn take_over(&mut self) {
        if self.agent().is_some() {
            self.taken = true;
            self.agent = None;
        }
    }

    /// Where a chat touched the screen a moment ago, in device pixels.
    pub fn agent_touch(&self) -> Option<(i32, i32)> {
        self.touch.filter(|(_, at)| at.elapsed() < Duration::from_millis(700)).map(|(at, _)| at)
    }

    /// The smoke run: `who` is shown using the phone, a finger mid-screen.
    pub fn demo_agent(&mut self, who: &str) {
        let later = Instant::now() + Duration::from_secs(3600);
        let screen = self.host.screen();
        self.agent = Some((who.to_string(), later));
        self.touch = Some(((screen.width as i32 / 2, screen.height as i32 * 2 / 5), later));
    }

    /// Whether the user took the phone from a chat and has not given it back.
    pub fn taken(&self) -> bool {
        self.taken
    }

    pub fn hand_back(&mut self) {
        self.taken = false;
    }

    fn act(&mut self, who: &str, input: Input) {
        self.agent = Some((who.to_string(), Instant::now()));
        // Where a chat's finger is, for the pane to show.
        if let Input::Down { x, y } | Input::Move { x, y } | Input::Up { x, y } = input {
            self.touch = Some(((x, y), Instant::now()));
        }
        self.host.input(input);
    }
}

/// The shared phone. Cheap to clone.
#[derive(Clone)]
pub struct Mobile(Arc<Mutex<Inner>>);

/// The app's phone, made from the saved choices the first time it is asked
/// for (by the pane, or by an agent's tool).
pub fn shared(store: &SharedStore) -> Mobile {
    static SHARED: OnceLock<Mobile> = OnceLock::new();
    SHARED.get_or_init(|| Mobile::new(store.clone())).clone()
}

impl Mobile {
    fn new(store: SharedStore) -> Self {
        let spec = saved_device(
            prefs::get(&store, prefs::MOBILE_DEVICE_KEY).as_deref(),
            prefs::get(&store, prefs::MOBILE_CUSTOM_KEY).as_deref(),
        );
        let chosen = prefs::get(&store, prefs::MOBILE_HOME_KEY).filter(|h| !h.trim().is_empty());
        let sdk = Sdk::discover(chosen.as_deref());
        // Where Android is; else where the user said; else the roomiest drive.
        let home = sdk
            .as_ref()
            .map(|sdk| sdk.home().to_path_buf())
            .or_else(|| chosen.map(PathBuf::from))
            .unwrap_or_else(toolchain::default_home);
        let real = prefs::get(&store, prefs::MOBILE_ENGINE_KEY).as_deref() != Some("test");
        let preview_url =
            prefs::get(&store, prefs::MOBILE_PREVIEW_URL_KEY).filter(|url| !url.is_empty());
        let host = host_for(sdk.as_ref(), real, false, spec, preview_url);
        Self(Arc::new(Mutex::new(Inner {
            store,
            host,
            sdk,
            real,
            test: false,
            generation: 0,
            last_ui: Vec::new(),
            agent: None,
            taken: false,
            touch: None,
            recording: None,
            run: None,
            home,
            offer: None,
            asking: false,
            setup: None,
            setup_problem: None,
            fast: None,
        })))
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Setup as it stands. Also notices an install that just finished:
    /// Android found for the first time switches the pane to it.
    pub fn setup_view(&self) -> SetupView {
        let mut inner = self.lock();
        let state = inner.setup.as_ref().map(Setup::state);
        if let Some(state) = state.as_ref().filter(|state| state.finished) {
            inner.setup = None;
            inner.setup_problem = state.failed.clone().filter(|why| why != "Cancelled.");
            // The offer listed what was missing then; ask again next time.
            inner.offer = None;
            inner.fast = None;
            if inner.sdk.is_none()
                && let Some(sdk) = Sdk::at(inner.home.clone())
            {
                inner.sdk = Some(sdk);
                let spec = inner.host.spec().clone();
                inner.replace(spec);
            }
        }
        let current = state.as_ref().filter(|s| !s.finished).and_then(|s| s.current.clone());
        let offer = inner.offer.as_ref().and_then(|offer| offer.as_ref().ok());
        let rows: Vec<SetupRow> = Item::ALL
            .into_iter()
            .map(|item| SetupRow {
                item,
                installed: item.installed(&inner.home),
                offered: offer
                    .and_then(|offer| offer.package(item))
                    .map(|package| (package.version.clone(), package.size)),
                phase: current
                    .as_ref()
                    .filter(|(at, _)| *at == item)
                    .map(|(_, phase)| phase.clone()),
            })
            .collect();
        // What Install would fetch: everything missing but the optional items.
        let missing: Vec<Item> =
            rows.iter().filter(|r| !r.installed && !r.item.optional()).map(|r| r.item).collect();
        let accepted = prefs::get(&inner.store, prefs::MOBILE_LICENSE_KEY).as_deref()
            == Some(toolchain::ANDROID_LICENSE);
        SetupView {
            home: inner.home.clone(),
            download: offer.map(|offer| offer.size_of(&missing)),
            license: offer.map(|offer| offer.license.clone()).filter(|text| !text.is_empty()),
            license_accepted: accepted,
            asking: inner.asking,
            installing: inner.setup.is_some(),
            problem: inner
                .setup_problem
                .clone()
                .or_else(|| inner.offer.as_ref().and_then(|offer| offer.clone().err())),
            fast: inner.fast.clone(),
            rows,
        }
    }

    /// The smoke run: setup as on a PC with nothing installed (an empty
    /// folder of its own; nothing is downloaded into it).
    pub fn demo_nothing_installed(&self) {
        let mut inner = self.lock();
        inner.home = std::env::temp_dir().join("bhippi-smoke-no-android");
        inner.sdk = None;
        inner.offer = None;
        let spec = inner.host.spec().clone();
        inner.replace(spec);
    }

    /// Asks the vendors, on a thread, what the missing items would be,
    /// and whether the emulator can run fast. Does nothing while an answer
    /// is on its way or already here.
    pub fn setup_ask(&self) {
        let (home, missing) = {
            let mut inner = self.lock();
            if inner.asking || inner.offer.as_ref().is_some_and(Result::is_ok) {
                return;
            }
            inner.asking = true;
            (inner.home.clone(), toolchain::missing(&inner.home))
        };
        let this = self.clone();
        let spawned =
            std::thread::Builder::new().name("bhippi-mobile-offer".into()).spawn(move || {
                let fast = toolchain::acceleration(&home);
                let offer = if missing.is_empty() {
                    Ok(Offer { packages: Vec::new(), license: String::new() })
                } else {
                    toolchain::fetch_offer(&missing)
                };
                let mut inner = this.lock();
                inner.asking = false;
                inner.offer = Some(offer);
                inner.fast = fast;
            });
        if spawned.is_err() {
            self.lock().asking = false;
        }
    }

    /// The user pressed Accept on Google's licence text.
    pub fn accept_license(&self) {
        let store = self.lock().store.clone();
        let _ = prefs::set(&store, prefs::MOBILE_LICENSE_KEY, toolchain::ANDROID_LICENSE);
        // Android's own build tools look for the acceptance in the SDK's
        // `licenses` folder before fetching a version a project asks for.
        let inner = self.lock();
        if let Some(Ok(offer)) = &inner.offer {
            let _ = toolchain::record_license(&inner.home, &offer.license);
        }
    }

    /// Starts installing `items` (those of them that are missing and on
    /// offer). Android packages need the licence accepted first.
    pub fn setup_start(&self, items: &[Item]) -> Result<(), String> {
        let view = self.setup_view();
        let wanted: Vec<Item> =
            view.missing().into_iter().filter(|item| items.contains(item)).collect();
        if wanted.is_empty() {
            return Err("That is already installed.".into());
        }
        if wanted.iter().any(|item| item.android()) && !view.license_accepted {
            return Err("The user has to accept Google's Android licence first: it is shown in \
                        the Mobile pane's setup, and only the user can press Accept."
                .into());
        }
        let mut inner = self.lock();
        if inner.setup.is_some() {
            return Err("Setup is already installing something.".into());
        }
        let offer = match &inner.offer {
            Some(Ok(offer)) => offer.clone(),
            Some(Err(why)) => return Err(why.clone()),
            None => return Err("Still asking what is on offer. Try again in a moment.".into()),
        };
        let packages: Vec<_> =
            wanted.iter().filter_map(|item| offer.package(*item).cloned()).collect();
        if packages.len() != wanted.len() {
            return Err("The vendors' lists do not have everything that is missing.".into());
        }
        // A wipe-and-replace while the phone runs from these files would fail.
        if wanted.iter().any(|item| item.android()) {
            inner.host.stop();
        }
        inner.setup_problem = None;
        inner.setup = Some(Setup::start(inner.home.clone(), packages));
        Ok(())
    }

    pub fn setup_cancel(&self) {
        if let Some(setup) = &self.lock().setup {
            setup.cancel();
        }
    }

    /// Setup in words, for an agent.
    fn setup_report(&self) -> String {
        let view = self.setup_view();
        let mut lines = vec![format!("Android folder: {}", view.home.display())];
        for row in &view.rows {
            let state = match (&row.phase, row.installed, &row.offered) {
                (Some(Phase::Downloading { done, total }), ..) => {
                    format!("downloading, {}%", done * 100 / (*total).max(1))
                }
                (Some(Phase::Checking), ..) => "checking the download".into(),
                (Some(Phase::Unpacking), ..) => "unpacking".into(),
                (None, true, _) => "installed".into(),
                (None, false, Some((version, size))) => {
                    format!("missing ({version}, {})", toolchain::size_text(*size))
                }
                (None, false, None) => "missing".into(),
            };
            lines.push(format!("- {} ({}): {state}", row.item.label(), row.item.key()));
        }
        match &view.fast {
            Some(Ok(said)) => lines.push(format!("Fast emulation: yes. {said}")),
            Some(Err(why)) => lines.push(format!("Fast emulation: NO. {why}")),
            None => {}
        }
        if view.missing().iter().any(|item| item.android()) {
            lines.push(if view.license_accepted {
                "Google's Android licence: accepted by the user.".into()
            } else {
                "Google's Android licence: not accepted yet. Only the user can accept it, in \
                 the Mobile pane's setup."
                    .into()
            });
        }
        if let Some(why) = &view.problem {
            lines.push(format!("Last problem: {why}"));
        }
        lines.join("\n")
    }

    /// Shows the user's own connected phone in the pane. Asking the phone
    /// about its screen takes a moment, so call this off the UI thread.
    pub fn select_phone(&self, phone: &bhippi_mobile::Phone) -> Result<(), String> {
        if !phone.allowed {
            return Err("The phone has not allowed this PC yet. Unlock it and answer \"Allow USB debugging\" on its screen."
                .into());
        }
        let exe = self.lock().adb_exe().ok_or("Android is not set up on this PC yet.")?;
        let adb = Adb { exe, serial: phone.serial.clone() };
        let device = bhippi_mobile::UsbDevice::connect(adb, &phone.model)?;
        let mut inner = self.lock();
        let mut host = MobileHost::with_device(Box::new(device));
        host.start();
        inner.host = host;
        inner.generation += 1;
        inner.last_ui.clear();
        inner.run = None;
        inner.recording = None;
        Ok(())
    }

    /// Builds and runs the project in `dir` on the phone, replacing any
    /// run already going. Returns at once with what kind of project it is;
    /// [`Mobile::run_view`] says how it is getting on.
    pub fn run_begin(&self, who: &str, dir: &Path) -> Result<&'static str, String> {
        let project = project_in(dir).ok_or(
            "This folder is not a mobile project Bhippi can run: it looks for Expo, React \
             Native, Flutter, Capacitor, an Android Gradle project, or a web app with a dev \
             script.",
        )?;
        let kind = project.kind;
        let mut inner = self.lock();
        let env = if inner.previewing() {
            // The preview is a web page: it can show a web app, not an
            // Android one.
            if kind != bhippi_mobile::ProjectKind::Web {
                return Err(format!(
                    "The Mobile pane is showing a layout preview, which runs web apps only. To run this {} project, pick an Android model and switch the pane to Android.",
                    kind.label()
                ));
            }
            let this = self.clone();
            RunEnv {
                sdk_root: inner.sdk.as_ref().map(Sdk::sdk_root),
                adb: None,
                java_home: None,
                tools: Vec::new(),
                show: Some(Arc::new(move |url: &str| this.lock().open_url(url).map(|_| ()))),
                fetch: None,
            }
        } else {
            let adb = inner.adb()?;
            let sdk = inner.sdk.clone().ok_or("Android is not set up on this PC.")?;
            let java_home = sdk.java_home();
            if kind.needs_flutter() && sdk.flutter_bin().is_none() && !on_path("flutter") {
                return Err("Flutter projects need Flutter, which is not installed yet: install it in the Mobile pane's setup (mobile_setup install flutter)."
                    .into());
            }
            if kind.needs_java() && java_home.is_none() && !on_path("java") {
                return Err(format!(
                    "{} projects are built with Java 17, which is not installed on this PC yet.",
                    kind.label()
                ));
            }
            RunEnv {
                sdk_root: Some(sdk.sdk_root()),
                adb: Some(adb),
                java_home,
                tools: sdk.flutter_bin().into_iter().collect(),
                show: None,
                fetch: Some(self.fetcher()),
            }
        };
        if kind.needs_node() && !on_path("node") {
            return Err(format!("{} projects need Node.js, which is not installed.", kind.label()));
        }
        inner.claim(who)?;
        // Dropping the old run ends its commands.
        inner.run = None;
        inner.run = Some(Run::start(project, env));
        Ok(kind.label())
    }

    /// A second layout preview of its own, showing `url` as `spec` (for
    /// comparing models side by side); `None` when the built-in browser is
    /// not available.
    pub fn extra_preview(&self, spec: DeviceSpec, url: Option<String>) -> Option<MobileHost> {
        let browser = BROWSER.get()?;
        let home = url.unwrap_or_else(crate::mobile_preview::welcome_page);
        let mut host = MobileHost::with_device(Box::new(
            crate::mobile_preview::PreviewDevice::new(browser.clone(), spec, home),
        ));
        host.start();
        Some(host)
    }

    /// Fills a new project's folder with a starter app. The web starter
    /// is written at once; the Expo one is made by Expo's generator, whose
    /// progress shows as a run in the Mobile pane.
    pub fn scaffold(&self, starter: Starter, dir: &Path) -> Result<(), String> {
        match starter {
            Starter::Web => {
                let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase());
                let name: String = name
                    .unwrap_or_default()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect();
                let package = format!(
                    "{{\n  \"name\": \"{}\",\n  \"private\": true,\n  \"scripts\": {{\n    \
                     \"dev\": \"node server.js\"\n  }}\n}}\n",
                    if name.is_empty() { "my-app" } else { &name }
                );
                for (file, text) in [
                    ("package.json", package.as_str()),
                    ("index.html", STARTER_INDEX),
                    ("style.css", STARTER_STYLE),
                    ("app.js", STARTER_APP),
                    ("server.js", STARTER_SERVER),
                ] {
                    std::fs::write(dir.join(file), text)
                        .map_err(|e| format!("Could not write {file}: {e}"))?;
                }
                Ok(())
            }
            Starter::Expo => {
                if !on_path("node") {
                    return Err("An Expo app needs Node.js, which is not installed.".into());
                }
                let mut inner = self.lock();
                inner.run = None;
                inner.run = Some(Run::create_expo(dir.to_path_buf()));
                Ok(())
            }
        }
    }

    /// Builds the file a store takes from the project in `dir`. Nothing
    /// is put on the phone, so it does not need one running.
    pub fn release_begin(&self, who: &str, dir: &Path) -> Result<&'static str, String> {
        let project =
            project_in(dir).ok_or("This folder is not a mobile project Bhippi can build.")?;
        let kind = project.kind;
        let mut inner = self.lock();
        let java_home = inner.sdk.as_ref().and_then(Sdk::java_home);
        if kind.needs_java() && java_home.is_none() && !on_path("java") {
            return Err(format!(
                "{} projects are built with Java 17, which is not installed yet (mobile_setup).",
                kind.label()
            ));
        }
        let tools: Vec<PathBuf> =
            inner.sdk.as_ref().and_then(Sdk::flutter_bin).into_iter().collect();
        if kind.needs_flutter() && tools.is_empty() && !on_path("flutter") {
            return Err("Flutter is not installed yet (mobile_setup install flutter).".into());
        }
        let env = RunEnv {
            sdk_root: inner.sdk.as_ref().map(Sdk::sdk_root),
            adb: None,
            java_home,
            tools,
            show: None,
            fetch: Some(self.fetcher()),
        };
        let run = Run::release(project, env)?;
        inner.claim(who)?;
        inner.run = None;
        inner.run = Some(run);
        Ok(kind.label())
    }

    /// Starts recording the screen: a video made by Android itself on a
    /// real Android system, an animated GIF of what the pane shows
    /// otherwise. The file is kept in the temporary folder until saved.
    pub fn record_start(&self) -> Result<(), String> {
        let mut inner = self.lock();
        if inner.recording.is_some() {
            return Ok(());
        }
        if inner.host.state() != DeviceState::Running {
            return Err("The phone is not running.".into());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let folder = std::env::temp_dir();
        let recording = match inner.adb() {
            Ok(adb) => bhippi_mobile::Recording::Android(bhippi_mobile::AndroidRecording::start(
                adb,
                &folder.join(format!("bhippi-recording-{stamp}.mp4")),
            )?),
            Err(_) => bhippi_mobile::Recording::Gif(bhippi_mobile::GifRecording::start(
                &folder.join(format!("bhippi-recording-{stamp}.gif")),
            )?),
        };
        inner.recording = Some(recording);
        Ok(())
    }

    /// How long the recording has run, while one is being made.
    pub fn recording(&self) -> Option<Duration> {
        self.lock().recording.as_ref().map(bhippi_mobile::Recording::elapsed)
    }

    /// Gives the recording the picture now on screen.
    pub fn record_frame(&self, frame: &bhippi_mobile::Frame) {
        if let Some(recording) = &mut self.lock().recording {
            recording.push(frame);
        }
    }

    /// Ends the recording and says where its file is. Finishing takes a
    /// moment, so the phone is not held while it does.
    pub fn record_stop(&self) -> Result<PathBuf, String> {
        let recording = self.lock().recording.take().ok_or("Nothing is being recorded.")?;
        recording.finish()
    }

    /// The whole screen as a PNG file's bytes, at full size.
    pub fn capture(&self) -> Result<Vec<u8>, String> {
        let reply = self.lock().host.screenshot(8000)?;
        let shot = reply
            .recv_timeout(Duration::from_secs(15))
            .unwrap_or_else(|_| Err("The phone did not answer in time.".into()))?;
        Ok(shot.png)
    }

    /// What a run calls when a build needs an Android part that is not
    /// installed: fetched from Google, once the user has accepted Google's
    /// licence (in the Mobile pane's setup), never before.
    fn fetcher(&self) -> bhippi_mobile::FetchParts {
        let this = self.clone();
        Arc::new(move |names: &[String]| {
            let (home, store) = {
                let inner = this.lock();
                (inner.home.clone(), inner.store.clone())
            };
            let accepted = prefs::get(&store, prefs::MOBILE_LICENSE_KEY).as_deref()
                == Some(toolchain::ANDROID_LICENSE);
            if !accepted {
                return Err(format!(
                    "The project needs more of Android's tools ({}). They come under Google's Android licence, which only the user can accept: in the Mobile pane's setup, press Install and Accept, then run again.",
                    names.join(", ")
                ));
            }
            let never = std::sync::atomic::AtomicBool::new(false);
            toolchain::install_extra(&home, names, &|_, _| {}, &never)
        })
    }

    /// Ends the run's commands. False when nothing was running.
    pub fn run_stop(&self) -> bool {
        self.lock().run.take().is_some()
    }

    pub fn run_view(&self, lines: usize) -> Option<RunView> {
        let inner = self.lock();
        let run = inner.run.as_ref()?;
        let state = run.state();
        let mut tail = run.tail(lines);
        // A real phone may be asking its owner to allow the install.
        if inner.real_phone()
            && matches!(state, RunState::Working(_))
            && run.started.elapsed() > Duration::from_secs(45)
        {
            tail.push(
                "Still installing? Look at the phone: it may be asking you to allow it.".into(),
            );
        }
        Some(RunView { kind: run.project.kind.label(), state, done: run.done, tail })
    }

    /// The run in words, for an agent: its state, then the lines that
    /// matter (errors when it failed, the newest otherwise).
    fn run_report(&self) -> String {
        let inner = self.lock();
        let Some(run) = inner.run.as_ref() else { return "Nothing is running.".into() };
        let kind = run.project.kind.label();
        let (head, lines) = match run.state() {
            RunState::Ready if run.done == "created" => {
                (format!("{kind}: the new app was created."), run.tail(4))
            }
            RunState::Ready if !run.project.release_outputs().is_empty() && run.url().is_none() => {
                let file = run.project.release_outputs().remove(0);
                (
                    format!(
                        "{kind}: built {}. An Android bundle is unsigned unless the project \
                         sets up signing; a store needs it signed with the user's own upload \
                         key, which only the user should create and keep.",
                        file.display()
                    ),
                    run.tail(6),
                )
            }
            RunState::Ready => {
                let at = run.url().map(|url| format!(" at {url}")).unwrap_or_default();
                // Chrome's own welcome screen is the user's to get past.
                let note = if run.url().is_some() {
                    " If the phone's browser shows its welcome screen first, the user has to get past it once."
                } else {
                    ""
                };
                (format!("{kind}: the app is up on the phone{at}.{note}"), run.tail(8))
            }
            RunState::Working(what) => (format!("{kind}: still working ({what})."), run.tail(8)),
            RunState::Stopped => (format!("{kind}: stopped."), Vec::new()),
            RunState::Failed(why) => {
                let errors = run.errors(12);
                (format!("{kind}: {why}"), if errors.is_empty() { run.tail(20) } else { errors })
            }
        };
        if lines.is_empty() { head } else { format!("{head}\n{}", lines.join("\n")) }
    }

    /// A point in agent pixels as a device pixel on the screen.
    fn device_point(&self, (x, y): (f64, f64)) -> Result<(i32, i32), String> {
        let inner = self.lock();
        let (scale, screen) = (inner.agent_scale(), inner.host.screen());
        let (x, y) = ((x as f32 / scale).round() as i32, (y as f32 / scale).round() as i32);
        if x < 0 || y < 0 || x >= screen.width as i32 || y >= screen.height as i32 {
            return Err("That point is off the screen.".into());
        }
        Ok((x, y))
    }

    fn running(&self) -> Result<(), String> {
        match self.lock().host.state() {
            DeviceState::Running => Ok(()),
            DeviceState::Starting => Err("The phone is still starting.".into()),
            DeviceState::Stopping => Err("The phone is shutting down.".into()),
            DeviceState::Off => Err("The phone is off. Start it with mobile_device.".into()),
            DeviceState::Lost(why) => Err(why),
        }
    }
}

/// The node showing `words`: the same words first, then one containing
/// them; something that can be pressed before something that cannot.
fn find_text<'a>(nodes: &'a [UiNode], words: &str) -> Option<&'a UiNode> {
    let wanted = words.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let says = |node: &UiNode| [node.text.to_lowercase(), node.label.to_lowercase()];
    let same = |node: &&UiNode| says(node).contains(&wanted);
    let within = |node: &&UiNode| says(node).iter().any(|s| s.contains(&wanted));
    nodes
        .iter()
        .filter(same)
        .max_by_key(|node| node.clickable)
        .or_else(|| nodes.iter().filter(within).max_by_key(|node| node.clickable))
}

/// Why words were not found, with some of what is there instead.
fn not_on_screen(words: &str, nodes: &[UiNode]) -> String {
    let there: Vec<&str> = nodes
        .iter()
        .map(|node| if node.text.is_empty() { node.label.as_str() } else { node.text.as_str() })
        .filter(|said| !said.is_empty())
        .take(10)
        .collect();
    if there.is_empty() {
        format!("{words:?} is not on screen, and nothing readable is.")
    } else {
        format!("{words:?} is not on screen. On screen: {}.", there.join(" | "))
    }
}

fn key_named(name: &str) -> Option<Key> {
    Some(match name {
        "back" => Key::Back,
        "home" => Key::Home,
        "recents" => Key::Recents,
        "enter" => Key::Enter,
        "volume_up" => Key::VolumeUp,
        "volume_down" => Key::VolumeDown,
        "power" => Key::Power,
        "notifications" => Key::Notifications,
        "quick_settings" => Key::QuickSettings,
        _ => return None,
    })
}

impl MobileOps for Mobile {
    /// On once the user has opened the Mobile pane (so chats of people who
    /// never build for phones do not carry the tools), unless switched off.
    fn enabled(&self) -> bool {
        let store = &self.lock().store;
        prefs::get(store, prefs::MOBILE_USED_KEY).is_some()
            && prefs::get(store, prefs::MOBILE_AGENT_TOOLS_KEY).as_deref() != Some("off")
    }

    /// A project chat lists the phone tools when its folder holds a phone
    /// app (harness plan H4.1); other chats reach them through more_tools.
    fn relevant(&self, chat: &str) -> bool {
        let store = self.lock().store.clone();
        chat_dir(&store, chat)
            .and_then(|dir| bhippi_mobile::project_in(&dir))
            .is_some_and(|p| p.is_phone_app())
    }

    fn strict(&self) -> bool {
        self.lock().real_phone()
    }

    fn status(&self) -> String {
        let inner = self.lock();
        let (spec, screen) = (inner.host.spec().clone(), inner.host.screen());
        let scale = inner.agent_scale();
        let engine = match inner.engine() {
            Engine::Android => "real Android in the emulator".to_string(),
            Engine::Usb => "the user's own Android phone, connected to this PC (it holds their real accounts and data: be careful)"
                .to_string(),
            Engine::Preview => {
                let at = inner.host.url().filter(|u| !u.starts_with("data:")).unwrap_or_default();
                let real = if spec.preview_only() {
                    "an Apple device cannot run on this PC"
                } else {
                    "not a real phone"
                };
                format!(
                    "a layout preview: a web page at this model's size in this PC's browser \
                     engine ({real}){}",
                    if at.is_empty() { String::new() } else { format!(", showing {at}") }
                )
            }
            Engine::Test if spec.preview_only() => "Bhippi's drawn test screen at this model's size (an Apple device cannot run on this PC)"
                .to_string(),
            Engine::Test => "Bhippi's drawn test screen".to_string(),
        };
        let state = match inner.host.state() {
            DeviceState::Running => "running".to_string(),
            DeviceState::Starting => "starting".to_string(),
            DeviceState::Stopping => "shutting down".to_string(),
            DeviceState::Off => "off (mobile_device start)".to_string(),
            DeviceState::Lost(why) => format!("stopped: {why}"),
        };
        let mut said = format!(
            "{} ({}): {engine}, {state}. Screen {}x{} in tool pixels (device {}x{}).",
            spec.name,
            spec.id,
            (screen.width as f32 * scale).round(),
            (screen.height as f32 * scale).round(),
            screen.width,
            screen.height,
        );
        if inner.previewing() {
            said.push_str(
                " mobile_app open shows a web address in it; mobile_run runs a web project in it.",
            );
        }
        if !inner.emulating() && !spec.preview_only() && inner.sdk.is_none() {
            said.push_str(" Android is not set up on this PC yet (mobile_setup).");
        }
        let adb_exe = inner.adb_exe();
        let on_phone = inner.real_phone();
        drop(inner);
        // The user's own phones, when any is attached (asked of adb
        // without holding the phone).
        if let Some(exe) = adb_exe.filter(|_| !on_phone) {
            let names: Vec<String> = bhippi_mobile::phones(&exe)
                .into_iter()
                .map(|p| {
                    if p.allowed {
                        p.model
                    } else {
                        format!("{} (not allowed on its screen yet)", p.model)
                    }
                })
                .collect();
            if !names.is_empty() {
                said.push_str(&format!(
                    " The user's own phone is attached: {}. mobile_device select with model \"phone\" switches to it; it holds their real data, so every action there asks them.",
                    names.join(", ")
                ));
            }
        }
        said.push_str(" Other models: mobile_device select with an id such as ");
        let ids: Vec<&str> =
            ["pixel-8", "galaxy-s24", "pixel-tablet", "pixel-fold", "iphone-16", "ipad-air-11"]
                .into_iter()
                .filter(|id| *id != spec.id)
                .collect();
        said.push_str(&ids.join(", "));
        said.push('.');
        said
    }

    fn device(&self, who: &str, action: &str, model: Option<&str>) -> Result<String, String> {
        match action {
            "start" => {
                {
                    let mut inner = self.lock();
                    inner.claim(who)?;
                    inner.host.start();
                }
                // Android takes a while; wait for it without holding the phone.
                let until = Instant::now() + START_WAIT;
                loop {
                    match self.lock().host.state() {
                        DeviceState::Running => return Ok("The phone is running.".into()),
                        DeviceState::Lost(why) => return Err(why),
                        DeviceState::Off => return Err("The phone was stopped.".into()),
                        _ if Instant::now() > until => {
                            return Ok("Still starting (a first start takes a minute or two). \
                                       Check mobile_status."
                                .into());
                        }
                        _ => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            }
            "stop" => {
                self.lock().host.stop();
                Ok("Stopping the phone.".into())
            }
            "select" => {
                let id = model.ok_or("Give `model`.")?;
                // The user's own attached phone, by the word or by its name.
                let exe = self.lock().adb_exe();
                if let Some(exe) = exe {
                    let attached = bhippi_mobile::phones(&exe);
                    let wanted = attached.iter().find(|p| {
                        id.eq_ignore_ascii_case("phone")
                            || id.eq_ignore_ascii_case("usb")
                            || p.model.eq_ignore_ascii_case(id)
                            || p.serial == id
                    });
                    if let Some(phone) = wanted {
                        self.lock().claim(who)?;
                        self.select_phone(phone)?;
                        return Ok(format!(
                            "The pane now shows the user's own phone, {}. It holds their real accounts and data: every action on it asks them first.",
                            phone.model
                        ));
                    }
                    if id.eq_ignore_ascii_case("phone") || id.eq_ignore_ascii_case("usb") {
                        return Err("No phone is attached. The user plugs one in with USB debugging on and allows this PC on its screen."
                            .into());
                    }
                }
                let spec = find(id).ok_or_else(|| {
                    let ids: Vec<&str> = catalog().iter().map(|d| d.id).collect();
                    format!("No model \"{id}\". Models: {}.", ids.join(", "))
                })?;
                let mut inner = self.lock();
                inner.claim(who)?;
                inner.select(spec.clone(), true);
                let next = if inner.emulating() { " It is off; start it." } else { "" };
                Ok(format!("The pane now shows {}.{next}", spec.name))
            }
            _ => Err("`action` is start, stop or select.".into()),
        }
    }

    fn screenshot(&self) -> Result<MobileShot, String> {
        let reply = self.lock().host.screenshot(AGENT_SIDE)?;
        let shot = reply
            .recv_timeout(Duration::from_secs(15))
            .unwrap_or_else(|_| Err("The phone did not answer in time.".into()))?;
        Ok(MobileShot { png: shot.png, width: shot.width, height: shot.height })
    }

    fn ui(&self) -> Result<String, String> {
        self.running()?;
        // Reading a real screen takes a second: done without the lock.
        let adb = {
            let inner = self.lock();
            inner.emulating().then(|| inner.adb()).transpose()?
        };
        let nodes = match adb {
            Some(adb) => adb.ui()?,
            None => self.lock().host.ui()?,
        };
        let mut inner = self.lock();
        let said = render_ui(&nodes, inner.agent_scale());
        inner.last_ui = nodes;
        Ok(said)
    }

    fn tap(&self, who: &str, target: Target, long: bool) -> Result<String, String> {
        self.running()?;
        self.lock().claim(who)?;
        let (x, y) = match target {
            Target::Ref(index) => {
                let inner = self.lock();
                let node = index
                    .checked_sub(1)
                    .and_then(|i| inner.last_ui.get(i))
                    .ok_or("No such ref. Read the screen again with mobile_ui.")?;
                node.centre()
            }
            Target::Point(x, y) => self.device_point((x, y))?,
            Target::Text(words) => {
                // The screen is read afresh, so the words are found where
                // they are now.
                self.ui()?;
                let inner = self.lock();
                find_text(&inner.last_ui, &words)
                    .map(UiNode::centre)
                    .ok_or_else(|| not_on_screen(&words, &inner.last_ui))?
            }
        };
        self.lock().act(who, Input::Down { x, y });
        std::thread::sleep(Duration::from_millis(if long { 700 } else { 60 }));
        self.lock().act(who, Input::Up { x, y });
        Ok(if long { "Long-pressed." } else { "Tapped." }.into())
    }

    fn swipe(
        &self,
        who: &str,
        from: (f64, f64),
        to: (f64, f64),
        millis: u64,
    ) -> Result<String, String> {
        self.running()?;
        self.lock().claim(who)?;
        let (from, to) = (self.device_point(from)?, self.device_point(to)?);
        let steps = (millis / 16).clamp(4, 120) as i32;
        self.lock().act(who, Input::Down { x: from.0, y: from.1 });
        for step in 1..=steps {
            std::thread::sleep(Duration::from_millis(millis / steps as u64));
            let at = |a: i32, b: i32| a + (b - a) * step / steps;
            self.lock().act(who, Input::Move { x: at(from.0, to.0), y: at(from.1, to.1) });
        }
        // A short rest at the end, so the swipe does not turn into a fling
        // further than asked.
        std::thread::sleep(Duration::from_millis(40));
        self.lock().act(who, Input::Up { x: to.0, y: to.1 });
        Ok("Swiped.".into())
    }

    fn type_text(&self, who: &str, text: &str, submit: bool) -> Result<String, String> {
        self.running()?;
        self.lock().claim(who)?;
        // The emulator pastes what cannot be typed; a real phone cannot.
        if self.lock().real_phone() && !bhippi_mobile::typeable(text) {
            return Err(
                "On the user's own phone only plain English letters, digits and punctuation can be typed for now."
                    .into(),
            );
        }
        self.lock().act(who, Input::Text(text.to_string()));
        if submit {
            std::thread::sleep(Duration::from_millis(120));
            self.lock().act(who, Input::Key(Key::Enter));
        }
        Ok("Typed.".into())
    }

    fn key(&self, who: &str, key: &str) -> Result<String, String> {
        self.running()?;
        self.lock().claim(who)?;
        let key = key_named(key).ok_or(
            "`key` is back, home, recents, enter, volume_up, volume_down, power, notifications or quick_settings.",
        )?;
        self.lock().act(who, Input::Key(key));
        Ok("Pressed.".into())
    }

    fn app(&self, who: &str, action: &str, target: &str) -> Result<String, String> {
        // The preview is a browser page: it can open an address, no more.
        if self.lock().previewing() {
            return match action {
                "open" if !target.is_empty() => {
                    let mut inner = self.lock();
                    inner.claim(who)?;
                    inner.open_url(target)
                }
                "open" => Err("Give `target`.".into()),
                _ => Err("The Mobile pane is showing a layout preview, which has no apps: only                           `open` with a web address works. Apps need an Android model."
                    .into()),
            };
        }
        let adb = {
            let mut inner = self.lock();
            let adb = inner.adb()?;
            inner.claim(who)?;
            adb
        };
        let need = || {
            if target.is_empty() { Err("Give `target`.".to_string()) } else { Ok(target) }
        };
        match action {
            "list" => {
                let apps = adb.packages()?;
                Ok(if apps.is_empty() {
                    "No apps have been installed on this phone.".into()
                } else {
                    apps.join("\n")
                })
            }
            "install" => {
                let path = std::path::Path::new(need()?);
                let is_apk = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("apk"));
                if !is_apk || !path.is_file() {
                    return Err("`target` must be the path of an .apk file that exists.".into());
                }
                adb.install(path)
            }
            "launch" => adb.launch(need()?),
            "stop" => adb.stop(need()?),
            "clear" => adb.clear_data(need()?),
            "uninstall" => adb.uninstall(need()?),
            "open" => adb.open_link(need()?),
            _ => Err("`action` is install, launch, stop, clear, uninstall, open or list.".into()),
        }
    }

    fn wait(&self, text: &str, gone: bool, seconds: u64) -> Result<String, String> {
        let started = Instant::now();
        let limit = Duration::from_secs(seconds);
        loop {
            self.ui()?;
            let there = find_text(&self.lock().last_ui, text).is_some();
            if there != gone {
                let took = started.elapsed().as_secs_f32();
                return Ok(if gone {
                    format!("{text:?} is gone ({took:.1} s).")
                } else {
                    format!("{text:?} is on screen ({took:.1} s).")
                });
            }
            if started.elapsed() >= limit {
                let inner = self.lock();
                return Err(if gone {
                    format!("{text:?} is still on screen after {seconds} s.")
                } else {
                    format!("After {seconds} s: {}", not_on_screen(text, &inner.last_ui))
                });
            }
            std::thread::sleep(Duration::from_millis(600));
        }
    }

    fn set(&self, who: &str, setting: &str, value: &str) -> Result<String, String> {
        // On Android the change goes through adb, which takes a moment:
        // not done while the phone is held.
        let adb = {
            let mut inner = self.lock();
            inner.claim(who)?;
            inner.emulating().then(|| inner.adb()).transpose()?
        };
        match adb {
            Some(adb) => adb.set(setting, value),
            None => self.lock().host.set(setting, value),
        }
    }

    fn setup(&self, _who: &str, action: &str, item: Option<&str>) -> Result<String, String> {
        // The vendors are asked first, so the report can say what is on offer.
        self.setup_ask();
        let until = Instant::now() + Duration::from_secs(40);
        while self.lock().asking && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        match action {
            "status" => Ok(self.setup_report()),
            "install" => {
                let key = item.ok_or("Give `item`.")?;
                let item = Item::from_key(key).ok_or_else(|| {
                    let keys: Vec<&str> = Item::ALL.iter().map(|item| item.key()).collect();
                    format!("No item \"{key}\". Items: {}.", keys.join(", "))
                })?;
                self.setup_start(&[item])?;
                let until = Instant::now() + SETUP_WAIT;
                while self.setup_view().installing && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(300));
                }
                Ok(self.setup_report())
            }
            _ => Err("`action` is status or install.".into()),
        }
    }

    fn run(&self, who: &str, chat: &str, action: &str) -> Result<String, String> {
        match action {
            "status" => Ok(self.run_report()),
            "stop" => {
                Ok(if self.run_stop() { "Stopped the run." } else { "Nothing was running." }.into())
            }
            "start" | "release" => {
                let store = self.lock().store.clone();
                let dir = chat_dir(&store, chat).ok_or("This chat has no project folder.")?;
                if action == "release" {
                    self.release_begin(who, &dir)?;
                } else {
                    self.run_begin(who, &dir)?;
                }
                let until = Instant::now() + RUN_WAIT;
                loop {
                    let working = self
                        .run_view(0)
                        .is_some_and(|view| matches!(view.state, RunState::Working(_)));
                    if !working || Instant::now() > until {
                        return Ok(self.run_report());
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            _ => Err("`action` is start, release, stop or status.".into()),
        }
    }

    fn logs(&self, package: Option<&str>, lines: usize) -> Result<String, String> {
        let adb = self.lock().adb()?;
        let said = adb.logs(package, lines)?;
        Ok(if said.trim().is_empty() { "No log lines.".into() } else { said })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_device_survives_bad_values() {
        assert_eq!(saved_device(None, None).id, DEFAULT_DEVICE);
        assert_eq!(saved_device(Some("iphone-15"), None).id, "iphone-15");
        assert_eq!(saved_device(Some("a-phone-from-the-future"), None).id, DEFAULT_DEVICE);
        // A custom size comes back as typed; a broken one is ignored.
        let custom = DeviceSpec::custom(800, 1280, 1.5).unwrap();
        let saved = custom_setting(&custom);
        assert_eq!(saved, "800x1280@1.5");
        assert_eq!(saved_device(Some("custom"), Some(&saved)), custom);
        for broken in ["", "800x1280", "800@2", "ax1280@2", "800x1280@0", "99999x1280@2"] {
            assert_eq!(saved_device(Some("custom"), Some(broken)).id, DEFAULT_DEVICE, "{broken:?}");
        }
        assert_eq!(saved_device(Some("custom"), None).id, DEFAULT_DEVICE);
        assert!(custom_from(" 800 ", "1280", "2").is_some(), "spaces are fine");
        assert!(custom_from("800", "", "2").is_none());
    }

    /// A phone on the test screen, with its own throwaway settings.
    fn phone() -> Mobile {
        let store: SharedStore =
            Arc::new(Mutex::new(bhippi_store::Store::open_in_memory().expect("a store")));
        let phone = Mobile::new(store);
        phone.lock().set_test(true);
        phone
    }

    #[test]
    fn an_agent_can_read_and_use_the_test_phone() {
        let phone = phone();
        // Off until the user has opened the pane once; then on, unless switched off.
        assert!(!phone.enabled());
        let store = phone.lock().store.clone();
        prefs::set(&store, prefs::MOBILE_USED_KEY, "1").unwrap();
        assert!(phone.enabled());
        prefs::set(&store, prefs::MOBILE_AGENT_TOOLS_KEY, "off").unwrap();
        assert!(!phone.enabled());

        let status = phone.status();
        assert!(status.starts_with("Pixel 8 (pixel-8): Bhippi's drawn test screen"), "{status}");
        assert!(status.contains("running") && status.contains("540x1200"), "{status}");

        // The screen as text, in the same pixels as the screenshot.
        let ui = phone.ui().unwrap();
        assert!(ui.starts_with("[1] Tile \"Tile 1\" @"), "{ui}");
        assert_eq!(ui.lines().count(), 12);
        let shot = phone.screenshot().unwrap();
        assert_eq!((shot.width, shot.height), (540, 1200));
        assert_eq!(&shot.png[1..4], b"PNG");

        // Tapping a ref turns that tile on, and the next read says so.
        assert_eq!(phone.tap("Saturn", Target::Ref(5), false).unwrap(), "Tapped.");
        assert_eq!(phone.lock().agent(), Some("Saturn"));
        let ui = phone.ui().unwrap();
        let line = ui.lines().nth(4).unwrap();
        assert!(line.contains("checked"), "{line}");
        assert_eq!(ui.lines().filter(|l| l.contains("checked")).count(), 1);
        // The point printed for a tile taps that tile.
        let at = ui.lines().nth(7).unwrap().split('@').nth(1).unwrap();
        let (x, y) = at.split_once(',').unwrap();
        let y = y.split(' ').next().unwrap();
        phone.tap("Saturn", Target::Point(x.parse().unwrap(), y.parse().unwrap()), false).unwrap();
        assert!(phone.ui().unwrap().lines().nth(7).unwrap().contains("checked"));
        // Back undoes the last tap.
        phone.key("Saturn", "back").unwrap();
        assert!(!phone.ui().unwrap().lines().nth(7).unwrap().contains("checked"));
        assert!(phone.key("Saturn", "eject").is_err());

        // Two chats cannot use the phone at once, and the user can take it.
        let busy = phone.tap("Mars", Target::Ref(1), false).unwrap_err();
        assert!(busy.contains("Saturn is using the phone"), "{busy}");
        phone.lock().take_over();
        assert!(phone.lock().taken() && phone.lock().agent().is_none());
        let stopped = phone.key("Saturn", "back").unwrap_err();
        assert!(stopped.contains("took over"), "{stopped}");
        // Looking is still allowed; acting is again once handed back.
        assert!(phone.ui().is_ok());
        phone.lock().hand_back();
        phone.key("Saturn", "back").unwrap();
        phone.key("Saturn", "back").unwrap();
        // Refusals are plain words.
        assert!(phone.tap("Saturn", Target::Ref(0), false).is_err());
        assert!(phone.tap("Saturn", Target::Ref(99), false).is_err());
        assert!(phone.tap("Saturn", Target::Point(-5., 10.), false).is_err());
        assert!(phone.tap("Saturn", Target::Point(541., 10.), false).is_err());
        assert!(phone.swipe("Saturn", (10., 10.), (10., 5000.), 100).is_err());
        phone.swipe("Saturn", (270., 900.), (270., 300.), 80).unwrap();
        phone.type_text("Saturn", "hello", true).unwrap();
        // Running a project needs real Android too.
        assert_eq!(phone.run("Saturn", "no-such-chat", "status").unwrap(), "Nothing is running.");
        assert_eq!(phone.run("Saturn", "no-such-chat", "stop").unwrap(), "Nothing was running.");
        assert!(
            phone.run("Saturn", "no-such-chat", "start").unwrap_err().contains("project folder")
        );
        assert!(phone.run("Saturn", "c", "dance").is_err());
        let empty = std::env::temp_dir();
        let why = phone.run_begin("Saturn", &empty.join("bhippi-no-project")).unwrap_err();
        assert!(why.contains("not a mobile project"), "{why}");
        assert!(phone.run_view(5).is_none());
        // Apps and logs need real Android, and say so.
        let why = phone.app("Saturn", "list", "").unwrap_err();
        assert!(why.contains("real Android"), "{why}");
        assert!(phone.logs(None, 10).is_err());

        // Choosing a model changes what the pane shows.
        let before = phone.lock().generation;
        let said = phone.device("Saturn", "select", Some("iphone-15")).unwrap();
        assert!(said.contains("iPhone 15"), "{said}");
        assert_eq!(phone.lock().host.spec().id, "iphone-15");
        assert!(phone.lock().generation > before);
        assert!(phone.status().contains("Apple device cannot run"));
        assert!(phone.device("Saturn", "select", Some("nokia")).unwrap_err().contains("pixel-8"));
        assert!(phone.device("Saturn", "select", None).is_err());
        assert!(phone.device("Saturn", "dance", None).is_err());
        // Off and on again.
        phone.device("Saturn", "stop", None).unwrap();
        assert!(phone.ui().unwrap_err().contains("off"));
        assert_eq!(phone.device("Saturn", "start", None).unwrap(), "The phone is running.");
    }

    fn view(installed: &[Item], accepted: bool, fast: Option<Result<String, String>>) -> SetupView {
        SetupView {
            home: PathBuf::from("D:/BhippiMobile"),
            rows: Item::ALL
                .into_iter()
                .map(|item| SetupRow {
                    item,
                    installed: installed.contains(&item),
                    offered: None,
                    phase: None,
                })
                .collect(),
            download: None,
            license: None,
            license_accepted: accepted,
            asking: false,
            installing: false,
            problem: None,
            fast,
        }
    }

    #[test]
    fn the_setup_prompt_is_written_from_what_is_missing() {
        // Nothing installed: every item, the tool to use, and the licence
        // left to the user.
        let nothing = view(&[], false, None);
        assert_eq!(nothing.missing().len(), 7);
        assert!(!nothing.can_run());
        let prompt = setup_prompt(&nothing);
        for word in ["D:/BhippiMobile", "platform-tools", "emulator", "system-image", "java"] {
            assert!(prompt.contains(word), "missing {word}");
        }
        assert!(prompt.contains("mobile_setup") && prompt.contains("Do not accept it for me"));
        assert!(prompt.contains("do not change the PATH"));

        // Only Java missing: nothing about Android packages or the licence.
        let java = view(
            &[
                Item::PlatformTools,
                Item::Emulator,
                Item::SystemImage,
                Item::Platform,
                Item::BuildTools,
                Item::Flutter,
            ],
            true,
            None,
        );
        assert!(java.can_run(), "the phone runs without Java");
        let prompt = setup_prompt(&java);
        assert!(prompt.contains("- Java 17 (java)"));
        assert!(!prompt.contains("emulator)") && !prompt.contains("licence"));

        // All there, but Windows' fast emulation is off: only the user can fix it.
        let slow = view(&Item::ALL, true, Some(Err("WHPX is not enabled.".into())));
        let prompt = setup_prompt(&slow);
        assert!(prompt.contains("already installed") && prompt.contains("WHPX is not enabled."));
        assert!(prompt.contains("administrator") && !prompt.contains("Missing:"));
    }

    #[test]
    fn android_packages_wait_for_the_users_accept() {
        let phone = phone();
        phone.demo_nothing_installed();
        let view = phone.setup_view();
        assert_eq!(view.missing(), Item::ALL);
        assert!(!view.license_accepted && !view.installing);
        // An agent (or anyone) cannot start an Android install before the
        // user has accepted Google's licence; nothing is asked of the network.
        let why = phone.setup_start(&[Item::Emulator]).unwrap_err();
        assert!(why.contains("only the user can press Accept"), "{why}");
        assert!(!phone.setup_view().installing);
        // Java is not Google's: it gets as far as needing the vendors' list.
        let why = phone.setup_start(&[Item::Java]).unwrap_err();
        assert!(why.contains("Still asking"), "{why}");
        // Accepted (the pane's button): Android gets that far too.
        phone.accept_license();
        assert!(phone.setup_view().license_accepted);
        assert!(phone.setup_start(&[Item::Emulator]).unwrap_err().contains("Still asking"));
        assert!(phone.setup_start(&[]).unwrap_err().contains("already installed"));
    }

    /// The whole way a chat's tool call travels, short of the network:
    /// the tool set, its checks, the shared phone, the device.
    #[test]
    fn a_chat_drives_the_phone_through_the_tools() {
        use bhippi_mcp::{Caller, MobileTools, ToolSet as _};
        use serde_json::json;
        let phone = phone();
        let store = phone.lock().store.clone();
        prefs::set(&store, prefs::MOBILE_USED_KEY, "1").unwrap();
        let tools = MobileTools::new(Arc::new(phone.clone()), None);
        let chat = Caller { chat_id: Some("chat-1".into()), name: "Venus".into() };
        let call = |name: &str, args: serde_json::Value| {
            let out = tools.call(&chat, name, &args).expect("a mobile tool");
            let text = out.content.last().unwrap()["text"].as_str().unwrap_or_default().to_string();
            (out.is_error, text, out.content.len())
        };
        assert_eq!(tools.list(&chat).len(), 13);

        // Look, find a tile by its text, tap it by ref, and see it change.
        let (failed, status, _) = call("mobile_status", json!({}));
        assert!(!failed && status.contains("Pixel 8") && status.contains("running"), "{status}");
        let (_, ui, _) = call("mobile_ui", json!({}));
        let line = ui.lines().find(|l| l.contains("\"Tile 7\"")).expect("tile 7 is listed");
        assert!(line.starts_with("[7] ") && !line.contains("checked"));
        let (failed, said, _) = call("mobile_tap", json!({ "ref": 7 }));
        assert!(!failed, "{said}");
        let (_, ui, _) = call("mobile_ui", json!({}));
        assert!(ui.lines().nth(6).unwrap().contains("checked"));
        assert_eq!(phone.lock().agent(), Some("Venus"));
        // By the words on it, and waiting for words.
        assert!(!call("mobile_tap", json!({ "text": "tile 3" })).0);
        let (_, ui, _) = call("mobile_ui", json!({}));
        assert!(ui.lines().nth(2).unwrap().contains("checked"));
        assert!(!call("mobile_key", json!({ "key": "back" })).0);
        let (failed, said, _) = call("mobile_wait", json!({ "text": "Tile 12", "seconds": 2 }));
        assert!(!failed && said.contains("on screen"), "{said}");
        let (failed, why, _) = call("mobile_wait", json!({ "text": "Checkout", "seconds": 1 }));
        assert!(failed && why.contains("not on screen") && why.contains("Tile 1"), "{why}");
        let (failed, why, _) = call("mobile_tap", json!({ "text": "Checkout" }));
        assert!(failed && why.contains("not on screen"), "{why}");
        // The test screen has no settings to change, and says so.
        let (failed, why, _) =
            call("mobile_device", json!({ "action": "set", "setting": "dark", "value": "on" }));
        assert!(failed && why.contains("cannot change"), "{why}");
        // A picture comes back as an image and a note.
        let (failed, note, blocks) = call("mobile_screenshot", json!({}));
        assert!(!failed && blocks == 2 && note.contains("540x1200"), "{note}");
        // Swipe, type, press: all reach the device.
        assert!(!call("mobile_swipe", json!({ "x1": 270, "y1": 900, "x2": 270, "y2": 300 })).0);
        assert!(!call("mobile_type", json!({ "text": "hello" })).0);
        // The swipe ended on a tile and lit it: one Back for that, one for the tap.
        assert!(!call("mobile_key", json!({ "key": "back" })).0);
        assert!(!call("mobile_key", json!({ "key": "back" })).0);
        let (_, ui, _) = call("mobile_ui", json!({}));
        assert!(!ui.lines().nth(6).unwrap().contains("checked"), "Back undid the tap");
        // What needs real Android says so, in words a model can act on.
        let (failed, why, _) = call("mobile_app", json!({ "action": "list" }));
        assert!(failed && why.contains("real Android"), "{why}");
        let (failed, why, _) = call("mobile_run", json!({ "action": "start" }));
        assert!(failed && why.contains("project folder"), "{why}");
        assert_eq!(call("mobile_run", json!({ "action": "status" })).1, "Nothing is running.");
        // Another model on request, then the user takes over.
        let (failed, said, _) =
            call("mobile_device", json!({ "action": "select", "model": "iphone-duo" }));
        assert!(!failed && said.contains("iPhone Duo"), "{said}");
        assert!(call("mobile_status", json!({})).1.contains("iPhone Duo"));
        // Its hold ends after some idle seconds: a slow PC may have used them.
        assert!(!call("mobile_tap", json!({ "x": 100, "y": 100 })).0);
        phone.lock().take_over();
        let (failed, why, _) = call("mobile_tap", json!({ "x": 100, "y": 100 }));
        assert!(failed && why.contains("took over"), "{why}");
        assert!(!call("mobile_ui", json!({})).0, "looking is still allowed");
    }

    #[test]
    fn the_web_starter_is_a_project_run_understands() {
        let dir = std::env::temp_dir().join(format!("bhippi-starter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("My Shop!")).unwrap();
        let root = dir.join("My Shop!");
        phone().scaffold(Starter::Web, &root).unwrap();
        for file in ["package.json", "index.html", "style.css", "app.js", "server.js"] {
            assert!(root.join(file).is_file(), "{file}");
        }
        let package: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("package.json")).unwrap())
                .expect("valid JSON");
        assert_eq!(package["name"], "my-shop-");
        assert_eq!(package["scripts"]["dev"], "node server.js");
        // Run sees a web app with a dev server and nothing to install first.
        let project = bhippi_mobile::detect(&root).unwrap();
        assert_eq!(project.kind, bhippi_mobile::ProjectKind::Web);
        let steps: Vec<String> = project.steps("").iter().map(|s| s.line()).collect();
        assert_eq!(steps, ["npm install", "npm run dev"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
