//! Thin, safe-ish wrapper over a Media Foundation `IMFSourceReader` that yields BGRA frames
//! already scaled to a requested size.
//!
//! Every object here is created and used on one thread (the decode thread, or a thumbnail
//! thread). [`MfRuntime`] must outlive every COM object created after it; callers keep it in a
//! local declared *before* the reader so drop order is reader first, runtime last.

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Foundation::{HMODULE, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};
use windows::core::{GUID, HRESULT, HSTRING, Interface};

use crate::error::MediaError;
use crate::fit::cover_decode_size;
use crate::player::{DecodeMode, VideoInfo};

/// COM (MTA) + Media Foundation started on the current thread; undone on drop.
pub(crate) struct MfRuntime {
    com_initialized: bool,
    /// COM/MF init is per thread, so the guard must not move to another thread.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl MfRuntime {
    pub(crate) fn init() -> Result<Self, MediaError> {
        // SAFETY: plain FFI call with no pointers. A success (S_OK/S_FALSE) is balanced by
        // CoUninitialize in Drop. RPC_E_CHANGED_MODE means this thread is already an STA owned
        // by someone else; MF's synchronous source reader works there too, and we must not
        // uninitialize what we did not initialize.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE) };
        let com_initialized = hr.is_ok();
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(decoder_err("CoInitializeEx", hr));
        }
        // SAFETY: MFStartup is reference counted and has no pointer arguments; balanced by
        // MFShutdown in Drop only when it succeeded (we return before constructing otherwise).
        if let Err(err) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
            if com_initialized {
                // SAFETY: balances the successful CoInitializeEx above on this same thread.
                unsafe { CoUninitialize() };
            }
            return Err(decoder_err("MFStartup", err.code()));
        }
        Ok(Self { com_initialized, _not_send: std::marker::PhantomData })
    }
}

impl Drop for MfRuntime {
    fn drop(&mut self) {
        // SAFETY: balances the successful MFStartup in `init`; all MF objects created on this
        // thread were dropped earlier (they are declared after the runtime by every caller).
        unsafe {
            let _ = MFShutdown();
        }
        if self.com_initialized {
            // SAFETY: balances the successful CoInitializeEx in `init`, same thread (the type is
            // !Send because of the marker below, so it cannot be dropped elsewhere).
            unsafe { CoUninitialize() };
        }
    }
}

/// One decoded frame in tightly packed BGRA (alpha forced to 255).
pub(crate) struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    /// Presentation time as stored in the file (not loop-adjusted).
    pub pts: Duration,
}

pub(crate) enum ReadOutcome {
    Frame(RawFrame),
    /// The reader returned no sample (a gap / stream tick); just read again.
    NoSample,
    EndOfStream,
}

pub(crate) struct Reader {
    // Field order matters for drop: reader before the device manager / device it uses.
    reader: IMFSourceReader,
    _device_manager: Option<IMFDXGIDeviceManager>,
    _device: Option<ID3D11Device>,
    path: PathBuf,
    pub info: VideoInfo,
    out_size: (u32, u32),
    default_stride: i32,
}

const VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

impl Reader {
    /// Open `path` decoding to the "cover" size for `target`. `Auto` tries hardware first.
    pub(crate) fn open(
        path: &Path,
        target: (u32, u32),
        mode: DecodeMode,
    ) -> Result<Self, MediaError> {
        crate::error::check_file(path)?;
        match mode {
            DecodeMode::Hardware => Self::open_with(path, target, true),
            DecodeMode::Software => Self::open_with(path, target, false),
            DecodeMode::Auto => match Self::open_with(path, target, true) {
                Ok(reader) => Ok(reader),
                // A file that is simply not a video won't work in software either.
                Err(err @ (MediaError::NotFound(_) | MediaError::Io { .. })) => Err(err),
                Err(_) => Self::open_with(path, target, false),
            },
        }
    }

