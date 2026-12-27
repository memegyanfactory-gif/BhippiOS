//! The keyframes of one clip: each value that can move has a row of its own
//! under the clip's layer.

use std::sync::Arc;

use bhippi_video::table::{self, on};
use bhippi_video::{Id, Num, Place, Prop};

#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    /// What commands call it.
    pub name: Arc<str>,
    pub label: Arc<str>,
    pub num: Num,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lanes {
    pub clip: Id,
    /// Which layer of the timeline it lies on.
    pub track: usize,
    pub all: Vec<Lane>,
}

impl Lanes {
    /// What one wants to move most, and everything that moves already. None
    /// for subtitles, and when the clip is gone.
    pub fn of(place: &Place, clip: &str) -> Option<Self> {
        let (track, i) = place.find(clip)?;
        let t = &place.tracks[track];
        let c = &t.clips[i];
        let usual: &[Prop] = match c.takes(t.id.kind) {
            on::PICTURE => &[Prop::Scale, Prop::X, Prop::Y, Prop::Opacity],
            on::TEXT => &[Prop::X, Prop::Y, Prop::Opacity],
            on::SOUND => &[Prop::Volume],
            on::LAYER => &[Prop::Opacity],
            _ => return None,
        };
        let more = c.nums.iter().filter(|(p, n)| n.moves() && !usual.contains(p)).map(|(p, _)| p);
        let props = usual.iter().chain(more).map(|p| Lane {
            name: p.info().name.into(),
            label: p.info().label.into(),
            num: c.num(*p).cloned().unwrap_or(Num::Still(c.usual(*p))),
        });
        // Of an effect its first knob: how much of it there is.
        let effects = c.effects.iter().filter_map(|e| {
            let info = table::effect(&e.kind)?;
            let num = e.num(info.knobs.first()?.name).filter(|n| n.moves())?;
            Some(Lane { name: info.id.into(), label: info.name.into(), num: num.clone() })
        });
        let all = props.chain(effects).collect();
        Some(Self { clip: Arc::clone(&c.id), track, all })
    }
}
