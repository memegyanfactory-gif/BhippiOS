//! The camera as other programs read it.

use serde_json::{Map, Value, json};

use super::{Shot, World, angles, quarter, table};
use crate::short;
use crate::space::{M, Scene, V, Way};

pub(super) const KINDS: [&str; 5] = [".json", ".csv", ".chan", ".py", ".gltf"];

pub(super) struct Saved<'a> {
    pub shot: &'a Shot<'a>,
    pub scene: &'a Scene,
    pub world: &'a World,
    pub stands: &'a [Option<(V, M)>],
    pub pins: &'a [(String, V)],
}

impl Saved<'_> {
    pub fn text(&self, name: &str) -> String {
        let name = name.to_lowercase();
        match KINDS.iter().find(|k| name.ends_with(**k)) {
            Some(&".csv") => self.csv(),
            Some(&".chan") => self.chan(),
            Some(&".py") => self.blender(),
            Some(&".gltf") => self.gltf(),
            _ => self.json(),
        }
    }

    fn number(&self, i: usize) -> usize {
        self.shot.frames.first + i
    }

    fn all(&self) -> impl Iterator<Item = (usize, V, M)> + '_ {
        self.stands.iter().enumerate().filter_map(|(i, s)| s.map(|(at, m)| (i, at, m)))
    }

    fn json(&self) -> String {
        let [w, _] = self.shot.frames.size;
        let frames: Vec<Value> = self
            .all()
            .map(|(i, at, m)| {
                let [pan, tilt, roll] = angles(&m);
                let mut one = json!({
                    "frame": self.number(i), "at": at.map(|v| short(v, 6)), "pan": short(pan, 5), "tilt": short(tilt, 5), "roll": short(roll, 5),
                    "camera_to_scene": table(at, &m).map(|r| r.map(|v| short(v, 8))), "lens_px": short(self.scene.lens[i].f, 3), "points_miss_px": short(self.scene.off[i], 3),
                });
                if let (Some(t), Some(o)) = (self.shot.seconds(i), one.as_object_mut()) {
                    o.insert("seconds".into(), short(t, 5));
                }
                one
            })
            .collect();
        let points: Vec<Value> = self.scene.spots.iter().map(|s| json!({ "at": self.world.out(s.at).map(|v| short(v, 5)), "misses_px": short(s.off, 3), "seen_under_degrees": short(s.angle, 2) })).collect();
        let mut pins = Map::new();
        for (name, x) in self.pins {
            let way: Vec<Value> = (0..self.shot.frames.count)
                .filter_map(|i| self.shot.seen(self.scene, i, *x).map(|p| json!({ "frame": self.number(i), "x": short(p[0], 3), "y": short(p[1], 3) })))
                .collect();
            pins.insert(
                name.clone(),
                json!({ "at": self.world.out(*x).map(|v| short(v, 5)), "in_the_picture": way }),
            );
        }
        let first = &self.scene.lens[0];
        let all = json!({
            "film": self.shot.video, "size": self.shot.frames.size, "each_second": self.shot.frames.fps,
            "camera": match self.scene.way { Way::Still => "still", Way::Turning => "turning on the spot", Way::Moving => "moving" },
            "about": "Right-handed: x right, y up, z back toward the viewer; the camera looks along its own -z. camera_to_scene: rows of a 4 by 4 table that takes the camera's own axes into the scene. pan, tilt, roll in degrees, roll applied first. A place v of the camera's view is seen at x = middle_x + lens_px * v.x / -v.z * d, y = middle_y - lens_px * v.y / -v.z * d with d = 1 + bend * (v.x² + v.y²) / v.z²; the middle of the top left pixel is 0,0.",
            "middle": self.shot.middle(), "lens_mm_on_36": short(first.f / w as f64 * 36.0, 3), "bend": short(first.bend, 6),
            "floor_at_y_0": self.world.floor.is_some(), "true_lengths": self.world.real,
            "frames": frames, "points": points, "pins": pins,
        });
        serde_json::to_string(&all).unwrap_or_default()
    }

    fn csv(&self) -> String {
        let mut out = String::from("frame,seconds,x,y,z,pan,tilt,roll,lens_px,points_miss_px\n");
        for (i, at, m) in self.all() {
            let [pan, tilt, roll] = angles(&m);
            let time = self.shot.seconds(i).map_or(String::new(), |t| format!("{t:.5}"));
            out += &format!(
                "{},{time},{:.6},{:.6},{:.6},{pan:.5},{tilt:.5},{roll:.5},{:.3},{:.3}\n",
                self.number(i),
                at[0],
                at[1],
                at[2],
                self.scene.lens[i].f,
                self.scene.off[i]
            );
        }
        out
    }

    /// Up-and-down angle of the view, in degrees.
    fn tall(&self, i: usize) -> f64 {
        2.0 * (self.shot.frames.size[1] as f64 / 2.0 / self.scene.lens[i].f).atan().to_degrees()
    }

    /// Nuke: frame, place, turn (ZXY) and the upright angle of the view.
    fn chan(&self) -> String {
        self.all()
            .map(|(i, at, m)| {
                let [pan, tilt, roll] = angles(&m);
                format!(
                    "{}\t{:.6}\t{:.6}\t{:.6}\t{tilt:.6}\t{pan:.6}\t{roll:.6}\t{:.6}\n",
                    self.number(i),
                    at[0],
                    at[1],
                    at[2],
                    self.tall(i)
                )
            })
            .collect()
    }

    /// A script for Blender: run it there, and the camera and the points stand
    /// in the scene (z is up in Blender).
    fn blender(&self) -> String {
        let [w, h] = self.shot.frames.size;
        // y up to z up: x stays, z becomes -y, y becomes z.
        let up = |v: V| [v[0], -v[2], v[1]];
        let list = |v: &[f64]| v.iter().map(|v| format!("{v:.6}")).collect::<Vec<_>>().join(",");
        let frames: Vec<String> = self
            .all()
            .map(|(i, at, m)| {
                let c: [V; 3] = std::array::from_fn(|c| up([m[0][c], m[1][c], m[2][c]]));
                let at = up(at);
                let rows: Vec<String> = (0..3)
                    .map(|r| format!("({})", list(&[c[0][r], c[1][r], c[2][r], at[r]])))
                    .collect();
                format!(
                    "({},({},(0,0,0,1)),{:.5})",
                    self.number(i),
                    rows.join(","),
                    self.scene.lens[i].f / w as f64 * 36.0
                )
            })
            .collect();
        let points: Vec<String> = self
            .scene
            .spots
            .iter()
            .map(|s| format!("({})", list(&up(self.world.out(s.at)))))
            .collect();
        let pins: Vec<String> = self
            .pins
            .iter()
            .map(|(n, x)| format!("({:?},({}))", n, list(&up(self.world.out(*x)))))
            .collect();
        let fps = self.shot.frames.fps.unwrap_or(24.0);
        format!(
            "# The camera of a film, worked out by Bhippi. Open Blender's Scripting tab, load this file and run it.\nimport bpy\nfrom mathutils import Matrix\n\nFRAMES = [\n{}\n]\nPOINTS = [{}]\nPINS = [{}]\n\nscene = bpy.context.scene\nscene.render.resolution_x, scene.render.resolution_y = {w}, {h}\nscene.render.fps = max(1, round({fps:.4}))\nscene.render.fps_base = scene.render.fps / {fps:.6}\nscene.frame_start, scene.frame_end = FRAMES[0][0], FRAMES[-1][0]\ndata = bpy.data.cameras.new('Film camera')\ncamera = bpy.data.objects.new('Film camera', data)\nscene.collection.objects.link(camera)\nscene.camera = camera\ndata.sensor_fit, data.sensor_width = 'HORIZONTAL', 36.0\ncamera.rotation_mode = 'QUATERNION'\nbefore = None\nfor number, table, lens in FRAMES:\n    camera.matrix_world = Matrix(table)\n    if before is not None and camera.rotation_quaternion.dot(before) < 0:\n        camera.rotation_quaternion.negate()\n    before = camera.rotation_quaternion.copy()\n    camera.keyframe_insert('location', frame=number)\n    camera.keyframe_insert('rotation_quaternion', frame=number)\n    data.lens = lens\n    data.keyframe_insert('lens', frame=number)\nif POINTS:\n    mesh = bpy.data.meshes.new('Film points')\n    mesh.from_pydata(POINTS, [], [])\n    scene.collection.objects.link(bpy.data.objects.new('Film points', mesh))\nfor name, at in PINS:\n    pin = bpy.data.objects.new(name, None)\n    pin.location = at\n    scene.collection.objects.link(pin)\n",
            frames.join(",\n"),
            points.join(","),
            pins.join(",")
        )
    }

    /// glTF 2.0: a camera that moves, and the points.
    fn gltf(&self) -> String {
        let fps = self.shot.frames.fps.unwrap_or(24.0);
        let all: Vec<(usize, V, M)> = self.all().collect();
        let mut bytes: Vec<u8> = Vec::new();
        let mut views = Vec::new();
        let mut tables = Vec::new();
        let mut add = |v: &[f32], each: usize, kind: &str, ends: bool| {
            let from = bytes.len();
            v.iter().for_each(|v| bytes.extend(v.to_le_bytes()));
            views
                .push(json!({ "buffer": 0, "byteOffset": from, "byteLength": bytes.len() - from }));
            let mut one = json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": v.len() / each, "type": kind });
            if ends && let Some(o) = one.as_object_mut() {
                let of = |f: fn(f32, f32) -> f32| -> Vec<f32> {
                    (0..each)
                        .map(|k| v.iter().skip(k).step_by(each).copied().reduce(f).unwrap_or(0.0))
                        .collect()
                };
                o.insert("min".into(), json!(of(f32::min)));
                o.insert("max".into(), json!(of(f32::max)));
            }
            tables.push(one);
            tables.len() - 1
        };
        let start = all.first().map_or(0, |f| f.0);
        let times: Vec<f32> = all.iter().map(|f| ((f.0 - start) as f64 / fps) as f32).collect();
        let at: Vec<f32> = all.iter().flat_map(|f| f.1.map(|v| v as f32)).collect();
        let mut before = [0.0, 0.0, 0.0, 1.0f64];
        let turns: Vec<f32> = all
            .iter()
            .flat_map(|f| {
                let mut q = quarter(&f.2);
                if (0..4).map(|k| q[k] * before[k]).sum::<f64>() < 0.0 {
                    q = q.map(|v| -v);
                }
                before = q;
                q.map(|v| v as f32)
            })
            .collect();
        let (t, p, r) = (
            add(&times, 1, "SCALAR", true),
            add(&at, 3, "VEC3", false),
            add(&turns, 4, "VEC4", false),
        );
        let points: Vec<f32> =
            self.scene.spots.iter().flat_map(|s| self.world.out(s.at).map(|v| v as f32)).collect();
        let own = (!points.is_empty()).then(|| add(&points, 3, "VEC3", true));
        let mut nodes = vec![
            json!({ "name": "Film camera", "camera": 0, "translation": at.get(..3).unwrap_or(&[0.0; 3]), "rotation": turns.get(..4).unwrap_or(&[0.0, 0.0, 0.0, 1.0]) }),
        ];
        let mut meshes = Vec::new();
        if let Some(own) = own {
            meshes.push(json!({ "name": "Film points", "primitives": [{ "attributes": { "POSITION": own }, "mode": 0 }] }));
            nodes.push(json!({ "name": "Film points", "mesh": 0 }));
        }
        for (name, x) in self.pins {
            nodes
                .push(json!({ "name": name, "translation": self.world.out(*x).map(|v| v as f32) }));
        }
        let [w, h] = self.shot.frames.size.map(|v| v as f64);
        let mut out = json!({
            "asset": { "version": "2.0", "generator": "Bhippi camera_track" },
            "scene": 0, "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }], "nodes": nodes,
            "cameras": [{ "type": "perspective", "perspective": { "aspectRatio": w / h, "yfov": self.tall(start).to_radians(), "znear": 0.01, "zfar": 10000.0 } }],
            "animations": [{ "name": "Film", "samplers": [{ "input": t, "output": p, "interpolation": "LINEAR" }, { "input": t, "output": r, "interpolation": "LINEAR" }],
                "channels": [{ "sampler": 0, "target": { "node": 0, "path": "translation" } }, { "sampler": 1, "target": { "node": 0, "path": "rotation" } }] }],
            "buffers": [{ "byteLength": bytes.len(), "uri": format!("data:application/octet-stream;base64,{}", in_letters(&bytes)) }],
            "bufferViews": views, "accessors": tables,
        });
        if let (false, Some(o)) = (meshes.is_empty(), out.as_object_mut()) {
            o.insert("meshes".into(), json!(meshes));
        }
        serde_json::to_string(&out).unwrap_or_default()
    }
}

/// Bytes as letters (base 64).
pub(super) fn in_letters(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let v = u32::from(c[0]) << 16
            | u32::from(*c.get(1).unwrap_or(&0)) << 8
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            out.push(if k <= c.len() {
                ALL[(v >> (18 - 6 * k)) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::in_letters;

    #[test]
    fn bytes_become_letters() {
        for (a, b) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")]
        {
            assert_eq!(in_letters(a.as_bytes()), b);
        }
    }
}
