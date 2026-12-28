//! The memory of the graphics card, and the way there and back. Its chips
//! pack and unpack films while the processor does something else, but only
//! from and to there.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, HMODULE};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{Interface, Result};

use crate::picture::Colours;

/// So many places for pictures on their way back are kept for the next ones.
const FREE: usize = 8;
/// And so many for those that stay there.
const LYING: usize = 12;

pub struct Card {
    device: ID3D11Device,
    does: ID3D11DeviceContext,
    /// Whoever packs or unpacks reaches the card through this.
    pub manager: IMFDXGIDeviceManager,
    free: Mutex<Vec<ID3D11Texture2D>>,
    lying: Mutex<Vec<Lying>>,
}

/// The strongest card there is, or the strongest of this maker: a laptop may
/// have a small one beside it.
fn adapter(maker: Option<u32>) -> Result<IDXGIAdapter> {
    let mut found: Option<(usize, IDXGIAdapter1)> = None;
    // SAFETY: plain calls on objects of our own.
    unsafe {
        let all: IDXGIFactory1 = CreateDXGIFactory1()?;
        // After the last one this is an error.
        for one in (0..).map_while(|i| all.EnumAdapters1(i).ok()) {
            let is = one.GetDesc1()?;
            let real = is.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0;
            let better = found.as_ref().is_none_or(|f| f.0 < is.DedicatedVideoMemory);
            if real && better && maker.is_none_or(|m| m == is.VendorId) {
                found = Some((is.DedicatedVideoMemory, one));
            }
        }
    }
    found.ok_or(E_POINTER)?.1.cast()
}

impl Card {
    /// The strongest one of this maker, or else of all.
    pub fn new(maker: Option<u32>) -> Result<Self> {
        let one = adapter(maker)?;
        Self::open(Some(&one), D3D_DRIVER_TYPE_UNKNOWN, D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
    }

    /// The one that reads films, draws and packs, as long as the program
    /// runs: what one of these made need not leave the card for the next.
    pub fn shared() -> Option<Arc<Self>> {
        static ONE: OnceLock<Option<Arc<Card>>> = OnceLock::new();
        ONE.get_or_init(|| Self::new(None).ok().map(Arc::new)).clone()
    }

    /// One of this maker: the shared one, if it is.
    pub fn of(maker: u32) -> Option<Arc<Self>> {
        let one = Self::shared().filter(|c| c.maker() == Some(maker));
        one.or_else(|| Self::new(Some(maker)).ok().map(Arc::new))
    }

    fn adapter(&self) -> Result<IDXGIAdapter> {
        // SAFETY: a plain question to an object that is there.
        unsafe { self.device.cast::<IDXGIDevice>()?.GetAdapter() }
    }

    fn maker(&self) -> Option<u32> {
        // SAFETY: as above.
        Some(unsafe { self.adapter().ok()?.GetDesc() }.ok()?.VendorId)
    }

    /// So many bytes of its memory are left for us. Others may need them too.
    pub fn room(&self) -> Option<u64> {
        let one: IDXGIAdapter3 = self.adapter().ok()?.cast().ok()?;
        let mut is = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        // SAFETY: the output lives until the call returns.
        unsafe { one.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut is) }.ok()?;
        Some(is.Budget.saturating_sub(is.CurrentUsage))
    }

    /// None at all: Windows does with the processor what a card would. Slow,
    /// but there on every PC, for tests.
    #[cfg(test)]
    pub fn none() -> Result<Self> {
        let kind = windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
        Self::open(None, kind, D3D11_CREATE_DEVICE_FLAG::default())
    }

