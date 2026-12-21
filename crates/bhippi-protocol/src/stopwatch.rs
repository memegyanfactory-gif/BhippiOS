//! Persistable stopwatch state shared by native and phone chat views.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopwatch {
    accumulated_ms: u64,
    started_ms: Option<u64>,
    lap_boundary_ms: Option<u64>,
    laps: Vec<Lap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lap {
    pub duration_ms: u64,
    pub excluded: bool,
}

impl Stopwatch {
    pub fn running(&self) -> bool {
        self.started_ms.is_some()
    }

    pub fn elapsed_ms(&self, now_ms: u64) -> u64 {
        self.accumulated_ms
            .saturating_add(self.started_ms.map_or(0, |start| now_ms.saturating_sub(start)))
    }

    pub fn start(&mut self, now_ms: u64) {
        self.started_ms.get_or_insert(now_ms);
    }

    pub fn stop(&mut self, now_ms: u64) {
        self.accumulated_ms = self.elapsed_ms(now_ms);
        self.started_ms = None;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn track_laps(&mut self, now_ms: u64) {
        let elapsed = self.elapsed_ms(now_ms);
        self.lap_boundary_ms.get_or_insert(elapsed);
    }

    pub fn record_lap(&mut self, now_ms: u64) -> Option<usize> {
        self.started_ms?;
        let elapsed = self.elapsed_ms(now_ms);
        let duration_ms = elapsed.checked_sub(self.lap_boundary_ms?)?;
        if duration_ms == 0 || self.laps.len() >= 4096 {
            return None;
        }
        self.laps.push(Lap { duration_ms, excluded: false });
        self.lap_boundary_ms = Some(elapsed);
        Some(self.laps.len())
    }

    pub fn laps(&self) -> &[Lap] {
        &self.laps
    }

    pub fn set_excluded(&mut self, lap_number: usize, excluded: bool) -> Option<()> {
        self.laps.get_mut(lap_number.checked_sub(1)?)?.excluded = excluded;
        Some(())
    }

    pub fn average_ms(&self) -> Option<f64> {
        let included = self.laps.iter().filter(|lap| !lap.excluded);
        let count = included.clone().count();
        (count > 0).then(|| included.map(|lap| lap.duration_ms as f64).sum::<f64>() / count as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_after_reload_ignores_paused_time_and_repeated_start() {
        let mut timer = Stopwatch::default();
        timer.start(100);
        timer.start(110);
        assert_eq!(timer.elapsed_ms(90), 0);
        timer.stop(120);
        timer.stop(150);
        timer.start(200);
        let mut restored: Stopwatch =
            serde_json::from_value(serde_json::to_value(timer).unwrap()).unwrap();
        assert_eq!(restored.elapsed_ms(205), 25);
        restored.reset();
        assert_eq!(restored.elapsed_ms(300), 0);
    }

    #[test]
    fn swim_log_uses_lap_tracking_start_and_reversible_exclusions() {
        let mut timer = Stopwatch::default();
        timer.start(0);
        timer.track_laps(5_000);
        for at in [45_000, 90_000, 140_000] {
            timer.track_laps(at);
            assert!(timer.record_lap(at).is_some());
        }
        assert_eq!(timer.average_ms(), Some(45_000.0));
        timer.set_excluded(3, true).unwrap();
        assert_eq!(timer.average_ms(), Some(42_500.0));
        timer.set_excluded(3, false).unwrap();
        assert_eq!(timer.average_ms(), Some(45_000.0));
    }
}
