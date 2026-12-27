//! Frame transport (engine plan G2.5, §5.3; video plan §4): a process that
//! draws or plays writes its frames (BGRA) into a named shared-memory region;
//! the window reads the newest one and paints it (Game pane, videos).
//!
//! The region is a lock-free triple buffer: three slots, a `latest` slot
//! index and a `reading` slot index (both atomics in the shared header).
//! The writer always fills a slot that is neither `latest` nor `reading`,
//! then publishes it; the reader marks the slot it copies. Frames never
//! tear, neither side ever waits, and an unchanged frame is not copied.
//!
//! Windows only for now (`CreateFileMappingW`); macOS uses IOSurface
//! (`docs/mac-plan.md` §7).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const MAGIC: u32 = 0x4248_4652; // "BHFR"
const VERSION: u32 = 1;
const SLOTS: usize = 3;
const NONE: u32 = u32::MAX;

/// The region cannot be made or found, or a frame does not fit in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameError(pub String);

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FrameError {}

/// The shared header at the start of the region.
#[repr(C)]
struct Header {
    magic: u32,
    version: u32,
    max_width: u32,
    max_height: u32,
    /// The slot holding the newest frame (or NONE).
    latest: AtomicU32,
    /// The slot the reader is copying (or NONE).
    reading: AtomicU32,
    /// Frames published so far.
    published: AtomicU64,
    slots: [SlotHeader; SLOTS],
}

#[repr(C)]
struct SlotHeader {
    width: AtomicU32,
    height: AtomicU32,
    /// Which publish this slot holds.
    sequence: AtomicU64,
}

/// One frame read from the transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFrame {
    pub width: u32,
    pub height: u32,
    /// Publish number (frames in between were dropped when larger than +1).
    pub sequence: u64,
    pub bgra: Vec<u8>,
}

fn region_size(max_width: u32, max_height: u32) -> usize {
    std::mem::size_of::<Header>() + SLOTS * slot_size(max_width, max_height)
}

fn slot_size(max_width: u32, max_height: u32) -> usize {
    max_width as usize * max_height as usize * 4
}

