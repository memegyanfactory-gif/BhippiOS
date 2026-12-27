//! Small sums such as `1+0.02*n`. One line then does something different for
//! each of a thousand clips. A sum is read once and worked out many times.
//!
//! Names: `n` the clip's number from 0, `count` how many there are, `col` and
//! `row` its place in a grid, `t` from 0 to 1 while something moves, `rnd` by
//! chance but always the same, `was` the value a setting has now, `pi`.

use crate::args::near as close_to;

use crate::time::Rate;

/// What a plain number means, and which units may stand behind one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    /// Just a number; `%` is allowed.
    Plain,
    /// Seconds; `2s`, `12f` (pictures), `80ms` and `0:12.4` are allowed.
    Time(Rate),
}

/// Whose turn it is.
#[derive(Debug, Clone, Copy)]
pub struct Here<'a> {
    pub n: usize,
    pub count: usize,
    pub col: usize,
    pub row: usize,
    pub t: f64,
    /// What the setting is now, for `scale=was*1.1`.
    pub was: f64,
    /// Which setting asks: `x=rnd` and `y=rnd` are two different chances.
    pub key: &'a str,
}

impl Default for Here<'_> {
    fn default() -> Self {
        Here { n: 0, count: 1, col: 0, row: 0, t: 0.0, was: 0.0, key: "" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Var {
    N,
    Count,
    Col,
    Row,
    T,
    Was,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Fun {
    Sin,
    Cos,
    Sqrt,
    Abs,
    Floor,
    Round,
    Min,
    Max,
    Mod,
    Pow,
}

const FUNS: &[(&str, Fun, usize)] = &[
    ("sin", Fun::Sin, 1),
    ("cos", Fun::Cos, 1),
    ("sqrt", Fun::Sqrt, 1),
    ("abs", Fun::Abs, 1),
    ("floor", Fun::Floor, 1),
    ("round", Fun::Round, 1),
    ("min", Fun::Min, 2),
    ("max", Fun::Max, 2),
    ("mod", Fun::Mod, 2),
    ("pow", Fun::Pow, 2),
];

#[derive(Debug, Clone, PartialEq)]
enum Op {
    Number(f64),
    Var(Var),
    Dice(u32),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Call(Fun),
}

/// A sum that was understood. It is kept as a list of steps, so working it
/// out needs no recursion.
#[derive(Debug, Clone, PartialEq)]
pub struct Sum {
    steps: Vec<Op>,
}

const LONGEST: usize = 400;

impl Sum {
    pub fn number(v: f64) -> Self {
        Sum { steps: vec![Op::Number(v)] }
    }

    pub fn read(text: &str, unit: Unit) -> Result<Self, String> {
        let clean: String =
            text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        if clean.is_empty() {
            return Err(format!("\"{text}\" is empty"));
        }
        if clean.len() > LONGEST {
            return Err(format!("This sum is longer than {LONGEST} letters"));
        }
        let mut r = Reader { s: clean.as_bytes(), at: 0, unit, dice: 0, out: Vec::new(), text };
        r.sum(0)?;
        if r.at < r.s.len() {
            return Err(format!("\"{text}\" is not clear"));
        }
        Ok(Sum { steps: r.out })
    }

    /// Does it change while something moves?
    pub fn moves(&self) -> bool {
        self.steps.contains(&Op::Var(Var::T))
    }

    /// Does it start from what is there now?
    pub fn builds_on(&self) -> bool {
        self.steps.contains(&Op::Var(Var::Was))
    }

    /// The same for every clip?
    pub fn still(&self) -> bool {
        self.steps.iter().all(|s| !matches!(s, Op::Var(_) | Op::Dice(_)))
    }

    /// NaN or infinite when the sum has no answer, as in `1/0`.
    pub fn at(&self, here: &Here<'_>) -> f64 {
        let mut stack: Vec<f64> = Vec::with_capacity(8);
        for s in &self.steps {
            let v = match s {
                Op::Number(v) => *v,
                Op::Var(v) => match v {
                    Var::N => here.n as f64,
                    Var::Count => here.count as f64,
                    Var::Col => here.col as f64,
                    Var::Row => here.row as f64,
                    Var::T => here.t,
                    Var::Was => here.was,
                },
                Op::Dice(k) => dice(here.n, here.key, *k),
                Op::Neg => -stack.pop().unwrap_or(f64::NAN),
                Op::Call(f @ (Fun::Min | Fun::Max | Fun::Mod | Fun::Pow)) => {
                    let b = stack.pop().unwrap_or(f64::NAN);
                    let a = stack.pop().unwrap_or(f64::NAN);
                    match f {
                        Fun::Min => a.min(b),
                        Fun::Max => a.max(b),
                        Fun::Mod => a.rem_euclid(b),
                        _ => a.powf(b),
                    }
                }
                Op::Call(f) => {
                    let a = stack.pop().unwrap_or(f64::NAN);
                    match f {
                        Fun::Sin => a.sin(),
                        Fun::Cos => a.cos(),
                        Fun::Sqrt => a.max(0.0).sqrt(),
                        Fun::Abs => a.abs(),
                        Fun::Floor => a.floor(),
                        _ => a.round(),
                    }
                }
                op => {
                    let b = stack.pop().unwrap_or(f64::NAN);
                    let a = stack.pop().unwrap_or(f64::NAN);
                    match op {
                        Op::Add => a + b,
                        Op::Sub => a - b,
                        Op::Mul => a * b,
                        _ => a / b,
                    }
                }
            };
            stack.push(v);
        }
        stack.pop().unwrap_or(f64::NAN)
    }
}

/// By chance, but always the same: from 0 up to 1.
pub fn dice(n: usize, key: &str, k: u32) -> f64 {
    let mut h = (n as u32)
        .wrapping_add(1)
        .wrapping_mul(374_761_393)
        .wrapping_add(k.wrapping_mul(668_265_263));
    for b in key.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    f64::from(h ^ (h >> 16)) / 4_294_967_296.0
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
    unit: Unit,
    dice: u32,
    out: Vec<Op>,
    text: &'a str,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    fn sum(&mut self, deep: usize) -> Result<(), String> {
        if deep > 40 {
            return Err("Too many brackets inside one another".into());
        }
        self.product(deep)?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.at += 1;
            self.product(deep)?;
            self.out.push(if op == b'+' { Op::Add } else { Op::Sub });
        }
        Ok(())
    }

    fn product(&mut self, deep: usize) -> Result<(), String> {
        self.one(deep)?;
        while let Some(op @ (b'*' | b'/')) = self.peek() {
            self.at += 1;
            self.one(deep)?;
            self.out.push(if op == b'*' { Op::Mul } else { Op::Div });
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if self.peek() != Some(b')') {
            return Err(format!("A bracket is missing in \"{}\"", self.text));
        }
        self.at += 1;
        Ok(())
    }

    fn one(&mut self, deep: usize) -> Result<(), String> {
        let mut minus = false;
        while let Some(c @ (b'-' | b'+')) = self.peek() {
            minus ^= c == b'-';
            self.at += 1;
        }
        match self.peek() {
            Some(b'(') => {
                self.at += 1;
                self.sum(deep + 1)?;
                self.close()?;
            }
            Some(c) if c.is_ascii_alphabetic() => self.word(deep)?,
            Some(c) if c.is_ascii_digit() || c == b'.' => self.literal()?,
            Some(_) => return Err(format!("\"{}\" is not a number or a small sum", self.text)),
            None => return Err(format!("\"{}\" stops in the middle", self.text)),
        }
        if minus {
            self.out.push(Op::Neg);
        }
        Ok(())
    }

    fn word(&mut self, deep: usize) -> Result<(), String> {
        let from = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic() || c == b'_') {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.s[from..self.at]).unwrap_or("");
        if let Some((name, fun, wants)) = FUNS.iter().find(|(n, ..)| *n == word) {
            if self.peek() != Some(b'(') {
                return Err(format!("{name} needs a bracket, as in {name}(n)"));
            }
            self.at += 1;
            self.sum(deep + 1)?;
            for _ in 1..*wants {
                if self.peek() != Some(b',') {
                    return Err(format!("{name} needs two numbers, as in {name}(n, 2)"));
                }
                self.at += 1;
                self.sum(deep + 1)?;
            }
            self.close()?;
            self.out.push(Op::Call(*fun));
            return Ok(());
        }
        self.out.push(match word {
            "n" => Op::Var(Var::N),
            "count" => Op::Var(Var::Count),
            "col" => Op::Var(Var::Col),
            "row" => Op::Var(Var::Row),
            "t" => Op::Var(Var::T),
            "was" => Op::Var(Var::Was),
            "pi" => Op::Number(std::f64::consts::PI),
            "rnd" => {
                self.dice += 1;
                Op::Dice(self.dice)
            }
            _ => {
                let known = ["n", "count", "col", "row", "t", "rnd", "was", "pi"];
                let names = known.iter().copied().chain(FUNS.iter().map(|(n, ..)| *n));
                let near = close_to(word, names.clone());
                let hint = if near.is_empty() || word.len() < 2 {
                    format!("There are: {}", names.collect::<Vec<_>>().join(", "))
                } else {
                    format!("Did you mean {}?", near.join(", "))
                };
                return Err(format!("\"{word}\" is not known in a sum. {hint}"));
            }
        });
        Ok(())
    }

    fn literal(&mut self) -> Result<(), String> {
        let from = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b':')) {
            self.at += 1;
        }
        let digits = std::str::from_utf8(&self.s[from..self.at]).unwrap_or("").to_string();
        let bad = || format!("\"{digits}\" is not a time. Use 4s, 12f, 0:20 or 00:00:12:12");
        if digits.contains(':') {
            let Unit::Time(rate) = self.unit else {
                return Err(format!("\"{digits}\" is a time; a number is wanted here"));
            };
            self.out.push(Op::Number(rate.colons(&digits).ok_or_else(bad)?));
            return Ok(());
        }
        let v: f64 = digits.parse().map_err(|_| format!("\"{digits}\" is not a number"))?;
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic() || c == b'%') {
            self.at += 1;
        }
        let unit = std::str::from_utf8(&self.s[start..self.at]).unwrap_or("");
        let v = match (self.unit, unit) {
            (_, "") => v,
            (Unit::Plain, "%") => v / 100.0,
            (Unit::Time(_), "s" | "sec" | "second" | "seconds") => v,
            (Unit::Time(_), "ms") => v / 1000.0,
            (Unit::Time(_), "m" | "min" | "minutes") => v * 60.0,
            (Unit::Time(r), "f" | "frame" | "frames") => v / r.per_second(),
            (Unit::Plain, "s" | "sec" | "f" | "ms" | "frames") => {
                return Err(format!("\"{digits}{unit}\" is a time; a number is wanted here"));
            }
            (Unit::Time(_), _) => {
                return Err(format!(
                    "\"{digits}{unit}\" is not a time. Use 4s, 12f, 0:20 or 00:00:12:12"
                ));
            }
            _ => return Err(format!("\"{digits}{unit}\" is not clear. Write {digits}*{unit}")),
        };
        self.out.push(Op::Number(v));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(s: &str) -> f64 {
        Sum::read(s, Unit::Plain).unwrap().at(&Here { n: 3, count: 10, ..Default::default() })
    }

    #[test]
    fn sums_with_the_usual_order() {
        assert_eq!(plain("1+2*3"), 7.0);
        assert_eq!(plain("(1+2)*3"), 9.0);
        assert_eq!(plain("-2*-3"), 6.0);
        assert_eq!(plain("10-3-2"), 5.0);
        assert_eq!(plain("50%"), 0.5);
        assert_eq!(plain("n/count"), 0.3);
        assert_eq!(plain("mod(n, 2)"), 1.0);
        assert_eq!(plain("max(min(n,2), 1.5)"), 2.0);
        assert!((plain("0.46*sqrt(n/count)*cos(2.4*n)") - 0.153_285).abs() < 1e-5);
        assert!(plain("1/0").is_infinite());
    }

    #[test]
    fn times_have_units() {
        let r = Rate::USUAL;
        let time = |s: &str| {
            let v = Sum::read(s, Unit::Time(r)).unwrap();
            r.frames(v.at(&Here { n: 2, ..Default::default() }))
        };
        assert_eq!(time("4.5"), 135);
        assert_eq!(time("4.5s"), 135);
        assert_eq!(time("372f"), 372);
        assert_eq!(time("0:12.4"), 372);
        assert_eq!(time("00:00:12:12"), 372);
        assert_eq!(time("0:12.4+n*2s"), 372 + 120);
        assert_eq!(time("1m"), 1800);
        assert_eq!(time("100ms"), 3);
    }

    #[test]
    fn chance_is_always_the_same_and_differs_by_setting() {
        let s = Sum::read("rnd", Unit::Plain).unwrap();
        let at = |n, key| s.at(&Here { n, key, ..Default::default() });
        assert_eq!(at(5, "x"), at(5, "x"));
        assert_ne!(at(5, "x"), at(5, "y"));
        assert_ne!(at(5, "x"), at(6, "x"));
        let mean: f64 = (0..4000).map(|n| at(n, "x")).sum::<f64>() / 4000.0;
        assert!((mean - 0.5).abs() < 0.03, "{mean}");
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, unit, part) in [
            ("1+", Unit::Plain, "stops in the middle"),
            ("(1+2", Unit::Plain, "bracket is missing"),
            ("coutn*2", Unit::Plain, "Did you mean count"),
            ("sin 2", Unit::Plain, "needs a bracket"),
            ("min(2)", Unit::Plain, "needs two numbers"),
            ("4s", Unit::Plain, "is a time"),
            ("0:20", Unit::Plain, "is a time"),
            ("4x", Unit::Time(Rate::USUAL), "is not a time"),
            ("1:2:3:4:5", Unit::Time(Rate::USUAL), "is not a time"),
            ("2n", Unit::Plain, "Write 2*n"),
            ("a;b", Unit::Plain, "is not known"),
            ("", Unit::Plain, "is empty"),
        ] {
            let e = Sum::read(text, unit).unwrap_err();
            assert!(e.contains(part), "{text}: {e}");
        }
        assert!(Sum::read(&"(".repeat(300), Unit::Plain).is_err());
    }
}
