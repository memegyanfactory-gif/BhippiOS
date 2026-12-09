//! The Mobile pane's layout preview: a web page shown at a phone's or
//! tablet's size (docs/mobile-dev-plan.md, 7.1).
//!
//! It is a page of the built-in browser that is not one of the Browser
//! pane's tabs. The page is told it is that device: its size in layout
//! units, its pixel ratio, touch input, a phone browser's name, the safe
//! areas. Its picture is read a dozen times a second and painted inside
//! the drawn device like any other engine's, so the pane, the pointer
//! mapping and the agents' tools need nothing special.
//!
//! It is not the real device: the engine is this PC's (Chromium), so what
//! is checked here is layout, not Safari's or a phone's own behaviour.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use bhippi_browser::BrowserHost;
use bhippi_mobile::{
    Device, DeviceSpec, DeviceState, Family, Frame, Input, Key, Layout, Screenshot,
    ScreenshotReply, System, UiNode,
};
use serde_json::{Value, json};

/// How often the page's picture is read while the pane shows it.
const TICK: Duration = Duration::from_millis(70);
const CALL: Duration = Duration::from_secs(5);

/// What the page shows before any address is given.
pub fn welcome_page() -> String {
    bhippi_browser::data_url(
        "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'>\
         <title>Layout preview</title>\
         <body style='margin:0;font:16px system-ui,sans-serif;background:#111318;color:#e8e6e3;\
         display:flex;min-height:100vh;align-items:center;justify-content:center'>\
         <div style='padding:28px;max-width:320px;line-height:1.5'>\
         <div style='font-size:20px;font-weight:600;margin-bottom:10px'>Layout preview</div>\
         <div style='color:#a9a7a3'>Type your app's address above, or press Run in a web \
         project. The page is shown at this device's size, with touch.</div>\
         <div style='color:#77756f;margin-top:14px;font-size:13px'>This is a preview in this \
         PC's browser engine, not the real device.</div></div>",
    )
}

/// The browser name a model's own browser sends.
fn user_agent(spec: &DeviceSpec) -> String {
    match (spec.system, spec.family) {
        (System::Ios, _) => "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) \
                             AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 \
                             Mobile/15E148 Safari/604.1"
            .into(),
        (System::Ipados, _) => "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) \
                                AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 \
                                Mobile/15E148 Safari/604.1"
            .into(),
        (System::Android, family) => format!(
            "Mozilla/5.0 (Linux; Android 16; {}) AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/140.0.0.0 {}Safari/537.36",
            spec.name,
            if family == Family::Tablet { "" } else { "Mobile " }
        ),
    }
}

enum Command {
    Input(Input),
    View(u32, u32),
    Visible(bool),
    Layout(Layout),
    Open(String),
    Reload,
    Screenshot(u32, Sender<Result<Screenshot, String>>),
    Ui(Sender<Result<Vec<UiNode>, String>>),
    Set(String, String, Sender<Result<String, String>>),
    Stop,
}

struct Shared {
    state: DeviceState,
    frame: Option<Frame>,
    seq: u64,
    url: String,
}

