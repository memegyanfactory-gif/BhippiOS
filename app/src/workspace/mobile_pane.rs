//! The Mobile pane: a phone or tablet beside the chat, for building mobile
//! apps (docs/mobile-dev-plan.md). Not Phone mode, which is using Bhippi
//! *from* a phone.
//!
//! So far the pane shows the built-in test device from `bhippi-mobile` (a
//! drawn screen that reacts to touches) as any model in the catalogue,
//! upright or on its side, folded or open, so the frame painting, the
//! pointer mapping and the layout are real before any emulator exists. The
//! device body, its camera hole or notch and its swipe bar are drawn here;
//! the screen is a picture the device hands over only when it changed,
//! painted as a GPUI image whose old texture is freed on the next draw
//! (measured in the plan, section 18.1).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_mobile::{
    Cutout, DeviceSpec, DeviceState, Fit, Group, Input, Key, Layout, Rect, Screen, Shape, catalog,
    find, search,
};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_ui::theme::{
    BUTTON_H, FONT_MONO, FONT_UI, ICON_SM, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
    STATUS_DOT, TEXT_META, TEXT_UI, Theme, active_theme,
};
use gpui::{
    AnyElement, AppContext as _, Bounds, Context, Corners, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, RenderImage, Rgba, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div, fill, point,
    prelude::FluentBuilder as _, px, rgb, rgba, size,
};

use super::Workspace;
use crate::mobile::{Engine, Mobile, RunView, SetupView, custom_from, parse_custom, setup_prompt};
use crate::prefs;

/// How often the device is asked for a new picture.
const FRAMES_PER_SECOND: u64 = 30;
/// Space kept clear around the device, in pane units.
const MARGIN: f32 = 30.;
const PICKER_W: f32 = 340.;
const PICKER_LIST_H: f32 = 380.;
/// A click this soon after the picker closed is the click that closed it.
const SAME_CLICK: Duration = Duration::from_millis(250);
/// With no draw for this long the pane is hidden (closed, behind another
/// tab, its window minimised) and the device may stop sending pictures.
const HIDDEN_AFTER: Duration = Duration::from_millis(2500);
/// While nothing is drawn, a redraw is asked for this often: it happens
/// only if the pane is in fact showing.
const PROBE_EVERY: Duration = Duration::from_secs(1);
/// A new size is asked of the device once the pane has held it this long,
/// so dragging a divider does not restart the stream at every step.
const SIZE_SETTLES: Duration = Duration::from_millis(150);
/// The smoke run's page: says what device the page believes it is on.
const PREVIEW_DEMO: &str = "<!doctype html><meta name=viewport content='width=device-width,\
initial-scale=1,viewport-fit=cover'><body style='margin:0;font:15px system-ui;background:#0b6;\
color:#fff'><div style='background:#063;padding:env(safe-area-inset-top,0px) 16px 8px'>\
<b>Header under the status bar</b></div><div style='padding:16px;line-height:1.6'>\
<h2 id=size></h2><p id=more></p><button style='font:inherit;padding:10px 16px' \
onclick=\"this.textContent='Tapped'\">Tap me</button><input placeholder='Type here' \
style='font:inherit;padding:8px;margin-top:10px;width:80%'></div>\
<div style='position:fixed;left:0;right:0;bottom:0;background:#063;padding:10px 16px \
calc(10px + env(safe-area-inset-bottom,0px))'>Tab bar above the swipe bar</div>\
<script>size.textContent=innerWidth+' x '+innerHeight+' @'+devicePixelRatio;\
more.textContent=(navigator.maxTouchPoints>0?'touch, ':'no touch, ')+\
navigator.userAgent.split(') ')[0]+')'</script>";

/// Another model shown beside the main one, to compare layouts.
struct Extra {
    host: bhippi_mobile::MobileHost,
    frame: Option<Arc<RenderImage>>,
    placed: Rc<Cell<Option<(Fit, f32)>>>,
    asked: (u32, u32),
}

/// The models compared with the one showing: a small phone, a large
/// phone and a tablet, leaving out the one already on screen.
const COMPARE_WITH: [&str; 4] = ["iphone-17", "pixel-9", "ipad-air-11", "galaxy-s25"];

/// Something to save: bytes in hand, or a finished file waiting in the
/// temporary folder.
enum Saved {
    Bytes(Vec<u8>),
    File(std::path::PathBuf),
}

/// Seconds since 1970, for file names that do not clash.
fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the drawer under the phone is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Info {
    /// Waiting for the phone to answer.
    Loading(&'static str),
    /// The apps installed on the phone, or why they could not be listed.
    Apps(Result<Vec<String>, String>),
    Logs(Result<String, String>),
    /// One line: a screenshot was saved, or something failed.
    Note(String),
}

/// How large the device is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zoom {
    /// As large as the pane allows.
    Fit,
    /// A percentage of real layout size: at 100 one layout unit of the
    /// device is one unit of the pane. Never larger than the pane allows.
    Percent(u32),
}

impl Zoom {
    const ALL: [Self; 4] = [Self::Fit, Self::Percent(100), Self::Percent(75), Self::Percent(50)];

    fn label(self) -> String {
        match self {
            Self::Fit => "Fit".into(),
            Self::Percent(p) => format!("{p}%"),
        }
    }

    fn as_setting(self) -> String {
        match self {
            Self::Fit => "fit".into(),
            Self::Percent(p) => p.to_string(),
        }
    }

    fn from_setting(text: &str) -> Self {
        let percent = text.trim().parse().ok().map(Self::Percent);
        percent.filter(|z| Self::ALL.contains(z)).unwrap_or(Self::Fit)
    }

    #[cfg(test)]
    fn next(self) -> Self {
        let at = Self::ALL.iter().position(|z| *z == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// Pane units per device pixel, or `None` to fit.
    fn scale(self, pixel_ratio: f32) -> Option<f32> {
        match self {
            Self::Fit => None,
            Self::Percent(p) => Some(p as f32 / 100. / pixel_ratio.max(0.1)),
        }
    }
}

/// Starred ids as saved, dropping ones no longer in the catalogue.
fn parse_favorites(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in text.split(',').map(str::trim) {
        if find(id).is_some() && !ids.iter().any(|known| known == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

pub struct MobilePane {
    store: SharedStore,
    /// The phone, shared with the agents' tools.
    mobile: Mobile,
    /// Which device the picture on screen belongs to (see `Inner::generation`).
    generation: u64,
    /// The state last drawn, to redraw when the device changes it.
    drawn_state: DeviceState,
    /// Whether the "an agent is using the phone" note is showing.
    agent_shown: (Option<String>, bool, Option<(i32, i32)>),
    /// The folder of the chat in front: what Run builds.
    folder: Option<std::path::PathBuf>,
    /// The run as last drawn, and why the last Run press could not start.
    run_drawn: Option<RunView>,
    run_error: Option<String>,
    /// The run's output is showing.
    log_open: bool,
    /// The More menu is open.
    more_open: bool,
    /// Apps, logs or a note, in a drawer under the phone.
    info: Option<Info>,
    /// Other models shown beside the main one (the preview's compare view).
    extras: Vec<Extra>,
    /// The user's own phones connected now (read when the picker opens).
    phones: Vec<bhippi_mobile::Phone>,
    /// The seconds recorded so far, as last drawn.
    recording_shown: Option<u64>,
    /// Dark mode as last asked for from the side strip.
    dark_asked: bool,
    /// The preview's address box, and the address it was last given by
    /// the page (so typing is not overwritten while the page stays put).
    address: Entity<TextInput>,
    address_seen: String,
    /// Setup is showing in place of the phone, as last drawn.
    setup_open: bool,
    setup_drawn: Option<SetupView>,
    /// Google's licence text is showing, waiting for Accept.
    license_open: bool,
    /// "Copied" is shown on the prompt button until then.
    copied_until: Option<Instant>,
    /// When the stage was last drawn, and when a redraw was last asked
    /// for to find out whether the pane is showing.
    painted: Rc<Cell<Instant>>,
    probed: Instant,
    /// The size the pane shows the screen at, since when, and the size
    /// last asked of the device.
    view_seen: ((u32, u32), Instant),
    view_asked: (u32, u32),
    /// The picture on screen.
    frame: Option<Arc<RenderImage>>,
    /// Pictures no longer shown, whose textures the next draw frees.
    stale: Vec<Arc<RenderImage>>,
    /// Where the device was last painted, and the window's pixels per
    /// unit, so pointer positions can be turned into device pixels.
    placed: Rc<Cell<Option<(Fit, f32)>>>,
    /// A finger (the left button) is down on the screen.
    touching: bool,
    zoom: Zoom,
    favorites: Vec<String>,
    picker_open: bool,
    picker_closed: Option<Instant>,
    search: Entity<TextInput>,
    /// The custom size's boxes are showing.
    custom_open: bool,
    /// Width, height, pixel ratio.
    custom: [Entity<TextInput>; 3],
    custom_error: bool,
    /// The smoke run's sheet of every model, turned (`true`) or upright.
    sheet: Option<bool>,
    _poll: Task<()>,
    _quit: gpui::Subscription,
}

impl MobilePane {
    pub fn new(store: SharedStore, cx: &mut Context<Self>) -> Self {
        let custom_saved = prefs::get(&store, prefs::MOBILE_CUSTOM_KEY);
        let favorites = prefs::get(&store, prefs::MOBILE_FAVORITES_KEY)
            .map(|text| parse_favorites(&text))
            .unwrap_or_default();
        let zoom = prefs::get(&store, prefs::MOBILE_ZOOM_KEY)
            .map_or(Zoom::Fit, |text| Zoom::from_setting(&text));

        let field = |placeholder: &'static str, text: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                input.set_max_lines(1, cx);
                input.set_text(text, cx);
                input
            })
        };
        let search = field("Search devices", String::new(), cx);
        cx.subscribe(&search, |this, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Changed => cx.notify(),
            // Enter takes the first match.
            TextInputEvent::Submit(query) => {
                if let Some(first) = bhippi_mobile::search(query).first() {
                    this.select((*first).clone(), true, cx);
                }
            }
            TextInputEvent::PasteImage { .. } => {}
        })
        .detach();
        let address = field("Address of your app, e.g. localhost:5173", String::new(), cx);
        cx.subscribe(&address, |this, _, event: &TextInputEvent, cx| {
            if let TextInputEvent::Submit(link) = event {
                this.open_address(link.clone(), cx);
            }
        })
        .detach();
        let typed = custom_saved.as_deref().and_then(parse_custom);
        let number = |pick: fn(&DeviceSpec) -> String| typed.as_ref().map(pick).unwrap_or_default();
        let custom = [
            field("Width", number(|d| d.width.to_string()), cx),
            field("Height", number(|d| d.height.to_string()), cx),
            field("Ratio", number(|d| d.pixel_ratio.to_string()), cx),
        ];
        for input in &custom {
            cx.subscribe(input, |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => {
                    this.custom_error = false;
                    cx.notify();
                }
                TextInputEvent::Submit(_) => this.use_custom(cx),
                TextInputEvent::PasteImage { .. } => {}
            })
            .detach();
        }

        let poll = cx.spawn(async move |this, cx| {
            let wait = Duration::from_millis(1000 / FRAMES_PER_SECOND);
            loop {
                cx.background_executor().timer(wait).await;
                if this.update(cx, |pane, cx| pane.poll(cx)).is_err() {
                    break;
                }
            }
        });
        // Opening the pane is what gives chats the phone tools.
        if prefs::get(&store, prefs::MOBILE_USED_KEY).is_none() {
            let _ = prefs::set(&store, prefs::MOBILE_USED_KEY, "1");
        }
        let mobile = crate::mobile::shared(&store);
        // A running Android device saves its state before the app goes.
        let quit = cx.on_app_quit(|this, _| {
            this.mobile.lock().shut_down();
            async {}
        });
        let (drawn_state, generation) = {
            let inner = mobile.lock();
            (inner.host.state(), inner.generation)
        };
        Self {
            store,
            drawn_state,
            agent_shown: (None, false, None),
            folder: None,
            run_drawn: None,
            run_error: None,
            log_open: false,
            more_open: false,
            info: None,
            extras: Vec::new(),
            phones: Vec::new(),
            recording_shown: None,
            dark_asked: false,
            address,
            address_seen: String::new(),
            setup_open: false,
            setup_drawn: None,
            license_open: false,
            copied_until: None,
            mobile,
            generation,
            painted: Rc::new(Cell::new(Instant::now())),
            probed: Instant::now(),
            view_seen: ((0, 0), Instant::now()),
            view_asked: (0, 0),
            frame: None,
            stale: Vec::new(),
            placed: Rc::new(Cell::new(None)),
            touching: false,
            zoom,
            favorites,
            picker_open: false,
            picker_closed: None,
            search,
            custom_open: false,
            custom,
            custom_error: false,
            sheet: None,
            _poll: poll,
            _quit: quit,
        }
    }