    fn open_with(path: &Path, target: (u32, u32), hardware: bool) -> Result<Self, MediaError> {
        let (device, manager) = if hardware {
            let (device, manager) = create_video_device()?;
            (Some(device), Some(manager))
        } else {
            (None, None)
        };

        let mut attrs: Option<IMFAttributes> = None;
        // SAFETY: out-pointer to a local Option; MF writes an owned interface pointer into it.
        unsafe { MFCreateAttributes(&mut attrs, 4) }
            .map_err(|e| decoder_err("MFCreateAttributes", e.code()))?;
        let attrs = attrs.ok_or_else(|| decoder_err("MFCreateAttributes", HRESULT(-1)))?;
        // SAFETY: attribute setters copy the GUID/value; the GUIDs are 'static constants and
        // `manager` is a live COM object that the attribute store AddRefs.
        unsafe {
            attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                .map_err(|e| decoder_err("set advanced video processing", e.code()))?;
            if let Some(manager) = &manager {
                attrs
                    .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager)
                    .map_err(|e| decoder_err("set D3D manager", e.code()))?;
                attrs
                    .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                    .map_err(|e| decoder_err("enable hardware transforms", e.code()))?;
            } else {
                attrs
                    .SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1)
                    .map_err(|e| decoder_err("disable DXVA", e.code()))?;
            }
        }

        let url = HSTRING::from(path.as_os_str());
        // SAFETY: `url` is a valid NUL-terminated wide string for the duration of the call and
        // `attrs` is a live attribute store.
        let reader = unsafe { MFCreateSourceReaderFromURL(&url, &attrs) }
            .map_err(|e| map_open_error(path, "open file", e.code()))?;

        // SAFETY: plain method calls on a live reader with constant stream indices.
        unsafe {
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(|e| decoder_err("deselect streams", e.code()))?;
            reader
                .SetStreamSelection(VIDEO_STREAM, true)
                .map_err(|_| unsupported(path, "the file has no video stream"))?;
        }

        // SAFETY: reading attributes of the native type the reader owns; values are copied out.
        let (source_size, frame_rate, codec) = unsafe {
            let native = reader
                .GetNativeMediaType(VIDEO_STREAM, 0)
                .map_err(|_| unsupported(path, "the file has no video stream"))?;
            let size = native
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map(unpack_u32_pair)
                .map_err(|_| unsupported(path, "video stream has no frame size"))?;
            let rate = native
                .GetUINT64(&MF_MT_FRAME_RATE)
                .ok()
                .map(unpack_u32_pair)
                .and_then(|(n, d)| (n > 0 && d > 0).then(|| f64::from(n) / f64::from(d)));
            let codec = native
                .GetGUID(&MF_MT_SUBTYPE)
                .map(|g| fourcc_name(&g))
                .unwrap_or_else(|_| "unknown".to_string());
            (size, rate, codec)
        };
        let duration = read_duration(&reader);

        let mut this = Self {
            reader,
            _device_manager: manager,
            _device: device,
            path: path.to_path_buf(),
            info: VideoInfo { source_size, frame_rate, duration, hardware, codec },
            out_size: (0, 0),
            default_stride: 0,
        };
        this.set_target(target)?;
        Ok(this)
    }

    /// Current output frame size.
    pub(crate) fn output_size(&self) -> (u32, u32) {
        self.out_size
    }

    /// Re-negotiate the output type so frames come out at the cover size for `target`.
    pub(crate) fn set_target(&mut self, target: (u32, u32)) -> Result<(), MediaError> {
        let want = cover_decode_size(self.info.source_size, target);
        if want == self.out_size {
            return Ok(());
        }
        // SAFETY: creating and filling a fresh media type (values copied), then handing it to
        // the live reader; all on the thread that owns the reader.
        unsafe {
            let ty = MFCreateMediaType().map_err(|e| decoder_err("MFCreateMediaType", e.code()))?;
            let set = |r: windows::core::Result<()>| {
                r.map_err(|e| decoder_err("build output type", e.code()))
            };
            set(ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video))?;
            set(ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32))?;
            set(ty.SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(want.0, want.1)))?;
            set(ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32_pair(1, 1)))?;
            set(ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32))?;
            self.reader
                .SetCurrentMediaType(VIDEO_STREAM, None, &ty)
                .map_err(|e| map_open_error(&self.path, "set output type", e.code()))?;
        }
        self.refresh_output_type()
    }

    fn refresh_output_type(&mut self) -> Result<(), MediaError> {
        // SAFETY: reads attributes of the reader's current type; values are copied out.
        unsafe {
            let ty = self
                .reader
                .GetCurrentMediaType(VIDEO_STREAM)
                .map_err(|e| decoder_err("GetCurrentMediaType", e.code()))?;
            self.out_size = ty
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map(unpack_u32_pair)
                .map_err(|e| decoder_err("read output size", e.code()))?;
            // MF_MT_DEFAULT_STRIDE is a UINT32 holding a signed LONG.
            self.default_stride = ty
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or(self.out_size.0 as i32 * 4);
        }
        Ok(())
    }

    /// Seek back to the start (for looping). The next frame read is the first frame.
    pub(crate) fn seek_to(&mut self, position: Duration) -> Result<(), MediaError> {
        let mut var = PROPVARIANT::default();
        let hns = i64::try_from(position.as_nanos() / 100).unwrap_or(i64::MAX);
        // SAFETY: writing the active union members of a zeroed PROPVARIANT we own: tag VT_I8
        // with its matching `hVal` payload, which is plain data (nothing to free).
        unsafe {
            let inner = &mut *var.Anonymous.Anonymous;
            inner.vt = VT_I8;
            inner.Anonymous.hVal = hns;
        }
        // SAFETY: GUID_NULL selects 100 ns units; `var` is a valid VT_I8 PROPVARIANT.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &var) }
            .map_err(|e| decoder_err("seek", e.code()))
    }

    /// Decode the next frame (blocking until the decoder has one).
    pub(crate) fn read_frame(&mut self) -> Result<ReadOutcome, MediaError> {
        let mut flags = 0u32;
        let mut timestamp = 0i64;
        let mut sample: Option<IMFSample> = None;
        // SAFETY: out-pointers to locals that live across the call; synchronous mode.
        unsafe {
            self.reader.ReadSample(
                VIDEO_STREAM,
                0,
                None,
                Some(&mut flags),
                Some(&mut timestamp),
                Some(&mut sample),
            )
        }
        .map_err(|e| decoder_err("ReadSample", e.code()))?;

        let flags = flags as i32;
        if flags & MF_SOURCE_READERF_ERROR.0 != 0 {
            return Err(decoder_err("ReadSample (stream error)", HRESULT(-1)));
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 != 0 {
            self.refresh_output_type()?;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 != 0 {
            return Ok(ReadOutcome::EndOfStream);
        }
        let Some(sample) = sample else {
            return Ok(ReadOutcome::NoSample);
        };
        let pts = Duration::from_nanos(u64::try_from(timestamp).unwrap_or(0).saturating_mul(100));
        let (width, height) = self.out_size;
        let data = copy_sample(&sample, width, height, self.default_stride)?;
        Ok(ReadOutcome::Frame(RawFrame { width, height, data, pts }))
    }
}

/// Copy the sample's single buffer into a tightly packed BGRA Vec, top-down, alpha = 255.
fn copy_sample(
    sample: &IMFSample,
    width: u32,
    height: u32,
    default_stride: i32,
) -> Result<Vec<u8>, MediaError> {
    let row_bytes = width as usize * 4;
    let mut out = vec![0u8; row_bytes * height as usize];
    // SAFETY: the sample is live; ConvertToContiguousBuffer returns an owned buffer.
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }
        .map_err(|e| decoder_err("ConvertToContiguousBuffer", e.code()))?;

    if let Ok(buffer2d) = buffer.cast::<IMF2DBuffer>() {
        let mut scan0: *mut u8 = std::ptr::null_mut();
        let mut pitch: i32 = 0;
        // SAFETY: Lock2D gives a pointer to the top scanline and a signed pitch valid until
        // Unlock2D; we read exactly `height` rows of `row_bytes` (<= |pitch|) and unlock below.
        unsafe { buffer2d.Lock2D(&mut scan0, &mut pitch) }
            .map_err(|e| decoder_err("Lock2D", e.code()))?;
        let result = if scan0.is_null() || (pitch.unsigned_abs() as usize) < row_bytes {
            Err(decoder_err("Lock2D (bad pitch)", HRESULT(-1)))
        } else {
            // SAFETY: see Lock2D comment above; rows are within the locked surface.
            unsafe { copy_rows(scan0, pitch as isize, row_bytes, height as usize, &mut out) };
            Ok(())
        };
        // SAFETY: balances the successful Lock2D above.
        let _ = unsafe { buffer2d.Unlock2D() };
        result?;
    } else {
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: Lock gives a pointer to `len` valid bytes until Unlock.
        unsafe { buffer.Lock(&mut ptr, None, Some(&mut len)) }
            .map_err(|e| decoder_err("Lock", e.code()))?;
        let stride = if default_stride == 0 { row_bytes as i32 } else { default_stride };
        let needed = stride.unsigned_abs() as usize * height as usize;
        let result = if ptr.is_null()
            || (len as usize) < needed
            || (stride.unsigned_abs() as usize) < row_bytes
        {
            Err(decoder_err("Lock (short buffer)", HRESULT(-1)))
        } else {
            // A negative default stride means bottom-up: the top row is the last one in memory.
            let top = if stride < 0 {
                // SAFETY: offset stays inside the `len`-byte buffer checked above.
                unsafe { ptr.add(stride.unsigned_abs() as usize * (height as usize - 1)) }
            } else {
                ptr
            };
            // SAFETY: rows addressed from `top` by `stride` stay inside the checked buffer.
            unsafe { copy_rows(top, stride as isize, row_bytes, height as usize, &mut out) };
            Ok(())
        };
        // SAFETY: balances the successful Lock above.
        let _ = unsafe { buffer.Unlock() };
        result?;
    }
    force_opaque(&mut out);
    Ok(out)
}

