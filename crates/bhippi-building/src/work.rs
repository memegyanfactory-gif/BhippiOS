//! What is on the bench while a building is worked out, and the settings it
//! becomes.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};

use crate::front::Through;
use crate::module::{Hole, Kits, Made, num, three};
use crate::plan::Body;
use crate::roof::Crowns;
use crate::spec::{Building, P2, Roof};

/// Where a module stands, and which way it looks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub at: [f64; 3],
    pub yaw: f64,
}

impl Spot {
    /// A place in the module's own measures, in those of the building.
    pub fn put(&self, p: [f64; 3]) -> [f64; 3] {
        let (s, c) = self.yaw.to_radians().sin_cos();
        [self.at[0] + p[0] * c + p[2] * s, self.at[1] + p[1], self.at[2] - p[0] * s + p[2] * c]
    }
}

pub(crate) struct Work<'a> {
    pub b: &'a Building,
    pub kits: Kits<'a>,
    pub bodies: Vec<Body>,
    pub crowns: Vec<Crowns>,
    /// The wish for the width of a bay, block by block.
    pub bay: Vec<f64>,
    /// Openings one can look through.
    pub through: Vec<Through>,
    pub parapets: BTreeMap<i64, (Vec<[P2; 2]>, Roof)>,
    /// Openings in slopes: the block, which slope, where on it, and what.
    pub slopes_cut: Vec<(usize, usize, P2, Hole)>,
    pub out: Out,
}

impl Work<'_> {
    pub fn bay_of(&self, body: &Body) -> f64 {
        let i = self.bodies.iter().position(|b| b.n == body.n);
        i.and_then(|i| self.bay.get(i)).copied().unwrap_or(2.0)
    }
}

/// Parts that are put up at several places: whether inside, the parts, and
/// where.
type Alike = (bool, Vec<Value>, Vec<[f64; 4]>);

/// The settings as they grow.
#[derive(Default)]
pub(crate) struct Out {
    pub parts: Vec<Value>,
    pub inside: Vec<Value>,
    pub nodes: Vec<Value>,
    pub views: Vec<Value>,
    pub places: Vec<Value>,
    many: Vec<Alike>,
    /// Where in `many` the same parts are, and whose nodes are the same.
    known: HashMap<(bool, String), usize>,
    twins: HashMap<String, String>,
}

impl Out {
    /// Puts a module up. Without a name it may have no nodes.
    pub fn module(&mut self, name: &str, made: &Made, spot: Spot) -> Result<(), String> {
        self.put(false, &made.parts, spot);
        self.put(true, &made.inside, spot);
        for p in &made.places {
            let of = |i: usize| p["at"].get(i).and_then(Value::as_f64).unwrap_or(0.0);
            let at = spot.put([of(0), of(1), of(2)]);
            let yaw = spot.yaw + p["yaw"].as_f64().unwrap_or(0.0);
            let n = p["n"].as_str().unwrap_or("loot");
            self.places.push(json!({"n": n, "at": three(at), "yaw": num(yaw)}));
        }
        if made.nodes.is_empty() {
            return Ok(());
        }
        if name.is_empty() {
            return Err("nothing that moves can stand here".into());
        }
        self.moving(name, &made.nodes, spot)
    }

    pub fn put(&mut self, inside: bool, parts: &[Value], spot: Spot) {
        if parts.is_empty() {
            return;
        }
        let key = (inside, Value::from(parts.to_vec()).to_string());
        let at = [spot.at[0], spot.at[1], spot.at[2], spot.yaw];
        match self.known.get(&key) {
            Some(i) => self.many[*i].2.push(at),
            None => {
                self.known.insert(key, self.many.len());
                self.many.push((inside, parts.to_vec(), vec![at]));
            }
        }
    }

