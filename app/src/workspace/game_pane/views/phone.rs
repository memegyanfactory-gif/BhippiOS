//! The viewport on a paired phone (Phone mode): the pictures the player
//! makes also go to the phone's tap, and its fingers do what the mouse does
//! here. Costs nothing while no phone looks.

use bhippi_phone::{FrameTap, GameState, Phase, ViewInput};

use super::*;
use crate::workspace::PaneTab;

/// A picture's pixels, shared with the pane.
struct Shown(Arc<RenderImage>);

impl AsRef<[u8]> for Shown {
    fn as_ref(&self) -> &[u8] {
        self.0.as_bytes(0).unwrap_or_default()
    }
}

impl GamePane {
    /// The picture now shown goes to the phone too.
    pub(in crate::workspace::game_pane) fn phone_frame(&self) {
        if let (Some(tap), Some(frame), Some((_, w, h))) =
            (&self.phone, &self.frame, self.displayed)
        {
            tap.put(w, h, Arc::new(Shown(frame.clone())));
        }
    }

    fn phone_watch(&mut self, tap: Option<Arc<FrameTap>>) {
        let same = match (&self.phone, &tap) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.phone = tap;
            self.phone_frame();
        }
    }

    fn phone_state(&self) -> GameState {
        let (run, message) = match &self.run {
            Run::NoGame => ("none", None),
            Run::Starting => ("starting", None),
            Run::Stopped => ("stopped", None),
            Run::Playing => ("playing", None),
            Run::Paused => ("paused", None),
            Run::Failed(why) => ("failed", Some(why.clone())),
        };
        let selected = self.tools.selected.is_some().then(|| self.inspector.name()).flatten();
        GameState { run, message, name: self.name.clone(), selected: selected.map(str::to_string) }
    }

    fn phone_input(&mut self, input: ViewInput, cx: &mut Context<Self>) {
        // The view the keys act on, as `look_moved` picks it.
        let shown = self.views.shown();
        let view = shown.iter().position(|k| *k == self.views.active).unwrap_or(0);
        let flat = self.is_flat_view(view);
        // A slide of the whole picture is a slide of the view's height.
        let slide = |dx: f32, dy: f32| [-dx / 360., dy / 360., 0.];
        match input {
            ViewInput::Open => {}
            ViewInput::Play if self.run != Run::Playing => self.play(cx),
            ViewInput::Pause if self.run == Run::Playing => self.pause(cx),
            ViewInput::Stop if matches!(self.run, Run::Playing | Run::Paused) => self.stop(cx),
            ViewInput::Play | ViewInput::Pause | ViewInput::Stop => {}
            ViewInput::Orbit { dx, dy } if self.looking_around() => {
                if flat {
                    self.navigate(view, [0.; 2], slide(dx, dy), false, cx);
                } else {
                    self.navigate(view, [dx * 0.0065, dy * 0.0065], [0.; 3], true, cx);
                }
            }
            ViewInput::Pan { dx, dy } if self.looking_around() => {
                let travel = if flat {
                    slide(dx, dy)
                } else {
                    // As the middle button: what is looked at stays under the fingers.
                    let far = self.views.cameras.get(view).map_or(12., |c| c.distance);
                    slide(dx, dy).map(|part| part * far.clamp(0.05, 2000.))
                };
                self.navigate(view, [0.; 2], travel, false, cx);
            }
            ViewInput::Zoom { by } if self.looking_around() => self.zoom_view(view, 1. / by, cx),
            ViewInput::Focus if self.looking_around() => {
                self.send(Command::SceneFrame { all: false, view: Some(view) }, cx);
            }
            ViewInput::Tap { x, y } if matches!(self.run, Run::Stopped | Run::Paused) => {
                if let Some((sequence, w, h)) = self.displayed {
                    let at = |part: f32, side: u32| ((part * side as f32) as u32).min(side - 1);
                    let pixel = Some([at(x, w), at(y, h)]);
                    self.send(Command::ScenePick { sequence, pixel, mode: Default::default() }, cx);
                }
            }
            ViewInput::Touch { id, phase, x, y } if self.run == Run::Playing => {
                let event = match phase {
                    Phase::Down => DeviceEvent::TouchDown { id, x, y },
                    Phase::Move => DeviceEvent::TouchMove { id, x, y },
                    Phase::Up => DeviceEvent::TouchUp { id },
                };
                self.send(Command::Device { event }, cx);
                // The first finger is the pointer too, for the HUD's buttons.
                if id == 0
                    && let Some((_, w, h)) = self.displayed
                {
                    let down = match phase {
                        Phase::Down => Some(true),
                        Phase::Move => None,
                        Phase::Up => Some(false),
                    };
                    self.send(Command::Pointer { x: x * w as f32, y: y * h as f32, down }, cx);
                }
            }
            _ => {}
        }
    }
}

impl crate::workspace::Workspace {
    /// A phone looks at the Game pane (`None`: the last one stopped).
    pub fn phone_watch(&mut self, tap: Option<Arc<FrameTap>>, cx: &mut Context<Self>) {
        if let Some(pane) = &self.game {
            pane.update(cx, |pane, _| pane.phone_watch(tap));
        }
    }

    pub fn phone_state(&self, cx: &gpui::App) -> GameState {
        match &self.game {
            Some(pane) if self.is_panel_open(PaneTab::Game) => pane.read(cx).phone_state(),
            _ => GameState { run: "none", ..Default::default() },
        }
    }

    pub fn phone_input(&mut self, input: ViewInput, cx: &mut Context<Self>) {
        if let Some(pane) = &self.game {
            pane.update(cx, |pane, cx| pane.phone_input(input, cx));
        }
    }
}
