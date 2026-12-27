//! In the picture, too, what was deleted falls to dust (`docs/video-plan.md`
//! §14.13): the picture without it is there at once, and over it the pieces
//! of the old one that are not in it any more drift away.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_ui::status::motion;
use bhippi_video::{Clip, Id};
use gpui::{
    Bounds, Canvas, Context, Corners, DevicePixels, Pixels, RenderImage, Styled as _, Window,
    canvas, point, px, size,
};

use super::Desk;
use super::picture::covering;
use crate::dust::{self, Bit, Grid};
use crate::stage::Painted;

/// The pieces drift so far, in points.
const FAR: f32 = 60.0;
/// The picture without it has to be there by then.
const WAITS: Duration = Duration::from_millis(600);
/// More of them at once would only be noise.
const MOST: usize = 4;

/// A picture that had something in it that is gone now.
struct Fall {
    was: Arc<RenderImage>,
    /// One of the clips that were deleted.
    clip: Id,
    bits: Arc<[Bit]>,
    /// How large the frame was, in points.
    frame: [f32; 2],
    since: Instant,
}

#[derive(Default)]
pub(super) struct Falls {
    /// Pixels of the screen for one point.
    scale: f32,
    /// Something was deleted, and the picture without it is not there yet.
    waits: Option<(Id, Instant)>,
    all: Vec<Fall>,
}

impl Falls {
    fn waits(&self) -> bool {
        self.waits.as_ref().is_some_and(|(_, since)| since.elapsed() < WAITS)
    }

    /// Lets go of those that are over, and of those for which `gone` says so.
    /// Their pictures are not needed any more.
    fn over(&mut self, gone: impl Fn(&Id) -> bool) -> Vec<Arc<RenderImage>> {
        let done = |f: &Fall| f.since.elapsed().as_secs_f32() >= dust::LASTS || gone(&f.clip);
        self.all.extract_if(.., |f| done(f)).map(|f| f.was).collect()
    }

    /// So much is seen of what takes the place of what fell last.
    pub fn after(&self) -> f32 {
        self.all.last().map_or(1.0, |f| dust::after(f.since))
    }

    pub fn clear(&mut self) -> Vec<Arc<RenderImage>> {
        self.waits = None;
        self.over(|_| true)
    }
}

impl Desk {
    /// Something has changed, and these clips were deleted: what is seen of
    /// them falls apart as soon as the picture without them is there. When
    /// nothing is left there is none, and all of it does.
    pub(super) fn deleted(&mut self, gone: &[Arc<Clip>], cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        // One that is back does not fall any more.
        let old = self.falls.over(|id| video.clip(id).is_some());
        self.let_go(old);
        let (p, at) = (&self.player, self.at(cx));
        let rests = !p.plays && !p.drags && p.peek.is_none();
        let here = gone.iter().find(|c| c.at <= at && at < c.end());
        let clip = here.filter(|_| rests && motion(cx)).map(|c| c.id.clone());
        let was = clip.and_then(|clip| Some((clip, p.painted.clone()?)));
        self.falls.waits = None;
        let Some((clip, was)) = was else { return };
        if video.place(self.line.read(cx).comp().map(|c| &**c)).is_some_and(|p| p.is_empty()) {
            let bits = self.apart(&was, None, true);
            self.fall(clip, was, bits);
        } else {
            self.falls.waits = Some((clip, Instant::now()));
        }
    }

    /// The player has painted another picture.
    pub(super) fn painted(&mut self, new: Painted) {
        let waits = self.falls.waits() && !self.player.plays;
        // A better one comes at once: until then it would only be a flash.
        if waits && new.shown.rough {
            return;
        }
        let alike = self.player.sharp == new.shown.sharp;
        let own = &mut self.player;
        (own.late, own.clear, own.sharp) = (new.shown.late, new.shown.clear, new.shown.sharp);
        let Some(was) = own.painted.replace(new.image.clone()) else { return };
        if waits {
            let bits = self.apart(&was, Some(&new.image), alike);
            if !bits.is_empty()
                && let Some((clip, _)) = self.falls.waits.take()
            {
                self.fall(clip, was.clone(), bits);
            }
        }
        self.let_go(vec![was]);
    }