    /// Does `work` (something that waits on the phone) off the UI thread
    /// and shows what it gives in the drawer.
    fn load_info(
        &mut self,
        what: &'static str,
        work: impl FnOnce(Mobile) -> Info + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.info = Some(Info::Loading(what));
        let mobile = self.mobile.clone();
        let task = cx.background_executor().spawn(async move { work(mobile) });
        cx.spawn(async move |this, cx| {
            let info = task.await;
            let _ = this.update(cx, |this, cx| {
                this.info = Some(info);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_apps(&mut self, cx: &mut Context<Self>) {
        use bhippi_mcp::mobile::MobileOps as _;
        self.load_info(
            "Reading the apps…",
            |mobile| {
                Info::Apps(mobile.app(crate::mobile::USER, "list", "").map(|said| {
                    said.lines().filter(|l| l.contains('.')).map(str::to_string).collect()
                }))
            },
            cx,
        );
    }

    fn show_logs(&mut self, cx: &mut Context<Self>) {
        use bhippi_mcp::mobile::MobileOps as _;
        self.load_info("Reading the log…", |mobile| Info::Logs(mobile.logs(None, 120)), cx);
    }

    /// Open, stop or uninstall an app, then list the apps again.
    fn app_action(&mut self, action: &'static str, id: String, cx: &mut Context<Self>) {
        use bhippi_mcp::mobile::MobileOps as _;
        self.load_info(
            "Working…",
            move |mobile| match mobile.app(crate::mobile::USER, action, &id) {
                Err(why) => Info::Note(why),
                Ok(_) => Info::Apps(mobile.app(crate::mobile::USER, "list", "").map(|said| {
                    said.lines().filter(|l| l.contains('.')).map(str::to_string).collect()
                })),
            },
            cx,
        );
    }

    /// Asks where to save (a normal Save dialog, starting in the folder
    /// used last time), then writes the file there.
    fn save_as(&mut self, saved: Saved, name: String, cx: &mut Context<Self>) {
        let folder = prefs::get(&self.store, prefs::MOBILE_SAVE_DIR_KEY)
            .map(std::path::PathBuf::from)
            .filter(|dir| dir.is_dir())
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|home| std::path::PathBuf::from(home).join("Pictures"))
            })
            .unwrap_or_default();
        let asked = bhippi_ui::outside::prompt_for_new_path(cx, &folder, Some(&name));
        let store = self.store.clone();
        cx.spawn(async move |this, cx| {
            let chosen = asked.await.ok().and_then(Result::ok).flatten();
            let note = match chosen {
                None => {
                    // Not saved: a recording's temporary file is not kept.
                    if let Saved::File(temp) = &saved {
                        let _ = std::fs::remove_file(temp);
                    }
                    "Not saved.".to_string()
                }
                Some(mut path) => {
                    // The dialog may give the name without its ending.
                    let ending = std::path::Path::new(&name).extension().map(|e| e.to_owned());
                    if path.extension().is_none()
                        && let Some(ending) = ending
                    {
                        path.set_extension(ending);
                    }
                    let target = path.clone();
                    let written = cx
                        .background_executor()
                        .spawn(async move {
                            match saved {
                                Saved::Bytes(bytes) => std::fs::write(&target, bytes),
                                // Another drive cannot be renamed onto: copy, then tidy.
                                Saved::File(temp) => {
                                    std::fs::rename(&temp, &target).or_else(|_| {
                                        std::fs::copy(&temp, &target)
                                            .map(|_| drop(std::fs::remove_file(&temp)))
                                    })
                                }
                            }
                        })
                        .await;
                    match written {
                        Ok(()) => {
                            if let Some(dir) = path.parent() {
                                let _ = prefs::set(
                                    &store,
                                    prefs::MOBILE_SAVE_DIR_KEY,
                                    &dir.to_string_lossy(),
                                );
                            }
                            format!("Saved {}", path.display())
                        }
                        Err(why) => format!("Could not save there: {why}"),
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.info = Some(Info::Note(note));
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes a picture of the phone's screen at full size, then asks
    /// where to save it.
    fn save_screenshot(&mut self, cx: &mut Context<Self>) {
        self.info = Some(Info::Loading("Taking a screenshot…"));
        let mobile = self.mobile.clone();
        let task = cx.background_executor().spawn(async move { mobile.capture() });
        cx.spawn(async move |this, cx| {
            let taken = task.await;
            let _ = this.update(cx, |this, cx| match taken {
                Ok(png) => {
                    this.info = None;
                    this.save_as(Saved::Bytes(png), format!("phone-{}.png", stamp()), cx);
                    cx.notify();
                }
                Err(why) => {
                    this.info = Some(Info::Note(format!("No screenshot: {why}")));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Starts recording the screen, or stops and asks where to save it.
    fn toggle_recording(&mut self, cx: &mut Context<Self>) {
        if self.mobile.recording().is_none() {
            if let Err(why) = self.mobile.record_start() {
                self.info = Some(Info::Note(format!("Could not record: {why}")));
            }
            cx.notify();
            return;
        }
        self.info = Some(Info::Loading("Finishing the recording…"));
        let mobile = self.mobile.clone();
        let task = cx.background_executor().spawn(async move { mobile.record_stop() });
        cx.spawn(async move |this, cx| {
            let made = task.await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(file) => {
                    this.info = None;
                    let ending =
                        file.extension().map_or("gif".into(), |e| e.to_string_lossy().into_owned());
                    this.save_as(Saved::File(file), format!("phone-{}.{ending}", stamp()), cx);
                    cx.notify();
                }
                Err(why) => {
                    this.info = Some(Info::Note(why));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The drawer: apps with their buttons, the log, or a note.
    fn render_info(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let info = self.info.clone()?;
        let small = |text: String, colour: Rgba| {
            div().text_size(px(TEXT_META)).text_color(colour).child(text)
        };
        let link = |id: SharedString, text: &'static str| {
            div()
                .id(id)
                .flex_none()
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .hover(|s| s.bg(theme.bg_active))
                .child(text)
        };
        let body = match info {
            Info::Loading(what) => small(what.to_string(), theme.text_muted).into_any_element(),
            Info::Note(text) => small(text, theme.text).into_any_element(),
            Info::Logs(Err(why)) | Info::Apps(Err(why)) => {
                small(why, theme.danger).into_any_element()
            }
            Info::Logs(Ok(text)) => div()
                .font_family(FONT_MONO)
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .children(
                    text.lines().map(|line| div().child(line.to_string())).collect::<Vec<_>>(),
                )
                .into_any_element(),
            Info::Apps(Ok(apps)) if apps.is_empty() => {
                small("No apps have been installed on this phone yet.".into(), theme.text_muted)
                    .into_any_element()
            }
            Info::Apps(Ok(apps)) => div()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .children(apps.into_iter().map(|id| {
                    let act = |action: &'static str, label: &'static str| {
                        let app = id.clone();
                        link(SharedString::from(format!("mobile-app-{action}-{id}")), label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.app_action(action, app.clone(), cx);
                            }))
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text)
                                .child(id.clone()),
                        )
                        .child(act("launch", "Open"))
                        .child(act("stop", "Stop"))
                        .child(act("uninstall", "Uninstall"))
                }))
                .into_any_element(),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .border_t_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .px(px(SPACE_LG))
                        .pt(px(SPACE_SM))
                        .child(
                            link("mobile-info-apps".into(), "Apps")
                                .on_click(cx.listener(|this, _, _, cx| this.show_apps(cx))),
                        )
                        .child(
                            link("mobile-info-logs".into(), "Logs")
                                .on_click(cx.listener(|this, _, _, cx| this.show_logs(cx))),
                        )
                        .child(div().flex_1())
                        .child(link("mobile-info-close".into(), "Close").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.info = None;
                                cx.notify();
                            },
                        ))),
                )
                .child(
                    div()
                        .id("mobile-info")
                        .max_h(px(170.))
                        .overflow_y_scroll()
                        .px(px(SPACE_LG))
                        .py(px(SPACE_SM))
                        .child(body),
                )
                .into_any_element(),
        )
    }

    /// Shows two more models beside this one, on the same address, or
    /// goes back to one.
    fn toggle_compare(&mut self, cx: &mut Context<Self>) {
        if !self.extras.is_empty() {
            for extra in self.extras.drain(..) {
                self.stale.extend(extra.frame);
            }
            self.forget_picture();
            cx.notify();
            return;
        }
        let (shown, url) = {
            let inner = self.mobile.lock();
            (inner.host.spec().id, inner.host.url().filter(|u| !u.starts_with("data:")))
        };
        for id in COMPARE_WITH.iter().filter(|id| **id != shown).take(2) {
            let Some(spec) = find(id) else { continue };
            if let Some(host) = self.mobile.extra_preview(spec.clone(), url.clone()) {
                self.extras.push(Extra {
                    host,
                    frame: None,
                    placed: Rc::new(Cell::new(None)),
                    asked: (0, 0),
                });
            }
        }
        self.forget_picture();
        cx.notify();
    }

    /// The compare view: the main model and the others in a row, each
    /// under its name. Looking only; touch goes back to one model.
    fn render_compare(&self, theme: &Theme) -> impl IntoElement + use<> {
        let dark = theme.is_dark();
        let cell = |name: String,
                    screen: Screen,
                    frame: Option<Arc<RenderImage>>,
                    placed: Rc<Cell<Option<(Fit, f32)>>>,
                    painted: Option<Rc<Cell<Instant>>>| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let fit = fit_in(bounds, &screen, 14., None);
                            placed.set(Some((fit, window.scale_factor())));
                            if let Some(painted) = &painted {
                                painted.set(Instant::now());
                            }
                            paint_device(&fit, &screen, frame, rgb(0x000000), dark, window);
                        },
                    )
                    .flex_1()
                    .w_full(),
                )
                .child(
                    div()
                        .flex_none()
                        .pb(px(SPACE_SM))
                        .text_center()
                        .truncate()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(name),
                )
        };
        let (name, screen) = {
            let inner = self.mobile.lock();
            (inner.host.spec().name.to_string(), inner.host.screen())
        };
        let mut row = div().flex().flex_1().min_h_0().child(cell(
            name,
            screen,
            self.frame.clone(),
            self.placed.clone(),
            Some(self.painted.clone()),
        ));
        for extra in &self.extras {
            row = row.child(cell(
                extra.host.spec().name.to_string(),
                extra.host.screen(),
                extra.frame.clone(),
                extra.placed.clone(),
                None,
            ));
        }
        row
    }

    /// Switches the device between light and dark, off the UI thread.
    fn toggle_dark(&mut self, cx: &mut Context<Self>) {
        use bhippi_mcp::mobile::MobileOps as _;
        self.dark_asked = !self.dark_asked;
        let value = if self.dark_asked { "on" } else { "off" };
        let mobile = self.mobile.clone();
        let task = cx
            .background_executor()
            .spawn(async move { mobile.set(crate::mobile::USER, "dark", value) });
        cx.spawn(async move |this, cx| {
            if let Err(why) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.dark_asked = !this.dark_asked;
                    this.info = Some(Info::Note(why));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// The strip beside the device: the buttons on a phone's edge and the
    /// two panels pulled down from its top, plus light and dark.
    fn render_side_strip(
        &self,
        android: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let button = |id: &'static str, glyph: Icon, lit: bool, tip: &'static str| {
            let colour = if lit { theme.accent_green } else { theme.text_muted };
            let (hover_bg, hover_text) = (theme.bg_active, theme.text);
            div()
                .id(id)
                .group(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(30.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .child(
                    icon(glyph)
                        .size(px(16.))
                        .text_color(colour)
                        .when(!lit, |i| i.group_hover(id, move |s| s.text_color(hover_text))),
                )
                .tooltip(kit::tooltip(tip))
        };
        let key =
            |id: &'static str, glyph: Icon, tip: &'static str, key: Key, cx: &mut Context<Self>| {
                button(id, glyph, false, tip)
                    .on_click(cx.listener(move |this, _, _, cx| this.key(key, cx)))
            };
        let mut strip = div()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(12.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_md();
        if android {
            strip = strip
                .child(key(
                    "mobile-side-power",
                    Icon::Lock,
                    "Lock or wake (power button)",
                    Key::Power,
                    cx,
                ))
                .child(key("mobile-side-up", Icon::VolumeUp, "Volume up", Key::VolumeUp, cx))
                .child(key(
                    "mobile-side-down",
                    Icon::VolumeDown,
                    "Volume down",
                    Key::VolumeDown,
                    cx,
                ))
                .child(div().h(px(1.)).mx(px(4.)).my(px(2.)).bg(theme.border))
                .child(key("mobile-side-bell", Icon::Bell, "Notifications", Key::Notifications, cx))
                .child(key(
                    "mobile-side-quick",
                    Icon::Settings,
                    "Quick settings",
                    Key::QuickSettings,
                    cx,
                ));
        }
        strip = strip.child(
            button(
                "mobile-side-dark",
                if self.dark_asked { Icon::Sun } else { Icon::Moon },
                self.dark_asked,
                if self.dark_asked { "Switch to light mode" } else { "Switch to dark mode" },
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_dark(cx))),
        );
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(SPACE_SM))
            .flex()
            .flex_col()
            .justify_center()
            .child(strip)
    }

    /// Looks for the user's own phones, off the UI thread.
    fn find_phones(&mut self, cx: &mut Context<Self>) {
        let Some(adb) = self.mobile.lock().adb_exe() else { return };
        let task = cx.background_executor().spawn(async move { bhippi_mobile::phones(&adb) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.phones != found {
                    this.phones = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Shows a connected phone in the pane.
    fn pick_phone(&mut self, phone: bhippi_mobile::Phone, cx: &mut Context<Self>) {
        self.close_picker(cx);
        self.info = Some(Info::Loading("Connecting to the phone…"));
        let mobile = self.mobile.clone();
        let task = cx.background_executor().spawn(async move { mobile.select_phone(&phone) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |this, cx| {
                this.info = done.err().map(Info::Note);
                this.forget_picture();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows the typed address in the preview.
    fn open_address(&mut self, link: String, cx: &mut Context<Self>) {
        if link.trim().is_empty() {
            return;
        }
        if let Err(why) = self.mobile.lock().open_url(&link) {
            self.run_error = Some(why);
            self.log_open = true;
        } else {
            self.run_error = None;
        }
        cx.notify();
    }

    /// The preview's address box and Reload.
    fn render_address(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .px(px(SPACE_LG))
            .py(px(SPACE_SM))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(BUTTON_H))
                    .px(px(SPACE_MD))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(TEXT_UI))
                    .child(icon(Icon::Globe).size(px(ICON_SM)).text_color(theme.text_faint))
                    .child(div().flex_1().min_w_0().child(self.address.clone())),
            )
            .child(
                kit::icon_button_sm("mobile-reload", Icon::Refresh, theme)
                    .tooltip(kit::tooltip("Reload"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.mobile.lock().host.reload();
                        cx.notify();
                    })),
            )
    }

    /// Shows or hides setup. Showing it asks the vendors what is on offer.
    fn toggle_setup(&mut self, cx: &mut Context<Self>) {
        self.setup_open = !self.setup_open;
        self.license_open = false;
        if self.setup_open {
            self.mobile.setup_ask();
            self.setup_drawn = Some(self.mobile.setup_view());
        }
        self.forget_picture();
        cx.notify();
    }

    /// Install: everything missing. Android packages show Google's
    /// licence first, unless the user accepted it before.
    fn install_missing(&mut self, cx: &mut Context<Self>) {
        let view = self.mobile.setup_view();
        // Flutter is large and only some projects need it: it has a
        // button of its own.
        let missing: Vec<_> = view.missing().into_iter().filter(|i| !i.optional()).collect();
        if missing.iter().any(|item| item.android()) && !view.license_accepted {
            self.license_open = true;
        } else {
            let _ = self.mobile.setup_start(&missing);
        }
        cx.notify();
    }

    /// The user pressed Accept on the licence: remember it and install.
    fn accept_and_install(&mut self, cx: &mut Context<Self>) {
        self.mobile.accept_license();
        self.license_open = false;
        let missing = self.mobile.setup_view().missing();
        let _ = self.mobile.setup_start(&missing);
        cx.notify();
    }

    fn copy_prompt(&mut self, cx: &mut Context<Self>) {
        let prompt = setup_prompt(&self.mobile.setup_view());
        bhippi_ui::outside::copy(cx, gpui::ClipboardItem::new_string(prompt));
        self.copied_until = Some(Instant::now() + Duration::from_secs(2));
        cx.notify();
    }

    /// Setup: what Android needs on this PC, what is there, and Install.
    fn render_setup(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        use bhippi_mobile::toolchain::{Phase, size_text};
        let Some(view) = self.setup_drawn.clone() else { return div().flex_1().into_any_element() };
        let missing: Vec<_> = view.missing().into_iter().filter(|i| !i.optional()).collect();
        let small =
            |text: String| div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text);
        let mut list = div().flex().flex_col().gap(px(SPACE_MD));
        for row in &view.rows {
            let (state, colour) = match (&row.phase, row.installed, &row.offered) {
                (Some(Phase::Downloading { done, total }), ..) => (
                    format!(
                        "Downloading {}% of {}",
                        done * 100 / (*total).max(1),
                        size_text(*total)
                    ),
                    theme.warn,
                ),
                (Some(Phase::Checking), ..) => ("Checking the download".into(), theme.warn),
                (Some(Phase::Unpacking), ..) => ("Unpacking".into(), theme.warn),
                (None, true, _) => ("Installed".into(), theme.accent_green),
                (None, false, Some((_, size))) if row.item.optional() => {
                    (format!("Optional · {}", size_text(*size)), theme.text_muted)
                }
                (None, false, Some((_, size))) => {
                    (format!("Missing · {}", size_text(*size)), theme.text)
                }
                (None, false, None) => ("Missing".into(), theme.text),
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text)
                                    .child(row.item.label()),
                            )
                            .child(small(row.item.why().to_string())),
                    )
                    .child(
                        div().flex_none().text_size(px(TEXT_META)).text_color(colour).child(state),
                    )
                    // Something optional is installed by its own button.
                    .when(
                        row.item.optional()
                            && !row.installed
                            && row.phase.is_none()
                            && row.offered.is_some()
                            && !view.installing,
                        |line| {
                            let item = row.item;
                            line.child(
                                kit::outline_button(
                                    SharedString::from(format!("mobile-setup-one-{}", item.key())),
                                    None,
                                    "Install",
                                    theme,
                                )
                                .h(px(24.))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let _ = this.mobile.setup_start(&[item]);
                                        cx.notify();
                                    },
                                )),
                            )
                        },
                    ),
            );
        }
        // Fast emulation is Windows' to switch on; Bhippi can only say.
        if let Some(fast) = &view.fast {
            let (state, colour, detail) = match fast {
                Ok(said) => ("Ready", theme.accent_green, said.clone()),
                Err(why) => (
                    "Needs you",
                    theme.danger,
                    format!(
                        "{why} Turn on \"Windows Hypervisor Platform\" in Windows Features (it asks \
                         for an administrator and a restart). Bhippi cannot do this for you."
                    ),
                ),
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text)
                                    .child("Fast emulation"),
                            )
                            .child(small(detail)),
                    )
                    .child(
                        div().flex_none().text_size(px(TEXT_META)).text_color(colour).child(state),
                    ),
            );
        }

        let footer = if view.installing {
            "Installing. You can keep working; closing Bhippi carries on next time.".to_string()
        } else if missing.is_empty() {
            "Everything is installed.".to_string()
        } else if view.asking {
            "Asking Google and Adoptium what is on offer…".to_string()
        } else {
            match view.download {
                Some(bytes) => format!(
                    "Install downloads {} from Google and Adoptium into {}. Unpacked it takes \
                     several times that.",
                    size_text(bytes),
                    view.home.display()
                ),
                None => format!("Files go into {}.", view.home.display()),
            }
        };
        let copied = self.copied_until.is_some();
        let mut buttons = div().flex().flex_wrap().items_center().gap(px(SPACE_SM));
        if view.installing {
            buttons = buttons.child(
                kit::outline_button("mobile-setup-cancel", None, "Cancel", theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.mobile.setup_cancel();
                        cx.notify();
                    }),
                ),
            );
        } else if !missing.is_empty() && view.download.is_some() {
            buttons = buttons.child(
                kit::outline_button("mobile-setup-install", None, "Install", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.install_missing(cx))),
            );
        } else if !missing.is_empty() && !view.asking {
            buttons = buttons.child(
                kit::outline_button("mobile-setup-retry", None, "Check again", theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.mobile.setup_ask();
                        cx.notify();
                    }),
                ),
            );
        }
        buttons = buttons
            .child(
                kit::outline_button(
                    "mobile-setup-prompt",
                    Some(Icon::Copy),
                    if copied { "Copied" } else { "Copy prompt for an AI" },
                    theme,
                )
                .tooltip(kit::tooltip("A prompt, written from what is missing here, that tells an AI chat how to finish setup"))
                .on_click(cx.listener(|this, _, _, cx| this.copy_prompt(cx))),
            )
            .child(
                kit::outline_button("mobile-setup-close", None, "Close", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_setup(cx))),
            );

        let body = if self.license_open {
            // Google's own words, and the one press only the user makes.
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_MD))
                .child(div().text_size(px(TEXT_UI)).text_color(theme.text).child("Google's licence for the Android tools"))
                .child(small("The Android packages are Google's and come under this agreement between you and Google. Read it; Bhippi does not accept it for you.".into()))
                .child(
                    div()
                        .id("mobile-license")
                        .h(px(260.))
                        .overflow_y_scroll()
                        .p(px(SPACE_MD))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .children(
                            view.license
                                .clone()
                                .unwrap_or_default()
                                .split("\n")
                                .map(|line| div().min_h(px(8.)).child(line.to_string()))
                                .collect::<Vec<_>>(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(SPACE_SM))
                        .child(
                            kit::outline_button("mobile-license-accept", None, "Accept and install", theme)
                                .on_click(cx.listener(|this, _, _, cx| this.accept_and_install(cx))),
                        )
                        .child(
                            kit::outline_button("mobile-license-back", None, "Back", theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.license_open = false;
                                    cx.notify();
                                })),
                        ),
                )
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .child(
                    div().text_size(px(TEXT_UI)).text_color(theme.text).child("Android on this PC"),
                )
                .child(list)
                .children(
                    view.problem.clone().map(|why| {
                        div().text_size(px(TEXT_META)).text_color(theme.danger).child(why)
                    }),
                )
                .child(small(footer))
                .child(buttons)
        };
        div()
            .id("mobile-setup")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(SPACE_LG))
            .child(body.max_w(px(520.)))
            .into_any_element()
    }

    /// The chat in front changed folder (called by the workspace).
    pub fn set_folder(&mut self, folder: Option<std::path::PathBuf>) {
        self.folder = folder;
    }

    /// Run: builds and runs the front chat's project on the phone, or
    /// stops the run that is going.
    fn toggle_run(&mut self, cx: &mut Context<Self>) {
        self.run_error = None;
        let going = self.run_drawn.as_ref().is_some_and(|run| {
            matches!(
                run.state,
                bhippi_mobile::RunState::Working(_) | bhippi_mobile::RunState::Ready
            )
        });
        if going {
            self.mobile.run_stop();
        } else {
            let started = match &self.folder {
                Some(folder) => self.mobile.run_begin("You", folder).map(|_| ()),
                None => Err("Open a chat in the project you want to run.".to_string()),
            };
            if let Err(why) = started {
                self.run_error = Some(why);
            }
            self.log_open = true;
        }
        cx.notify();
    }

    /// Switches between real Android and the test screen.
    fn set_real(&mut self, real: bool, save: bool, cx: &mut Context<Self>) {
        self.mobile.lock().set_real(real, save);
        self.forget_picture();
        cx.notify();
    }

    /// Takes the device's new picture, if its screen changed.
    fn poll(&mut self, cx: &mut Context<Self>) {
        if self.sheet.is_some() {
            return;
        }
        // Hidden panes ask for no pictures. Whether it is hidden is known
        // from the stage not being drawn, so ask for a draw now and then.
        let since_paint = self.painted.get().elapsed();
        self.mobile.lock().host.set_visible(since_paint < HIDDEN_AFTER);
        if since_paint > PROBE_EVERY && self.probed.elapsed() > PROBE_EVERY {
            self.probed = Instant::now();
            cx.notify();
        }
        // An agent may have changed the model, and its actions show a note.
        let (state, generation, agent) = {
            let inner = self.mobile.lock();
            (
                inner.host.state(),
                inner.generation,
                (inner.agent().map(str::to_string), inner.taken(), inner.agent_touch()),
            )
        };
        if generation != self.generation {
            self.generation = generation;
            self.forget_picture();
            cx.notify();
        }
        if self.setup_open {
            let view = Some(self.mobile.setup_view());
            if view != self.setup_drawn {
                self.setup_drawn = view;
                cx.notify();
            }
            if self.copied_until.is_some_and(|until| Instant::now() > until) {
                self.copied_until = None;
                cx.notify();
            }
        }
        // The preview's address follows the page (links, redirects, Run).
        let url = self.mobile.lock().host.url().unwrap_or_default();
        if url != self.address_seen {
            self.address_seen = url.clone();
            let shown = if url.starts_with("data:") { String::new() } else { url };
            self.address.update(cx, |input, cx| input.set_text(shown, cx));
        }
        let run = self.mobile.run_view(60);
        if run != self.run_drawn {
            self.run_drawn = run;
            cx.notify();
        }
        if agent != self.agent_shown {
            self.agent_shown = agent;
            cx.notify();
        }
        if state != self.drawn_state {
            if state != DeviceState::Running {
                self.touching = false;
                self.stale.extend(self.frame.take());
            }
            self.drawn_state = state;
            cx.notify();
        }
        if let Some((fit, pixels_per_unit)) = self.placed.get() {
            let size = fit.view_pixels(pixels_per_unit);
            if self.view_seen.0 != size {
                self.view_seen = (size, Instant::now());
            } else if self.view_asked != size && self.view_seen.1.elapsed() > SIZE_SETTLES {
                self.view_asked = size;
                self.mobile.lock().host.set_view_size(size.0, size.1);
            }
        }
        // The compared models follow the main one's address and size.
        if !self.extras.is_empty() {
            let url = self.mobile.lock().host.url();
            let mut changed = false;
            for extra in &mut self.extras {
                if let Some(url) = &url
                    && !url.starts_with("data:")
                    && extra.host.url().as_ref() != Some(url)
                    && extra.host.state() == DeviceState::Running
                {
                    let _ = extra.host.open(url);
                }
                if let Some((fit, pixels_per_unit)) = extra.placed.get() {
                    let size = fit.view_pixels(pixels_per_unit);
                    if extra.asked != size {
                        extra.asked = size;
                        extra.host.set_view_size(size.0, size.1);
                    }
                }
                if let Some(frame) = extra.host.frame()
                    && let Some(buffer) =
                        image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)
                {
                    let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
                    self.stale.extend(extra.frame.replace(image));
                    changed = true;
                }
            }
            if changed {
                cx.notify();
            }
        }
        // The recording's clock ticks in the controls.
        let recording = self.mobile.recording().map(|d| d.as_secs());
        if recording != self.recording_shown {
            self.recording_shown = recording;
            cx.notify();
        }
        let Some(frame) = self.mobile.lock().host.frame() else { return };
        if recording.is_some() {
            self.mobile.record_frame(&frame);
        }
        let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra) else {
            return;
        };
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        if let Some(old) = self.frame.replace(image) {
            self.stale.push(old);
        }
        cx.notify();
    }

    /// Drops the picture and where it was: the screen's shape is changing.
    fn forget_picture(&mut self) {
        self.touching = false;
        self.stale.extend(self.frame.take());
        self.placed.set(None);
        self.view_asked = (0, 0);
    }

    fn set_power(&mut self, on: bool, cx: &mut Context<Self>) {
        if on {
            self.mobile.lock().host.start();
        } else {
            self.mobile.lock().host.stop();
            self.touching = false;
            self.stale.extend(self.frame.take());
        }
        cx.notify();
    }

    /// Shows `spec`; `save` remembers it for next time.
    fn select(&mut self, spec: DeviceSpec, save: bool, cx: &mut Context<Self>) {
        for extra in self.extras.drain(..) {
            self.stale.extend(extra.frame);
        }
        self.mobile.lock().select(spec, save);
        self.forget_picture();
        self.close_picker(cx);
    }

    fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        self.mobile.lock().host.set_layout(layout);
        self.forget_picture();
        cx.notify();
    }

    fn rotate(&mut self, cx: &mut Context<Self>) {
        let layout = self.mobile.lock().host.layout();
        self.set_layout(Layout { landscape: !layout.landscape, ..layout }, cx);
    }

    /// Switches a foldable to its other screen.
    fn fold(&mut self, cx: &mut Context<Self>) {
        let layout = self.mobile.lock().host.layout();
        self.set_layout(Layout { alt: !layout.alt, ..layout }, cx);
    }

    fn toggle_favorite(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.favorites.iter().position(|known| known == id) {
            Some(at) => drop(self.favorites.remove(at)),
            None => self.favorites.push(id.to_string()),
        }
        let _ = prefs::set(&self.store, prefs::MOBILE_FAVORITES_KEY, &self.favorites.join(","));
        cx.notify();
    }

    fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker_open {
            self.close_picker(cx);
        } else if self.picker_closed.is_none_or(|at| at.elapsed() > SAME_CLICK) {
            self.picker_open = true;
            self.custom_error = false;
            self.find_phones(cx);
            self.search.update(cx, |input, cx| input.clear(cx));
            window.focus(&self.search.focus_handle(cx));
            cx.notify();
        }
    }

    fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker_open {
            self.picker_open = false;
            self.picker_closed = Some(Instant::now());
        }
        cx.notify();
    }

    /// Shows the size typed into the custom boxes, or marks them wrong.
    fn use_custom(&mut self, cx: &mut Context<Self>) {
        let [w, h, ratio] = self.custom.each_ref().map(|input| input.read(cx).text().to_string());
        match custom_from(&w, &h, &ratio) {
            Some(spec) => self.select(spec, true, cx),
            None => {
                self.custom_error = true;
                cx.notify();
            }
        }
    }

    fn key(&mut self, key: Key, cx: &mut Context<Self>) {
        self.mobile.lock().host.input(Input::Key(key));
        cx.notify();
    }

    /// The device pixel under a window position: `None` off the screen,
    /// unless `clamp` (a drag that left it stays at the edge).
    fn device_point(&self, at: Point<Pixels>, clamp: bool) -> Option<(i32, i32)> {
        let (fit, _) = self.placed.get()?;
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        if clamp { Some(fit.to_device_clamped(x, y)) } else { fit.to_device(x, y) }
    }

    fn pointer_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        // The click that closed the picker is not also a tap on the phone.
        if self.picker_open || self.picker_closed.is_some_and(|at| at.elapsed() < SAME_CLICK) {
            return;
        }
        if let Some((x, y)) = self.device_point(event.position, false) {
            // Touching the phone takes it from a chat that is using it.
            self.mobile.lock().take_over();
            self.touching = true;
            self.mobile.lock().host.input(Input::Down { x, y });
            cx.notify();
        }
    }

    fn pointer_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.touching {
            return;
        }
        // The button was let go outside the window: lift the finger there.
        if event.pressed_button != Some(MouseButton::Left) {
            self.pointer_up(event.position, cx);
        } else if let Some((x, y)) = self.device_point(event.position, true) {
            self.mobile.lock().host.input(Input::Move { x, y });
        }
    }

    fn pointer_up(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.touching) {
            return;
        }
        if let Some((x, y)) = self.device_point(at, true) {
            self.mobile.lock().host.input(Input::Up { x, y });
        }
        cx.notify();
    }

    /// The smoke run: `picker` (the list open), `picker-search` (a query
    /// typed), `picker-custom` (the custom boxes, wrong), `landscape`,
    /// `sheet` and `sheet-landscape` (every model at once), `android`
    /// (starts the real emulator), or a model's id, with `-open` for a
    /// foldable's other screen and `-landscape`. Nothing is saved.
    pub fn demo(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        // `android`: the one mode that starts the real emulator (when
        // Android is set up on this PC), to check the live screen.
        if what == "android" {
            self.set_real(true, false, cx);
            self.set_power(true, cx);
            return;
        }
        // `preview-<model>[-landscape]`: the real layout preview on a page
        // of its own (or the address in BHIPPI_SMOKE_URL).
        if let Some(rest) = what.strip_prefix("preview-") {
            let (id, landscape) = match rest.strip_suffix("-landscape") {
                Some(id) => (id, true),
                None => (rest, false),
            };
            self.mobile.lock().set_real(false, false);
            if let Some(spec) = find(id) {
                self.select(spec.clone(), false, cx);
            }
            self.set_layout(Layout { landscape, alt: false }, cx);
            let url = std::env::var("BHIPPI_SMOKE_URL")
                .unwrap_or_else(|_| bhippi_browser::data_url(PREVIEW_DEMO));
            let _ = self.mobile.lock().host.open(&url);
            if std::env::var("BHIPPI_SMOKE_COMPARE").is_ok() {
                self.toggle_compare(cx);
                for extra in &mut self.extras {
                    let _ = extra.host.open(&url);
                }
            }
            return;
        }
        // Every other screenshot shows the test screen.
        self.mobile.lock().set_test(true);
        self.forget_picture();
        match what {
            "" => {}
            // Setup as it really is on this PC (asks the vendors, installs nothing).
            "setup" => self.toggle_setup(cx),
            // The same on a PC with nothing installed, and its licence step.
            "setup-missing" | "setup-license" => {
                self.mobile.demo_nothing_installed();
                self.toggle_setup(cx);
                self.license_open = what == "setup-license";
            }
            "picker" | "picker-search" | "picker-custom" => {
                self.favorites = vec!["pixel-8".into(), "iphone-16-pro".into()];
                self.toggle_picker(window, cx);
                if what == "picker-search" {
                    self.search.update(cx, |input, cx| input.set_text("pro", cx));
                }
                if what == "picker-custom" {
                    self.custom_open = true;
                    self.custom_error = true;
                    self.custom[0].update(cx, |input, cx| input.set_text("90", cx));
                }
            }
            // A chat using the phone: the pill, the glow and its finger.
            "agent" => self.mobile.lock().demo_agent("Mercury"),
            "taken" => {
                let mut inner = self.mobile.lock();
                inner.demo_agent("Mercury");
                inner.take_over();
            }
            "apps" => {
                self.info = Some(Info::Apps(Ok(vec![
                    "com.example.shop".into(),
                    "host.exp.exponent".into(),
                ])));
            }
            "sheet" => self.sheet = Some(false),
            "sheet-landscape" => self.sheet = Some(true),
            other => {
                let (rest, landscape) = match other.strip_suffix("landscape") {
                    Some(rest) => (rest.trim_end_matches('-'), true),
                    None => (other, false),
                };
                let (id, alt) = match rest.strip_suffix("-open") {
                    Some(id) => (id, true),
                    None => (rest, false),
                };
                if let Some(spec) = find(id) {
                    self.select(spec.clone(), false, cx);
                }
                self.set_layout(Layout { landscape, alt }, cx);
            }
        }
        cx.notify();
    }

    /// The top of the pane: which device, how it is shown, and one line
    /// of facts about it. Everything that acts on the device is at the
    /// bottom ([`Self::render_controls`]).
    fn render_header(
        &self,
        state: &DeviceState,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (spec, screen, engine, can_emulate, real) = {
            let inner = self.mobile.lock();
            (
                inner.host.spec().clone(),
                inner.host.screen(),
                inner.engine(),
                // Real Android can be chosen for an Android model once it is set up.
                inner.can_emulate(),
                inner.real(),
            )
        };
        let lit = |button: gpui::Stateful<gpui::Div>, lit: bool| {
            button.when(lit, |b| b.bg(theme.bg_active).border_color(theme.window_border))
        };
        let running = *state == DeviceState::Running;
        let device = div()
            .relative()
            .flex_shrink()
            .min_w_0()
            .child(
                kit::outline_button("mobile-device", Some(Icon::Devices), spec.name, theme)
                    .max_w_full()
                    .overflow_hidden()
                    .child(icon(Icon::ChevronDown).size(px(ICON_SM)).text_color(theme.text_faint))
                    .tooltip(kit::tooltip("Choose a device"))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_picker(window, cx))),
            )
            .when(self.picker_open, |d| {
                d.child(bhippi_ui::layer(
                    div()
                        .absolute()
                        .top(px(BUTTON_H + SPACE_SM))
                        .left_0()
                        .child(self.render_picker(theme, cx)),
                ))
            });
        let (dot, word) = match state {
            DeviceState::Running => (theme.accent_green, "running"),
            DeviceState::Starting => (theme.warn, "starting"),
            DeviceState::Off => (theme.text_faint, "off"),
            DeviceState::Stopping => (theme.warn, "stopping"),
            DeviceState::Lost(_) => (theme.danger, "stopped"),
        };
        let can_run = engine != Engine::Test;
        let engine = match engine {
            Engine::Android => "Android emulator",
            Engine::Usb => "Your phone, connected",
            // Said plainly, so a preview is never taken for a test on the device.
            Engine::Preview if spec.preview_only() => "Layout preview, not a real Apple device",
            Engine::Preview => "Layout preview, not a real phone",
            Engine::Test => "Test device",
        };
        let (w, h) = screen.points();
        let facts = format!(
            "{engine} · {} × {} px · {w} × {h} pt · {:.1}″ · {word}",
            screen.width, screen.height, screen.inches
        );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(SPACE_XS))
            .px(px(SPACE_LG))
            .pt(px(SPACE_SM))
            .pb(px(SPACE_SM))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .child(device)
                    .child(div().flex_1())
                    // Run: the one thing done most, so it has words.
                    .when(running && can_run, |bar| {
                        let going = self.run_drawn.as_ref().is_some_and(|run| {
                            matches!(
                                run.state,
                                bhippi_mobile::RunState::Working(_)
                                    | bhippi_mobile::RunState::Ready
                            )
                        });
                        bar.child(
                            kit::outline_button(
                                "mobile-run",
                                Some(if going { Icon::Stop } else { Icon::Play }),
                                if going { "Stop" } else { "Run" },
                                theme,
                            )
                            .px(px(SPACE_MD))
                            .tooltip(kit::tooltip(if going {
                                "Stop the run"
                            } else {
                                "Build and run this chat's project on the phone"
                            }))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_run(cx))),
                        )
                    })
                    .when(can_emulate, |bar| {
                        bar.child(
                            lit(
                                kit::outline_button(
                                    "mobile-engine",
                                    None,
                                    if real { "Android" } else { "Preview" },
                                    theme,
                                )
                                .px(px(SPACE_MD)),
                                real,
                            )
                            .tooltip(kit::tooltip(if real {
                                "Real Android, in the emulator. Click for the web preview."
                            } else {
                                "A web page at this model's size. Click for real Android."
                            }))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.set_real(!real, true, cx)),
                            ),
                        )
                    })
                    // Android models with no Android on this PC: the way in to setup.
                    .when(!can_emulate && !spec.preview_only(), |bar| {
                        bar.child(
                            lit(
                                kit::outline_button(
                                    "mobile-setup-open",
                                    None,
                                    "Set up Android",
                                    theme,
                                )
                                .px(px(SPACE_MD)),
                                self.setup_open,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_setup(cx))),
                        )
                    })
                    .when(can_emulate, |bar| {
                        bar.child(
                            lit(
                                kit::icon_button_sm("mobile-setup-open", Icon::Settings, theme),
                                self.setup_open,
                            )
                            .tooltip(kit::tooltip("Android setup"))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_setup(cx))),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(div().flex_none().size(px(STATUS_DOT)).rounded_full().bg(dot))
                    .child(div().min_w_0().truncate().child(facts))
                    // The run, in a word; a click shows or hides its output.
                    .when_some(self.run_summary(theme), |line, (text, colour)| {
                        line.child(
                            div()
                                .id("mobile-run-status")
                                .flex_none()
                                .cursor_pointer()
                                .text_color(colour)
                                .child(text)
                                .tooltip(kit::tooltip("Show or hide the output"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.log_open = !this.log_open;
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    /// The More menu: turning, unfolding, zoom, apps and logs, compare.
    #[allow(clippy::too_many_arguments)]
    fn render_more(
        &self,
        spec: &DeviceSpec,
        layout: Layout,
        on: bool,
        emulating: bool,
        previewing: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let close = |this: &mut Self| this.more_open = false;
        let mut menu = kit::popover("mobile-more-menu", theme)
            .w(px(230.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.more_open = false;
                cx.notify();
            }))
            .child(
                kit::menu_row(
                    "mobile-more-rotate",
                    Some(Icon::Rotate),
                    if layout.landscape { "Turn upright" } else { "Turn on its side" },
                    None,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    close(this);
                    this.rotate(cx);
                })),
            );
        // The emulator has the model's main screen only.
        if !emulating && let Some(label) = spec.alt_label() {
            menu = menu.child(
                kit::menu_row(
                    "mobile-more-fold",
                    Some(Icon::Columns),
                    if layout.alt { "Main screen" } else { label },
                    None,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    close(this);
                    this.fold(cx);
                })),
            );
        }
        menu = menu.child(kit::menu_separator(theme)).child(kit::popover_title("Zoom", theme));
        for zoom in Zoom::ALL {
            let label = match zoom {
                Zoom::Fit => "Fit the pane".to_string(),
                other => other.label(),
            };
            menu = menu.child(
                kit::menu_row(
                    SharedString::from(format!("mobile-more-zoom-{}", zoom.as_setting())),
                    None,
                    label,
                    None,
                    self.zoom == zoom,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    close(this);
                    this.set_zoom(zoom, cx);
                })),
            );
        }
        if on && (emulating || previewing) {
            menu = menu.child(kit::menu_separator(theme));
        }
        if on && emulating {
            menu = menu.child(
                kit::menu_row(
                    "mobile-more-apps",
                    Some(Icon::Grid),
                    "Apps and logs",
                    None,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    close(this);
                    this.show_apps(cx);
                })),
            );
        }
        if on && previewing {
            menu = menu.child(
                kit::menu_row(
                    "mobile-more-compare",
                    Some(Icon::Columns),
                    "Compare with other models",
                    None,
                    !self.extras.is_empty(),
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    close(this);
                    this.toggle_compare(cx);
                })),
            );
        }
        menu
    }

    fn set_zoom(&mut self, zoom: Zoom, cx: &mut Context<Self>) {
        self.zoom = zoom;
        let _ = prefs::set(&self.store, prefs::MOBILE_ZOOM_KEY, &self.zoom.as_setting());
        self.placed.set(None);
        cx.notify();
    }

    /// The bottom of the pane: everything that acts on the device, in one
    /// row under it, the way a phone's own controls sit under its screen.
    fn render_controls(
        &self,
        state: &DeviceState,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (spec, layout, emulating, previewing) = {
            let inner = self.mobile.lock();
            (inner.host.spec().clone(), inner.host.layout(), inner.emulating(), inner.previewing())
        };
        let on = *state == DeviceState::Running;
        let busy = matches!(state, DeviceState::Running | DeviceState::Starting);
        let stopping = *state == DeviceState::Stopping;
        let recording = self.recording_shown;
        // One control: a roomy square with a clear glyph. `lit` tints it
        // in the accent; `alert` (recording, power while on) in red.
        let control =
            |id: &'static str, glyph: Icon, lit: bool, alert: bool, tip: &'static str| {
                let colour = if alert {
                    theme.danger
                } else if lit {
                    theme.accent_green
                } else {
                    theme.text_muted
                };
                let (hover_bg, hover_text) = (theme.bg_active, theme.text);
                div()
                    .id(id)
                    .group(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(lit || alert, |b| b.bg(gpui::Hsla::from(colour).opacity(0.14)))
                    .hover(move |s| s.bg(hover_bg))
                    .child(icon(glyph).size(px(18.)).text_color(colour).when(!lit && !alert, |i| {
                        i.group_hover(id, move |s| s.text_color(hover_text))
                    }))
                    .tooltip(kit::tooltip(tip))
            };
        let gap = || div().flex_none().w(px(1.)).h(px(18.)).mx(px(SPACE_XS)).bg(theme.border);
        // In a narrow pane the row wraps onto a second line.
        let mut bar = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .max_w_full()
            .gap(px(2.))
            .p(px(5.))
            .rounded(px(14.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_md();
        // Live: the screen shown is the device's own, as it happens.
        bar = bar
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .h(px(34.))
                    .pl(px(SPACE_MD))
                    .pr(px(SPACE_SM))
                    .text_size(px(TEXT_META))
                    .text_color(if on { theme.text } else { theme.text_faint })
                    .child(div().size(px(7.)).rounded_full().bg(if on {
                        theme.accent_green
                    } else {
                        theme.text_faint
                    }))
                    .child(if on {
                        "Live"
                    } else if busy {
                        "Starting"
                    } else {
                        "Off"
                    }),
            )
            .child(gap());
        if on {
            bar = bar
                .child(
                    control("mobile-back", Icon::NavBack, false, false, "Back")
                        .on_click(cx.listener(|this, _, _, cx| this.key(Key::Back, cx))),
                )
                .child(
                    control("mobile-home", Icon::NavHome, false, false, "Home")
                        .on_click(cx.listener(|this, _, _, cx| this.key(Key::Home, cx))),
                );
            if emulating {
                bar = bar.child(
                    control("mobile-recents", Icon::NavRecents, false, false, "Recent apps")
                        .on_click(cx.listener(|this, _, _, cx| this.key(Key::Recents, cx))),
                );
            }
            bar = bar.child(gap());
        }
        if on {
            bar = bar
                .child(
                    control("mobile-shot", Icon::Camera, false, false, "Take a screenshot")
                        .on_click(cx.listener(|this, _, _, cx| this.save_screenshot(cx))),
                )
                .child(match recording {
                    // While recording: a red stop with the time beside it.
                    Some(seconds) => div()
                        .id("mobile-record")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .h(px(32.))
                        .px(px(SPACE_SM))
                        .rounded(px(9.))
                        .cursor_pointer()
                        .bg(gpui::Hsla::from(theme.danger).opacity(0.14))
                        .text_size(px(TEXT_META))
                        .text_color(theme.danger)
                        .child(icon(Icon::Stop).size(px(16.)).text_color(theme.danger))
                        .child(format!("{}:{:02}", seconds / 60, seconds % 60))
                        .tooltip(kit::tooltip("Stop recording and save"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_recording(cx)))
                        .into_any_element(),
                    None => {
                        control("mobile-record", Icon::Record, false, false, "Record the screen")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_recording(cx)))
                            .into_any_element()
                    }
                });
        }
        // Everything used less often is in one menu, so the row stays short.
        let more_lit = self.more_open || layout.landscape || self.zoom != Zoom::Fit;
        bar = bar.child(
            div()
                .relative()
                .flex_none()
                .child(control("mobile-more", Icon::Ellipsis, more_lit, false, "More").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.more_open = !this.more_open;
                        cx.notify();
                    }),
                ))
                .when(self.more_open, |d| {
                    d.child(bhippi_ui::layer(div().absolute().bottom(px(42.)).right_0().child(
                        self.render_more(&spec, layout, on, emulating, previewing, theme, cx),
                    )))
                }),
        );
        // Power: turns the device fully off (the emulator shuts down and
        // saves; a preview's page is closed), or on again.
        bar = bar.child(gap()).child(if stopping {
            div()
                .flex_none()
                .px(px(SPACE_MD))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child("Turning off…")
                .into_any_element()
        } else {
            control(
                "mobile-power",
                Icon::Power,
                !busy,
                busy,
                if busy { "Turn the phone off" } else { "Turn the phone on" },
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set_power(!busy, cx)))
            .into_any_element()
        });
        div()
            .flex()
            .flex_none()
            .justify_center()
            .px(px(SPACE_LG))
            .pt(px(SPACE_SM))
            .pb(px(SPACE_LG))
            .child(bar)
    }

    /// One model in the picker: name, size, a star.
    fn picker_row(
        &self,
        section: &str,
        spec: &'static DeviceSpec,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let starred = self.favorites.iter().any(|id| id == spec.id);
        let (star_colour, star_hover) =
            (if starred { theme.warn } else { theme.text_faint }, theme.text);
        kit::menu_row(
            SharedString::from(format!("mobile-pick-{section}-{}", spec.id)),
            None,
            spec.name,
            Some(spec.summary().into()),
            self.mobile.lock().host.spec().id == spec.id,
            theme,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.select(spec.clone(), true, cx)))
        .child(
            div()
                .id(SharedString::from(format!("mobile-star-{section}-{}", spec.id)))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_color(star_colour)
                .hover(move |s| s.text_color(star_hover))
                .child(
                    icon(if starred { Icon::StarFilled } else { Icon::Star })
                        .size(px(ICON_SM))
                        .text_color(star_colour),
                )
                .tooltip(kit::tooltip(if starred { "Remove from favourites" } else { "Favourite" }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_favorite(spec.id, cx);
                })),
        )
    }

    /// The device list: a search box, favourites, the models by kind, and
    /// a custom size.
    fn render_picker(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let query = self.search.read(cx).text().to_string();
        let matches = search(&query);
        let boxed = |child: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(BUTTON_H))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.panel)
                .text_size(px(TEXT_UI))
                .child(child)
        };
        let mut list = div().flex().flex_col();
        // The user's own phones, when any is plugged in or paired.
        if query.trim().is_empty() && !self.phones.is_empty() {
            list = list.child(kit::popover_title("Your phones", theme));
            for phone in &self.phones {
                let chosen = phone.clone();
                let state = if phone.allowed { "Connected" } else { "Allow it on the phone" };
                list = list.child(
                    kit::menu_row(
                        SharedString::from(format!("mobile-phone-{}", phone.serial)),
                        Some(Icon::Smartphone),
                        phone.model.clone(),
                        Some(state.into()),
                        false,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pick_phone(chosen.clone(), cx);
                    })),
                );
            }
        }
        if query.trim().is_empty() && !self.favorites.is_empty() {
            list = list.child(kit::popover_title("Favourites", theme));
            for id in &self.favorites {
                if let Some(spec) = find(id) {
                    list = list.child(self.picker_row("fav", spec, theme, cx));
                }
            }
        }
        for group in Group::ALL {
            let models: Vec<_> = matches.iter().filter(|d| d.group() == group).collect();
            let Some(first) = models.first() else { continue };
            // Apple devices cannot run on Windows: say so where they are listed.
            let title = if first.preview_only() {
                format!("{} · layout preview only", group.label())
            } else {
                group.label().to_string()
            };
            list = list.child(kit::popover_title(title, theme));
            for spec in models {
                list = list.child(self.picker_row("all", spec, theme, cx));
            }
        }
        if matches.is_empty() {
            list = list.child(
                div()
                    .px(px(SPACE_MD))
                    .py(px(SPACE_LG))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("No device matches. Try a custom size below."),
            );
        }
        let custom_open = self.custom_open;
        let custom_shown = self.mobile.lock().host.spec().id == "custom";
        let mut custom = div().flex().flex_col().gap(px(SPACE_XS)).child(
            kit::menu_row(
                "mobile-custom",
                None,
                "Custom size",
                custom_shown.then(|| self.mobile.lock().host.spec().summary().into()),
                custom_shown,
                theme,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.custom_open = !custom_open;
                if this.custom_open {
                    window.focus(&this.custom[0].focus_handle(cx));
                }
                cx.notify();
            })),
        );
        if custom_open {
            let [w, h, ratio] = self.custom.clone();
            let cell = |input: Entity<TextInput>| {
                boxed(div().flex_1().min_w_0().child(input).into_any_element()).flex_1().min_w_0()
            };
            custom = custom
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .px(px(SPACE_MD))
                        .child(cell(w))
                        .child(div().text_color(theme.text_faint).child("×"))
                        .child(cell(h))
                        .child(div().text_color(theme.text_faint).child("@"))
                        .child(cell(ratio))
                        .child(
                            kit::outline_button("mobile-custom-use", None, "Use", theme)
                                .on_click(cx.listener(|this, _, _, cx| this.use_custom(cx))),
                        ),
                )
                .child(
                    div()
                        .px(px(SPACE_MD))
                        .pb(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(if self.custom_error { theme.danger } else { theme.text_faint })
                        .child(format!(
                            "Width and height in pixels ({} to {}), then pixels per layout unit (1 to 4).",
                            bhippi_mobile::CUSTOM_MIN,
                            bhippi_mobile::CUSTOM_MAX
                        )),
                );
        }
        kit::popover("mobile-picker", theme)
            .w(px(PICKER_W))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_picker(cx)))
            .child(boxed(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .child(icon(Icon::Search).size(px(ICON_SM)).text_color(theme.text_faint))
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .into_any_element(),
            ))
            .child(
                div()
                    .id("mobile-picker-list")
                    .max_h(px(PICKER_LIST_H))
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(kit::menu_separator(theme))
            .child(custom)
    }

    /// The device body with its screen, fitted into whatever room there is.
    fn render_stage(
        &self,
        state: &DeviceState,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = *state == DeviceState::Running;
        let (emulating, previewing, mut screen, shape) = {
            let inner = self.mobile.lock();
            (inner.emulating(), inner.previewing(), inner.host.screen(), inner.host.shape())
        };
        if emulating {
            // A real Android system draws its own bars. Its camera hole and
            // corners are drawn where the system itself says they are, so
            // the picture and what an app is told always agree.
            screen.cutout = Cutout::None;
            screen.home_indicator = false;
            screen.hinge = false;
            if let Some(shape) = shape {
                screen.hole = shape.hole;
                if let Some(radius) = shape.corner_radius {
                    screen.corner_radius = radius;
                }
            }
        }
        let (agent, taken, touch) = self.agent_shown.clone();
        let accent = theme.accent_green;
        let painted = self.painted.clone();
        let zoom = self.zoom.scale(screen.pixel_ratio);
        let frame = self.frame.clone().filter(|_| on);
        let placed = self.placed.clone();
        let dark = theme.is_dark();
        let glowing = agent.is_some();
        // Who has the phone, said above it: a chat (with Stop), or the
        // user after taking it (with the way to give it back).
        let pill = (agent.is_some() || taken).then(|| {
            let (text, action) = match &agent {
                Some(who) => (format!("{who} is using this device"), "Stop"),
                None => ("You took over".to_string(), "Hand back"),
            };
            let stop = agent.is_some();
            div().absolute().top(px(SPACE_SM)).left_0().right_0().flex().justify_center().child(
                div()
                    .id("mobile-agent-pill")
                    .occlude()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .h(px(26.))
                    .pl(px(SPACE_MD))
                    .pr(px(SPACE_XS))
                    .rounded_full()
                    .bg(theme.popover)
                    .border_1()
                    .border_color(if stop { accent } else { theme.border })
                    .shadow_md()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text)
                    .child(div().size(px(STATUS_DOT)).rounded_full().bg(if stop {
                        accent
                    } else {
                        theme.warn
                    }))
                    .child(text)
                    .child(
                        div()
                            .id("mobile-agent-pill-action")
                            .px(px(SPACE_MD))
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(theme.bg_active)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .child(action)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let mut inner = this.mobile.lock();
                                if stop {
                                    inner.take_over()
                                } else {
                                    inner.hand_back()
                                }
                                drop(inner);
                                cx.notify();
                            })),
                    ),
            )
        });
        div()
            .id("mobile-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.pointer_down(event, cx)),
            )
            .on_mouse_move(
                cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_move(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.pointer_up(event.position, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.pointer_up(event.position, cx);
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let fit = fit_in(bounds, &screen, MARGIN, zoom);
                        placed.set(Some((fit, window.scale_factor())));
                        painted.set(Instant::now());
                        // A chat is using the phone: the device glows.
                        if glowing {
                            let short = fit.body.w.min(fit.body.h);
                            let edge = screen.bezel.0.min(screen.bezel.1) * fit.scale;
                            let radius = screen.corner_radius as f32 * fit.scale + edge;
                            window.paint_shadows(
                                to_bounds(fit.body),
                                Corners::all(px(radius)),
                                &[gpui::BoxShadow {
                                    color: gpui::Hsla::from(accent).opacity(0.55),
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(short * 0.07),
                                    spread_radius: px(2.),
                                }],
                            );
                        }
                        paint_device(&fit, &screen, frame, rgb(0x000000), dark, window);
                        // Where the chat's finger is: a ring and a dot.
                        if let Some((x, y)) = touch {
                            let at = fit.place(x as f32, y as f32, 0., 0.);
                            let disc = |r: f32| {
                                to_bounds(Rect { x: at.x - r, y: at.y - r, w: 2. * r, h: 2. * r })
                            };
                            window.paint_quad(gpui::quad(
                                disc(15.),
                                px(15.),
                                gpui::Hsla::from(accent).opacity(0.22),
                                px(1.5),
                                gpui::Hsla::from(accent).opacity(0.9),
                                gpui::BorderStyle::default(),
                            ));
                            window.paint_quad(fill(disc(4.), accent).corner_radii(px(4.)));
                        }
                    },
                )
                .size_full(),
            )
            .children(pill)
            .when(on && (emulating || previewing), |stage| {
                stage.child(self.render_side_strip(emulating, theme, cx))
            })
            .when(!on, |stage| {
                // What the screen would say, over the dark device.
                let note = |text: String| {
                    div()
                        .max_w(px(260.))
                        .text_size(px(TEXT_META))
                        .text_color(rgb(0xb8b8be))
                        .text_center()
                        .child(text)
                };
                let start = |label: &'static str, cx: &mut Context<Self>| {
                    kit::outline_button("mobile-start", None, label, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.set_power(true, cx)))
                };
                let mut card =
                    div().flex().flex_col().items_center().gap(px(SPACE_MD)).px(px(SPACE_LG));
                card = match state {
                    DeviceState::Starting => card
                        .child(note("Starting Android…".into()))
                        .child(note("The first start of a device takes a minute or two. After that it takes a few seconds.".into())),
                    DeviceState::Stopping => {
                        card.child(note("Saving the device's state…".into()))
                    }
                    DeviceState::Lost(why) => {
                        card.child(note(why.clone())).child(start("Start again", cx))
                    }
                    _ if emulating => card
                        .child(start("Start Android", cx))
                        .child(note("Real Android, running hidden on this PC.".into())),
                    _ => card.child(start("Start", cx)),
                };
                stage.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(card),
                )
            })
    }

    /// Every model at once, small, for checking the drawn bodies by eye.
    fn render_sheet(&self, landscape: bool, theme: &Theme) -> impl IntoElement + use<> {
        const CELL: f32 = 64.;
        let dark = theme.is_dark();
        let mut sheet = div().flex().flex_wrap().gap(px(SPACE_XS)).p(px(SPACE_MD));
        for spec in catalog() {
            for alt in [false, true] {
                if alt && spec.alt.is_none() {
                    continue;
                }
                let screen = spec.screen(Layout { landscape, alt });
                let name = if alt { format!("{} ·2", spec.name) } else { spec.name.to_string() };
                sheet = sheet.child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(CELL))
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, window, _| {
                                    let fit = fit_in(bounds, &screen, 3., None);
                                    paint_device(&fit, &screen, None, rgb(0x3a4654), dark, window);
                                },
                            )
                            .w(px(CELL))
                            .h(px(CELL)),
                        )
                        .child(
                            div()
                                .text_size(px(9.))
                                .text_color(theme.text_muted)
                                .truncate()
                                .child(name),
                        ),
                );
            }
        }
        div().id("mobile-sheet").flex_1().min_h_0().overflow_y_scroll().child(sheet)
    }

    /// "Expo: starting Expo" and the colour to say it in.
    fn run_summary(&self, theme: &Theme) -> Option<(String, gpui::Rgba)> {
        use bhippi_mobile::RunState;
        if self.run_error.is_some() {
            return Some(("Run could not start".into(), theme.danger));
        }
        let run = self.run_drawn.as_ref()?;
        Some(match &run.state {
            RunState::Working(what) => (format!("{}: {}…", run.kind, what), theme.warn),
            RunState::Ready => (format!("{}: {}", run.kind, run.done), theme.accent_green),
            RunState::Failed(_) => (format!("{}: failed", run.kind), theme.danger),
            RunState::Stopped => (format!("{}: stopped", run.kind), theme.text_faint),
        })
    }

    /// The run's newest output, or why Run could not start.
    fn render_run_log(&self, theme: &Theme) -> Option<impl IntoElement + use<>> {
        if !self.log_open {
            return None;
        }
        let lines: Vec<String> = match (&self.run_error, &self.run_drawn) {
            (Some(why), _) => vec![why.clone()],
            (None, Some(run)) => run.tail.clone(),
            (None, None) => return None,
        };
        let failed = self.run_error.is_some();
        Some(
            div()
                .id("mobile-run-log")
                .flex_none()
                .max_h(px(150.))
                .overflow_y_scroll()
                .px(px(SPACE_LG))
                .py(px(SPACE_SM))
                .border_t_1()
                .border_color(theme.border)
                .font_family(if failed { FONT_UI } else { FONT_MONO })
                .text_size(px(TEXT_META))
                .text_color(if failed { theme.danger } else { theme.text_muted })
                .children(lines.into_iter().map(|line| div().child(line))),
        )
    }
}

