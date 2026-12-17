//! Where the time of a picture goes, for the benches. Off, it costs a branch.
use std::time::Instant;

/// The most passes of one picture that are timed.
const PASSES: u32 = 16;

/// Milliseconds since the last look, by stage.
#[derive(Default)]
pub struct Stages {
    /// None: not measured.
    pub on: bool,
    /// On the CPU, in the order they ran.
    pub cpu: Vec<(&'static str, f64)>,
    /// On the GPU, where it can tell.
    pub gpu: Vec<(&'static str, f64)>,
    last: Option<Instant>,
    clock: Option<Clock>,
    passes: Vec<&'static str>,
}

struct Clock {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: wgpu::Buffer,
    /// Nanoseconds of a tick.
    tick: f64,
}

impl Stages {
    pub(super) fn start(&mut self) {
        if self.on {
            self.last = Some(Instant::now());
            self.passes.clear();
        }
    }

    /// The time since the last mark was spent on `name`.
    pub(super) fn mark(&mut self, name: &'static str) {
        let Some(last) = self.last.filter(|_| self.on) else { return };
        let now = Instant::now();
        let ms = (now - last).as_secs_f64() * 1e3;
        match self.cpu.iter_mut().find(|s| s.0 == name) {
            Some(s) => s.1 += ms,
            None => self.cpu.push((name, ms)),
        }
        self.last = Some(now);
    }

    /// Before the passes of a picture are recorded.
    pub(super) fn ready(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.on
            || self.clock.is_some()
            || !device.features().contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return;
        }
        let size = u64::from(PASSES) * 16;
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pass times"),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        self.clock = Some(Clock {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: PASSES * 2,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::MAP_READ),
            tick: f64::from(queue.get_timestamp_period()),
        });
    }

    /// Times the next pass.
    pub(super) fn pass(
        &mut self,
        name: &'static str,
    ) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let clock = self.clock.as_ref().filter(|_| self.on)?;
        let at = self.passes.len() as u32;
        if at >= PASSES {
            return None;
        }
        self.passes.push(name);
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &clock.queries,
            beginning_of_pass_write_index: Some(at * 2),
            end_of_pass_write_index: Some(at * 2 + 1),
        })
    }

    /// Once the passes are recorded.
    pub(super) fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        let Some(clock) = self.clock.as_ref().filter(|_| self.on && !self.passes.is_empty()) else {
            return;
        };
        let count = self.passes.len() as u32 * 2;
        encoder.resolve_query_set(&clock.queries, 0..count, &clock.resolved, 0);
        encoder.copy_buffer_to_buffer(&clock.resolved, 0, &clock.read, 0, u64::from(count) * 8);
    }

    /// Once the GPU is done.
    pub(super) fn read(&mut self, device: &wgpu::Device) {
        let Some(clock) = self.clock.as_ref().filter(|_| self.on && !self.passes.is_empty()) else {
            return;
        };
        clock.read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        if let Ok(data) = clock.read.slice(..).get_mapped_range() {
            let ticks: Vec<u64> = bytemuck::pod_collect_to_vec(&data[..self.passes.len() * 16]);
            for (name, t) in self.passes.iter().zip(ticks.as_chunks::<2>().0) {
                let ms = t[1].saturating_sub(t[0]) as f64 * clock.tick / 1e6;
                match self.gpu.iter_mut().find(|s| s.0 == *name) {
                    Some(s) => s.1 += ms,
                    None => self.gpu.push((name, ms)),
                }
            }
        }
        clock.read.unmap();
    }
}