pub struct PreviewDevice {
    spec: DeviceSpec,
    browser: BrowserHost,
    /// The address shown when it starts.
    home: String,
    shared: Arc<Mutex<Shared>>,
    commands: Option<Sender<Command>>,
    layout: Layout,
    view: (u32, u32),
    visible: bool,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PreviewDevice {
    pub fn new(browser: BrowserHost, spec: DeviceSpec, home: String) -> Self {
        let shared = Shared { state: DeviceState::Off, frame: None, seq: 0, url: home.clone() };
        Self {
            spec,
            browser,
            home,
            shared: Arc::new(Mutex::new(shared)),
            commands: None,
            layout: Layout::default(),
            view: (0, 0),
            visible: true,
        }
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

impl Device for PreviewDevice {
    fn spec(&self) -> &DeviceSpec {
        &self.spec
    }

    fn state(&self) -> DeviceState {
        lock(&self.shared).state.clone()
    }

    fn start(&mut self) {
        if matches!(self.state(), DeviceState::Starting | DeviceState::Running) {
            return;
        }
        lock(&self.shared).state = DeviceState::Starting;
        let (commands, inbox) = channel();
        let _ = commands.send(Command::View(self.view.0, self.view.1));
        let _ = commands.send(Command::Visible(self.visible));
        self.commands = Some(commands);
        let mut page = Page {
            browser: self.browser.clone(),
            spec: self.spec.clone(),
            shared: self.shared.clone(),
            layout: self.layout,
            home: self.home.clone(),
            tab: 0,
            view: self.view,
            visible: self.visible,
            last: String::new(),
            scale_fix: 1.,
        };
        let shared = self.shared.clone();
        let spawned =
            std::thread::Builder::new().name("bhippi-mobile-preview".into()).spawn(move || {
                let end = page.run(&inbox);
                page.close();
                let mut shared = lock(&shared);
                shared.frame = None;
                shared.state = match end {
                    Ok(()) => DeviceState::Off,
                    Err(why) => DeviceState::Lost(why),
                };
            });
        if let Err(e) = spawned {
            lock(&self.shared).state = DeviceState::Lost(format!("Could not start: {e}"));
        }
    }

    fn stop(&mut self) {
        self.send(Command::Stop);
        self.commands = None;
    }

    fn input(&mut self, input: Input) {
        self.send(Command::Input(input));
    }

    fn layout(&self) -> Layout {
        self.layout
    }

    fn set_layout(&mut self, layout: Layout) {
        // A model with one screen has nothing to switch to.
        let layout = Layout { alt: layout.alt && self.spec.alt.is_some(), ..layout };
        if self.layout != layout {
            self.layout = layout;
            lock(&self.shared).frame = None;
            self.send(Command::Layout(layout));
        }
    }

    fn set_view_size(&mut self, width: u32, height: u32) {
        if self.view != (width, height) {
            self.view = (width, height);
            self.send(Command::View(width, height));
        }
    }

    fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            self.send(Command::Visible(visible));
        }
    }

    fn screenshot(&mut self, max_side: u32) -> ScreenshotReply {
        let (reply, answer) = channel();
        match &self.commands {
            Some(commands) => {
                let _ = commands.send(Command::Screenshot(max_side, reply));
            }
            None => drop(reply.send(Err("The preview is off.".into()))),
        }
        answer
    }

    fn ui(&mut self) -> Result<Vec<UiNode>, String> {
        let (reply, answer) = channel();
        self.send(Command::Ui(reply));
        answer
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| Err("The page did not answer in time.".into()))
    }

    fn set(&mut self, name: &str, value: &str) -> Result<String, String> {
        let (reply, answer) = channel();
        self.send(Command::Set(name.to_string(), value.to_string(), reply));
        answer
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| Err("The page did not answer in time.".into()))
    }

    fn open(&mut self, link: &str) -> Result<String, String> {
        // Checked here, so a refused address is said at once.
        let url = self.browser.resolve(link).map_err(|blocked| blocked.to_string())?;
        self.send(Command::Open(url.clone()));
        Ok(format!("Opened {url} in the preview."))
    }

    fn reload(&mut self) {
        self.send(Command::Reload);
    }

    fn url(&self) -> Option<String> {
        Some(lock(&self.shared).url.clone())
    }

    fn frame(&mut self) -> Option<Frame> {
        let mut shared = lock(&self.shared);
        if shared.state == DeviceState::Running { shared.frame.take() } else { None }
    }
}

impl Drop for PreviewDevice {
    fn drop(&mut self) {
        self.send(Command::Stop);
    }
}

/// The worker's side: the hidden page and how it is being shown.
struct Page {
    browser: BrowserHost,
    spec: DeviceSpec,
    shared: Arc<Mutex<Shared>>,
    layout: Layout,
    home: String,
    tab: u64,
    view: (u32, u32),
    visible: bool,
    /// The last picture as it came, to skip ones that did not change.
    last: String,
    /// Corrects the asked scale once the first picture shows what came back.
    scale_fix: f64,
}

