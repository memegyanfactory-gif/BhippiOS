//! Windows apps in the dock: the list (Settings › Desktop › Apps, added from
//! the Start menu or by browsing to an `.exe`/`.lnk`), their real icons, a
//! launcher grid, and each app's window (running dot, click to focus,
//! right-click to open, quit or remove).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bhippi_computer::apps::{self as winapps, DockApp};
use bhippi_computer::shortcuts::Shortcut;
use bhippi_computer::{DOCK_APPS_KEY, TopWindowInfo};
use bhippi_ui::TextInput;
use gpui::{
    AnyElement, Context, Entity, FontWeight, ObjectFit, RenderImage, ScrollHandle, SharedString,
    StyledImage, Window, div, img, prelude::*, px, rgba,
};

use super::settings::{button, note};
use super::{Shell, art, dock, glass};

/// Icon size asked of the shell (the dock magnifies up to ~83 px).
const ICON_PX: u32 = 96;
/// How often open windows are looked up.
const WATCH: Duration = Duration::from_millis(1500);

/// The apps' state, kept by the shell.
#[derive(Default)]
pub struct AppsState {
    pub list: Vec<DockApp>,
    /// Icons by lower-case path (`None` while loading or when there is none).
    icons: HashMap<String, Option<Arc<RenderImage>>>,
    /// Each app's front-most window, by app id.
    pub running: HashMap<String, isize>,
    /// Every taskbar window, from the last look.
    pub windows: Vec<TopWindowInfo>,
    watching: bool,
    /// The Start menu's programs, once read (`Some(empty)` while reading).
    start_menu: Option<Vec<Shortcut>>,
    reading_start_menu: bool,
    pub picker_open: bool,
    filter: Option<Entity<TextInput>>,
    picker_scroll: ScrollHandle,
    /// The right-click menu: the app and the icon's centre.
    pub menu: Option<(String, f32)>,
    pub launcher_open: bool,
    /// The smoke run's made-up lists: nothing is launched or watched.
    demo: bool,
}

fn icon_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

impl Shell {
    fn save_apps(&mut self) {
        let json = winapps::to_json(&self.apps.list);
        self.save_setting(DOCK_APPS_KEY, &json);
    }

    /// Reads the saved apps and starts loading their icons and watching their windows.
    pub fn load_dock_apps(&mut self, cx: &mut Context<Self>) {
        self.apps.list =
            self.setting(DOCK_APPS_KEY).map(|t| winapps::parse_list(&t)).unwrap_or_default();
        for path in self.apps.list.iter().map(|a| a.path.clone()).collect::<Vec<_>>() {
            self.load_icon(&path, cx);
        }
        if !self.apps.list.is_empty() {
            self.watch_windows(cx);
        }
    }

    /// The smoke run: a made-up dock list and Start menu (system programs
    /// for real icons). Nothing is launched and no input is sent.
    pub fn demo_apps(&mut self, picker: bool, window: &mut Window, cx: &mut Context<Self>) {
        let system = |name: &str, file: &str| DockApp {
            name: name.into(),
            path: PathBuf::from(format!(r"C:\Windows\System32\{file}")),
            args: String::new(),
        };
        self.apps.demo = true;
        self.apps.list = vec![
            system("Notepad", "notepad.exe"),
            system("Calculator", "calc.exe"),
            system("Paint", "mspaint.exe"),
            system("Command Prompt", "cmd.exe"),
        ];
        self.apps.running = HashMap::from([(self.apps.list[0].id(), 1)]);
        let shortcut = |name: &str, file: &str| Shortcut {
            name: name.into(),
            lnk: PathBuf::from(format!(r"C:\ProgramData\Start Menu\{name}.lnk")),
            target: Some(PathBuf::from(format!(r"C:\Windows\System32\{file}"))),
            args: String::new(),
        };
        self.apps.start_menu = Some(vec![
            shortcut("Calculator", "calc.exe"),
            shortcut("Character Map", "charmap.exe"),
            shortcut("Command Prompt", "cmd.exe"),
            shortcut("Notepad", "notepad.exe"),
            shortcut("Paint", "mspaint.exe"),
            shortcut("Registry Editor", "regedit.exe"),
            shortcut("Remote Desktop Connection", "mstsc.exe"),
            shortcut("Snipping Tool", "SnippingTool.exe"),
            shortcut("Task Manager", "Taskmgr.exe"),
        ]);
        let paths: Vec<PathBuf> = self
            .apps
            .list
            .iter()
            .map(|a| a.path.clone())
            .chain(self.apps.start_menu.iter().flatten().map(|s| s.launch_path().to_path_buf()))
            .collect();
        for path in paths {
            self.load_icon(&path, cx);
        }
        if picker {
            self.apps.picker_open = true;
            self.ensure_filter(window, cx);
        }
        cx.notify();
    }