#[cfg(windows)]
mod os {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
        OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    };
    use windows::core::HSTRING;

    /// A mapped view of a named region.
    pub struct Region {
        handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
    }

    // SAFETY: the view is plain shared memory; access goes through atomics
    // in the header and the writer/reader protocol.
    unsafe impl Send for Region {}

    impl Region {
        pub fn create(name: &str, len: usize) -> Result<Self, String> {
            // SAFETY: Win32 calls with checked results; the mapping is
            // backed by the paging file and sized by `len`.
            unsafe {
                let handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    (len as u64 >> 32) as u32,
                    len as u32,
                    &HSTRING::from(name),
                )
                .map_err(|e| e.to_string())?;
                let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, len);
                if view.Value.is_null() {
                    let _ = CloseHandle(handle);
                    return Err("could not map the frame region".into());
                }
                Ok(Self { handle, view })
            }
        }

        pub fn open(name: &str, len: usize) -> Result<Self, String> {
            // SAFETY: as above.
            unsafe {
                let handle = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, &HSTRING::from(name))
                    .map_err(|e| e.to_string())?;
                let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, len);
                if view.Value.is_null() {
                    let _ = CloseHandle(handle);
                    return Err("could not map the frame region".into());
                }
                Ok(Self { handle, view })
            }
        }

        pub fn ptr(&self) -> *mut u8 {
            self.view.Value.cast()
        }
    }

    impl Drop for Region {
        fn drop(&mut self) {
            // SAFETY: unmapping our own view and closing our own handle once.
            unsafe {
                let _ = UnmapViewOfFile(self.view);
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(not(windows))]
mod os {
    pub struct Region;

    impl Region {
        pub fn create(_name: &str, _len: usize) -> Result<Self, String> {
            Err("frame transport is Windows-only for now (macOS: IOSurface, mac-plan §7)".into())
        }

        pub fn open(_name: &str, _len: usize) -> Result<Self, String> {
            Self::create(_name, _len)
        }

        pub fn ptr(&self) -> *mut u8 {
            std::ptr::null_mut()
        }
    }
}

fn header(region: &os::Region) -> &Header {
    // SAFETY: the region is at least a header long and created by us with
    // that layout; all mutable fields are atomics.
    unsafe { &*region.ptr().cast::<Header>() }
}

fn slot_ptr(region: &os::Region, slot: usize, max_width: u32, max_height: u32) -> *mut u8 {
    // SAFETY: slot < SLOTS and the region holds SLOTS slots after the header.
    unsafe {
        region.ptr().add(std::mem::size_of::<Header>() + slot * slot_size(max_width, max_height))
    }
}

/// The player's end: writes frames.
pub struct FrameWriter {
    region: os::Region,
    max_width: u32,
    max_height: u32,
}

impl FrameWriter {
    /// Creates the region `name` (for example `Local\bhippi-frames-1234`)
    /// for frames up to `max_width` × `max_height`.
    pub fn create(name: &str, max_width: u32, max_height: u32) -> Result<Self, FrameError> {
        let len = region_size(max_width, max_height);
        let region = os::Region::create(name, len)
            .map_err(|e| FrameError(format!("Could not create the frame region {name}: {e}.")))?;
        // SAFETY: we just created and own the header; initialise it before
        // anyone reads (the reader checks the magic).
        unsafe {
            let h = region.ptr().cast::<Header>();
            std::ptr::addr_of_mut!((*h).max_width).write(max_width);
            std::ptr::addr_of_mut!((*h).max_height).write(max_height);
            std::ptr::addr_of_mut!((*h).version).write(VERSION);
        }
        let h = header(&region);
        h.latest.store(NONE, Ordering::Relaxed);
        h.reading.store(NONE, Ordering::Relaxed);
        h.published.store(0, Ordering::Relaxed);
        // SAFETY: as above; the magic goes last so readers see a complete header.
        unsafe {
            std::sync::atomic::fence(Ordering::Release);
            std::ptr::addr_of_mut!((*region.ptr().cast::<Header>()).magic).write_volatile(MAGIC);
        }
        Ok(Self { region, max_width, max_height })
    }

    /// Publishes one BGRA frame (`width * height * 4` bytes, tightly packed).
    pub fn write(&mut self, width: u32, height: u32, bgra: &[u8]) -> Result<u64, FrameError> {
        let fits = bgra.len() == width as usize * height as usize * 4;
        self.write_with(width, height, |slot| {
            if fits {
                slot.copy_from_slice(bgra);
            }
            fits
        })
    }

    /// Publishes the frame `fill` puts straight into the region, unless it
    /// says that it could not. What is there before it is of no use.
    pub fn write_with(
        &mut self,
        width: u32,
        height: u32,
        fill: impl FnOnce(&mut [u8]) -> bool,
    ) -> Result<u64, FrameError> {
        let bad = || {
            FrameError(format!(
                "A {width}×{height} frame does not fit the {}×{} region.",
                self.max_width, self.max_height
            ))
        };
        if width > self.max_width || height > self.max_height {
            return Err(bad());
        }
        let h = header(&self.region);
        let latest = h.latest.load(Ordering::SeqCst);
        let reading = h.reading.load(Ordering::SeqCst);
        let slot = (0..SLOTS as u32).find(|s| *s != latest && *s != reading).unwrap_or(0) as usize;
        // SAFETY: the slot is neither published nor being read, so only we
        // touch it, and it is as long as the largest frame.
        let room = unsafe {
            std::slice::from_raw_parts_mut(
                slot_ptr(&self.region, slot, self.max_width, self.max_height),
                width as usize * height as usize * 4,
            )
        };
        if !fill(room) {
            return Err(bad());
        }
        let sequence = h.published.load(Ordering::Relaxed) + 1;
        let s = &h.slots[slot];
        s.width.store(width, Ordering::Relaxed);
        s.height.store(height, Ordering::Relaxed);
        s.sequence.store(sequence, Ordering::Relaxed);
        h.published.store(sequence, Ordering::Relaxed);
        h.latest.store(slot as u32, Ordering::SeqCst);
        Ok(sequence)
    }
}

/// The host's end: reads the newest frame.
pub struct FrameReader {
    region: os::Region,
    max_width: u32,
    max_height: u32,
    last: u64,
}

impl FrameReader {
    /// Opens the region the player created (same name and size).
    pub fn open(name: &str, max_width: u32, max_height: u32) -> Result<Self, FrameError> {
        let len = region_size(max_width, max_height);
        let region = os::Region::open(name, len)
            .map_err(|e| FrameError(format!("Could not open the frame region {name}: {e}.")))?;
        let h = header(&region);
        // SAFETY: reading plain header fields after checking the magic.
        let magic = unsafe { std::ptr::addr_of!(h.magic).read_volatile() };
        if magic != MAGIC
            || h.version != VERSION
            || h.max_width != max_width
            || h.max_height != max_height
        {
            return Err(FrameError(format!(
                "The frame region {name} is not one this Bhippi wrote."
            )));
        }
        Ok(Self { region, max_width, max_height, last: 0 })
    }

    /// The newest frame, or `None` when there is no new one since the last read.
    pub fn read(&mut self) -> Option<SharedFrame> {
        let h = header(&self.region);
        let mut slot = h.latest.load(Ordering::SeqCst);
        loop {
            if slot == NONE {
                return None;
            }
            h.reading.store(slot, Ordering::SeqCst);
            // Published again meanwhile? Then the writer may have taken the
            // slot before it was marked. Is it still the latest, the writer
            // leaves it alone from now on.
            let now = h.latest.load(Ordering::SeqCst);
            if now == slot {
                break;
            }
            slot = now;
        }
        let s = &h.slots[slot as usize];
        let sequence = s.sequence.load(Ordering::Acquire);
        if sequence <= self.last {
            h.reading.store(NONE, Ordering::Release);
            return None;
        }
        let (width, height) = (s.width.load(Ordering::Relaxed), s.height.load(Ordering::Relaxed));
        let len = width as usize * height as usize * 4;
        let mut bgra = vec![0u8; len];
        // SAFETY: the slot is marked as being read, so the writer skips it.
        unsafe {
            std::ptr::copy_nonoverlapping(
                slot_ptr(&self.region, slot as usize, self.max_width, self.max_height),
                bgra.as_mut_ptr(),
                len,
            );
        }
        h.reading.store(NONE, Ordering::Release);
        self.last = sequence;
        Some(SharedFrame { width, height, sequence, bgra })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn name(tag: &str) -> String {
        format!("Local\\bhippi-frames-test-{tag}-{}", std::process::id())
    }

    fn frame(w: u32, h: u32, fill: u8) -> Vec<u8> {
        vec![fill; (w * h * 4) as usize]
    }

    #[test]
    fn frames_arrive_whole_and_only_once() {
        let n = name("basic");
        let mut w = FrameWriter::create(&n, 64, 32).unwrap();
        let mut r = FrameReader::open(&n, 64, 32).unwrap();
        assert_eq!(r.read(), None, "nothing published yet");
        w.write(64, 32, &frame(64, 32, 7)).unwrap();
        let f = r.read().expect("a frame");
        assert_eq!((f.width, f.height, f.sequence), (64, 32, 1));
        assert!(f.bgra.iter().all(|b| *b == 7));
        assert_eq!(r.read(), None, "the same frame is not read twice");
        // Smaller frames fit; only the newest of several is read.
        w.write(10, 10, &frame(10, 10, 1)).unwrap();
        w.write(20, 10, &frame(20, 10, 2)).unwrap();
        let f = r.read().unwrap();
        assert_eq!((f.width, f.height, f.sequence), (20, 10, 3));
        assert!(f.bgra.iter().all(|b| *b == 2));
        assert!(w.write(65, 1, &frame(65, 1, 0)).is_err(), "too wide");
        assert!(FrameReader::open(&n, 32, 32).is_err(), "a size mismatch is refused");
    }

    /// A writer and a reader on two threads: every frame read is whole (all
    /// bytes equal) and sequences only go up.
    #[test]
    fn frames_never_tear_under_load() {
        let n = name("load");
        let mut w = FrameWriter::create(&n, 256, 256).unwrap();
        let mut r = FrameReader::open(&n, 256, 256).unwrap();
        let writer = std::thread::spawn(move || {
            for i in 0..2_000u32 {
                w.write(256, 256, &frame(256, 256, (i % 251) as u8)).unwrap();
            }
            w
        });
        let mut last = 0;
        let mut seen = 0;
        while !writer.is_finished() || seen == 0 {
            if let Some(f) = r.read() {
                let first = f.bgra[0];
                assert!(f.bgra.iter().all(|b| *b == first), "a torn frame at {}", f.sequence);
                assert!(f.sequence > last);
                last = f.sequence;
                seen += 1;
            }
        }
        let _w = writer.join().unwrap();
        assert!(seen > 0);
    }

    /// B9: a 1080p frame written and read takes ≤ 4 ms on this PC (timed in
    /// release only; run with --ignored).
    #[test]
    #[ignore = "timing budget: run in release with --ignored"]
    fn a_1080p_frame_crosses_in_time() {
        let n = name("budget");
        let mut w = FrameWriter::create(&n, 1920, 1080).unwrap();
        let mut r = FrameReader::open(&n, 1920, 1080).unwrap();
        let data = frame(1920, 1080, 9);
        let start = std::time::Instant::now();
        let frames = 200;
        for _ in 0..frames {
            w.write(1920, 1080, &data).unwrap();
            assert!(r.read().is_some());
        }
        let ms = start.elapsed().as_secs_f64() * 1e3 / f64::from(frames);
        eprintln!("1080p frame write + read: {ms:.2} ms");
        assert!(ms <= 4.0, "{ms:.2} ms per frame (budget 4 ms)");
    }
}