/// Where `screen` goes inside `bounds`.
fn fit_in(bounds: Bounds<Pixels>, screen: &Screen, margin: f32, zoom: Option<f32>) -> Fit {
    let area = Rect {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        w: f32::from(bounds.size.width),
        h: f32::from(bounds.size.height),
    };
    Fit::new(area, (screen.width, screen.height), screen.bezel, margin, zoom)
}

fn to_bounds(r: Rect) -> Bounds<Pixels> {
    Bounds { origin: point(px(r.x), px(r.y)), size: size(px(r.w), px(r.h)) }
}

/// A frame colour made lighter (`by` above 0) or darker (below).
fn shade(colour: [u8; 3], by: f32) -> Rgba {
    let channel = |c: u8| {
        let c = f32::from(c) / 255.;
        if by >= 0. { c + (1. - c) * by } else { c * (1. + by) }
    };
    Rgba { r: channel(colour[0]), g: channel(colour[1]), b: channel(colour[2]), a: 1. }
}

/// Paints a device as an object: a metal frame that catches light from
/// the top left, its buttons, the black glass, the screen (`frame`, or
/// `blank` without one), the camera, and a soft shadow under it all.
/// Everything is drawn from the model's numbers, so it is sharp at any
/// size and turns with the device.
fn paint_device(
    fit: &Fit,
    screen: &Screen,
    frame: Option<Arc<RenderImage>>,
    blank: Rgba,
    dark: bool,
    window: &mut Window,
) {
    use gpui::{BoxShadow, linear_color_stop, linear_gradient};
    let look = screen.look;
    let (body, lit) = (fit.body, fit.screen);
    let screen_radius = screen.corner_radius as f32 * fit.scale;
    let edge = screen.bezel.0.min(screen.bezel.1) * fit.scale;
    let body_radius = if screen.home_button { edge * 4. } else { screen_radius + edge };
    // The metal seen around the glass, and the short side it is measured by.
    let band = (edge * look.band).max(1.);
    let short = body.w.min(body.h);
    let metal = |from: f32, to: f32, angle: f32| {
        linear_gradient(
            angle,
            linear_color_stop(shade(look.frame, from), 0.),
            linear_color_stop(shade(look.frame, to), 1.),
        )
    };
    let inset = |r: Rect, by: f32| Rect {
        x: r.x + by,
        y: r.y + by,
        w: (r.w - 2. * by).max(0.),
        h: (r.h - 2. * by).max(0.),
    };
    let body_corners = Corners::all(px(body_radius));

    // The shadow it casts on the pane: a wide soft one and a close one.
    let shadow = |alpha: f32, drop: f32, blur: f32| BoxShadow {
        color: gpui::Hsla { h: 0., s: 0., l: 0., a: alpha },
        offset: point(px(0.), px(short * drop)),
        blur_radius: px(short * blur),
        spread_radius: px(0.),
    };
    let strength = if dark { 1. } else { 0.6 };
    window.paint_shadows(
        to_bounds(body),
        body_corners,
        &[shadow(0.42 * strength, 0.045, 0.16), shadow(0.5 * strength, 0.008, 0.03)],
    );

    // Buttons stand out from the edge, so they go on before the frame.
    let out = (short * 0.011).max(1.5);
    let thick = (short * 0.03).max(3.);
    for button in look.buttons {
        use bhippi_mobile::Side;
        // Upright positions; turned, the top of the body is on the left.
        let (along, length) = (button.at, button.len);
        let rect = match (button.side, screen.landscape) {
            (Side::Left, false) => {
                Rect { x: body.x - out, y: body.y + body.h * along, w: thick, h: body.h * length }
            }
            (Side::Right, false) => Rect {
                x: body.x + body.w + out - thick,
                y: body.y + body.h * along,
                w: thick,
                h: body.h * length,
            },
            (Side::Top, false) => {
                Rect { x: body.x + body.w * along, y: body.y - out, w: body.w * length, h: thick }
            }
            (Side::Left, true) => Rect {
                x: body.x + body.w * along,
                y: body.y + body.h + out - thick,
                w: body.w * length,
                h: thick,
            },
            (Side::Right, true) => {
                Rect { x: body.x + body.w * along, y: body.y - out, w: body.w * length, h: thick }
            }
            (Side::Top, true) => Rect {
                x: body.x - out,
                y: body.y + body.h * (1. - along - length),
                w: thick,
                h: body.h * length,
            },
        };
        if button.flush {
            continue;
        }
        window.paint_quad(
            fill(to_bounds(rect), metal(0.18 * look.gloss, -0.35, 180.))
                .corner_radii(px(out.min(thick / 2.))),
        );
    }

    // The frame: lit from the top left, darker towards the bottom right,
    // with a bright line where its outer edge turns and a dark one inside.
    window.paint_quad(gpui::quad(
        to_bounds(body),
        body_corners,
        metal(0.42 * look.gloss + 0.08, -0.42, 135.),
        px((band * 0.18).clamp(0.6, 1.5)),
        shade(look.frame, 0.55 * look.gloss + 0.1),
        gpui::BorderStyle::default(),
    ));
    // The inner slope of the frame, lit the other way: this is what makes
    // the edge read as rounded metal and not a flat ring.
    let slope = inset(body, band * 0.45);
    window.paint_quad(
        fill(to_bounds(slope), metal(-0.3, 0.3 * look.gloss + 0.05, 135.))
            .corner_radii(px((body_radius - band * 0.45).max(0.))),
    );
    // A touch-sensitive strip sits in the frame's face, darker than it.
    for button in look.buttons.iter().filter(|b| b.flush) {
        let (w, len) = ((band * 0.9).max(1.5), button.len);
        let rect = if screen.landscape {
            Rect { x: body.x + body.w * button.at, y: body.y, w: body.w * len, h: w }
        } else {
            Rect { x: body.x + body.w - w, y: body.y + body.h * button.at, w, h: body.h * len }
        };
        window.paint_quad(fill(to_bounds(rect), shade(look.frame, -0.45)).corner_radii(px(w / 2.)));
    }

    // The glass: black to the screen's edge, with a faint rim of light.
    let glass = inset(body, band);
    let glass_radius = (body_radius - band).max(0.);
    window.paint_quad(gpui::quad(
        to_bounds(glass),
        Corners::all(px(glass_radius)),
        rgb(0x050506),
        px(0.75),
        rgba(0xffffff14),
        gpui::BorderStyle::default(),
    ));

    if screen.home_button {
        // The thick ends of the old shape: a round button at the bottom
        // (the right when turned) and the earpiece slit opposite it.
        let end = if screen.landscape { lit.x - body.x } else { lit.y - body.y };
        let (button, slit) = if screen.landscape {
            let mid = body.y + body.h / 2.;
            ((lit.x + lit.w + end / 2., mid), (body.x + end / 2., mid))
        } else {
            let mid = body.x + body.w / 2.;
            ((mid, lit.y + lit.h + end / 2.), (mid, body.y + end / 2.))
        };
        let disc = |(x, y): (f32, f32), r: f32| Rect { x: x - r, y: y - r, w: 2. * r, h: 2. * r };
        let ring = end * 0.3;
        window.paint_quad(
            fill(to_bounds(disc(button, ring)), metal(0.2, -0.5, 135.)).corner_radii(px(ring)),
        );
        let inner = ring - (ring * 0.14).max(1.);
        window.paint_quad(
            fill(to_bounds(disc(button, inner)), rgb(0x0b0b0d)).corner_radii(px(inner)),
        );
        let (long, thin) = (end * 0.5, (end * 0.06).max(1.5));
        let slit = if screen.landscape {
            Rect { x: slit.0 - thin / 2., y: slit.1 - long / 2., w: thin, h: long }
        } else {
            Rect { x: slit.0 - long / 2., y: slit.1 - thin / 2., w: long, h: thin }
        };
        window.paint_quad(fill(to_bounds(slit), rgb(0x1d1d21)).corner_radii(px(thin / 2.)));
    }

    let corners = Corners::all(px(screen_radius));
    let has_picture = frame.is_some();
    match frame {
        Some(frame) => {
            let _ = window.paint_image(to_bounds(lit), corners, frame, 0, false);
        }
        None => window.paint_quad(fill(to_bounds(lit), blank).corner_radii(corners)),
    }
    // A dark screen shows the room's light across its glass; a lit one is
    // left clean so nothing sits over the app.
    if !has_picture {
        window.paint_quad(
            fill(
                to_bounds(lit),
                linear_gradient(
                    125.,
                    linear_color_stop(rgba(0xffffff12), 0.),
                    linear_color_stop(rgba(0xffffff00), 0.55),
                ),
            )
            .corner_radii(corners),
        );
    }

    let over = |s: Shape| to_bounds(fit.place(s.x, s.y, s.w, s.h));
    if let Some(line) = screen.fold_line() {
        // Mid grey, so the crease shows on a dark screen and a light one.
        window.paint_quad(fill(over(line), rgba(0x8a8a8a59)));
    }
    if let Some(cut) = screen.cut() {
        let r = px(cut.radius * fit.scale);
        let none = px(0.);
        let radii = match (cut.attached, screen.landscape) {
            (false, _) => Corners::all(r),
            // A notch is square where it meets the edge it grows from.
            (true, false) => {
                Corners { top_left: none, top_right: none, bottom_right: r, bottom_left: r }
            }
            (true, true) => {
                Corners { top_left: none, top_right: r, bottom_right: r, bottom_left: none }
            }
        };
        let hole = over(cut);
        window.paint_quad(fill(hole, rgb(0x000000)).corner_radii(radii));
        // The camera's lens: glass over a dark blue iris, with one glint.
        let place = fit.place(cut.x, cut.y, cut.w, cut.h);
        let size = place.w.min(place.h) * if cut.attached { 0.42 } else { 0.62 };
        if size >= 3. {
            // In a pill or a notch the lens sits towards one end.
            let wide = place.w > place.h * 1.3;
            let tall = place.h > place.w * 1.3;
            let centre = if wide {
                (place.x + place.w - place.h / 2. - place.h * 0.1, place.y + place.h / 2.)
            } else if tall {
                (place.x + place.w / 2., place.y + place.w / 2. + place.w * 0.1)
            } else {
                (place.x + place.w / 2., place.y + place.h / 2.)
            };
            let disc = |r: f32| Rect { x: centre.0 - r, y: centre.1 - r, w: 2. * r, h: 2. * r };
            let r = size / 2.;
            window.paint_quad(fill(to_bounds(disc(r)), rgb(0x0b0d14)).corner_radii(px(r)));
            window.paint_quad(
                fill(
                    to_bounds(disc(r * 0.62)),
                    linear_gradient(
                        135.,
                        linear_color_stop(rgb(0x27314f), 0.),
                        linear_color_stop(rgb(0x05060a), 1.),
                    ),
                )
                .corner_radii(px(r * 0.62)),
            );
            let glint =
                Rect { x: centre.0 - r * 0.42, y: centre.1 - r * 0.42, w: r * 0.26, h: r * 0.26 };
            window.paint_quad(fill(to_bounds(glint), rgba(0xffffff66)).corner_radii(px(r * 0.13)));
        }
    }
    if let Some(bar) = screen.indicator() {
        window
            .paint_quad(fill(over(bar), rgba(0xffffff99)).corner_radii(px(bar.radius * fit.scale)));
    }
}