    pub fn open_launcher(&mut self, cx: &mut Context<Self>) {
        self.apps.launcher_open = true;
        cx.notify();
    }

    /// The smoke run: the right-click menu on the first (running) app.
    pub fn demo_app_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(app) = self.apps.list.first() {
            // Placed over its icon once the dock has laid it out.
            self.apps.menu = Some((app.id(), f32::NAN));
        }
        cx.notify();
    }

    fn load_icon(&mut self, path: &Path, cx: &mut Context<Self>) {
        let key = icon_key(path);
        if self.apps.icons.contains_key(&key) {
            return;
        }
        self.apps.icons.insert(key.clone(), None);
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    let icon = winapps::icon_for(&path, ICON_PX)?;
                    let image = image::RgbaImage::from_raw(icon.width, icon.height, icon.rgba)?;
                    Some(bhippi_media::to_render_image(image))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.apps.icons.insert(key, made);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn app_icon(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.apps.icons.get(&icon_key(path)).cloned().flatten()
    }

    /// Looks up open windows every 1.5 s while there are apps in the dock.
    fn watch_windows(&mut self, cx: &mut Context<Self>) {
        if self.apps.watching || self.apps.demo {
            return;
        }
        self.apps.watching = true;
        cx.spawn(async move |this, cx| {
            loop {
                let windows = cx.background_spawn(async { bhippi_computer::top_windows() }).await;
                let alive = this.update(cx, |this, cx| {
                    if this.apps.demo {
                        return;
                    }
                    let running: HashMap<String, isize> =
                        winapps::match_windows(&this.apps.list, &windows)
                            .into_iter()
                            .zip(&this.apps.list)
                            .filter_map(|(w, app)| w.map(|w| (app.id(), w.hwnd)))
                            .collect();
                    if running != this.apps.running {
                        this.apps.running = running;
                        cx.notify();
                    }
                    this.apps.windows = windows;
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(WATCH).await;
            }
        })
        .detach();
    }

    pub fn add_app(&mut self, app: DockApp, cx: &mut Context<Self>) {
        if self.apps.list.iter().any(|a| a.id() == app.id()) {
            return;
        }
        self.load_icon(&app.path.clone(), cx);
        self.apps.list.push(app);
        self.save_apps();
        self.watch_windows(cx);
        cx.notify();
    }

    pub fn remove_app(&mut self, id: &str, cx: &mut Context<Self>) {
        self.apps.list.retain(|a| a.id() != id);
        self.apps.menu = None;
        self.save_apps();
        cx.notify();
    }

    /// Click in the dock or the launcher: focus its window, else start it.
    /// True when it starts (the icon bounces).
    pub(super) fn activate_app(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        self.apps.menu = None;
        self.apps.launcher_open = false;
        if self.apps.demo {
            return false;
        }
        if let Some(hwnd) = self.apps.running.get(id)
            && winapps::focus_window(*hwnd)
        {
            return false;
        }
        let Some(app) = self.apps.list.iter().find(|a| a.id() == id).cloned() else { return false };
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { winapps::launch(&app) }).await;
            if let Err(err) = result {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.into());
                    cx.notify();
                });
            }
        })
        .detach();
        true
    }

    /// Asks every window of the app to close (it may ask to save first).
    fn quit_app(&mut self, id: &str, cx: &mut Context<Self>) {
        self.apps.menu = None;
        let Some(app) = self.apps.list.iter().find(|a| a.id() == id) else { return };
        if !self.apps.demo {
            for window in &self.apps.windows {
                if window.exe.as_deref().is_some_and(|exe| app.owns(exe)) {
                    winapps::close_window(window.hwnd);
                }
            }
        }
        cx.notify();
    }

    fn browse_for_app(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add to the dock".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let probe = path.clone();
            let resolved = cx
                .background_spawn(async move {
                    let _com = bhippi_computer::win::ComGuard::init();
                    bhippi_computer::shortcuts::resolve(&probe)
                })
                .await;
            let _ = this.update(cx, |this, cx| match DockApp::from_path(&path, resolved) {
                Some(app) => this.add_app(app, cx),
                None => {
                    this.error = Some("Pick a program (.exe) or a shortcut (.lnk).".into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn open_start_menu_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apps.picker_open = true;
        self.ensure_filter(window, cx);
        if self.apps.start_menu.is_none() && !self.apps.reading_start_menu {
            self.apps.reading_start_menu = true;
            cx.spawn(async move |this, cx| {
                let list = cx
                    .background_spawn(async { bhippi_computer::shortcuts::list_start_menu() })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    for path in
                        list.iter().map(|s| s.launch_path().to_path_buf()).collect::<Vec<_>>()
                    {
                        this.load_icon(&path, cx);
                    }
                    this.apps.start_menu = Some(list);
                    this.apps.reading_start_menu = false;
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn ensure_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.apps.filter.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search programs", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input.update(cx, |input, _| input.focus(window));
        self.apps.filter = Some(input);
    }

    /// One icon: the real one, else a folder tile with the initial.
    fn app_art(&self, path: &Path, name: &str, size: f32) -> AnyElement {
        match self.app_icon(path) {
            Some(image) => div()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .child(img(image).size(px(size * 0.86)).object_fit(ObjectFit::Contain))
                .into_any_element(),
            None => {
                let colour = dock::tile_colour(name);
                div()
                    .size(px(size))
                    .relative()
                    .child(img(art::folder_tile(colour)).absolute().inset_0().size_full())
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(size * 0.42))
                            .bottom(px(size * 0.1))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(size * 0.3))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xffffffff))
                            .child(dock::initial(name)),
                    )
                    .into_any_element()
            }
        }
    }

    /// A dock app's art at `size`.
    pub(super) fn dock_app_art(&self, id: &str, size: f32) -> AnyElement {
        match self.apps.list.iter().find(|a| a.id() == id) {
            Some(app) => self.app_art(&app.path, &app.name, size),
            None => div().into_any_element(),
        }
    }

    /// Settings › Desktop › Apps.
    pub(super) fn render_apps_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap_1();
        if self.apps.list.is_empty() {
            list =
                list.child(note("No apps yet. Add programs from the Start menu or browse to one."));
        }
        for app in self.apps.list.clone() {
            let id = app.id();
            let running = self.apps.running.contains_key(&id);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .bg(rgba(0xffffff0d))
                    .child(self.app_art(&app.path, &app.name, 30.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::MEDIUM).child(app.name.clone()))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(glass::muted())
                                    .truncate()
                                    .child(app.path.display().to_string()),
                            ),
                    )
                    .when(running, |row| {
                        row.child(
                            div().text_size(px(12.)).text_color(rgba(0x57d68dff)).child("Running"),
                        )
                    })
                    .child(
                        button(SharedString::from(format!("app-remove-{id}")), "Remove")
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_app(&id, cx))),
                    ),
            );
        }

        let actions = div()
            .flex()
            .gap_2()
            .child(button("apps-start-menu", "Add from Start menu…").on_click(
                cx.listener(|this, _, window, cx| this.open_start_menu_picker(window, cx)),
            ))
            .child(
                button("apps-browse", "Browse…")
                    .on_click(cx.listener(|this, _, _, cx| this.browse_for_app(cx))),
            );

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Apps in the dock"))
            .child(note(
                "Any installed Windows program, with its own icon, after the divider in the dock. Click \
                 opens it or brings its window forward; right-click to quit it or remove it.",
            ))
            .child(list)
            .child(actions)
            .when(self.apps.picker_open, |d| d.child(self.render_start_menu_picker(cx)))
            .into_any_element()
    }

    fn render_start_menu_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = self
            .apps
            .filter
            .as_ref()
            .map(|f| f.read(cx).text().trim().to_lowercase())
            .unwrap_or_default();
        let added: HashSet<String> = self.apps.list.iter().map(DockApp::id).collect();
        let mut rows = div().flex().flex_col().gap_0p5();
        match &self.apps.start_menu {
            None => rows = rows.child(note("Reading the Start menu…")),
            Some(list) => {
                let shown: Vec<&Shortcut> = list
                    .iter()
                    .filter(|s| query.is_empty() || s.name.to_lowercase().contains(&query))
                    .collect();
                if shown.is_empty() {
                    rows = rows.child(note("No programs match."));
                }
                for (i, shortcut) in shown.into_iter().enumerate() {
                    let app = DockApp {
                        name: shortcut.name.clone(),
                        path: shortcut.launch_path().to_path_buf(),
                        args: if shortcut.target.is_some() {
                            shortcut.args.clone()
                        } else {
                            String::new()
                        },
                    };
                    let is_added = added.contains(&app.id());
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("start-menu-{i}")))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .hover(|s| s.bg(rgba(0xffffff0f)))
                            .child(self.app_art(&app.path, &app.name, 24.))
                            .child(div().flex_1().min_w_0().truncate().child(app.name.clone()))
                            .child(if is_added {
                                div()
                                    .text_size(px(12.))
                                    .text_color(glass::muted())
                                    .child("In the dock")
                                    .into_any_element()
                            } else {
                                button(SharedString::from(format!("start-menu-add-{i}")), "Add")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.add_app(app.clone(), cx)
                                    }))
                                    .into_any_element()
                            }),
                    );
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(10.))
            .border_1()
            .border_color(glass::edge())
            .bg(rgba(0x00000033))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().font_weight(FontWeight::MEDIUM).child("Start menu"))
                    .child(div().flex_1())
                    .child(button("start-menu-close", "Done").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.apps.picker_open = false;
                            cx.notify();
                        },
                    ))),
            )
            .children(self.apps.filter.clone().map(|input| {
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .bg(rgba(0xffffff14))
                    .border_1()
                    .border_color(glass::edge())
                    .child(input)
            }))
            .child(
                div()
                    .id("start-menu-list")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .track_scroll(&self.apps.picker_scroll)
                    .child(rows),
            )
            .into_any_element()
    }

    /// The launcher: every dock app in a grid over the desktop.
    pub(super) fn render_launcher(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.apps.launcher_open {
            return None;
        }
        let mut grid = div().flex().flex_wrap().justify_center().gap(px(28.)).max_w(px(760.));
        for app in &self.apps.list {
            let id = app.id();
            let running = self.apps.running.contains_key(&id);
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("launcher-{id}")))
                    .w(px(128.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .rounded(px(14.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff1a)))
                    .child(self.app_art(&app.path, &app.name, 72.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(13.))
                            .when(running, |d| {
                                d.child(div().size(px(5.)).rounded_full().bg(rgba(0xffffffd9)))
                            })
                            .child(div().max_w(px(118.)).truncate().child(app.name.clone())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_app(&id, cx);
                        cx.notify();
                    })),
            );
        }
        let body = if self.apps.list.is_empty() {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(div().text_size(px(15.)).child("No apps in the dock yet."))
                .child(button("launcher-add", "Add apps…").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.apps.launcher_open = false;
                        this.open_settings(super::settings::Section::Desktop, cx);
                    },
                )))
                .into_any_element()
        } else {
            grid.into_any_element()
        };
        Some(
            div()
                .id("launcher")
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_6()
                .bg(rgba(0x0a0a0cc4))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.apps.launcher_open = false;
                    cx.notify();
                }))
                .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child("Apps"))
                .child(body)
                .into_any_element(),
        )
    }

    /// The right-click menu above a dock app.
    pub(super) fn render_app_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (id, centre) = self.apps.menu.clone()?;
        let app = self.apps.list.iter().find(|a| a.id() == id)?;
        let centre = if centre.is_nan() {
            self.dock.icon_centre(&dock::DockKey::App(id.clone())).map_or(600., |(x, _)| x)
        } else {
            centre
        };
        let running = self.apps.running.contains_key(&id);
        let item = |key: &str, label: &str| {
            div()
                .id(SharedString::from(format!("app-menu-{key}")))
                .px_3()
                .py(px(5.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x3b82f6ff)))
                .child(label.to_string())
        };
        let (open_id, quit_id, remove_id) = (id.clone(), id.clone(), id.clone());
        let viewport = window.viewport_size();
        let width = 190.;
        let left = (centre - width / 2.).clamp(8., f32::from(viewport.width) - width - 8.);
        let menu = div()
            .id("app-menu")
            .occlude()
            .absolute()
            .left(px(left))
            .bottom(px(dock::BOTTOM + dock::SHELF + 14.))
            .w(px(width))
            .p_1()
            .flex()
            .flex_col()
            .rounded(px(9.))
            .bg(rgba(0x1e1e22f2))
            .border_1()
            .border_color(glass::edge())
            .shadow_lg()
            .text_size(px(13.))
            .child(
                div().px_3().py_1().text_color(glass::muted()).truncate().child(app.name.clone()),
            )
            .child(item("open", if running { "Show" } else { "Open" }).on_click(cx.listener(
                move |this, _, _, cx| {
                    if this.activate_app(&open_id, cx) {
                        this.dock_bounce_app(&open_id);
                    }
                    cx.notify();
                },
            )))
            .when(running, |m| {
                m.child(
                    item("quit", "Quit")
                        .on_click(cx.listener(move |this, _, _, cx| this.quit_app(&quit_id, cx))),
                )
            })
            .child(div().h(px(1.)).my_1().bg(glass::edge()))
            .child(
                item("remove", "Remove from dock")
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_app(&remove_id, cx))),
            );
        // A click anywhere else closes it.
        Some(
            div()
                .id("app-menu-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.apps.menu = None;
                        cx.notify();
                    }),
                )
                .child(menu)
                .into_any_element(),
        )
    }
}
