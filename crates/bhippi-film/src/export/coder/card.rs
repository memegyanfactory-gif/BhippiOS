//! Pictures in the memory of the graphics card.
//!
//! A chip takes one picture at a time: it fetches it, packs it, and only then
//! wants the next one. Fetching takes long while others use the memory of the
//! PC as well, and an export does so all the time. What lies on the card
//! already was fetched while the chip packed the one before.

use windows::Win32::Foundation::{E_POINTER, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{Interface, Result};

use super::super::nv12::Nv12;

pub struct Card {
    device: ID3D11Device,
    /// Whoever packs reaches the card through this.
    pub manager: IMFDXGIDeviceManager,
}

/// The first card of this maker.
fn adapter(maker: u32) -> Result<IDXGIAdapter1> {
    // SAFETY: plain calls on objects of our own.
    unsafe {
        let all: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut i = 0;
        loop {
            // After the last one this is an error.
            let one = all.EnumAdapters1(i)?;
            if one.GetDesc1()?.VendorId == maker {
                return Ok(one);
            }
            i += 1;
        }
    }
}

impl Card {
    pub fn new(maker: u32) -> Result<Self> {
        let adapter = adapter(maker)?;
        let (mut device, mut token, mut manager) = (None, 0, None);
        let how = D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        // SAFETY: the outputs live until the calls return.
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                how,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device: ID3D11Device = device.ok_or(E_POINTER)?;
            // The chip's own threads use it at the same time.
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager: IMFDXGIDeviceManager = manager.ok_or(E_POINTER)?;
            manager.ResetDevice(&device, token)?;
            Ok(Self { device, manager })
        }
    }

    /// Brings a picture there.
    pub fn buffer(&self, p: &Nv12) -> Result<IMFMediaBuffer> {
        let [w, h] = p.size;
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
            pSysMem: p.all.as_ptr().cast(),
            SysMemPitch: w,
            SysMemSlicePitch: 0,
        };
        let mut there = None;
        // SAFETY: `data` is one and a half times `w` × `h` bytes long, as this
        // format wants it, and is copied before the call returns.
        unsafe {
            self.device.CreateTexture2D(&how, Some(&data), Some(&mut there))?;
            let there: ID3D11Texture2D = there.ok_or(E_POINTER)?;
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &there, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            Ok(buffer)
        }
    }
}