    fn open(
        adapter: Option<&IDXGIAdapter>,
        kind: D3D_DRIVER_TYPE,
        how: D3D11_CREATE_DEVICE_FLAG,
    ) -> Result<Self> {
        let (mut device, mut token, mut manager) = (None, 0, None);
        // SAFETY: the outputs live until the calls return.
        unsafe {
            D3D11CreateDevice(
                adapter,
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
            let (free, lying) = (Mutex::default(), Mutex::default());
            Ok(Self { device, does, manager, free, lying })
        }
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// For whoever tells it what to do, one at a time.
    pub fn does(&self) -> &ID3D11DeviceContext {
        &self.does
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
            surface(&there.ok_or(E_POINTER)?)
        }
    }

    /// Begins to fetch a picture that a chip unpacked. The card does so by
    /// itself as soon as it is ready. An error: it does not lie there.
    pub fn fetch(self: &Arc<Self>, sample: &IMFSample) -> Result<Fetched> {
        let (from, part) = unpacked(sample)?;
        self.fetch_part(&from, part)
    }

    /// Begins to fetch a picture, or one of several that lie in one.
    pub fn fetch_part(self: &Arc<Self>, from: &ID3D11Texture2D, part: u32) -> Result<Fetched> {
        let mut is = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: plain calls on objects that are there; the output lives
        // until the call returns, and both pictures have one size and format.
        unsafe {
            from.GetDesc(&mut is);
            let to = self.place([is.Width, is.Height], is.Format)?;
            self.does.CopySubresourceRegion(&to, 0, 0, 0, 0, from, part, None);
            self.does.Flush();
            Ok(Fetched { card: self.clone(), to: Mutex::new(Some(to)), rows: is.Height })
        }
    }

    /// Keeps a picture that a chip unpacked in the card's memory, and of it
    /// what is seen: left, top, width, height. The chip needs its own place
    /// for the next ones.
    pub fn keep(
        self: &Arc<Self>,
        sample: &IMFSample,
        seen: [u32; 4],
        looks: (Colours, u8, bool),
    ) -> Result<Stays> {
        let (from, part) = unpacked(sample)?;
        let mut is = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the output lives until the call returns.
        unsafe { from.GetDesc(&mut is) };
        let ten = is.Format == DXGI_FORMAT_P010;
        if !ten && is.Format != DXGI_FORMAT_NV12 {
            return Err(E_NOTIMPL.into());
        }
        let [left, top, w, h] = seen;
        // Two rows and two columns share their colours.
        let size = [w, h].map(|n| n.next_multiple_of(2));
        let inside = left + size[0] <= is.Width && top + size[1] <= is.Height;
        if !inside || left % 2 + top % 2 > 0 {
            return Err(E_NOTIMPL.into());
        }
        let is = self.lie(size, ten)?;
        let some = D3D11_BOX {
            left,
            top,
            front: 0,
            right: left + size[0],
            bottom: top + size[1],
            back: 1,
        };
        // SAFETY: both have one format, and the box lies inside of both.
        unsafe {
            self.does.CopySubresourceRegion(&is.whole, 0, 0, 0, 0, &from, part, Some(&some));
        }
        let (colours, turn, flip) = looks;
        Ok(Stays { card: self.clone(), is: Some(is), size: [w, h], colours, turn, flip })
    }

    fn lie(&self, size: [u32; 2], ten: bool) -> Result<Lying> {
        let mut lying = self.lying.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = lying.iter().position(|l| l.size == size && l.ten == ten) {
            return Ok(lying.swap_remove(i));
        }
        drop(lying);
        let how = D3D11_TEXTURE2D_DESC {
            Width: size[0],
            Height: size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: if ten { DXGI_FORMAT_P010 } else { DXGI_FORMAT_NV12 },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut whole = None;
        // SAFETY: the outputs live until the calls return.
        unsafe {
            self.device.CreateTexture2D(&how, None, Some(&mut whole))?;
            let whole: ID3D11Texture2D = whole.ok_or(E_POINTER)?;
            // Brightness and colours, each seen as a picture of its own.
            let formats = if ten {
                [DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM]
            } else {
                [DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM]
            };
            let view = |format| -> Result<ID3D11ShaderResourceView> {
                let how = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 },
                    },
                };
                let mut out = None;
                self.device.CreateShaderResourceView(&whole, Some(&how), Some(&mut out))?;
                out.ok_or(E_POINTER.into())
            };
            let [light, tints] = [view(formats[0])?, view(formats[1])?];
            Ok(Lying { whole, light, tints, size, ten })
        }
    }

    /// Somewhere to put a picture of this size, where the processor can read
    /// it.
    pub fn place(&self, size: [u32; 2], format: DXGI_FORMAT) -> Result<ID3D11Texture2D> {
        let same = |t: &ID3D11Texture2D| {
            let mut is = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: the output lives until the call returns.
            unsafe { t.GetDesc(&mut is) };
            ([is.Width, is.Height], is.Format) == (size, format)
        };
        let mut free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = free.iter().position(same) {
            return Ok(free.swap_remove(i));
        }
        // Those of another size are not needed any more. They go after the
        // lock: for that the card has to be free, and whoever has it may want
        // a place.
        let old = std::mem::take(&mut *free);
        drop(free);
        drop(old);
        let how = D3D11_TEXTURE2D_DESC {
            Width: size[0],
            Height: size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut there = None;
        // SAFETY: the output lives until the call returns.
        unsafe { self.device.CreateTexture2D(&how, None, Some(&mut there))? };
        there.ok_or(E_POINTER.into())
    }

    /// It is not needed any more.
    pub fn put_back(&self, place: ID3D11Texture2D) {
        let mut free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        if free.len() < FREE {
            free.push(place);
        }
    }
}