    /// The pieces of the old picture that are not in the new one.
    fn apart(&self, was: &RenderImage, now: Option<&RenderImage>, alike: bool) -> Vec<Bit> {
        let size = points(self.frame.get());
        if size[0] < 1.0 || size[1] < 1.0 {
            return Vec::new();
        }
        let grid = Grid { size, scale: self.falls.scale.max(1.0), alike };
        dust::between(was, now, &grid, FAR)
    }

    fn fall(&mut self, clip: Id, was: Arc<RenderImage>, bits: Vec<Bit>) {
        if self.falls.all.len() >= MOST {
            let first = self.falls.all.remove(0).was;
            self.let_go(vec![first]);
        }
        let (bits, frame) = (bits.into(), points(self.frame.get()));
        self.falls.all.push(Fall { was, clip, bits, frame, since: Instant::now() });
    }

    /// These pictures are not needed here any more, unless something else
    /// still shows them.
    fn let_go(&mut self, images: Vec<Arc<RenderImage>>) {
        let shown = self.player.painted.iter().chain(self.falls.all.iter().map(|f| &f.was));
        let shown: Vec<_> = shown.map(Arc::as_ptr).collect();
        let old = images.into_iter().filter(|i| !shown.contains(&Arc::as_ptr(i)));
        self.player.old.extend(old);
    }

    /// What falls, over the picture. `at`: where that was in the window, when
    /// it is not there any more.
    pub(super) fn falling(
        &mut self,
        at: Option<Bounds<Pixels>>,
        window: &mut Window,
    ) -> Option<Canvas<()>> {
        self.falls.scale = window.scale_factor();
        let old = self.falls.over(|_| false);
        self.let_go(old);
        if self.falls.all.is_empty() {
            return None;
        }
        window.request_animation_frame();
        let all: Vec<_> = self.falls.all.iter().map(Fall::now).collect();
        let paint = canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let b = at.unwrap_or(b);
                window.paint_layer(b.dilate(px(FAR * 1.6)), |window| {
                    for (image, bits, frame, t) in &all {
                        paint(image, bits, *frame, *t, b, window);
                    }
                });
            },
        );
        Some(paint.absolute().inset_0())
    }
}

type Now = (Arc<RenderImage>, Arc<[Bit]>, [f32; 2], f32);

impl Fall {
    fn now(&self) -> Now {
        (self.was.clone(), self.bits.clone(), self.frame, self.since.elapsed().as_secs_f32())
    }
}

fn points(b: Bounds<Pixels>) -> [f32; 2] {
    [b.size.width, b.size.height].map(f32::from)
}

fn paint(
    image: &Arc<RenderImage>,
    bits: &[Bit],
    was: [f32; 2],
    t: f32,
    frame: Bounds<Pixels>,
    window: &mut Window,
) {
    // The part of the image that was seen, in its own pixels.
    let some = covering(image.size(0), frame.size);
    let some = [some.origin.x, some.origin.y, some.size.width, some.size.height];
    let [sx, sy, sw, sh] = some.map(|n| n.0 as f32);
    let (kx, ky) = (sw / was[0], sh / was[1]);
    // It may have another size by now.
    let [w, h] = points(frame);
    let (gx, gy) = (w / was[0], h / was[1]);
    let whole = |n: f32| DevicePixels(n.round() as i32);
    for bit in bits {
        let Some(([x, y, w, h], much)) = bit.now(t, false) else { continue };
        let to = Bounds {
            origin: frame.origin + point(px(x * gx), px(y * gy)),
            size: size(px(w * gx), px(h * gy)),
        };
        let [x, y, w, h] = bit.at;
        let from = point(whole(sx + x * kx), whole(sy + y * ky));
        let end = point(whole(sx + (x + w) * kx), whole(sy + (y + h) * ky));
        let least = DevicePixels(1);
        let part = Bounds {
            origin: from,
            size: size((end.x - from.x).max(least), (end.y - from.y).max(least)),
        };
        window.with_element_opacity(Some(much), |window| {
            let _ = window.paint_image_part(to, Corners::default(), image.clone(), part);
        });
    }
}
