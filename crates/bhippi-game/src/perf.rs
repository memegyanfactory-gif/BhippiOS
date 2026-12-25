//! `game_perf` (engine plan §5.6, G3.23): how busy this PC is and what still
//! fits under the user's load limit, for agents; and the names long tool
//! calls carry while the app shows them.

use std::time::Duration;

use bhippi_governor::{self as governor, meter};
use bhippi_mcp::rpc::ToolOutput;
use serde_json::{Value, json};

/// What the app calls a tool's work, for the tools that can take long.
pub(crate) fn work_name(tool: &str, args: &Value) -> Option<String> {
    let verb = match tool {
        "model_run" => "Modelling",
        "paint_run" => "Painting",
        "graph_run" => "Running the graph",
        "draw_run" => "Drawing",
        "character_make" => "Making",
        "asset_render" => "Rendering",
        "lighting_bake" => "Baking light for",
        "game_export" => return Some("Exporting the game".into()),
        _ => return None,
    };
    let file = ["file", "scene"].iter().find_map(|k| args.get(k)?.as_str());
    let name = file.map_or("", |f| f.rsplit(['/', '\\']).next().unwrap_or(f));
    Some(format!("{verb} {name}").trim_end().to_string())
}

pub(crate) fn report() -> ToolOutput {
    let (mut cpu, mut gpu) = (meter::Meter::default(), meter::GpuMeter::new());
    cpu.read(0);
    std::thread::sleep(Duration::from_millis(400));
    let load = cpu.read(0);
    let busy = gpu.as_mut().and_then(|g| g.read(&[])).map(|g| g.0);
    let (limit, now) = (governor::limit(), governor::limit_now());
    let gb = |b: u64| (b as f64 / f64::from(1u32 << 30) * 10.0).round() / 10.0;
    let part = |v: f32| (v * 10.0).round() / 10.0;
    let room = |used: f32| part((now as f32 - used).max(0.0));
    let mut out = json!({
        "limit_percent": limit,
        "held_back": governor::held(),
        "work": governor::works().iter().map(|w| json!({
            "name": w.name,
            "seconds": part(w.seconds),
            "done_percent": w.progress.map(|p| part(p * 100.0)),
            "paused": w.paused,
        })).collect::<Vec<_>>(),
    });
    if now != limit {
        out["limit_now_percent"] = json!(now);
        out["why_lower"] = json!(match load.map(|l| l.power) {
            Some(p) if p.battery => "The PC runs on battery.",
            _ => "The processor is slowed for heat.",
        });
    }
    if let Some(l) = load {
        let allowed = l.memory_total / 100 * u64::from(limit);
        out["processor"] = json!({ "used_percent": part(l.cpu), "room_percent": room(l.cpu) });
        out["memory"] = json!({
            "used_gb": gb(l.memory_used),
            "total_gb": gb(l.memory_total),
            "room_gb": gb(allowed.saturating_sub(l.memory_used)),
        });
    } else {
        out["note"] = json!("This system's load cannot be read yet; nothing is held back.");
    }
    if let Some(g) = busy {
        out["graphics"] = json!({ "used_percent": part(g), "room_percent": room(g) });
    }
    if let Some(v) = meter::video_memory() {
        out["video_memory"] = json!({ "total_gb": gb(v.total), "room_gb": gb(v.room(limit)) });
    }
    crate::agent::ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_work_is_named_as_people_read_it() {
        let args = json!({ "file": "assets/models/chair.paint.txt" });
        assert_eq!(work_name("paint_run", &args).unwrap(), "Painting chair.paint.txt");
        assert_eq!(work_name("game_export", &json!({})).unwrap(), "Exporting the game");
        assert_eq!(work_name("game_status", &json!({})), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_report_has_the_room_that_is_left() {
        let _work = governor::begin("Baking a test");
        let out = report();
        let v: Value = serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap();
        println!("{v:#}");
        assert_eq!(v["ok"], true);
        assert_eq!(v["limit_percent"], 80);
        let m = &v["memory"];
        assert!(m["total_gb"].as_f64().unwrap() > m["used_gb"].as_f64().unwrap());
        assert!(v["processor"]["used_percent"].as_f64().is_some());
        let work = v["work"].as_array().unwrap();
        assert!(work.iter().any(|w| w["name"] == "Baking a test"), "{v:#}");
    }
}
