//! The other end of the wire: a process that only plays.

use std::io::{BufRead, Write};
use std::sync::{Mutex, PoisonError};

use super::{Player, Screen};
use crate::talk::{Ask, Said, Say, line};

/// Plays what is asked for, line by line, until there is nothing more to
/// read or it is told to quit.
pub fn serve(
    screen: impl Screen + 'static,
    input: impl BufRead,
    output: impl Write + Send + 'static,
) {
    let output = Mutex::new(output);
    let say = move |s: Said| {
        let mut out = output.lock().unwrap_or_else(PoisonError::into_inner);
        // Nobody listens any more: then nothing more comes in either.
        let _ = out.write_all(line(&s).as_bytes()).and_then(|()| out.flush());
    };
    say(Said { film: 0, say: Say::Ready });
    let player = Player::new(screen, say);
    for text in input.lines() {
        let Ok(text) = text else { break };
        match serde_json::from_str(&text) {
            Ok(Ask::Quit) => break,
            Ok(ask) => player.ask(ask),
            // From a newer window: what this one does not know it leaves.
            Err(_) => {}
        }
    }
}
