//! FBX animation curves: keys with their interpolation (constant, linear,
//! cubic Bézier with user, auto, weighted or TCB tangents), extrapolation
//! before and after the keys (constant, slope, repeat, mirror, relative
//! repeat), and how animation layers combine (additive, override, override
//! passthrough; rotations composed as quaternions, scales multiplied).
//!
//! The rules follow ufbx 0.11 (`ufbxi_read_animation_curve`,
//! `ufbx_evaluate_curve`, `ufbxi_extrapolate_curve`,
//! `ufbxi_combine_anim_layer`), our test oracle; the code is ours.

use super::node::{Node, Value};

/// FBX time units per second.
pub const TICKS: f64 = 46_186_158_000.0;

const CONSTANT: u32 = 0x2;
const LINEAR: u32 = 0x4;
const CUBIC: u32 = 0x8;
const TANGENT_TCB: u32 = 0x200;
const TANGENT_USER: u32 = 0x400;
const CONSTANT_NEXT: u32 = 0x100;
const CLAMP: u32 = 0x1000;
const TIME_INDEPENDENT: u32 = 0x2000;
const CLAMP_PROGRESSIVE: u32 = 0x4000;
const WEIGHTED_RIGHT: u32 = 0x100_0000;
const WEIGHTED_NEXT_LEFT: u32 = 0x200_0000;
/// Values this close count as equal for clamped tangents (ufbx's default).
const CLAMP_THRESHOLD: f64 = 0.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Interp {
    ConstantPrev,
    ConstantNext,
    Linear,
    Cubic,
}

