//! The other end of the wire: a process that only plays.

use std::io::{BufRead, Write};
use std::sync::mpsc::{Receiver, channel};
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
    let (tell, asked) = channel();
    std::thread::scope(|all| {
        // Reading by itself: so it is known what else waits.
        all.spawn(move || answer(&player, &asked));
        for text in input.lines() {
            let Ok(text) = text else { break };
            // From a newer window: what this one does not know it leaves.
            let Ok(ask) = serde_json::from_str(&text) else { continue };
            if ask == Ask::Quit || tell.send(ask).is_err() {
                break;
            }
        }
        drop(tell);
    });
}

fn answer(player: &Player, asked: &Receiver<Ask>) {
    let mut next = asked.recv().ok();
    while let Some(ask) = next.take() {
        let Ask::Change { mut version, patch } = ask else {
            player.ask(ask);
            next = asked.recv().ok();
            continue;
        };
        // Changes that wait are made all at once: only the last one is seen.
        let mut patches = vec![patch];
        while let Ok(ask) = asked.try_recv() {
            match ask {
                Ask::Change { version: v, patch } => {
                    patches.push(patch);
                    version = v;
                }
                other => {
                    next = Some(other);
                    break;
                }
            }
        }
        player.change(version, &patches);
        next = next.or_else(|| asked.recv().ok());
    }
}
