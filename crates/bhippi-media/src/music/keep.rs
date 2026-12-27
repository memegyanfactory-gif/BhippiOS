//! A piece written down for other programs: JSON with every time, and a MIDI
//! file whose beats are the piece's own, so that it lies on the sound.

use serde_json::{Value, json};

use super::Piece;
use crate::hear::note_word;
use crate::short;

/// Ticks of a beat in a MIDI file.
const BEAT: f64 = 480.0;

impl Piece {
    /// Everything found, with times in seconds of the file; the part listened
    /// to began at `from`.
    pub fn json(&self, from: f64) -> Value {
        let at = |t: f64| short(from + t, 3);
        let times = |v: &[f64]| v.iter().map(|t| at(*t)).collect::<Vec<_>>();
        let line = |v: &[super::Note]| -> Vec<Value> {
            v.iter().map(|n| json!({ "from": at(n.from), "to": at(n.to), "note": self.spelled(&note_word(n.note)), "midi": n.note })).collect()
        };
        let p = &self.pulse;
        let bars: Vec<f64> = p.bars.iter().map(|i| p.beats[*i]).collect();
        json!({
            "bpm": short(p.bpm, 3),
            "beats_in_a_bar": p.per_bar,
            "beats": times(&p.beats),
            "bars": times(&bars),
            "off_beat_at": p.between.as_ref().filter(|b| b.offbeat > 0.0).map(|b| short(b.offbeat, 3)),
            "key": self.key.as_ref().map(|k| self.spelled(&k.name)),
            "key_or": self.key.as_ref().and_then(|k| k.or.as_ref()).map(|k| self.spelled(k)),
            "cents_from_a440": self.cents.map(|c| short(c, 1)),
            "chords": self.chords.iter().filter(|c| !c.name.is_empty()).map(|c| json!({ "from": at(c.from), "to": at(c.to), "name": self.spelled(&c.name), "sure": short(c.sure, 2) })).collect::<Vec<_>>(),
            "tune": line(&self.tune),
            "bass": line(&self.bass),
            "parts": self.parts.iter().map(|p| json!({ "from": at(p.from), "to": at(p.to), "name": p.name })).collect::<Vec<_>>(),
        })
    }

    /// A MIDI file: tempo from beat to beat, the parts as markers, and tune,
    /// bass and chords as three tracks. Its beginning is second `lead` before
    /// the first sample listened to, so that it lies on the whole file.
    pub fn midi(&self, lead: f64) -> Vec<u8> {
        let p = &self.pulse;
        // Where each beat lies; before the first one, one long beat or none.
        let step = if p.beats.len() > 1 { 60.0 / p.bpm } else { 0.5 };
        let mut beats: Vec<f64> = p.beats.iter().map(|t| t + lead).collect();
        if beats.is_empty() {
            beats.push(0.0);
        }
        while beats[0] > step * 1.5 {
            beats.insert(0, beats[0] - step);
        }
        if beats[0] > 1e-4 {
            beats.insert(0, 0.0);
        }
        let ends = lead + self.seconds;
        while beats[beats.len() - 1] < ends {
            beats.push(beats[beats.len() - 1] + step);
        }
        let tick = |t: f64| -> u32 {
            let t = t + lead;
            let i = beats.partition_point(|b| *b <= t).clamp(1, beats.len() - 1) - 1;
            ((i as f64 + (t - beats[i]) / (beats[i + 1] - beats[i])) * BEAT).round().max(0.0) as u32
        };
        let mut first: Vec<(u32, Vec<u8>)> = Vec::new();
        for (i, w) in beats.windows(2).enumerate() {
            let us = ((w[1] - w[0]) * 1e6).round().clamp(1.0, 16_777_215.0) as u32;
            first.push((
                i as u32 * BEAT as u32,
                [&[0xff, 0x51, 3][..], &us.to_be_bytes()[1..]].concat(),
            ));
        }
        if let Some(bar) = p.bars.first() {
            first.push((tick(p.beats[*bar]), vec![0xff, 0x58, 4, p.per_bar as u8, 2, 24, 8]));
        }
        first.extend(self.parts.iter().map(|q| (tick(q.from), words(6, &q.name))));
        let line = |v: &[super::Note], channel: u8, name: &str| -> Vec<(u32, Vec<u8>)> {
            let mut out = vec![(0, words(3, name))];
            for n in v {
                let (a, b) = (tick(n.from), tick(n.to).max(tick(n.from) + 1));
                let loud = (50.0 + 60.0 * n.sure) as u8;
                out.push((a, vec![0x90 | channel, n.note.clamp(0, 127) as u8, loud]));
                out.push((b, vec![0x80 | channel, n.note.clamp(0, 127) as u8, 0]));
            }
            out
        };
        let chords: Vec<super::Note> = self
            .chords
            .iter()
            .flat_map(|c| {
                c.notes().into_iter().map(|note| super::Note {
                    from: c.from,
                    to: c.to,
                    note,
                    sure: 0.3,
                })
            })
            .collect();
        let mut named = line(&chords, 2, "Chords");
        named.extend(
            self.chords
                .iter()
                .filter(|c| !c.name.is_empty())
                .map(|c| (tick(c.from), words(1, &self.spelled(&c.name)))),
        );
        let tracks = [first, line(&self.tune, 0, "Tune"), line(&self.bass, 1, "Bass"), named];
        let mut out = b"MThd\0\0\0\x06\0\x01".to_vec();
        out.extend((tracks.len() as u16).to_be_bytes());
        out.extend((BEAT as u16).to_be_bytes());
        for t in tracks {
            let body = track(t);
            out.extend(b"MTrk");
            out.extend((body.len() as u32).to_be_bytes());
            out.extend(body);
        }
        out
    }
}

/// Words in a track: 1 is a text, 3 its name, 6 a marker.
fn words(kind: u8, s: &str) -> Vec<u8> {
    let s = &s.as_bytes()[..s.len().min(120)];
    [&[0xff, kind, s.len() as u8], s].concat()
}

/// What happens when, with the ticks from one to the next.
fn track(mut v: Vec<(u32, Vec<u8>)>) -> Vec<u8> {
    // At the same tick a note ends before the next begins.
    v.sort_by_key(|(t, e)| (*t, (e[0] & 0xf0) != 0x80));
    let mut out = Vec::new();
    let mut now = 0;
    for (t, e) in v {
        let mut d = t - now;
        now = t;
        let mut long = vec![(d & 0x7f) as u8];
        while d > 0x7f {
            d >>= 7;
            long.push((d & 0x7f) as u8 | 0x80);
        }
        out.extend(long.iter().rev());
        out.extend(e);
    }
    out.extend([0, 0xff, 0x2f, 0]);
    out
}