/// A picture as Windows' film parts hand it on.
pub fn surface(picture: &ID3D11Texture2D) -> Result<IMFMediaBuffer> {
    // SAFETY: plain calls on objects that are there.
    unsafe {
        let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, picture, 0, false)?;
        buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
        Ok(buffer)
    }
}

/// Where a chip put a picture: one of several that lie in one.
fn unpacked(sample: &IMFSample) -> Result<(ID3D11Texture2D, u32)> {
    // SAFETY: plain calls on objects that are there; the output lives until
    // the call returns, and what it gives belongs to whoever asked.
    unsafe {
        let lies: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
        let mut from: *mut c_void = std::ptr::null_mut();
        lies.GetResource(&ID3D11Texture2D::IID, &mut from)?;
        if from.is_null() {
            return Err(E_POINTER.into());
        }
        Ok((ID3D11Texture2D::from_raw(from), lies.GetSubresourceIndex()?))
    }
}

/// A picture that a chip unpacked, where programs can look at it.
struct Lying {
    whole: ID3D11Texture2D,
    light: ID3D11ShaderResourceView,
    tints: ID3D11ShaderResourceView,
    size: [u32; 2],
    ten: bool,
}

/// One that stays there for as long as somebody needs it.
pub struct Stays {
    card: Arc<Card>,
    is: Option<Lying>,
    /// What is seen of it. Its place may be a little larger.
    pub size: [u32; 2],
    pub colours: Colours,
    /// How it is held upright: as in a [`Picture`](crate::picture::Picture).
    pub turn: u8,
    pub flip: bool,
}

// SAFETY: the card's objects may be used by any thread, one at a time; the
// card sees to that (`SetMultithreadProtected`).
unsafe impl Send for Stays {}
unsafe impl Sync for Stays {}

impl Stays {
    /// Its brightness and its colours, the size of its place, and whether its
    /// numbers have ten bits.
    pub fn views(&self) -> Result<([&ID3D11ShaderResourceView; 2], [u32; 2], bool)> {
        let is = self.is.as_ref().ok_or(E_POINTER)?;
        Ok(([&is.light, &is.tints], is.size, is.ten))
    }

    pub fn is_on(&self, card: &Arc<Card>) -> bool {
        Arc::ptr_eq(&self.card, card)
    }

    /// Begins to fetch it. Also says whether it has ten bits.
    pub fn fetch(&self) -> Result<(Fetched, [u32; 2], bool)> {
        let is = self.is.as_ref().ok_or(E_POINTER)?;
        Ok((self.card.fetch_part(&is.whole, 0)?, is.size, is.ten))
    }
}

impl Drop for Stays {
    fn drop(&mut self) {
        let Some(is) = self.is.take() else { return };
        let mut lying = self.card.lying.lock().unwrap_or_else(PoisonError::into_inner);
        lying.push(is);
        let old = (lying.len() > LYING).then(|| lying.remove(0));
        // First the lock, as in `place`.
        drop(lying);
        drop(old);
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
        to.take().into_iter().for_each(|to| self.card.put_back(to));
    }
}