/// Copy `rows` rows of `row_bytes` from `top` (advancing by `pitch` bytes) into `dst`.
///
/// # Safety
/// `top + i*pitch .. + row_bytes` must be readable for every `i < rows`, and `dst` must hold
/// `rows * row_bytes` bytes.
unsafe fn copy_rows(top: *const u8, pitch: isize, row_bytes: usize, rows: usize, dst: &mut [u8]) {
    for (i, dst_row) in dst.chunks_exact_mut(row_bytes).take(rows).enumerate() {
        // SAFETY: guaranteed by the caller contract above.
        let src = unsafe { std::slice::from_raw_parts(top.offset(i as isize * pitch), row_bytes) };
        dst_row.copy_from_slice(src);
    }
}

/// RGB32 leaves the 4th byte undefined (often 0); GPUI blends with it, so force it to 255.
pub(crate) fn force_opaque(bgra: &mut [u8]) {
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 0xFF;
    }
}

/// D3D11 device with video support, protected for multithreaded use, wrapped in a DXGI
/// device manager that the source reader uses for DXVA decode and GPU colour conversion/scaling.
fn create_video_device() -> Result<(ID3D11Device, IMFDXGIDeviceManager), MediaError> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: standard device creation with out-pointer to a local; feature level array lives
    // across the call.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }
    .map_err(|e| decoder_err("D3D11CreateDevice", e.code()))?;
    let device = device.ok_or_else(|| decoder_err("D3D11CreateDevice", HRESULT(-1)))?;

    // MF uses the device from its own worker threads.
    let mt: ID3D11Multithread =
        device.cast().map_err(|e| decoder_err("ID3D11Multithread", e.code()))?;
    // SAFETY: simple flag setter on a live device.
    unsafe {
        let _ = mt.SetMultithreadProtected(true);
    }

    let mut token = 0u32;
    let mut manager: Option<IMFDXGIDeviceManager> = None;
    // SAFETY: out-pointers to locals.
    unsafe { MFCreateDXGIDeviceManager(&mut token, &mut manager) }
        .map_err(|e| decoder_err("MFCreateDXGIDeviceManager", e.code()))?;
    let manager = manager.ok_or_else(|| decoder_err("MFCreateDXGIDeviceManager", HRESULT(-1)))?;
    // SAFETY: hands a live device to the manager with the token it just issued.
    unsafe { manager.ResetDevice(&device, token) }
        .map_err(|e| decoder_err("IMFDXGIDeviceManager::ResetDevice", e.code()))?;
    Ok((device, manager))
}

