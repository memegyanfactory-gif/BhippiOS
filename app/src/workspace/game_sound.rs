//! Listening to the game's sounds in the content panel: one at a time, with
//! its wave to see where it is and to jump in. The work happens on the
//! listener's own threads (`bhippi_game::listen`); this looks at it about 30
//! times a second while a sound plays, and does nothing otherwise.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bhippi_game::content::kept_wave;
use bhippi_game::listen::{Listener, Now};
use bhippi_game::waves::Wave;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{icon_button, icon_button_sm, tooltip};
use bhippi_ui::theme::{
    ICON_SM, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme,
};
use gpui::{
    Bounds, Context, CursorStyle, EventEmitter, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, Task, Window, canvas, div, fill, hsla, point, prelude::*,
    px, size,
};

const LOOK: Duration = Duration::from_millis(33);
const BAR: f32 = 44.;
const WAVE: f32 = 30.;
const VOLUME: f32 = 64.;
/// From the middle of one line of the wave to the next, and its width.
const STEP: f32 = 4.;
const LINE: f32 = 2.;

/// Something about the sound changed: which, whether it plays, where it is.
pub(super) struct Changed;

#[derive(Clone, Copy, PartialEq)]
enum Held {
    Wave,
    Volume,
}

pub(super) struct SoundPlayer {
    root: PathBuf,
    listener: Listener,
    now: Now,
    /// The sound the bar shows, relative to the project.
    path: Option<String>,
    wave: Option<Arc<Wave>>,
    volume: f32,
    muted: bool,
    /// What the pointer holds, and where on the wave it would jump to.
    held: Option<Held>,
    aim: f64,
    looking: bool,
    reading: Task<()>,
}

impl EventEmitter<Changed> for SoundPlayer {}

impl SoundPlayer {
    pub fn new(root: PathBuf, _: &mut Context<Self>) -> Self {
        Self {
            root,
            listener: Listener::new(),
            now: Now::default(),
            path: None,
            wave: None,
            volume: 0.8,
            muted: false,
            held: None,
            aim: 0.,
            looking: false,
            reading: Task::ready(()),
        }
    }

    /// The sound that is heard now (not one that is paused).
    pub fn playing(&self) -> Option<&str> {
        self.path.as_deref().filter(|_| self.now.playing || self.now.starting)
    }

    /// The sound the bar is for.
    pub fn shown(&self) -> Option<&str> {
        self.path.as_deref()
    }

    /// Seconds, 0 until it is known.
    fn length(&self) -> f64 {
        match &self.wave {
            Some(w) if self.now.length == 0. => w.seconds(),
            _ => self.now.length,
        }
    }

    /// Shows a sound in the bar without playing it; another one stops.
    pub fn show(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.path.as_deref() == Some(path) {
            return;
        }
        self.stop(cx);
        self.path = Some(path.into());
        self.read(cx);
    }

    /// Plays a sound from its start, in place of the one before.
    pub fn play(&mut self, path: &str, cx: &mut Context<Self>) {
        self.play_from(path, 0., cx);
    }

    fn play_from(&mut self, path: &str, from: f64, cx: &mut Context<Self>) {
        self.path = Some(path.into());
        self.sound(cx);
        self.listener.play(&self.root.join(path), from);
        // Read again each time: the file may be another one by now.
        self.read(cx);
        self.look(cx);
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.listener.pause();
        self.look(cx);
    }

    pub fn resume(&mut self, cx: &mut Context<Self>) {
        // After its end, or when only shown, the file is opened afresh.
        match self.path.clone() {
            Some(p) if self.now.path.is_none() || self.now.position == 0. => self.play(&p, cx),
            Some(_) => {
                self.listener.resume();
                self.look(cx);
            }
            None => {}
        }
    }

    /// Plays or pauses a sound: for its tile and the space bar.
    pub fn toggle(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.path.as_deref() != Some(path) {
            self.play(path, cx);
        } else if self.playing().is_some() {
            self.pause(cx);
        } else {
            self.resume(cx);
        }
    }