impl Render for MobilePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        let (state, previewing) = {
            let inner = self.mobile.lock();
            (inner.host.state(), inner.previewing())
        };
        let body = match self.sheet {
            _ if self.setup_open => self.render_setup(&theme, cx).into_any_element(),
            _ if !self.extras.is_empty() => self.render_compare(&theme).into_any_element(),
            Some(landscape) => self.render_sheet(landscape, &theme).into_any_element(),
            None => self.render_stage(&state, &theme, cx).into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.panel)
            .child(self.render_header(&state, &theme, cx))
            .when(previewing && !self.setup_open, |pane| {
                pane.child(self.render_address(&theme, cx))
            })
            .child(body)
            .children(self.render_run_log(&theme))
            .children(self.render_info(&theme, cx))
            .when(!self.setup_open && self.sheet.is_none(), |pane| {
                pane.child(self.render_controls(&state, &theme, cx))
            })
    }
}

impl Workspace {
    fn mobile_pane(&mut self, cx: &mut Context<Self>) -> Entity<MobilePane> {
        let store = self.store.clone();
        self.mobile.get_or_insert_with(|| cx.new(|cx| MobilePane::new(store, cx))).clone()
    }

    /// The Mobile pane's view, made the first time it is asked for.
    pub(super) fn mobile_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let pane = self.mobile_pane(cx);
        // Run builds the project of the chat in front.
        let folder = self.focused_chat_id().and_then(|id| self.chat_folder(&id));
        pane.update(cx, |pane, _| pane.set_folder(folder));
        pane.into_any_element()
    }

    /// The smoke run: see [`MobilePane::demo`].
    pub fn demo_mobile(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.mobile_pane(cx);
        pane.update(cx, |pane, cx| pane.demo(what, window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_settings_round_trip_and_cycle() {
        for zoom in Zoom::ALL {
            assert_eq!(Zoom::from_setting(&zoom.as_setting()), zoom);
        }
        // Anything odd falls back to fitting the pane.
        for odd in ["", "big", "0", "33", "-50", "1e9"] {
            assert_eq!(Zoom::from_setting(odd), Zoom::Fit, "{odd:?}");
        }
        // The button goes round every choice and comes back.
        let mut zoom = Zoom::Fit;
        let mut seen = Vec::new();
        for _ in 0..Zoom::ALL.len() {
            seen.push(zoom.label());
            zoom = zoom.next();
        }
        assert_eq!(seen, ["Fit", "100%", "75%", "50%"]);
        assert_eq!(zoom, Zoom::Fit);
        // At 100% one layout unit is one pane unit.
        assert_eq!(Zoom::Fit.scale(3.), None);
        assert!((Zoom::Percent(100).scale(2.625).unwrap() * 2.625 - 1.).abs() < 1e-6);
        assert!((Zoom::Percent(50).scale(2.).unwrap() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn favourites_drop_unknown_and_repeated_ids() {
        assert_eq!(parse_favorites("pixel-8, iphone-15,pixel-8,gone,,"), ["pixel-8", "iphone-15"]);
        assert!(parse_favorites("").is_empty());
    }
}