impl Page {
    fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let said = self.browser.cdp(self.tab, method, &params, CALL)?;
        serde_json::from_str(&said).map_err(|e| format!("{method}: {e}"))
    }

    /// The screen in layout units as held now, and real pixels per unit.
    fn metrics(&self) -> (u32, u32, f64) {
        let screen = self.spec.screen(self.layout);
        let (w, h) = screen.points();
        (w.max(1), h.max(1), f64::from(screen.pixel_ratio))
    }

    /// Tells the page what device it is on.
    fn dress(&self) {
        let (width, height, ratio) = self.metrics();
        self.browser.park(self.tab, Some((width as i32, height as i32)));
        let _ = self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": width, "height": height, "deviceScaleFactor": ratio, "mobile": true,
                "screenWidth": width, "screenHeight": height,
                "screenOrientation": if self.layout.landscape {
                    json!({ "type": "landscapePrimary", "angle": 90 })
                } else {
                    json!({ "type": "portraitPrimary", "angle": 0 })
                },
            }),
        );
        let _ = self.call(
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": true, "maxTouchPoints": 5 }),
        );
        let platform = match self.spec.system {
            System::Ios => "iPhone",
            System::Ipados => "iPad",
            System::Android => "Linux armv81",
        };
        let _ = self.call(
            "Emulation.setUserAgentOverride",
            json!({ "userAgent": user_agent(&self.spec), "platform": platform }),
        );
        // The notch and the swipe bar's room, for pages that ask for it.
        // Turned, the top of the phone is on the left. Older engines do
        // not know this call; the page then sees no safe areas.
        let (top, bottom) = (self.spec.safe_top, self.spec.safe_bottom);
        let insets = if self.layout.alt {
            json!({})
        } else if self.layout.landscape {
            json!({ "left": top, "bottom": bottom.min(21) })
        } else {
            json!({ "top": top, "bottom": bottom })
        };
        let _ = self.call("Emulation.setSafeAreaInsetsOverride", json!({ "insets": insets }));
    }

    /// Runs until stopped. An error is why the page was lost.
    fn run(&mut self, inbox: &Receiver<Command>) -> Result<(), String> {
        self.tab = self
            .browser
            .open_hidden_tab(&self.home)
            .map_err(|blocked| format!("The preview could not open: {blocked}"))?;
        self.dress();
        lock(&self.shared).state = DeviceState::Running;
        loop {
            match inbox.recv_timeout(TICK) {
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // Everything that is waiting, then one picture.
            loop {
                match inbox.try_recv() {
                    Ok(Command::Stop) => return Ok(()),
                    Ok(command) => self.handle(command),
                    Err(_) => break,
                }
            }
            let Some(tab) = self.browser.tab(self.tab) else {
                return Err("The preview's page was closed.".into());
            };
            if let Some(why) = tab.error {
                return Err(format!("The preview could not start: {why}"));
            }
            lock(&self.shared).url = tab.url;
            if self.visible {
                self.picture();
            }
        }
    }

    fn close(&self) {
        if self.tab != 0 {
            self.browser.close_tab(self.tab);
        }
    }

    fn handle(&mut self, command: Command) {
        let (_, _, ratio) = self.metrics();
        // Device pixels to the page's own units.
        let at = |x: i32, y: i32| json!([{ "x": f64::from(x) / ratio, "y": f64::from(y) / ratio }]);
        let touch = |kind: &str, points: Value| {
            let _ = self
                .call("Input.dispatchTouchEvent", json!({ "type": kind, "touchPoints": points }));
        };
        match command {
            Command::Input(Input::Down { x, y }) => touch("touchStart", at(x, y)),
            Command::Input(Input::Move { x, y }) => touch("touchMove", at(x, y)),
            Command::Input(Input::Up { .. }) => touch("touchEnd", json!([])),
            Command::Input(Input::Key(Key::Back)) => self.browser.back(self.tab),
            Command::Input(Input::Key(Key::Home)) => {
                let _ = self.browser.navigate(self.tab, &self.home);
            }
            Command::Input(Input::Key(Key::Enter)) => {
                for kind in ["keyDown", "keyUp"] {
                    let _ = self.call(
                        "Input.dispatchKeyEvent",
                        json!({
                            "type": kind, "key": "Enter", "code": "Enter", "text": "\r",
                            "windowsVirtualKeyCode": 13,
                        }),
                    );
                }
            }
            Command::Input(Input::Key(_)) => {}
            Command::Input(Input::Text(text)) => {
                let _ = self.call("Input.insertText", json!({ "text": text }));
            }
            Command::View(width, height) => {
                if self.view != (width, height) {
                    self.view = (width, height);
                    self.last.clear();
                }
            }
            Command::Visible(visible) => {
                self.visible = visible;
                self.last.clear();
            }
            Command::Layout(layout) => {
                self.layout = layout;
                self.last.clear();
                self.scale_fix = 1.;
                self.dress();
            }
            Command::Open(url) => {
                let _ = self.browser.navigate(self.tab, &url);
            }
            Command::Reload => self.browser.reload(self.tab),
            Command::Screenshot(max_side, reply) => {
                let _ = reply.send(self.screenshot(max_side));
            }
            Command::Ui(reply) => {
                let _ = reply.send(self.ui());
            }
            Command::Set(name, value, reply) => {
                let _ = reply.send(self.set(&name, &value));
            }
            Command::Stop => {}
        }
    }

    /// One capture of the whole screen, `wide` pixels across.
    fn capture(&self, format: &str, wide: f64) -> Result<String, String> {
        let (width, height, ratio) = self.metrics();
        // The engine multiplies the clip's scale by the pixel ratio.
        let scale = (wide / (f64::from(width) * ratio) * self.scale_fix).clamp(0.02, 4.);
        let said = self.call(
            "Page.captureScreenshot",
            json!({
                "format": format, "quality": 72, "optimizeForSpeed": true,
                "clip": { "x": 0, "y": 0, "width": width, "height": height, "scale": scale },
            }),
        )?;
        said["data"].as_str().map(str::to_string).ok_or_else(|| "No picture came back.".into())
    }

    /// Reads the page's picture into the shared frame, when it changed.
    fn picture(&mut self) {
        let (width, _, ratio) = self.metrics();
        let full = f64::from(width) * ratio;
        let wide = if self.view.0 == 0 { full } else { f64::from(self.view.0).min(full) };
        let Ok(data) = self.capture("jpeg", wide) else { return };
        if data == self.last {
            return;
        }
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&data) else { return };
        let Ok(picture) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        else {
            return;
        };
        let picture = picture.into_rgba8();
        // If the engine scaled differently than assumed, ask right next time.
        let got = f64::from(picture.width());
        if (got - wide).abs() > wide * 0.03 && got > 0. {
            self.scale_fix *= wide / got;
            return;
        }
        self.last = data;
        let (w, h) = picture.dimensions();
        let mut bgra = picture.into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let mut shared = lock(&self.shared);
        shared.seq += 1;
        shared.frame = Some(Frame { width: w, height: h, bgra, seq: shared.seq });
    }

    /// Tells the page the system is in dark mode, or where it is.
    fn set(&self, name: &str, value: &str) -> Result<String, String> {
        match name {
            "dark" => {
                let dark = matches!(value, "on" | "true" | "yes" | "dark");
                self.call(
                    "Emulation.setEmulatedMedia",
                    json!({ "features": [{
                        "name": "prefers-color-scheme",
                        "value": if dark { "dark" } else { "light" },
                    }] }),
                )?;
                Ok(format!("The page is told dark mode is {}.", if dark { "on" } else { "off" }))
            }
            "location" => {
                let (lat, lon) = bhippi_mobile::parse_location(value)?;
                self.call(
                    "Emulation.setGeolocationOverride",
                    json!({ "latitude": lat, "longitude": lon, "accuracy": 20 }),
                )?;
                Ok(format!("The page is told it is at {lat}, {lon}."))
            }
            _ => Err("A layout preview can change `dark` and `location` only.".into()),
        }
    }

    fn screenshot(&self, max_side: u32) -> Result<Screenshot, String> {
        let (width, height, ratio) = self.metrics();
        let (full_w, full_h) = (f64::from(width) * ratio, f64::from(height) * ratio);
        let scale = (f64::from(max_side.max(1)) / full_w.max(full_h)).min(1.);
        let data = self.capture("png", full_w * scale)?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(&data)
            .map_err(|e| format!("The picture could not be read: {e}"))?;
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(&png))
            .with_guessed_format()
            .ok()
            .and_then(|reader| reader.into_dimensions().ok())
            .ok_or("The picture could not be read.")?;
        Ok(Screenshot { width, height, png })
    }

    /// What is on the page, as the same nodes Android's screen dump gives.
    fn ui(&self) -> Result<Vec<UiNode>, String> {
        let said = self.browser.eval(self.tab, UI_SCRIPT, CALL)?;
        // The script's answer is a JSON string holding JSON.
        let text: String = serde_json::from_str(&said).map_err(|e| e.to_string())?;
        let list: Vec<Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let (_, _, ratio) = self.metrics();
        let px = |v: &Value| (v.as_f64().unwrap_or(0.) * ratio).round() as i32;
        Ok(list
            .iter()
            .map(|node| {
                let word = |key: &str| node[key].as_str().unwrap_or_default().to_string();
                let yes = |key: &str| node[key].as_bool().unwrap_or(false);
                UiNode {
                    class: word("tag"),
                    text: word("text"),
                    label: word("label"),
                    id: word("id"),
                    bounds: (px(&node["l"]), px(&node["t"]), px(&node["r"]), px(&node["b"])),
                    clickable: yes("click"),
                    scrollable: false,
                    checked: yes("checked"),
                    focused: yes("focused"),
                    password: yes("password"),
                    enabled: !yes("disabled"),
                }
            })
            .collect())
    }
}