    fn moving(&mut self, name: &str, nodes: &[Value], spot: Spot) -> Result<(), String> {
        let key = Value::from(nodes.to_vec()).to_string();
        let twin = self.twins.get(&key).cloned();
        let mut had: Vec<String> = Vec::new();
        for n in nodes {
            let Some(o) = n.as_object() else { return Err(format!("{n} is no node")) };
            let word = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let mut own = match word("n") {
                n if n.is_empty() => word("kit"),
                n => n,
            };
            // Of a repeat every one gets its number.
            let same = had.iter().filter(|h| **h == own).count();
            had.push(own.clone());
            if same > 0 {
                own = format!("{own}{}", same + 1);
            }
            let mut n = o.clone();
            n.insert("n".into(), json!(format!("{name}_{own}")));
            if !word("of").is_empty() {
                // It goes with what it is fixed to.
                if twin.is_some() {
                    continue;
                }
                n.insert("of".into(), json!(format!("{name}_{}", word("of"))));
                for key in ["aim", "follow"] {
                    if let Some(to) = n.get_mut(key).and_then(Value::as_object_mut) {
                        let of = to.get("node").and_then(Value::as_str).unwrap_or("").to_string();
                        to.insert("node".into(), json!(format!("{name}_{of}")));
                    }
                }
                self.nodes.push(n.into());
                continue;
            }
            let list = |k: &str| -> [f64; 3] {
                let of = |i: usize| o.get(k).and_then(|v| v.get(i)).and_then(Value::as_f64);
                [0, 1, 2].map(|i| of(i).unwrap_or(0.0))
            };
            let (at, rot) = (spot.put(list("at")), list("rot"));
            let yaw = spot.yaw + o.get("yaw").and_then(Value::as_f64).unwrap_or(0.0);
            if let Some(twin) = &twin {
                n = Map::from_iter([
                    ("n".to_string(), json!(format!("{name}_{own}"))),
                    ("like".to_string(), json!(format!("{twin}_{own}"))),
                ]);
            }
            n.insert("at".into(), three(at));
            n.remove("yaw");
            // About x, then y: only what is turned about z as well needs both.
            if rot[2] == 0.0 {
                n.insert("rot".into(), three([rot[0], rot[1] + yaw, 0.0]));
            } else {
                n.insert("rot".into(), three(rot));
                n.insert("yaw".into(), num(yaw));
            }
            n.insert("local".into(), json!(true));
            self.nodes.push(n.into());
        }
        if twin.is_none() {
            self.twins.insert(key, name.into());
        }
        Ok(())
    }

    /// All parts, those of the modules with their places.
    pub fn done(&mut self) {
        for (inside, parts, at) in std::mem::take(&mut self.many) {
            let at: Vec<Value> = at.iter().map(|a| a.iter().map(|x| num(*x)).collect()).collect();
            let one = json!({"t": "many", "parts": parts, "at": at});
            if inside { self.inside.push(one) } else { self.parts.push(one) }
        }
        self.known.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_modules_are_one_and_their_nodes_are_alike() {
        let mut out = Out::default();
        let made = Made {
            parts: vec![json!({"t": "box"})],
            nodes: vec![json!({"n": "leaf", "at": [1, 0, 0]}), json!({"n": "knob", "of": "leaf"})],
            ..Made::default()
        };
        out.module("a", &made, Spot { at: [0.0, 1.0, 5.0], yaw: 0.0 }).unwrap();
        out.module("b", &made, Spot { at: [4.0, 1.0, 0.0], yaw: 90.0 }).unwrap();
        out.done();
        assert_eq!(out.parts.len(), 1);
        assert_eq!(out.parts[0]["at"].as_array().unwrap().len(), 2);
        assert_eq!(out.nodes.len(), 3);
        assert_eq!(out.nodes[1]["of"], "a_leaf");
        assert_eq!(
            (&out.nodes[2]["like"], &out.nodes[2]["n"]),
            (&json!("a_leaf"), &json!("b_leaf"))
        );
        // One metre to its right is one metre back, as it looks to +x.
        assert_eq!(out.nodes[2]["at"], json!([4.0, 1.0, -1.0]));
        assert_eq!(out.nodes[2]["rot"][1], 90.0);
    }
}