#[derive(Debug, Clone, Copy)]
struct Key {
    time: f64,
    value: f64,
    interp: Interp,
    left: (f64, f64),
    right: (f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Extrapolation {
    Constant,
    Slope,
    Repeat,
    Mirror,
    RepeatRelative,
}

#[derive(Debug, Clone)]
pub struct Curve {
    keys: Vec<Key>,
    pre: (Extrapolation, i64),
    post: (Extrapolation, i64),
}

fn extrapolation(node: &Node, name: &str) -> (Extrapolation, i64) {
    let Some(child) = node.child(name) else { return (Extrapolation::Constant, -1) };
    // Binary files store the letter as a number, ASCII files as a bare letter.
    let letter = child.child_value("Type").and_then(|v| match v {
        Value::String(s) => s.chars().next(),
        other => other.as_i64().map(|c| c as u8 as char),
    });
    let mode = match letter {
        Some('A') => Extrapolation::RepeatRelative,
        Some('K') => Extrapolation::Slope,
        Some('M') => Extrapolation::Mirror,
        Some('R') => Extrapolation::Repeat,
        _ => Extrapolation::Constant,
    };
    let repeat = child.child_value("Repetition").and_then(Value::as_i64).unwrap_or(-1).max(-1);
    (mode, repeat)
}

/// The raw 32 bits of each value of a "float" array (binary files store
/// floats; ASCII files write the bit patterns as integers).
fn raw_bits(node: &Node, name: &str) -> Vec<u32> {
    let Some(c) = node.child(name) else { return Vec::new() };
    let one = |v: &Value| -> Vec<u32> {
        match v {
            Value::Ints(v) => v.iter().map(|&i| i as i32 as u32).collect(),
            Value::Floats(v) => v.iter().map(|&f| (f as f32).to_bits()).collect(),
            Value::Int(i) => vec![*i as i32 as u32],
            Value::Float(f) => vec![(*f as f32).to_bits()],
            _ => Vec::new(),
        }
    };
    if c.values.len() == 1 { one(&c.values[0]) } else { c.values.iter().flat_map(one).collect() }
}

#[allow(clippy::too_many_arguments)]
fn auto_tangent(
    prev_time: f64,
    time: f64,
    next_time: f64,
    prev_value: f64,
    value: f64,
    next_value: f64,
    weight_left: f64,
    weight_right: f64,
    auto_bias: f64,
    flags: u32,
) -> f64 {
    if flags & CLAMP != 0
        && (prev_value - value).abs().min((next_value - value).abs()) <= CLAMP_THRESHOLD
    {
        return 0.0;
    }
    let mut slope = (next_value - prev_value) / (next_time - prev_time);
    if flags & TIME_INDEPENDENT == 0 {
        let slope_left = (value - prev_value) / (time - prev_time);
        let slope_right = (next_value - value) / (next_time - time);
        let delta = (time - prev_time) / (next_time - prev_time);
        slope = slope * 0.5 + (slope_left * (1.0 - delta) + slope_right * delta) * 0.5;
        let bias_weight = auto_bias.abs() / 100.0;
        if bias_weight > 0.0001 {
            let target = if auto_bias > 0.0 { slope_right } else { slope_left };
            let bias_delta = target - slope;
            slope = slope * (1.0 - bias_weight) + target * bias_weight;
            let abs_weight = bias_weight - 5.0;
            if abs_weight > 0.0 {
                let sign = if bias_delta.abs() > 0.00001 { bias_delta } else { auto_bias };
                let sign = if sign > 0.0 { 1.0 } else { -1.0 };
                slope += abs_weight * abs_weight * sign * 40.0;
            }
        }
    }
    if flags & CLAMP_PROGRESSIVE != 0 {
        let sign = if slope >= 0.0 { 1.0 } else { -1.0 };
        let mut abs_slope = sign * slope;
        let range_left = weight_left * (time - prev_time);
        let range_right = weight_right * (next_time - time);
        let mut max_left =
            if range_left > 0.0 { sign * (value - prev_value) / range_left } else { 0.0 };
        let mut max_right =
            if range_right > 0.0 { sign * (next_value - value) / range_right } else { 0.0 };
        if max_left.is_nan() || max_left <= 0.0 {
            max_left = 0.0;
        }
        if max_right.is_nan() || max_right <= 0.0 {
            max_right = 0.0;
        }
        abs_slope = abs_slope.min(max_left).min(max_right);
        slope = sign * abs_slope;
    }
    f64::from(slope as f32)
}

fn edge_tangent(
    a_time: f64,
    b_time: f64,
    a_value: f64,
    b_value: f64,
    auto_bias: f64,
    flags: u32,
) -> f64 {
    if flags & CLAMP_PROGRESSIVE != 0 {
        return 0.0;
    }
    if flags & CLAMP != 0 && (b_value - a_value).abs() <= CLAMP_THRESHOLD {
        return 0.0;
    }
    let mut slope = (b_value - a_value) / (b_time - a_time);
    if flags & TIME_INDEPENDENT == 0 {
        let abs_weight = auto_bias.abs() / 100.0 - 5.0;
        if abs_weight > 0.0 {
            let sign = if auto_bias > 0.0 { 1.0 } else { -1.0 };
            slope += abs_weight * abs_weight * sign * 40.0;
        }
    }
    f64::from(slope as f32)
}

impl Curve {
    /// Reads an `AnimationCurve` node; `None` when it has no usable keys.
    pub fn parse(node: &Node) -> Option<Self> {
        let times: Vec<f64> =
            node.child_ints("KeyTime").iter().map(|&t| t as f64 / TICKS).collect();
        let values = node.child_floats("KeyValueFloat");
        if times.is_empty() || times.len() != values.len() {
            return None;
        }
        let flags = node.child_ints("KeyAttrFlags");
        let attrs = raw_bits(node, "KeyAttrDataFloat");
        let refs = node.child_ints("KeyAttrRefCount");
        // Without the attribute arrays, keys are linear.
        let have_attrs =
            !flags.is_empty() && flags.len() == refs.len() && attrs.len() == refs.len() * 4;
        let n = times.len();
        let mut keys = Vec::with_capacity(n);
        let (mut slope_left, mut weight_left) = (0.0f64, 0.333333f64);
        let mut prev_time = 0.0;
        let mut next_time = times[0];
        let (mut attr_ix, mut refs_left) = (0usize, refs.first().copied().unwrap_or(0));
        for i in 0..n {
            let time = next_time;
            let value = values[i];
            if i + 1 < n {
                next_time = times[i + 1];
            }
            let (fl, a) = if have_attrs && attr_ix < flags.len() {
                (flags[attr_ix] as u32, &attrs[attr_ix * 4..attr_ix * 4 + 4])
            } else {
                (LINEAR, &[0u32; 4][..])
            };
            let float = |bits: u32| f64::from(f32::from_bits(bits));
            let mut slope_right = float(a[0]);
            let mut weight_right = 0.333333;
            let mut next_slope_left = float(a[1]);
            let mut next_weight_left = 0.333333;
            if fl & (WEIGHTED_RIGHT | WEIGHTED_NEXT_LEFT) != 0 {
                let packed = a[2];
                if fl & WEIGHTED_RIGHT != 0 {
                    weight_right = f64::from((packed & 0xffff) as f32 * 0.0001);
                }
                if fl & WEIGHTED_NEXT_LEFT != 0 {
                    next_weight_left = f64::from((packed >> 16) as f32 * 0.0001);
                }
            }
            let interp;
            if fl & CONSTANT != 0 {
                interp = if fl & CONSTANT_NEXT != 0 {
                    Interp::ConstantNext
                } else {
                    Interp::ConstantPrev
                };
                weight_right = 0.333333;
                next_weight_left = 0.333333;
                slope_right = 0.0;
                next_slope_left = 0.0;
            } else if fl & CUBIC != 0 {
                interp = Interp::Cubic;
                if fl & TANGENT_TCB != 0 {
                    let mut edge = false;
                    let tl = if i > 0 && time > prev_time {
                        (value - values[i - 1]) / (time - prev_time)
                    } else {
                        edge = true;
                        0.0
                    };
                    let tr = if i + 1 < n && next_time > time {
                        (values[i + 1] - value) / (next_time - time)
                    } else {
                        edge = true;
                        0.0
                    };
                    let (tension, continuity, bias) = (float(a[0]), float(a[1]), float(a[2]));
                    let f = if edge { 1.0 } else { 0.5 };
                    let d00 = f * (1.0 - tension) * (1.0 + bias) * (1.0 - continuity);
                    let d01 = f * (1.0 - tension) * (1.0 - bias) * (1.0 + continuity);
                    let d10 = f * (1.0 - tension) * (1.0 + bias) * (1.0 + continuity);
                    let d11 = f * (1.0 - tension) * (1.0 - bias) * (1.0 - continuity);
                    slope_left = f64::from((d00 * tl + d01 * tr) as f32);
                    slope_right = f64::from((d10 * tl + d11 * tr) as f32);
                    next_slope_left = 0.0;
                    next_weight_left = 0.333333;
                } else if fl & TANGENT_USER != 0 {
                    // User tangents: the slopes are as written.
                } else if i > 0 && i + 1 < n && time > prev_time && next_time > time {
                    let (pv, nv) = (values[i - 1], values[i + 1]);
                    if (slope_left + slope_right).abs() <= 0.0001 {
                        let s = auto_tangent(
                            prev_time,
                            time,
                            next_time,
                            pv,
                            value,
                            nv,
                            weight_left,
                            weight_right,
                            slope_right,
                            fl,
                        );
                        slope_left = s;
                        slope_right = s;
                    } else {
                        let l = auto_tangent(
                            prev_time,
                            time,
                            next_time,
                            pv,
                            value,
                            nv,
                            weight_left,
                            weight_right,
                            -slope_left,
                            fl,
                        );
                        let r = auto_tangent(
                            prev_time,
                            time,
                            next_time,
                            pv,
                            value,
                            nv,
                            weight_left,
                            weight_right,
                            slope_right,
                            fl,
                        );
                        slope_left = l;
                        slope_right = r;
                    }
                } else if i > 0 && time > prev_time {
                    let s = edge_tangent(prev_time, time, values[i - 1], value, -slope_left, fl);
                    slope_left = s;
                    slope_right = s;
                } else if i + 1 < n && next_time > time {
                    let s = edge_tangent(time, next_time, value, values[i + 1], slope_right, fl);
                    slope_left = s;
                    slope_right = s;
                } else {
                    slope_left = 0.0;
                    slope_right = 0.0;
                }
            } else {
                interp = Interp::Linear;
                weight_right = 0.333333;
                next_weight_left = 0.333333;
                let s = if next_time > time {
                    f64::from(
                        ((values.get(i + 1).copied().unwrap_or(value) - value) / (next_time - time))
                            as f32,
                    )
                } else {
                    0.0
                };
                slope_right = s;
                next_slope_left = s;
            }
            let left = if time > prev_time {
                let dx = f64::from((weight_left * (time - prev_time)) as f32);
                (dx, f64::from((dx * slope_left) as f32))
            } else {
                (0.0, 0.0)
            };
            let right = if next_time > time {
                let dx = f64::from((weight_right * (next_time - time)) as f32);
                (dx, f64::from((dx * slope_right) as f32))
            } else {
                (0.0, 0.0)
            };
            keys.push(Key { time, value, interp, left, right });
            slope_left = next_slope_left;
            weight_left = next_weight_left;
            prev_time = time;
            if have_attrs {
                refs_left -= 1;
                if refs_left <= 0 {
                    attr_ix += 1;
                    refs_left = refs.get(attr_ix).copied().unwrap_or(0);
                }
            }
        }
        Some(Self {
            keys,
            pre: extrapolation(node, "Pre-Extrapolation"),
            post: extrapolation(node, "Post-Extrapolation"),
        })
    }

    /// Reads an FBX 6 (and older) take channel's `Key` list: per key the
    /// time, the value, a mode letter and its tangent data, by ufbx's rules
    /// (`ufbxi_read_take_anim_channel`). `version` is the file's FBX
    /// version (it picks the key layout when `KeyVer` is missing). `None`
    /// when the channel has no keys or they do not parse.
    pub fn legacy(node: &Node, version: i64) -> Option<Self> {
        let key = node.child("Key")?;
        // A mixed list: integers, floats and bare letters, all as numbers.
        let one = |v: &Value| -> Vec<f64> {
            match v {
                Value::Int(i) => vec![*i as f64],
                Value::Float(f) => vec![*f],
                Value::Bool(b) => vec![f64::from(u8::from(*b))],
                Value::String(s) => vec![s.chars().next().map_or(0.0, |c| c as u32 as f64)],
                Value::Ints(v) => v.iter().map(|&i| i as f64).collect(),
                Value::Floats(v) => v.clone(),
                _ => Vec::new(),
            }
        };
        let data: Vec<f64> = key.values.iter().flat_map(one).collect();
        let letter = |x: f64| char::from_u32(x as u32).unwrap_or('\0');
        let mut key_ver = node.child_value("KeyVer").and_then(Value::as_i64).unwrap_or(0);
        if key_ver <= 0 {
            key_ver = if version < 5000 {
                4003
            } else if version < 6000 {
                4004
            } else {
                4005
            };
        }
        let count = usize::try_from(node.child_value("KeyCount").and_then(Value::as_i64)?).ok()?;
        if count == 0 || data.len() < 2 {
            return None;
        }
        let mut keys: Vec<Key> = Vec::with_capacity(count.min(data.len() / 3));
        let (mut slope_left, mut weight_left) = (0.0f32, 0.333_333f32);
        let mut next_time = data[0] / TICKS;
        let mut next_value = data[1];
        let mut prev_time = 0.0f64;
        let mut at = 0usize;
        let take = |at: &mut usize, n: usize| -> Option<usize> {
            let start = *at;
            (start + n <= data.len()).then(|| {
                *at += n;
                start
            })
        };
        for i in 0..count {
            let base = take(&mut at, 3)?;
            let (time, value, mode) = (next_time, next_value, letter(data[base + 2]));
            let mut slope_right = 0.0f32;
            let mut weight_right = 0.333_333f32;
            let mut next_slope_left = 0.0f32;
            let mut next_weight_left = 0.333_333f32;
            let mut auto_slope = false;
            let interp = match mode {
                'U' => {
                    let s = take(&mut at, 1)?;
                    let mut weights = 1;
                    match letter(data[s]) {
                        's' | 'b' => {
                            let p = take(&mut at, 2)?;
                            slope_right = data[p] as f32;
                            next_slope_left = data[p + 1] as f32;
                            if key_ver == 4003 {
                                weights = 0;
                            }
                        }
                        'a' => {
                            auto_slope = true;
                            if key_ver <= 4004 {
                                weights = 0;
                            }
                        }
                        'p' | 'q' => {
                            auto_slope = true;
                            take(&mut at, 2)?;
                            weights = if key_ver <= 4004 { 1 } else { 2 };
                        }
                        't' => {
                            auto_slope = true;
                            take(&mut at, 3)?;
                            weights = 0;
                        }
                        'd' => {
                            auto_slope = true;
                            take(&mut at, 1)?;
                        }
                        _ => return None,
                    }
                    for _ in 0..weights {
                        let w = take(&mut at, 1)?;
                        match letter(data[w]) {
                            'n' | 'c' => {}
                            'a' => {
                                let p = take(&mut at, 2)?;
                                weight_right = data[p] as f32;
                                next_weight_left = data[p + 1] as f32;
                            }
                            'l' => next_weight_left = data[take(&mut at, 1)?] as f32,
                            'r' => weight_right = data[take(&mut at, 1)?] as f32,
                            _ => return None,
                        }
                    }
                    Interp::Cubic
                }
                'L' => Interp::Linear,
                'C' => {
                    if key_ver >= 4004 {
                        let p = take(&mut at, 1)?;
                        if letter(data[p]) == 'n' {
                            Interp::ConstantNext
                        } else {
                            Interp::ConstantPrev
                        }
                    } else {
                        Interp::ConstantPrev
                    }
                }
                _ => return None,
            };
            if i + 1 < count {
                let p = take(&mut at, 2)?;
                next_time = data[p] / TICKS;
                next_value = data[p + 1];
                // The next key's data starts again at its time.
                at = p;
            }
            if auto_slope {
                if let Some(prev) = keys.last() {
                    let s = auto_tangent(
                        prev_time,
                        time,
                        next_time,
                        prev.value,
                        value,
                        next_value,
                        f64::from(weight_left),
                        f64::from(weight_right),
                        0.0,
                        CLAMP_PROGRESSIVE | TIME_INDEPENDENT,
                    ) as f32;
                    slope_left = s;
                    slope_right = s;
                } else {
                    slope_left = 0.0;
                    slope_right = 0.0;
                }
            }
            if interp == Interp::Linear {
                let s = if next_time > time {
                    ((next_value - value) / (next_time - time)) as f32
                } else {
                    0.0
                };
                slope_right = s;
                next_slope_left = s;
            }
            let left = if time > prev_time {
                let dx = (f64::from(weight_left) * (time - prev_time)) as f32;
                (f64::from(dx), f64::from(dx * slope_left))
            } else {
                (0.0, 0.0)
            };
            let right = if next_time > time {
                let dx = (f64::from(weight_right) * (next_time - time)) as f32;
                (f64::from(dx), f64::from(dx * slope_right))
            } else {
                (0.0, 0.0)
            };
            keys.push(Key { time, value, interp, left, right });
            slope_left = next_slope_left;
            weight_left = next_weight_left;
            prev_time = time;
        }
        // Every value read, as ufbx requires.
        if at != data.len() {
            return None;
        }
        Some(Self {
            keys,
            pre: extrapolation(node, "Pre-Extrapolation"),
            post: extrapolation(node, "Post-Extrapolation"),
        })
    }

    /// Each key's time, and whether the value jumps at the next key (a
    /// constant segment), so sampling can keep the step sharp.
    pub fn key_times(&self) -> impl Iterator<Item = (f64, bool)> + '_ {
        self.keys
            .iter()
            .map(|k| (k.time, matches!(k.interp, Interp::ConstantPrev | Interp::ConstantNext)))
    }

    pub fn first_time(&self) -> f64 {
        self.keys[0].time
    }

    pub fn last_time(&self) -> f64 {
        self.keys[self.keys.len() - 1].time
    }

    /// The curve's value at `time` seconds.
    pub fn at(&self, time: f64) -> f64 {
        self.eval(time, true)
    }

    fn eval(&self, time: f64, extrapolate: bool) -> f64 {
        let keys = &self.keys;
        if keys.len() == 1 {
            return keys[0].value;
        }
        if extrapolate && (time < self.first_time() || time > self.last_time()) {
            return self.extrapolate(time);
        }
        let next = keys.partition_point(|k| k.time <= time);
        if next == 0 {
            return keys[0].value;
        }
        if next >= keys.len() {
            return keys[keys.len() - 1].value;
        }
        let (prev, next) = (&keys[next - 1], &keys[next]);
        if prev.time == time {
            return prev.value;
        }
        let rcp = 1.0 / (next.time - prev.time);
        let t = (time - prev.time) * rcp;
        match prev.interp {
            Interp::ConstantPrev => prev.value,
            Interp::ConstantNext => next.value,
            Interp::Linear => prev.value * (1.0 - t) + next.value * t,
            Interp::Cubic => {
                let x1 = prev.right.0 * rcp;
                let x2 = 1.0 - next.left.0 * rcp;
                let t = bezier_t(x1, x2, t);
                let (t2, t3) = (t * t, t * t * t);
                let u = 1.0 - t;
                let (u2, u3) = (u * u, u * u * u);
                let y0 = prev.value;
                let y3 = next.value;
                let y1 = y0 + prev.right.1;
                let y2 = y3 - next.left.1;
                u3 * y0 + 3.0 * (u2 * t * y1 + u * t2 * y2) + t3 * y3
            }
        }
    }

    fn extrapolate(&self, real_time: f64) -> f64 {
        let pre = real_time < self.first_time();
        let (key, (mode, repeat)) = if pre {
            (self.keys[0], self.pre)
        } else {
            (self.keys[self.keys.len() - 1], self.post)
        };
        match mode {
            Extrapolation::Constant => return key.value,
            Extrapolation::Slope => {
                let (dx, dy) = if pre { key.right } else { key.left };
                return if dx != 0.0 {
                    key.value + dy * ((real_time - key.time) / dx)
                } else {
                    key.value
                };
            }
            _ if repeat == 0 => return key.value,
            _ => {}
        }
        // In FBX time units, to be frame exact.
        let min_time = (self.first_time() * TICKS).round();
        let max_time = (self.last_time() * TICKS).round();
        let time = real_time * TICKS;
        let delta = if pre { min_time - time } else { time - max_time };
        let duration = max_time - min_time;
        if duration.is_nan() || duration < 1.0 {
            return key.value;
        }
        let rep = delta / duration;
        let mut rep_n = rep.floor();
        let mut rep_d = delta - rep_n * duration;
        if repeat > 0 && rep_n >= repeat as f64 {
            rep_n = (repeat - 1) as f64;
            rep_d = duration;
        }
        if mode == Extrapolation::Mirror {
            let parity = rep_n * 0.5 - (rep_n * 0.5).floor();
            if parity <= 0.25 {
                rep_d = duration - rep_d;
            }
        }
        if pre {
            rep_d = duration - rep_d;
        }
        let mut value = self.eval((min_time + rep_d) / TICKS, false);
        if mode == Extrapolation::RepeatRelative {
            let mut d = self.keys[self.keys.len() - 1].value - self.keys[0].value;
            if pre {
                d = -d;
            }
            value += d * (rep_n + 1.0);
        }
        value
    }
}

/// The Bézier parameter whose x is `x0` (Newton–Raphson, as ufbx).
fn bezier_t(p1: f64, p2: f64, x0: f64) -> f64 {
    let (p1_3, p2_3) = (p1 * 3.0, p2 * 3.0);
    let a = p1_3 - p2_3 + 1.0;
    let b = p2_3 - p1_3 - p1_3;
    let c = p1_3;
    let (a3, b2) = (3.0 * a, 2.0 * b);
    let mut t = x0;
    let mut x1 = 0.0;
    for _ in 0..3 {
        let (t2, t3) = (t * t, t * t * t);
        x1 = a * t3 + b * t2 + c * t - x0;
        t -= x1 / (a3 * t2 + b2 * t + c);
    }
    let eps = 8.881784197001252e-16;
    if x1.abs() <= eps {
        return t;
    }
    for _ in 0..8 {
        let (t2, t3) = (t * t, t * t * t);
        x1 = a * t3 + b * t2 + c * t - x0;
        t -= x1 / (a3 * t2 + b2 * t + c);
        if x1.abs() <= eps {
            return t;
        }
    }
    t
}

/// How a layer combines with the layers under it.
#[derive(Debug, Clone, Copy)]
pub struct Blend {
    pub weight: f64,
    pub additive: bool,
    pub blended: bool,
    pub compose_rotation: bool,
    pub compose_scale: bool,
}

impl Blend {
    pub fn of(props: &std::collections::HashMap<String, Vec<Value>>) -> Self {
        let int = |n: &str, d: i64| {
            props.get(n).and_then(|v| v.first()).and_then(Value::as_i64).unwrap_or(d)
        };
        let (blended, additive) = match int("BlendMode", 0) {
            0 => (true, true),
            2 => (true, false),
            _ => (false, false),
        };
        let weight =
            props.get("Weight").and_then(|v| v.first()).and_then(Value::as_f64).map_or(1.0, |w| {
                let w = (w / 100.0).max(0.0);
                if w > 0.99999 { 1.0 } else { w }
            });
        Self {
            weight,
            additive,
            blended,
            compose_rotation: int("RotationAccumulationMode", 0) == 0,
            compose_scale: int("ScaleAccumulationMode", 0) == 0,
        }
    }

