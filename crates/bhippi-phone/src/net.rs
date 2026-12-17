//! The phone's connection without polling: a reader thread says when there
//! is something to read, so the connection's own thread can sleep until the
//! phone speaks or Bhippi has news. (Before, it woke every 20 ms, and a
//! timed read on Windows takes longer than asked.)

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};

use crate::session::Out;

struct Gate {
    /// There may be bytes waiting (or the phone is gone).
    ready: Arc<AtomicBool>,
    /// Asks the reader thread to look again.
    again: Sender<()>,
}

/// A socket that blocks like any other until [`Socket::watch`]; after that
/// a read with nothing there returns at once, and `out` hears when there is.
pub struct Socket {
    pub tcp: TcpStream,
    gate: Option<Gate>,
}

impl Socket {
    pub fn new(tcp: TcpStream) -> Self {
        Self { tcp, gate: None }
    }

    /// From now on reads never wait; `out` gets [`Out::Readable`] when one
    /// has something to give.
    pub fn watch(&mut self, out: Sender<Out>) -> io::Result<()> {
        let peeker = self.tcp.try_clone()?;
        // The reader thread waits as long as it takes.
        self.tcp.set_read_timeout(None)?;
        let ready = Arc::new(AtomicBool::new(false));
        let (again, asked) = mpsc::channel();
        let flag = ready.clone();
        std::thread::Builder::new().name("bhippi-phone-read".into()).stack_size(64 * 1024).spawn(
            move || {
                let mut byte = [0u8; 1];
                loop {
                    let gone = match peeker.peek(&mut byte) {
                        Ok(n) => n == 0,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => true,
                    };
                    flag.store(true, Ordering::SeqCst);
                    if out.send(Out::Readable).is_err() || gone || asked.recv().is_err() {
                        return;
                    }
                }
            },
        )?;
        self.gate = Some(Gate { ready, again });
        Ok(())
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(gate) = &self.gate else { return self.tcp.read(buf) };
        if !gate.ready.swap(false, Ordering::SeqCst) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let n = self.tcp.read(buf);
        let _ = gate.again.send(());
        n
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // Ends the reader thread's wait too.
        let _ = self.tcp.shutdown(Shutdown::Both);
    }
}