/// Lists what can be read or pressed on the page that is on screen now.
/// Passwords are never read.
const UI_SCRIPT: &str = r#"(() => {
  const out = [];
  const press = 'a,button,input,select,textarea,summary,[role=button],[role=link],[role=tab],[role=checkbox],[onclick],[tabindex]';
  const read = 'h1,h2,h3,h4,h5,h6,p,li,label,td,th,figcaption,[role=heading]';
  const seen = new Set();
  for (const el of document.querySelectorAll(press + ',' + read)) {
    if (out.length >= 150) break;
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) continue;
    const style = getComputedStyle(el);
    if (style.visibility === 'hidden' || style.display === 'none') continue;
    const click = el.matches(press);
    const password = el.type === 'password';
    let text = '';
    if (el.matches('input,textarea,select')) text = password ? '' : (el.value || el.placeholder || '');
    else text = (el.innerText || '').trim().replace(/\s+/g, ' ');
    if (!click && (!text || [...seen].some(p => p.contains(el)))) continue;
    if (click) seen.add(el);
    out.push({
      tag: el.tagName.toLowerCase(), text: text.slice(0, 120),
      label: el.getAttribute('aria-label') || el.getAttribute('alt') || el.getAttribute('title') || '',
      id: el.id || '', l: r.left, t: r.top, r: r.right, b: r.bottom, click,
      checked: !!el.checked, focused: document.activeElement === el, password,
      disabled: !!el.disabled,
    });
  }
  return JSON.stringify(out);
})()"#;

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_mobile::find;

    #[test]
    fn each_kind_of_device_names_its_own_browser() {
        let agent = |id: &str| user_agent(find(id).unwrap());
        assert!(agent("iphone-15").contains("iPhone;") && agent("iphone-15").contains("Safari"));
        assert!(agent("ipad-air-11").contains("iPad;"));
        let pixel = agent("pixel-8");
        assert!(pixel.contains("Android") && pixel.contains("Pixel 8") && pixel.contains("Mobile"));
        // An Android tablet's browser does not call itself Mobile.
        assert!(!agent("pixel-tablet").contains("Mobile"));
        // The first page is one the browser's own rules let through.
        assert!(welcome_page().starts_with("data:text/html"));
    }
}