    /// Puts `value` (this layer's) on top of `result` (the layers below).
    pub fn combine(
        &self,
        property: &str,
        order: i64,
        result: [f64; 3],
        value: [f64; 3],
    ) -> [f64; 3] {
        let w = self.weight;
        let rotation = property == "Lcl Rotation";
        let scaling = property == "Lcl Scaling";
        if self.additive {
            if self.compose_scale && scaling {
                return [0, 1, 2].map(|i| result[i] * pow_abs(value[i], w));
            }
            if self.compose_rotation && rotation {
                let a = euler_to_quat(result, order);
                let b = slerp([0.0, 0.0, 0.0, 1.0], euler_to_quat(value, order), w);
                return quat_to_euler(mul_quat(a, b), order);
            }
            return [0, 1, 2].map(|i| result[i] + value[i] * w);
        }
        if self.blended {
            let rw = 1.0 - w;
            if self.compose_scale && scaling {
                return [0, 1, 2].map(|i| pow_abs(result[i], rw) * pow_abs(value[i], w));
            }
            if self.compose_rotation && rotation {
                let a = euler_to_quat(result, order);
                let b = euler_to_quat(value, order);
                return quat_to_euler(slerp(a, b, w), order);
            }
            return [0, 1, 2].map(|i| result[i] * rw + value[i] * w);
        }
        value
    }
}

fn pow_abs(v: f64, e: f64) -> f64 {
    if e <= 0.0 {
        return 1.0;
    }
    if e >= 1.0 {
        return v;
    }
    let sign = if v < 0.0 { -1.0 } else { 1.0 };
    sign * (v * sign).powf(e)
}

type Quat = [f64; 4];

fn mul_quat(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn slerp(a: Quat, b: Quat, t: f64) -> Quat {
    let mut b = b;
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if dot < 0.0 {
        dot = -dot;
        b = b.map(|v| -v);
    }
    let omega = dot.clamp(0.0, 1.0).acos();
    if omega <= 1.175494351e-38 {
        return a;
    }
    let rcp = 1.0 / omega.sin();
    let (af, bf) = (((1.0 - t) * omega).sin() * rcp, (t * omega).sin() * rcp);
    let q = [0, 1, 2, 3].map(|i| af * a[i] + bf * b[i]);
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    q.map(|v| v / l)
}

/// Euler angles in degrees (FBX order numbers) to a quaternion (x, y, z, w).
fn euler_to_quat(v: [f64; 3], order: i64) -> Quat {
    let h = std::f64::consts::PI / 180.0 * 0.5;
    let (sx, cx) = (v[0] * h).sin_cos();
    let (sy, cy) = (v[1] * h).sin_cos();
    let (sz, cz) = (v[2] * h).sin_cos();
    match order {
        1 => [
            cx * sy * sz + cy * cz * sx,
            cx * cz * sy + cy * sx * sz,
            cx * cy * sz - cz * sx * sy,
            cx * cy * cz - sx * sy * sz,
        ],
        2 => [
            -cx * sy * sz + cy * cz * sx,
            cx * cz * sy - cy * sx * sz,
            cx * cy * sz + cz * sx * sy,
            cx * cy * cz + sx * sy * sz,
        ],
        3 => [
            -cx * sy * sz + cy * cz * sx,
            cx * cz * sy + cy * sx * sz,
            cx * cy * sz + cz * sx * sy,
            cx * cy * cz - sx * sy * sz,
        ],
        4 => [
            cx * sy * sz + cy * cz * sx,
            cx * cz * sy - cy * sx * sz,
            cx * cy * sz - cz * sx * sy,
            cx * cy * cz + sx * sy * sz,
        ],
        5 => [
            cx * sy * sz + cy * cz * sx,
            cx * cz * sy - cy * sx * sz,
            cx * cy * sz + cz * sx * sy,
            cx * cy * cz - sx * sy * sz,
        ],
        _ => [
            -cx * sy * sz + cy * cz * sx,
            cx * cz * sy + cy * sx * sz,
            cx * cy * sz - cz * sx * sy,
            cx * cy * cz + sx * sy * sz,
        ],
    }
}

/// A quaternion back to Euler degrees in the given order.
fn quat_to_euler(q: Quat, order: i64) -> [f64; 3] {
    let eps = 0.999999999;
    let [qx, qy, qz, qw] = q;
    let half_pi = std::f64::consts::FRAC_PI_2;
    let (vx, vy, vz);
    match order {
        1 => {
            let t = 2.0 * (qw * qz + qx * qy);
            if t.abs() < eps {
                vz = t.asin();
                vy = (2.0 * (qw * qy - qx * qz)).atan2(2.0 * (qw * qw + qx * qx) - 1.0);
                vx = -(-2.0 * (qw * qx - qy * qz)).atan2(2.0 * (qw * qw + qy * qy) - 1.0);
            } else {
                vz = half_pi.copysign(t);
                vy = (2.0 * t * (qw * qx + qy * qz)).atan2(-t * (2.0 * qx * qy - 2.0 * qw * qz));
                vx = 0.0;
            }
        }
        2 => {
            let t = 2.0 * (qw * qz - qx * qy);
            if t.abs() < eps {
                vz = t.asin();
                vx = (2.0 * (qw * qx + qy * qz)).atan2(2.0 * (qw * qw + qy * qy) - 1.0);
                vy = -(-2.0 * (qw * qy + qx * qz)).atan2(2.0 * (qw * qw + qx * qx) - 1.0);
            } else {
                vz = half_pi.copysign(t);
                vx = (-2.0 * t * (qw * qy - qx * qz)).atan2(t * (2.0 * qw * qz + 2.0 * qx * qy));
                vy = 0.0;
            }
        }
        3 => {
            let t = 2.0 * (qw * qx + qy * qz);
            if t.abs() < eps {
                vx = t.asin();
                vz = (2.0 * (qw * qz - qx * qy)).atan2(2.0 * (qw * qw + qy * qy) - 1.0);
                vy = -(-2.0 * (qw * qy - qx * qz)).atan2(2.0 * (qw * qw + qz * qz) - 1.0);
            } else {
                vx = half_pi.copysign(t);
                vz = (2.0 * t * (qw * qy + qx * qz)).atan2(-t * (2.0 * qy * qz - 2.0 * qw * qx));
                vy = 0.0;
            }
        }
        4 => {
            let t = 2.0 * (qw * qx - qy * qz);
            if t.abs() < eps {
                vx = t.asin();
                vy = (2.0 * (qw * qy + qx * qz)).atan2(2.0 * (qw * qw + qz * qz) - 1.0);
                vz = -(-2.0 * (qw * qz + qx * qy)).atan2(2.0 * (qw * qw + qy * qy) - 1.0);
            } else {
                vx = half_pi.copysign(t);
                vy = (-2.0 * t * (qw * qz - qx * qy)).atan2(t * (2.0 * qw * qx + 2.0 * qy * qz));
                vz = 0.0;
            }
        }
        5 => {
            let t = 2.0 * (qw * qy + qx * qz);
            if t.abs() < eps {
                vy = t.asin();
                vx = (2.0 * (qw * qx - qy * qz)).atan2(2.0 * (qw * qw + qz * qz) - 1.0);
                vz = -(-2.0 * (qw * qz - qx * qy)).atan2(2.0 * (qw * qw + qx * qx) - 1.0);
            } else {
                vy = half_pi.copysign(t);
                vx = (2.0 * t * (qw * qz + qx * qy)).atan2(-t * (2.0 * qx * qz - 2.0 * qw * qy));
                vz = 0.0;
            }
        }
        _ => {
            let t = 2.0 * (qw * qy - qx * qz);
            if t.abs() < eps {
                vy = t.asin();
                vz = (2.0 * (qw * qz + qx * qy)).atan2(2.0 * (qw * qw + qx * qx) - 1.0);
                vx = -(-2.0 * (qw * qx + qy * qz)).atan2(2.0 * (qw * qw + qz * qz) - 1.0);
            } else {
                vy = half_pi.copysign(t);
                vz = (-2.0 * t * (qw * qx - qy * qz)).atan2(t * (2.0 * qw * qy + 2.0 * qx * qz));
                vx = 0.0;
            }
        }
    }
    let d = 180.0 / std::f64::consts::PI;
    [vx * d, vy * d, vz * d]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn euler_round_trips_in_every_order() {
        for order in 0..6 {
            let e = [20.0, -35.0, 50.0];
            let back = quat_to_euler(euler_to_quat(e, order), order);
            for i in 0..3 {
                assert!((back[i] - e[i]).abs() < 1e-6, "order {order}: {back:?}");
            }
        }
    }

    /// FBX 6 take keys: a mixed list of time, value, mode letter and its
    /// data. Linear, then a constant key holding until the next, then a
    /// cubic key with explicit slopes ('s') and automatic weights ('n').
    #[test]
    fn legacy_take_keys() {
        let t = TICKS as i64;
        let field = |name: &str, values: Vec<Value>| Node {
            name: name.into(),
            values,
            ..Default::default()
        };
        let key = |text: &str, letter_as_number: bool| -> Vec<Value> {
            text.split(',')
                .map(|w| match w.parse::<i64>() {
                    Ok(i) => Value::Int(i),
                    Err(_) if letter_as_number => Value::Int(w.chars().next().unwrap() as i64),
                    Err(_) => Value::String(w.into()),
                })
                .collect()
        };
        let keys = format!("0,0,L,{t},10,C,n,{},20,U,s,0,0,n,{},20,L", 2 * t, 3 * t);
        // ASCII files write bare letters; binary files store them as numbers.
        for numbers in [false, true] {
            let mut n = Node { name: "Channel".into(), ..Default::default() };
            n.children.push(field("KeyVer", vec![Value::Int(4005)]));
            n.children.push(field("KeyCount", vec![Value::Int(4)]));
            n.children.push(field("Key", key(&keys, numbers)));
            let c = Curve::legacy(&n, 6100).expect("keys");
            assert!((c.at(0.5) - 5.0).abs() < 1e-9, "{}", c.at(0.5));
            // 'C' with 'n': the next key's value right after the key.
            assert!((c.at(1.5) - 20.0).abs() < 1e-9, "{}", c.at(1.5));
            // Flat cubic between two equal values.
            assert!((c.at(2.5) - 20.0).abs() < 1e-9, "{}", c.at(2.5));
            assert_eq!(c.at(5.0), 20.0);
        }
        // A list that does not end where the keys do is refused.
        let mut bad = Node { name: "Channel".into(), ..Default::default() };
        bad.children.push(field("KeyCount", vec![Value::Int(2)]));
        bad.children.push(field("Key", key("0,0,L", false)));
        assert!(Curve::legacy(&bad, 6100).is_none());
    }

    #[test]
    fn linear_keys_and_constant_extrapolation() {
        let mut n = Node { name: "AnimationCurve".into(), ..Default::default() };
        n.children.push(Node {
            name: "KeyTime".into(),
            values: vec![Value::Ints(vec![0, TICKS as i64])],
            ..Default::default()
        });
        n.children.push(Node {
            name: "KeyValueFloat".into(),
            values: vec![Value::Floats(vec![0.0, 10.0])],
            ..Default::default()
        });
        let c = Curve::parse(&n).unwrap();
        assert_eq!(c.at(0.5), 5.0);
        assert_eq!(c.at(-1.0), 0.0);
        assert_eq!(c.at(3.0), 10.0);
    }
}