    /// Stops, and puts the bar away.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.listener.stop();
        (self.now, self.path, self.wave, self.held) = (Now::default(), None, None, None);
        self.reading = Task::ready(());
        self.tell(cx);
    }

    /// Goes to a part of the length, 0 to 1.
    pub fn seek(&mut self, to: f64, cx: &mut Context<Self>) {
        match (&self.now.path, self.path.clone()) {
            // Not opened yet: from there on.
            (None, Some(p)) => self.play_from(&p, to, cx),
            (Some(_), _) => {
                self.listener.seek(to);
                self.look(cx);
            }
            _ => {}
        }
    }

    /// 0 to 1.
    pub fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        (self.volume, self.muted) = (volume.clamp(0., 1.), false);
        self.sound(cx);
    }

    fn sound(&mut self, cx: &mut Context<Self>) {
        self.listener.set_volume(if self.muted { 0. } else { self.volume });
        self.tell(cx);
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        cx.emit(Changed);
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else { return };
        let root = self.root.clone();
        self.reading = cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move { kept_wave(&root, &path) }).await;
            let _ = this.update(cx, |this, cx| {
                match read {
                    Ok(w) => this.wave = Some(Arc::new(w)),
                    Err(e) => {
                        this.wave = None;
                        this.now.error.get_or_insert(e);
                    }
                }
                this.tell(cx);
            });
        });
    }

    /// Follows the sound until it is still again.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.take(cx);
        if std::mem::replace(&mut self.looking, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut still = 0;
            loop {
                cx.background_executor().timer(LOOK).await;
                let Ok(moving) = this.update(cx, |this, cx| {
                    this.take(cx);
                    this.now.playing || this.now.starting
                }) else {
                    return;
                };
                // A few looks more: what was just asked for shows by then.
                still = if moving { 0 } else { still + 1 };
                if still > 4 {
                    let _ = this.update(cx, |this, _| this.looking = false);
                    return;
                }
            }
        })
        .detach();
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        let now = self.listener.now();
        if now != self.now {
            self.now = now;
            self.tell(cx);
        }
    }

    fn hold(&mut self, what: Held, at: f32, cx: &mut Context<Self>) {
        self.held = Some(what);
        self.drag(at, cx);
    }

    fn drag(&mut self, at: f32, cx: &mut Context<Self>) {
        match self.held {
            Some(Held::Wave) => {
                self.aim = f64::from(at);
                cx.notify();
            }
            Some(Held::Volume) => self.set_volume(at, cx),
            None => {}
        }
    }

    fn drop_held(&mut self, cx: &mut Context<Self>) {
        // The jump is made once, where the pointer lets go.
        if self.held.take() == Some(Held::Wave) {
            self.seek(self.aim, cx);
        }
        cx.notify();
    }

    /// A strip that is clicked and dragged along, also beyond its ends.
    fn strip(
        &self,
        what: Held,
        paint: impl Fn(Bounds<Pixels>, &mut Window) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Canvas<()> {
        let (me, held) = (cx.entity(), self.held);
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                paint(b, window);
                let part = move |p: Point<Pixels>| {
                    (f32::from(p.x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 1.)
                };
                if held == Some(what) {
                    let this = me.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase.bubble() {
                            let inside = Bounds::new(Point::default(), window.viewport_size())
                                .contains(&e.position);
                            this.update(cx, |this, cx| {
                                if e.pressed_button == Some(MouseButton::Left) {
                                    this.drag(part(e.position), cx);
                                } else if inside {
                                    // Let go where the window did not hear it.
                                    this.drop_held(cx);
                                }
                            });
                        }
                    });
                    let this = me.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() {
                            this.update(cx, |this, cx| this.drop_held(cx));
                        }
                    });
                } else {
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                        if phase.bubble()
                            && e.button == MouseButton::Left
                            && b.contains(&e.position)
                        {
                            cx.stop_propagation();
                            me.update(cx, |this, cx| this.hold(what, part(e.position), cx));
                        }
                    });
                }
            },
        )
    }

    fn wave(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Canvas<()> {
        let length = self.length();
        let at = match self.held {
            Some(Held::Wave) => self.aim,
            _ if length > 0. => self.now.position / length,
            _ => 0.,
        } as f32;
        let (played, rest) = (colour(), Hsla::from(theme.text_muted).opacity(0.38));
        let (head, wave) = (Hsla::from(theme.text), self.wave.clone());
        let started = at > 0. || self.now.playing;
        self.strip(
            Held::Wave,
            move |b, window| {
                let (wide, middle) = (f32::from(b.size.width), b.center().y);
                let n = (wide / STEP).floor().max(1.) as usize;
                // Without its wave yet: a dotted line, as for silence.
                let heights = wave.as_ref().map_or_else(|| vec![[0.; 2]; n], |w| w.heights(n));
                let gone = at * wide;
                for (i, [top, _]) in heights.into_iter().enumerate() {
                    let x = (i as f32 + 0.5) * STEP - LINE / 2.;
                    let tall = (top * f32::from(b.size.height)).max(LINE);
                    let line = Bounds::new(
                        point(b.left() + px(x), middle - px(tall / 2.)),
                        size(px(LINE), px(tall)),
                    );
                    let ink = if started && x < gone { played } else { rest };
                    window.paint_quad(fill(line, ink).corner_radii(px(LINE / 2.)));
                }
                if started {
                    let x = b.left() + px(gone.min(wide - 1.));
                    let line = Bounds::new(point(x, b.top()), size(px(1.), b.size.height));
                    window.paint_quad(fill(line, head));
                }
            },
            cx,
        )
    }

    fn volume_strip(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Canvas<()> {
        let v = if self.muted { 0. } else { self.volume };
        let (full, rest) = (Hsla::from(theme.text_muted), Hsla::from(theme.border));
        let knob = Hsla::from(theme.text);
        self.strip(
            Held::Volume,
            move |b, window| {
                let (wide, middle) = (f32::from(b.size.width), b.center().y);
                let bar =
                    |w: f32| Bounds::new(point(b.left(), middle - px(1.5)), size(px(w), px(3.)));
                window.paint_quad(fill(bar(wide), rest).corner_radii(px(1.5)));
                window.paint_quad(fill(bar(wide * v), full).corner_radii(px(1.5)));
                let x = b.left() + px(v * (wide - 10.));
                let dot = Bounds::new(point(x, middle - px(5.)), size(px(10.), px(10.)));
                window.paint_quad(fill(dot, knob).corner_radii(px(5.)));
            },
            cx,
        )
    }
}

/// The colour of sounds, as on their tags and tiles.
fn colour() -> Hsla {
    hsla(250. / 360., 0.45, 0.62, 1.)
}

/// Minutes and seconds, with tenths for a sound as short as an effect.
fn clock(seconds: f64, length: f64) -> String {
    if length < 10. {
        let tenths = (seconds.max(0.) * 10.).round() as u64;
        return format!("{}.{} s", tenths / 10, tenths % 10);
    }
    let s = seconds.max(0.) as u64;
    if s >= 3600 {
        return format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    }
    format!("{}:{:02}", s / 60, s % 60)
}

impl Render for SoundPlayer {
    /// The bar for the foot of the content panel; nothing without a sound.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        if self.path.is_none() {
            return div();
        }
        let on = self.playing().is_some();
        let (glyph, words) =
            if on { (Icon::Pause, "Pause") } else { (Icon::Play, "Play this sound") };
        let length = self.length();
        let at = match self.held {
            Some(Held::Wave) => self.aim * length,
            _ => self.now.position,
        };
        let loud = if self.muted { 0. } else { self.volume };
        let speaker = match loud {
            0. => Icon::VolumeOff,
            v if v < 0.5 => Icon::VolumeDown,
            _ => Icon::VolumeUp,
        };
        let middle = div().flex_1().min_w_0().h(px(WAVE));
        let middle = match &self.now.error {
            Some(e) => middle
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .child(icon(Icon::AlertCircle).size(px(ICON_SM)).text_color(theme.danger))
                .child(div().min_w_0().truncate().text_color(theme.text).child(e.clone()))
                .id("sound-error")
                .tooltip(tooltip(e.clone())),
            None => middle
                .id("sound-wave")
                .cursor(CursorStyle::PointingHand)
                .child(self.wave(&theme, cx).size_full()),
        };
        div()
            .flex_none()
            .w_full()
            .h(px(BAR))
            .px(px(SPACE_MD))
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .child(icon_button("sound-play", glyph, on, &theme).tooltip(tooltip(words)).on_click(
                cx.listener(|this, _, _, cx| {
                    if this.playing().is_some() {
                        this.pause(cx);
                    } else {
                        this.resume(cx);
                    }
                }),
            ))
            .child(middle)
            .when(length > 0., |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(SPACE_XS))
                        // Wide enough for any time in it: nothing moves.
                        .child(
                            div()
                                .min_w(px(34.))
                                .flex()
                                .justify_end()
                                .text_color(theme.text)
                                .child(clock(at, length)),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(format!("/ {}", clock(length, length))),
                        ),
                )
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .pl(px(SPACE_XS))
                    .pr(px(SPACE_MD))
                    .py(px(2.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_raised)
                    .child(
                        icon_button_sm("sound-mute", speaker, &theme)
                            .tooltip(tooltip(if loud > 0. { "Mute" } else { "Sound on" }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.muted = !this.muted;
                                if !this.muted && this.volume < 0.05 {
                                    this.volume = 0.5;
                                }
                                this.sound(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("sound-volume")
                            .w(px(VOLUME))
                            .h(px(20.))
                            .cursor(CursorStyle::PointingHand)
                            .tooltip(tooltip("Volume"))
                            .child(self.volume_strip(&theme, cx).size_full()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn times_are_short_and_readable() {
        assert_eq!(clock(0.34, 0.8), "0.3 s");
        assert_eq!(clock(61.9, 184.), "1:01");
        assert_eq!(clock(3725., 4000.), "1:02:05");
        assert_eq!(clock(-1., 20.), "0:00");
    }
}
