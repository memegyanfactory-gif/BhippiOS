//! A film for Windows' film parts that nobody else is kept from. Opened by
//! its name, Windows would hold on to it, and an agent could not make the
//! film anew while somebody looks at it.

use std::ffi::c_void;
use std::fs::File;
use std::io::ErrorKind;
use std::os::windows::fs::FileExt as _;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{
    E_NOTIMPL, E_POINTER, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM,
    STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::{Error, HRESULT, HSTRING, Interface as _, Ref, Result, implement};

/// Windows' reader for this film. Everybody else may go on writing, moving
/// and deleting the file.
pub fn reader(path: &Path, how: Option<&IMFAttributes>) -> Result<IMFSourceReader> {
    let name = HSTRING::from(path.as_os_str());
    // Rust opens files so that others may do everything with them.
    let shared = File::open(path).map_err(Error::from).and_then(|file| {
        let stream: IStream = Shared { file, at: Mutex::new(0) }.into();
        let flags = MF_RESOLUTION_MEDIASOURCE.0
            | MF_RESOLUTION_READ.0
            | MF_RESOLUTION_CONTENT_DOES_NOT_HAVE_TO_MATCH_EXTENSION_OR_MIME_TYPE.0;
        // SAFETY: plain calls on objects this function owns; the outputs
        // live until the call returns.
        unsafe {
            let bytes = MFCreateMFByteStreamOnStream(&stream)?;
            let (mut kind, mut source) = (MF_OBJECT_INVALID, None);
            MFCreateSourceResolver()?.CreateObjectFromByteStream(
                &bytes,
                &name,
                flags as u32,
                None,
                &mut kind,
                &mut source,
            )?;
            let source: IMFMediaSource = source.ok_or(E_POINTER)?.cast()?;
            // The reader ends the source when it is let go of.
            MFCreateSourceReaderFromMediaSource(&source, how)
        }
    });
    // Some kinds may only be read by their name.
    // SAFETY: as above.
    shared.or_else(|e| unsafe { MFCreateSourceReaderFromURL(&name, how) }.map_err(|_| e))
}

/// A file as Windows' parts read from it.
#[implement(IStream)]
struct Shared {
    file: File,
    /// Where the next bytes come from.
    at: Mutex<u64>,
}

impl ISequentialStream_Impl for Shared_Impl {
    fn Read(&self, to: *mut c_void, room: u32, came: *mut u32) -> HRESULT {
        let mut at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        let mut done = 0;
        let mut gone = S_OK;
        if !to.is_null() {
            // SAFETY: whoever calls gives room for so many bytes.
            let to = unsafe { std::slice::from_raw_parts_mut(to.cast::<u8>(), room as usize) };
            while done < to.len() {
                match self.file.seek_read(&mut to[done..], *at) {
                    Ok(0) => {
                        gone = S_FALSE;
                        break;
                    }
                    Ok(n) => {
                        done += n;
                        *at += n as u64;
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => {
                        gone = Error::from(e).code();
                        break;
                    }
                }
            }
        }
        if !came.is_null() {
            // SAFETY: not null, so it is a place for the number.
            unsafe { *came = done as u32 };
        }
        gone
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Shared_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let mut at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        let start = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *at,
            STREAM_SEEK_END => self.file.metadata()?.len(),
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        *at = start.checked_add_signed(by).ok_or(STG_E_INVALIDFUNCTION)?;
        if !now.is_null() {
            // SAFETY: not null, so it is a place for the number.
            unsafe { *now = *at };
        }
        Ok(())
    }

    fn Stat(&self, about: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if about.is_null() {
            return Err(E_POINTER.into());
        }
        let said = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.file.metadata()?.len(),
            ..Default::default()
        };
        // SAFETY: not null, so it is a place for this.
        unsafe { about.write(said) };
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}
