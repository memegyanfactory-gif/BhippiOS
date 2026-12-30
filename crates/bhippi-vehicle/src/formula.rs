//! Numbers that are worked out: a word in a kit that begins with `=`.
//!
//! `+ - * / ^ ( )`, `< > <= >= == !=` (1 or 0), `min max round floor ceil abs
//! sqrt sin cos tan asin acos atan2 mod sign clamp if mix rnd`, `pi`. Angles
//! are degrees. Names are the kit's values and the counters of the repeats
//! round it. `rnd(k)` is a chance number from 0 to 1, always the same for the
//! same `seed` and the same `k`.

use crate::math::Chance;

/// What a name stands for.
pub type Names<'a> = &'a dyn Fn(&str) -> Option<f64>;

/// The number a formula gives (without its `=`).
pub fn worth(text: &str, names: Names<'_>) -> Result<f64, String> {
    let mut r = Reader { s: text.as_bytes(), at: 0, names, deep: 0 };
    let x = r.compared().map_err(|e| format!("={text}: {e}"))?;
    r.space();
    if r.at < r.s.len() {
        return Err(format!("={text}: what is {:?} there?", &text[r.at..]));
    }
    if x.is_finite() { Ok(x) } else { Err(format!("={text} gives no number")) }
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
    names: Names<'a>,
    deep: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.s.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    /// The next sign, if it is one of these.
    fn takes(&mut self, signs: &[&str]) -> Option<usize> {
        self.space();
        let i = signs.iter().position(|w| self.s[self.at..].starts_with(w.as_bytes()))?;
        self.at += signs[i].len();
        Some(i)
    }
    fn compared(&mut self) -> Result<f64, String> {
        self.deep += 1;
        if self.deep > 60 {
            return Err("too many brackets".into());
        }
        let mut a = self.sum()?;
        while let Some(k) = self.takes(&["<=", ">=", "==", "!=", "<", ">"]) {
            let b = self.sum()?;
            let same = (a - b).abs() < 1e-9;
            let is = match k {
                0 => a < b || same,
                1 => a > b || same,
                2 => same,
                3 => !same,
                4 => a < b && !same,
                _ => a > b && !same,
            };
            a = f64::from(u8::from(is));
        }
        self.deep -= 1;
        Ok(a)
    }
    fn sum(&mut self) -> Result<f64, String> {
        let mut a = self.product()?;
        while let Some(k) = self.takes(&["+", "-"]) {
            let b = self.product()?;
            a += if k == 0 { b } else { -b };
        }
        Ok(a)
    }
    fn product(&mut self) -> Result<f64, String> {
        let mut a = self.signed()?;
        while let Some(k) = self.takes(&["*", "/"]) {
            let b = self.signed()?;
            if k == 1 && b == 0.0 {
                return Err("nothing can be divided by 0".into());
            }
            a = if k == 0 { a * b } else { a / b };
        }
        Ok(a)
    }
    fn signed(&mut self) -> Result<f64, String> {
        match self.takes(&["-", "+"]) {
            Some(0) => Ok(-self.signed()?),
            Some(_) => self.signed(),
            None => {
                let a = self.one()?;
                if self.takes(&["^"]).is_some() { Ok(a.powf(self.signed()?)) } else { Ok(a) }
            }
        }
    }
    fn one(&mut self) -> Result<f64, String> {
        if self.takes(&["("]).is_some() {
            let a = self.compared()?;
            return self.takes(&[")"]).map(|_| a).ok_or_else(|| "a bracket stays open".into());
        }
        self.space();
        let from = self.at;
        let is = |c: Option<&u8>, more: &[u8]| {
            c.is_some_and(|c| c.is_ascii_alphanumeric() || more.contains(c))
        };
        while is(self.s.get(self.at), b"_.") {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.s[from..self.at]).unwrap_or_default().to_string();
        if word.is_empty() {
            return Err("a number is missing".into());
        }
        if word.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            return word.parse().map_err(|_| format!("{word} is no number"));
        }
        if self.takes(&["("]).is_none() {
            let known = (self.names)(&word).or(if word == "pi" {
                Some(std::f64::consts::PI)
            } else {
                None
            });
            return known.ok_or_else(|| format!("it needs a value for {word}"));
        }
        let mut a = Vec::new();
        if self.takes(&[")"]).is_none() {
            loop {
                a.push(self.compared()?);
                match self.takes(&[",", ")"]) {
                    Some(0) => {}
                    Some(_) => break,
                    None => return Err(format!("{word}( stays open")),
                }
            }
        }
        self.call(&word, &a)
    }
    fn call(&self, name: &str, a: &[f64]) -> Result<f64, String> {
        let rad = |x: f64| x.to_radians();
        Ok(match (name, a) {
            ("min", [_, ..]) => a.iter().fold(f64::MAX, |m, x| m.min(*x)),
            ("max", [_, ..]) => a.iter().fold(f64::MIN, |m, x| m.max(*x)),
            ("round", [x]) => x.round(),
            // What is a whole number but for the last digit is one.
            ("floor", [x]) => (x + 1e-9).floor(),
            ("ceil", [x]) => (x - 1e-9).ceil(),
            ("abs", [x]) => x.abs(),
            ("sign", [x]) => f64::from(u8::from(*x > 0.0)) - f64::from(u8::from(*x < 0.0)),
            ("sqrt", [x]) => x.max(0.0).sqrt(),
            ("sin", [x]) => rad(*x).sin(),
            ("cos", [x]) => rad(*x).cos(),
            ("tan", [x]) => rad(*x).tan(),
            ("asin", [x]) => x.clamp(-1.0, 1.0).asin().to_degrees(),
            ("acos", [x]) => x.clamp(-1.0, 1.0).acos().to_degrees(),
            ("atan2", [y, x]) => y.atan2(*x).to_degrees(),
            ("mod", [x, y]) if *y != 0.0 => x.rem_euclid(*y),
            ("clamp", [x, lo, hi]) => x.max(*lo).min(*hi),
            ("if", [c, x, y]) => {
                if *c != 0.0 {
                    *x
                } else {
                    *y
                }
            }
            ("mix", [x, y, t]) => x + (y - x) * t,
            ("rnd", _) => {
                let seed = (self.names)("seed").unwrap_or(0.0);
                let key = a.iter().fold((seed * 64.0).round() as i64 as u64, |k, x| {
                    k.wrapping_mul(0x0000_0100_0000_01B3) ^ ((x * 1024.0).round() as i64 as u64)
                });
                let mut c = Chance(key.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                c.next();
                c.next()
            }
            _ => return Err(format!("there is no {name} of {} values", a.len())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &str) -> Option<f64> {
        [("w", 2.4), ("h2", 1.8), ("i", 3.0), ("seed", 7.0)]
            .into_iter()
            .find(|q| q.0 == n)
            .map(|q| q.1)
    }

    #[test]
    fn it_reckons_as_one_writes() {
        for (text, x) in [
            ("1+2*3", 7.0),
            ("(1+2)*3 - 4/2", 7.0),
            ("-w/2+0.1", -1.1),
            ("2^3^1", 8.0),
            ("max(1, w, h2)", 2.4),
            ("if(i>=3, 5, 6)", 5.0),
            ("if(w<2.4, 5, 6)", 6.0),
            ("sin(30)*2", 1.0),
            ("mod(7, 4) + floor(2.9999999999)", 6.0),
            ("mix(10, 20, 0.25)", 12.5),
            ("1 - -1", 2.0),
            ("ceil(h2/0.45)-1", 3.0),
        ] {
            let got = worth(text, &names).unwrap();
            assert!((got - x).abs() < 1e-9, "{text} gave {got}");
        }
    }

    #[test]
    fn chance_is_the_same_every_time_and_spread_out() {
        let all: Vec<f64> =
            (0..200).map(|k| worth(&format!("rnd({k})"), &names).unwrap()).collect();
        assert_eq!(all[5], worth("rnd(5)", &names).unwrap());
        let mean = all.iter().sum::<f64>() / 200.0;
        assert!((mean - 0.5).abs() < 0.07, "{mean}");
        assert!(all.iter().all(|x| (0.0..1.0).contains(x)));
        let other = worth("rnd(5)", &|n| (n == "seed").then_some(8.0)).unwrap();
        assert_ne!(all[5], other);
    }

    #[test]
    fn what_makes_no_sense_is_told() {
        for text in ["", "1+", "2 3", "foo", "foo(1)", "1/0", "(1", "min(1", "max()"] {
            assert!(worth(text, &names).is_err(), "{text}");
        }
    }
}
