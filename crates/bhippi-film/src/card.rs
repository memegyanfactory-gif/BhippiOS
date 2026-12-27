//! The memory of the graphics card, and the way there and back. Its chips
//! pack and unpack films while the processor does something else, but only
//! from and to there.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{E_POINTER, HMODULE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_WAS_STILL_DRAWING, IDXGIAdapter, IDXGIFactory1,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{Interface, Result};

/// So many places for pictures on their way back are kept for the next ones.
const FREE: usize = 8;

pub struct Card {
    device: ID3D11Device,
    does: ID3D11DeviceContext,
    /// Whoever packs or unpacks reaches the card through this.
    pub manager: IMFDXGIDeviceManager,
    free: Mutex<Vec<ID3D11Texture2D>>,
}

/// The first card of this maker.
fn adapter(maker: u32) -> Result<IDXGIAdapter> {
    // SAFETY: plain calls on objects of our own.
    unsafe {
        let all: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut i = 0;
        loop {
            // After the last one this is an error.
            let one = all.EnumAdapters1(i)?;
            if one.GetDesc1()?.VendorId == maker {
                return one.cast();
            }
            i += 1;
        }
    }
}

impl Card {
    /// The first card of this maker, or else the first of all.
    pub fn new(maker: Option<u32>) -> Result<Self> {
        let adapter = maker.map(adapter).transpose()?;
        let kind =
            if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
        let (mut device, mut token, mut manager) = (None, 0, None);
        let how = D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        // SAFETY: the outputs live until the calls return.
        unsafe {
            D3D11CreateDevice(
                adapter.as_ref(),
                kind,
                HMODULE::default(),
                how,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device: ID3D11Device = device.ok_or(E_POINTER)?;
            // Windows' own threads use it at the same time.
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager: IMFDXGIDeviceManager = manager.ok_or(E_POINTER)?;
            manager.ResetDevice(&device, token)?;
            let does = device.GetImmediateContext()?;
            Ok(Self { device, does, manager, free: Mutex::default() })
        }
    }

    /// Brings a picture there: brightness first, `size` in rows without gaps,
    /// then the colours.
    pub fn bring(&self, size: [u32; 2], all: &[u8]) -> Result<IMFMediaBuffer> {
        let [w, h] = size;
        assert!(all.len() as u64 >= u64::from(w) * u64::from(h) * 3 / 2);
        let how = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_VIDEO_ENCODER.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        // The colours follow the brightness, with rows just as long.
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: all.as_ptr().cast(),
            SysMemPitch: w,
            SysMemSlicePitch: 0,
        };
        let mut there = None;
        // SAFETY: `data` is long enough for this format, as was made sure,
        // and is copied before the call returns.
        unsafe {
            self.device.CreateTexture2D(&how, Some(&data), Some(&mut there))?;
            let there: ID3D11Texture2D = there.ok_or(E_POINTER)?;
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &there, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            Ok(buffer)
        }
    }

    /// Begins to fetch a picture that a chip unpacked. The card does so by
    /// itself as soon as it is ready. An error: it does not lie there.
    pub fn fetch(self: &Arc<Self>, sample: &IMFSample) -> Result<Fetched> {
        let mut is = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: plain calls on objects that are there; the outputs live
        // until the calls return, and both pictures have one size and format.
        unsafe {
            let lies: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut from: *mut c_void = std::ptr::null_mut();
            lies.GetResource(&ID3D11Texture2D::IID, &mut from)?;
            if from.is_null() {
                return Err(E_POINTER.into());
            }
            let from = ID3D11Texture2D::from_raw(from);
            from.GetDesc(&mut is);
            let to = self.place(&is)?;
            let part = lies.GetSubresourceIndex()?;
            self.does.CopySubresourceRegion(&to, 0, 0, 0, 0, &from, part, None);
            self.does.Flush();
            Ok(Fetched { card: self.clone(), to: Mutex::new(Some(to)), rows: is.Height })
        }
    }

    /// Somewhere to put a picture like this one.
    fn place(&self, like: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
        let same = |t: &ID3D11Texture2D| {
            let mut is = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: the output lives until the call returns.
            unsafe { t.GetDesc(&mut is) };
            (is.Width, is.Height, is.Format) == (like.Width, like.Height, like.Format)
        };
        let mut free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = free.iter().position(same) {
            return Ok(free.swap_remove(i));
        }
        // Those of another size are not needed any more.
        free.clear();
        drop(free);
        let how = D3D11_TEXTURE2D_DESC {
            MipLevels: 1,
            ArraySize: 1,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..*like
        };
        let mut there = None;
        // SAFETY: the output lives until the call returns.
        unsafe { self.device.CreateTexture2D(&how, None, Some(&mut there))? };
        there.ok_or(E_POINTER.into())
    }
}

/// A picture on its way back from the card.
pub struct Fetched {
    card: Arc<Card>,
    /// Only one at a time may look at it.
    to: Mutex<Option<ID3D11Texture2D>>,
    /// With those that only fill the last blocks. The colours follow then.
    pub rows: u32,
}

// SAFETY: the card's objects may be used by any thread, one at a time; the
// card sees to that (`SetMultithreadProtected`).
unsafe impl Send for Fetched {}
unsafe impl Sync for Fetched {}
unsafe impl Send for Card {}
unsafe impl Sync for Card {}

impl Fetched {
    /// Waits until it is here, and lends all its bytes, and how many there
    /// are from one row to the next.
    pub fn show<T>(&self, look: impl FnOnce(&[u8], usize) -> T) -> Result<T> {
        let to = self.to.lock().map_err(|_| E_POINTER)?;
        let to = to.as_ref().ok_or(E_POINTER)?;
        let mut is = D3D11_MAPPED_SUBRESOURCE::default();
        // Whoever waits inside holds up everybody else who uses the card.
        let later = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
        // SAFETY: what is lent is as long as the card says, and is given back
        // before `Unmap`.
        unsafe {
            loop {
                match self.card.does.Map(to, 0, D3D11_MAP_READ, later, Some(&mut is)) {
                    Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                        std::thread::sleep(Duration::from_micros(200));
                    }
                    done => break done?,
                }
            }
            let pitch = is.RowPitch as usize;
            let all = pitch * self.rows as usize * 3 / 2;
            let seen = look(std::slice::from_raw_parts(is.pData.cast(), all), pitch);
            self.card.does.Unmap(to, 0);
            Ok(seen)
        }
    }
}

impl Drop for Fetched {
    fn drop(&mut self) {
        // Whoever fell over while it was lent did not give it back.
        let Ok(to) = self.to.get_mut() else { return };
        let mut free = self.card.free.lock().unwrap_or_else(PoisonError::into_inner);
        if free.len() < FREE {
            free.extend(to.take());
        }
    }
}
