//! G0.5: how much frame time do gameplay scripts cost on QuickJS-NG
//! (through rquickjs), with 1,000 scripted entities? And do the memory
//! limit and the interrupt handler (runaway-script guard) work?

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use rquickjs::{Context, Function, Runtime};

const ENTITIES: usize = 1000;
const FRAMES: usize = 600;

/// What a typical small game script does each frame per entity: read input
/// state, move, bounce off bounds, check distance to the player, count score.
const SCRIPT: &str = r#"
let seed = 12345;
function rand() { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; }
const entities = [];
for (let i = 0; i < ENTITIES; i++) {
  entities.push({ x: rand() * 100, y: rand() * 100, vx: rand() - 0.5, vy: rand() - 0.5, alive: true, hp: 3 });
}
const player = { x: 50, y: 50 };
let score = 0;
function tick(dt) {
  player.x += Math.sin(score * 0.01) * dt;
  for (const e of entities) {
    if (!e.alive) continue;
    e.x += e.vx * dt * 60; e.y += e.vy * dt * 60;
    if (e.x < 0 || e.x > 100) e.vx = -e.vx;
    if (e.y < 0 || e.y > 100) e.vy = -e.vy;
    const dx = e.x - player.x, dy = e.y - player.y;
    if (dx * dx + dy * dy < 4) { e.hp -= 1; if (e.hp <= 0) { e.alive = false; score += 1; } }
  }
  return score;
}
"#;

fn main() -> rquickjs::Result<()> {
    let rt = Runtime::new()?;
    rt.set_memory_limit(64 << 20);
    rt.set_max_stack_size(1 << 20);
    let ctx = Context::full(&rt)?;
    let per_frame = ctx.with(|ctx| -> rquickjs::Result<Vec<f64>> {
        ctx.eval::<(), _>(SCRIPT.replace("ENTITIES", &ENTITIES.to_string()))?;
        let tick: Function = ctx.globals().get("tick")?;
        let mut times = Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            let t = Instant::now();
            let _: i32 = tick.call((1.0f64 / 60.0,))?;
            times.push(t.elapsed().as_secs_f64() * 1000.);
        }
        Ok(times)
    })?;
    let mut sorted = per_frame.clone();
    sorted.sort_by(f64::total_cmp);
    let mean = per_frame.iter().sum::<f64>() / per_frame.len() as f64;
    println!(
        "{ENTITIES} entities, {FRAMES} frames: mean {mean:.3} ms, p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms",
        sorted[sorted.len() / 2],
        sorted[sorted.len() * 99 / 100],
        sorted[sorted.len() - 1]
    );

    // The memory limit: a script that grows without end must fail, not
    // take the machine.
    let grown = ctx.with(|ctx| {
        ctx.eval::<(), _>("let a = []; while (true) { a.push(new Array(100000).fill(1)); }")
            .is_err()
    });
    println!("memory limit stops a runaway allocation: {grown}");

    // The interrupt handler: an endless loop is cut off after a budget.
    let polls = Arc::new(AtomicU64::new(0));
    let counter = polls.clone();
    let started = Instant::now();
    rt.set_interrupt_handler(Some(Box::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
        started.elapsed().as_millis() > 50
    })));
    let t = Instant::now();
    let stopped = ctx.with(|ctx| ctx.eval::<(), _>("while (true) {}").is_err());
    println!(
        "interrupt stops an endless loop: {stopped} after {:.1} ms ({} polls)",
        t.elapsed().as_secs_f64() * 1000.,
        polls.load(Ordering::Relaxed)
    );
    Ok(())
}
