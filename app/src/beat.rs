//! An even beat for what moves: games and models. The executor's own timer
//! wakes only every 15.6 ms on Windows, so a wait of 16.7 ms took 31 and half
//! of a game's pictures were never shown. A sleeping thread is exact.

use std::time::{Duration, Instant};

/// Beats `rate()` times a second until the receiver is dropped. A beat that
/// nobody has taken yet is not sent again.
pub fn beats(rate: fn() -> f32) -> async_channel::Receiver<()> {
    let (tx, rx) = async_channel::bounded(1);
    let run = move || {
        let mut next = Instant::now();
        while !tx.is_closed() {
            next += Duration::from_secs_f32(1.0 / rate().clamp(1.0, 1000.0));
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(left) => std::thread::sleep(left),
                // Held up: go on from here instead of catching up.
                None => next = now,
            }
            let _ = tx.try_send(());
        }
    };
    // Without a thread the receiver is closed at once, and nothing moves.
    let _ = std::thread::Builder::new().name("beat".into()).spawn(run);
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beat_is_even_and_ends_with_its_listener() {
        let rx = beats(|| 60.0);
        rx.recv_blocking().unwrap();
        let from = Instant::now();
        for _ in 0..30 {
            rx.recv_blocking().unwrap();
        }
        let took = from.elapsed();
        assert!(took >= Duration::from_millis(480), "{took:?} for half a second");
        // With the coarse timer this was 940 ms.
        assert!(took < Duration::from_millis(750), "{took:?} for half a second");
    }
}