fn read_duration(reader: &IMFSourceReader) -> Option<Duration> {
    // SAFETY: returns an owned PROPVARIANT; we read the VT_UI8 member only when tagged so and
    // clear it afterwards (a no-op for integers, but correct for any other tag).
    unsafe {
        let mut var = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()?;
        let inner = &var.Anonymous.Anonymous;
        let hns = (inner.vt == VT_UI8).then(|| inner.Anonymous.uhVal);
        let _ = PropVariantClear(&mut var);
        hns.filter(|v| *v > 0).map(|v| Duration::from_nanos(v.saturating_mul(100)))
    }
}

fn pack_u32_pair(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

fn unpack_u32_pair(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

/// Media subtypes are FOURCC-based GUIDs; show the FOURCC ("H264", "HEVC"...).
fn fourcc_name(guid: &GUID) -> String {
    let bytes = guid.data1.to_le_bytes();
    if bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b' ') {
        String::from_utf8_lossy(&bytes).trim().to_string()
    } else {
        format!("{guid:?}")
    }
}

fn unsupported(path: &Path, detail: &str) -> MediaError {
    MediaError::Unsupported { path: path.to_path_buf(), detail: detail.to_string() }
}

pub(crate) fn decoder_err(context: &'static str, hr: HRESULT) -> MediaError {
    MediaError::Decoder { context, hresult: hr.0 as u32, message: hr.message().to_string() }
}

const HR_FILE_NOT_FOUND: HRESULT = HRESULT(0x8007_0002_u32 as i32);
const HR_PATH_NOT_FOUND: HRESULT = HRESULT(0x8007_0003_u32 as i32);

/// Map an HRESULT from opening/configuring a reader to a typed error.
pub(crate) fn map_open_error(path: &Path, context: &'static str, hr: HRESULT) -> MediaError {
    match hr {
        HR_FILE_NOT_FOUND | HR_PATH_NOT_FOUND => MediaError::NotFound(path.to_path_buf()),
        MF_E_UNSUPPORTED_BYTESTREAM_TYPE
        | MF_E_UNSUPPORTED_FORMAT
        | MF_E_INVALID_FORMAT
        | MF_E_INVALIDMEDIATYPE
        | MF_E_TOPO_CODEC_NOT_FOUND
        | MF_E_NO_MORE_TYPES
        | MF_E_INVALID_FILE_FORMAT
        | MF_E_UNSUPPORTED_SCHEME
        | MF_E_INVALIDSTREAMNUMBER
        // A garbage/truncated file: the MP4 parser runs out of data while probing.
        | MF_E_END_OF_STREAM => MediaError::Unsupported {
            path: path.to_path_buf(),
            detail: format!("{context}: {} (0x{:08X})", hr.message(), hr.0 as u32),
        },
        _ => decoder_err(context, hr),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_packing_roundtrips() {
        assert_eq!(pack_u32_pair(1920, 1080), (1920u64 << 32) | 1080);
        assert_eq!(unpack_u32_pair(pack_u32_pair(3840, 2160)), (3840, 2160));
    }

    #[test]
    fn fourcc_of_h264() {
        assert_eq!(fourcc_name(&MFVideoFormat_H264), "H264");
    }

    #[test]
    fn error_mapping() {
        let p = Path::new("a.mp4");
        assert!(matches!(map_open_error(p, "x", HR_FILE_NOT_FOUND), MediaError::NotFound(_)));
        assert!(matches!(
            map_open_error(p, "x", MF_E_UNSUPPORTED_BYTESTREAM_TYPE),
            MediaError::Unsupported { .. }
        ));
        assert!(matches!(
            map_open_error(p, "x", MF_E_TOPO_CODEC_NOT_FOUND),
            MediaError::Unsupported { .. }
        ));
        assert!(matches!(
            map_open_error(p, "x", MF_E_END_OF_STREAM),
            MediaError::Unsupported { .. }
        ));
        assert!(matches!(
            map_open_error(p, "x", HRESULT(0x8000_4005_u32 as i32)),
            MediaError::Decoder { hresult: 0x8000_4005, .. }
        ));
    }

    #[test]
    fn opaque_forcing() {
        let mut px = vec![1, 2, 3, 0, 4, 5, 6, 7];
        force_opaque(&mut px);
        assert_eq!(px, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn copy_rows_handles_bottom_up() {
        // Two rows of one pixel stored bottom-up: memory = [row1, row0].
        let mem = [9u8, 9, 9, 9, 1, 1, 1, 1];
        let mut out = [0u8; 8];
        // Top row is at offset 4, pitch -4.
        // SAFETY: both rows are inside `mem`.
        unsafe { copy_rows(mem.as_ptr().add(4), -4, 4, 2, &mut out) };
        assert_eq!(out, [1, 1, 1, 1, 9, 9, 9, 9]);
    }
}
