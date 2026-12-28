//! The graphics card as something to draw with: pictures in its memory, the
//! small programs that fill them (`shade.hlsl`), and how both come together.
//!
//! One picture at a time is drawn by it. Whoever draws holds the [`Gear`] for
//! as long as it takes to tell the card everything, which is far shorter than
//! the card needs to do it.

use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Foundation::{CloseHandle, E_FAIL, E_POINTER, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, IDXGIDevice2};
use windows::Win32::Media::MediaFoundation::IMFMediaBuffer;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Error, Interface, Result};

use super::shades::{Shade, Shades};
use crate::card::{Card, surface};
use crate::draw::Sheet;
use crate::draw::effects::{NOISE, noise};
use crate::pool;

/// So many numbers a program gets, four by four; and before them the box and
/// the size.
pub const NUMBERS: usize = 30;
pub type Numbers = [[f32; 4]; NUMBERS];

#[repr(C)]
struct All {
    at: [f32; 4],
    to: [f32; 4],
    n: Numbers,
}

/// What the pixels of a picture are made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Blue, green, red, and how much is there: a byte each.
    Bgra,
    /// The same, finer: for what is made of many parts.
    Fine,
    /// One byte.
    One,
    /// Two of them.
    Two,
    /// One number.
    Number,
}

impl Kind {
    fn format(self) -> DXGI_FORMAT {
        match self {
            Kind::Bgra => DXGI_FORMAT_B8G8R8A8_UNORM,
            Kind::Fine => DXGI_FORMAT_R16G16B16A16_FLOAT,
            Kind::One => DXGI_FORMAT_R8_UNORM,
            Kind::Two => DXGI_FORMAT_R8G8_UNORM,
            Kind::Number => DXGI_FORMAT_R32_FLOAT,
        }
    }

    fn bytes(self) -> usize {
        match self {
            Kind::One => 1,
            Kind::Two => 2,
            Kind::Bgra | Kind::Number => 4,
            Kind::Fine => 8,
        }
    }
}

/// How what is drawn comes together with what is there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mix {
    /// Instead of it.
    Instead,
    /// On top of it.
    Over,
    Add,
    Screen,
    /// Only on a picture nothing shines through.
    Multiply,
    /// So much of the way toward the new one; `false`: how much is there
    /// stays as it is.
    Toward(f32, bool),
}

/// Memory of the card for one picture.
struct Room {
    whole: ID3D11Texture2D,
    reads: ID3D11ShaderResourceView,
    writes: ID3D11RenderTargetView,
    size: [u32; 2],
    kind: Kind,
}

impl Room {
    fn bytes(&self) -> usize {
        self.size[0] as usize * self.size[1] as usize * self.kind.bytes()
    }
}

/// Rooms nobody needs right now, the oldest first.
#[derive(Default)]
struct Rooms(Mutex<Vec<Room>>);

/// Kept at most: so many bytes, or so many of the largest one.
const MOST: (usize, usize) = (if cfg!(test) { 8 } else { 192 } << 20, 10);

// SAFETY: the card's objects may be used by any thread, one at a time; the
// card sees to that (`SetMultithreadProtected`), and a room has one owner.
unsafe impl Send for Room {}
unsafe impl Sync for Room {}
unsafe impl Send for Gear {}
unsafe impl Send for Back {}
unsafe impl Send for View {}
unsafe impl Sync for View {}
unsafe impl Send for Flat {}
unsafe impl Sync for Flat {}

/// A picture in the card's memory. Its room goes to the next one when nobody
/// needs it any more.
pub struct Pane {
    room: Option<Room>,
    home: Arc<Rooms>,
    pub size: [u32; 2],
    /// Something can be seen through it.
    pub clear: bool,
}

impl Drop for Pane {
    fn drop(&mut self) {
        let Some(room) = self.room.take() else { return };
        let mut free = self.home.0.lock().unwrap_or_else(PoisonError::into_inner);
        free.push(room);
        let most = MOST.0.max(free.iter().map(Room::bytes).max().unwrap_or(0) * MOST.1);
        let mut all = free.iter().map(Room::bytes).sum::<usize>();
        let mut old = Vec::new();
        while all > most && !free.is_empty() {
            let one = free.remove(0);
            all -= one.bytes();
            old.push(one);
        }
        // They go after the lock: for that the card has to be free, and
        // whoever has it may want a room.
        drop(free);
        drop(old);
    }
}

impl Pane {
    pub fn view(&self) -> Result<View> {
        let room = self.room()?;
        Ok(View { reads: room.reads.clone(), seen: self.size.map(f64::from), room: room.size })
    }

    fn room(&self) -> Result<&Room> {
        self.room.as_ref().ok_or(E_POINTER.into())
    }
}

/// Something a program looks at.
#[derive(Clone)]
pub struct View {
    pub reads: ID3D11ShaderResourceView,
    /// How many of its pixels are the picture, from its corner on. The last
    /// one may count only in part.
    pub seen: [f64; 2],
    pub room: [u32; 2],
}

impl View {
    /// How large it is, and one by what it lies in: as the programs want it.
    pub fn size(&self) -> [f32; 4] {
        let [w, h] = self.seen.map(|n| n as f32);
        [w, h, 1.0 / self.room[0] as f32, 1.0 / self.room[1] as f32]
    }
}

pub struct Gear {
    pub card: Arc<Card>,
    corner: ID3D11VertexShader,
    shades: Vec<ID3D11PixelShader>,
    soft: ID3D11SamplerState,
    instead: ID3D11BlendState,
    over: ID3D11BlendState,
    add: ID3D11BlendState,
    screen: ID3D11BlendState,
    multiply: ID3D11BlendState,
    toward: ID3D11BlendState,
    toward_colours: ID3D11BlendState,
    numbers: ID3D11Buffer,
    /// What film grain is made of.
    pub noise: View,
    rooms: Arc<Rooms>,
}

/// How two pictures are mixed: for the colours, and for how much is there.
type Parts = ([D3D11_BLEND; 2], [D3D11_BLEND; 2]);

fn mixes(device: &ID3D11Device, parts: Option<Parts>, all: bool) -> Result<ID3D11BlendState> {
    let ((from, to), on) = match parts {
        Some(p) => (p, true),
        None => (([D3D11_BLEND_ONE, D3D11_BLEND_ZERO], [D3D11_BLEND_ONE, D3D11_BLEND_ZERO]), false),
    };
    let mask = if all { D3D11_COLOR_WRITE_ENABLE_ALL.0 } else { 0b0111 };
    let mut how = D3D11_BLEND_DESC::default();
    how.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: on.into(),
        SrcBlend: from[0],
        DestBlend: from[1],
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: to[0],
        DestBlendAlpha: to[1],
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: mask as u8,
    };
    made(|out| unsafe { device.CreateBlendState(&how, Some(out)) })
}

fn texture(size: [u32; 2], kind: Kind, bind: i32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size[0],
        Height: size[1],
        MipLevels: 1,
        ArraySize: 1,
        Format: kind.format(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    }
}

/// A picture that comes from the PC's memory; `pitch` bytes from one row to
/// the next. Any thread may do that at any time.
pub fn bring(card: &Card, size: [u32; 2], kind: Kind, all: &[u8], pitch: usize) -> Result<View> {
    let [w, h] = size.map(|n| n as usize);
    assert!(w > 0 && h > 0 && all.len() >= pitch * (h - 1) + w * kind.bytes());
    let how = texture(size, kind, D3D11_BIND_SHADER_RESOURCE.0);
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: all.as_ptr().cast(),
        SysMemPitch: pitch as u32,
        SysMemSlicePitch: 0,
    };
    let device = card.device();
    // SAFETY: `data` is long enough, as was made sure, and is copied before
    // the call returns.
    unsafe {
        let is: ID3D11Texture2D = made(|out| device.CreateTexture2D(&how, Some(&data), Some(out)))?;
        let reads = made(|out| device.CreateShaderResourceView(&is, None, Some(out)))?;
        Ok(View { reads, seen: size.map(f64::from), room: size })
    }
}

/// What a call puts into its last place.
fn made<T>(call: impl FnOnce(&mut Option<T>) -> Result<()>) -> Result<T> {
    let mut out = None;
    call(&mut out)?;
    out.ok_or(E_POINTER.into())
}

impl Gear {
    pub fn new(card: Arc<Card>) -> Result<Self> {
        let device = card.device();
        // SAFETY: plain calls on objects of our own; everything that is
        // pointed to lives until the calls return.
        unsafe {
            if device.GetFeatureLevel().0 < D3D_FEATURE_LEVEL_11_0.0 {
                return Err(Error::new(E_FAIL, "This graphics card is too old"));
            }
            let all = Shades::get().map_err(|why| Error::new(E_FAIL, why))?;
            let corner = made(|out| device.CreateVertexShader(all.corner(), None, Some(out)))?;
            let shade =
                |s: &Shade| made(|out| device.CreatePixelShader(all.of(*s), None, Some(out)));
            let shades = Shade::ALL.iter().map(shade).collect::<Result<Vec<_>>>()?;
            let how = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let soft = made(|out| device.CreateSamplerState(&how, Some(out)))?;
            let how = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<All>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let numbers = made(|out| device.CreateBuffer(&how, None, Some(out)))?;
            use {
                D3D11_BLEND_BLEND_FACTOR as MUCH, D3D11_BLEND_DEST_COLOR as THERE,
                D3D11_BLEND_INV_BLEND_FACTOR as REST, D3D11_BLEND_INV_SRC_ALPHA as UNDER,
                D3D11_BLEND_INV_SRC_COLOR as LESS, D3D11_BLEND_ONE as ONE,
                D3D11_BLEND_ZERO as ZERO,
            };
            // Light covers nothing: how much is there stays as it is.
            let stays = [ZERO, ONE];
            let mixes = |parts, all| mixes(device, parts, all);
            let specks: Vec<u8> = noise().iter().flat_map(|n| n.to_ne_bytes()).collect();
            let side = NOISE as u32;
            Ok(Self {
                noise: bring(&card, [side; 2], Kind::Number, &specks, NOISE * 4)?,
                corner,
                shades,
                soft,
                instead: mixes(None, true)?,
                over: mixes(Some(([ONE, UNDER], [ONE, UNDER])), true)?,
                add: mixes(Some(([ONE, ONE], stays)), true)?,
                screen: mixes(Some(([ONE, LESS], stays)), true)?,
                multiply: mixes(Some(([THERE, UNDER], stays)), true)?,
                toward: mixes(Some(([MUCH, REST], [MUCH, REST])), true)?,
                toward_colours: mixes(Some(([MUCH, REST], stays)), false)?,
                numbers,
                rooms: Arc::default(),
                card,
            })
        }
    }

    /// Everything that is the same for all passes: others may have used the
    /// card since. Nobody else does until what this gives is gone.
    pub fn begin(&self) -> Result<Turn<'_>> {
        let does = self.card.does();
        let alone: ID3D11Multithread = self.card.device().cast()?;
        // SAFETY: plain calls with objects that are there. `Turn` leaves
        // again.
        unsafe {
            alone.Enter();
            does.IASetInputLayout(None);
            does.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            does.VSSetShader(&self.corner, None);
            does.VSSetConstantBuffers(0, Some(&[Some(self.numbers.clone())]));
            does.PSSetConstantBuffers(0, Some(&[Some(self.numbers.clone())]));
            does.PSSetSamplers(0, Some(&[Some(self.soft.clone())]));
            does.RSSetState(None);
            does.OMSetDepthStencilState(None, 0);
        }
        Ok(Turn { gear: self, alone })
    }

    /// Room for a picture, with anything in it.
    pub fn pane(&self, size: [u32; 2], kind: Kind, clear: bool) -> Result<Pane> {
        let size = size.map(|n| n.max(1));
        let mut free = self.rooms.0.lock().unwrap_or_else(PoisonError::into_inner);
        let found = free.iter().rposition(|r| r.size == size && r.kind == kind);
        let room = found.map(|i| free.remove(i));
        drop(free);
        let room = match room {
            Some(room) => room,
            None => self.room(size, kind)?,
        };
        Ok(Pane { room: Some(room), home: self.rooms.clone(), size, clear })
    }

    fn room(&self, size: [u32; 2], kind: Kind) -> Result<Room> {
        let how = texture(size, kind, D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0);
        let device = self.card.device();
        // SAFETY: the outputs live until the calls return.
        unsafe {
            let whole: ID3D11Texture2D = made(|out| device.CreateTexture2D(&how, None, Some(out)))?;
            let reads = made(|out| device.CreateShaderResourceView(&whole, None, Some(out)))?;
            let writes = made(|out| device.CreateRenderTargetView(&whole, None, Some(out)))?;
            Ok(Room { whole, reads, writes, size, kind })
        }
    }

    /// All of one colour: red, green, blue, how much is there.
    pub fn fill(&self, to: &Pane, colour: [f32; 4]) {
        let Some(room) = &to.room else { return };
        // SAFETY: a plain call.
        unsafe { self.card.does().ClearRenderTargetView(&room.writes, &colour) };
    }

    /// A box of one picture, to the same place of another one that is as
    /// large.
    pub fn copy(&self, to: &Pane, from: &Pane, at: [u32; 4]) -> Result<()> {
        let [left, top, right, bottom] = at;
        if right <= left || bottom <= top {
            return Ok(());
        }
        let some = D3D11_BOX { left, top, front: 0, right, bottom, back: 1 };
        let (to, from) = (&to.room()?.whole, &from.room()?.whole);
        // SAFETY: both have one size and one kind, and the box lies inside.
        let does = self.card.does();
        unsafe { does.CopySubresourceRegion(to, 0, left, top, 0, from, 0, Some(&some)) };
        Ok(())
    }

    /// Fills a box of a picture: left, top, right, bottom.
    pub fn draw(
        &self,
        shade: Shade,
        to: &Pane,
        at: [u32; 4],
        from: &[&View],
        n: &Numbers,
        mix: Mix,
    ) -> Result<()> {
        if at[2] <= at[0] || at[3] <= at[1] {
            return Ok(());
        }
        self.draw_on(shade, &to.room()?.writes, to.size, at, from, n, mix)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_on(
        &self,
        shade: Shade,
        to: &ID3D11RenderTargetView,
        size: [u32; 2],
        at: [u32; 4],
        from: &[&View],
        n: &Numbers,
        mix: Mix,
    ) -> Result<()> {
        let does = self.card.does();
        let [w, h] = size.map(|n| n as f32);
        let all = All { at: at.map(|v| v as f32), to: [w, h, 1.0 / w, 1.0 / h], n: *n };
        let (state, much) = match mix {
            Mix::Instead => (&self.instead, 0.0),
            Mix::Over => (&self.over, 0.0),
            Mix::Add => (&self.add, 0.0),
            Mix::Screen => (&self.screen, 0.0),
            Mix::Multiply => (&self.multiply, 0.0),
            Mix::Toward(much, true) => (&self.toward, much),
            Mix::Toward(much, false) => (&self.toward_colours, much),
        };
        let screen = D3D11_VIEWPORT { Width: w, Height: h, MaxDepth: 1.0, ..Default::default() };
        let mut reads: [Option<ID3D11ShaderResourceView>; 5] = Default::default();
        reads.iter_mut().zip(from).for_each(|(to, v)| *to = Some(v.reads.clone()));
        // SAFETY: what is mapped is as large as it was made, and written
        // before `Unmap`; everything else are plain calls with objects that
        // are there.
        unsafe {
            let mut is = D3D11_MAPPED_SUBRESOURCE::default();
            does.Map(&self.numbers, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut is))?;
            is.pData.cast::<All>().write(all);
            does.Unmap(&self.numbers, 0);
            // What is drawn on now may have been looked at before.
            does.PSSetShaderResources(0, Some(&[const { None }; 5]));
            does.OMSetRenderTargets(Some(&[Some(to.clone())]), None);
            does.OMSetBlendState(state, Some(&[much; 4]), u32::MAX);
            does.RSSetViewports(Some(&[screen]));
            does.PSSetShader(&self.shades[shade as usize], None);
            does.PSSetShaderResources(0, Some(&reads));
            does.Draw(4, 0);
        }
        Ok(())
    }

    /// Begins to fetch a picture. The card does so when it has drawn it.
    pub fn fetch(&self, from: &Pane) -> Result<Back> {
        let room = from.room()?;
        fetch(&self.card, &room.whole, room.kind.format(), (from.size, from.clear))
    }

    /// The same picture as encoders take it, still in the card's memory:
    /// brightness and colours apart, in the range of BT.709 that every player
    /// expects. `whole` is the size it gets at least: beyond its edge the last
    /// pixels go on.
    pub fn flat(&self, from: &Pane, whole: [u32; 2]) -> Result<Flat> {
        let size = [0, 1].map(|i| whole[i].max(from.size[i]).next_multiple_of(2));
        let mut how = texture(size, Kind::One, 0);
        how.Format = DXGI_FORMAT_NV12;
        how.BindFlags = (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32;
        let device = self.card.device();
        // SAFETY: the outputs live until the calls return.
        let whole: ID3D11Texture2D =
            unsafe { made(|out| device.CreateTexture2D(&how, None, Some(out)))? };
        let writes = |kind: Kind| -> Result<ID3D11RenderTargetView> {
            let how = D3D11_RENDER_TARGET_VIEW_DESC {
                Format: kind.format(),
                ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            // SAFETY: as above.
            unsafe { made(|out| device.CreateRenderTargetView(&whole, Some(&how), Some(out))) }
        };
        let (light, tints) = (writes(Kind::One)?, writes(Kind::Two)?);
        let view = from.view()?;
        let mut n = [[0.0; 4]; NUMBERS];
        n[0] = view.size();
        n[1] = LIGHT;
        let draw = |shade, to, size: [u32; 2], n: &Numbers| {
            self.draw_on(shade, to, size, [0, 0, size[0], size[1]], &[&view], n, Mix::Instead)
        };
        draw(Shade::Light, &light, size, &n)?;
        (n[1], n[2]) = (TINTS[0], TINTS[1]);
        draw(Shade::Colour, &tints, size.map(|n| n / 2), &n)?;
        // It has to be done before somebody else looks at it.
        // SAFETY: a plain call.
        unsafe { self.card.does().Flush() };
        Ok(Flat { card: self.card.clone(), whole, size })
    }
}

/// How much of red, green and blue is in the brightness, and what is added.
const LIGHT: [f32; 4] = from_colours([0.2126, 0.7152, 0.0722], 219.0, 16.0);
/// The same for the blue and for the red difference.
const TINTS: [[f32; 4]; 2] = [
    from_colours([-0.2126 / 1.8556, -0.7152 / 1.8556, 0.5], 224.0, 128.0),
    from_colours([0.5, -0.7152 / 1.5748, -0.0722 / 1.5748], 224.0, 128.0),
];

const fn from_colours(of: [f64; 3], range: f64, zero: f64) -> [f32; 4] {
    let k = range / 255.0;
    [(of[0] * k) as f32, (of[1] * k) as f32, (of[2] * k) as f32, (zero / 255.0) as f32]
}

/// Whoever holds this has the card to itself.
pub struct Turn<'a> {
    gear: &'a Gear,
    alone: ID3D11Multithread,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let does = self.gear.card.does();
        // SAFETY: plain calls; `begin` entered. Nothing is held on to any
        // longer.
        unsafe {
            does.PSSetShaderResources(0, Some(&[const { None }; 5]));
            does.OMSetRenderTargets(None, None);
            self.alone.Leave();
        }
    }
}

/// A picture in the card's memory as encoders take it.
pub struct Flat {
    card: Arc<Card>,
    whole: ID3D11Texture2D,
    size: [u32; 2],
}

impl Flat {
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub(crate) fn is_on(&self, card: &Arc<Card>) -> bool {
        Arc::ptr_eq(card, &self.card)
    }

    /// For an encoder on this card.
    pub(crate) fn surface(&self) -> Result<IMFMediaBuffer> {
        surface(&self.whole)
    }

    /// Fetches it: the brightness, then the colours, in rows without gaps.
    pub fn fetch(&self) -> Result<Vec<u8>> {
        let alone = Alone::new(&self.card)?;
        let back = fetch(&self.card, &self.whole, DXGI_FORMAT_NV12, (self.size, false))?;
        drop(alone);
        let long = self.size[0] as usize;
        let mut all = pool::take(long * self.size[1] as usize * 3 / 2);
        back.rows(|y, row| all[y * long..][..long].copy_from_slice(&row[..long]))?;
        Ok(all)
    }
}

/// Nobody else tells the card anything for as long as this is there.
struct Alone(ID3D11Multithread);

impl Alone {
    fn new(card: &Card) -> Result<Self> {
        let all: ID3D11Multithread = card.device().cast()?;
        // SAFETY: a plain call; it is left again when this goes.
        unsafe { all.Enter() };
        Ok(Self(all))
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        // SAFETY: `new` entered.
        unsafe { self.0.Leave() };
    }
}

fn fetch(
    card: &Arc<Card>,
    from: &ID3D11Texture2D,
    format: DXGI_FORMAT,
    (size, clear): ([u32; 2], bool),
) -> Result<Back> {
    let to = card.place(size, format)?;
    // SAFETY: both have one size and one format; the event is there until
    // `Back` is gone.
    unsafe {
        card.does().CopyResource(&to, from);
        let done = Event(CreateEventW(None, true, false, None)?);
        let device: IDXGIDevice2 = card.device().cast()?;
        device.EnqueueSetEvent(done.0)?;
        card.does().Flush();
        let both = format == DXGI_FORMAT_NV12;
        Ok(Back { card: card.clone(), to: Some(to), done, size, clear, both })
    }
}

/// Rings once.
struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: nobody else closes it.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A picture on its way back.
pub struct Back {
    card: Arc<Card>,
    to: Option<ID3D11Texture2D>,
    done: Event,
    size: [u32; 2],
    clear: bool,
    /// It is one for encoders: the colours follow the brightness.
    both: bool,
}

/// Seconds. Whoever takes longer than this for a picture does not work any
/// more. While others use it, a second or two can pass.
const LONG: u32 = 20;

impl Back {
    /// Whether it is here after so many thousandths of a second.
    fn wait(&self, long: u32) -> bool {
        // SAFETY: the event is there for as long as this is.
        unsafe { WaitForSingleObject(self.done.0, long) == WAIT_OBJECT_0 }
    }

    /// Waits until it is here, but no longer than so many seconds.
    pub fn soon(self, long: f64) -> Result<Option<Sheet>> {
        if self.wait((long * 1000.0) as u32) { self.sheet().map(Some) } else { Ok(None) }
    }

    /// Waits until it is here.
    pub fn sheet(self) -> Result<Sheet> {
        let mut to = Sheet::raw(self.size, self.clear);
        let long = self.size[0] as usize * 4;
        self.rows(|y, row| to.bgra[y * long..][..long].copy_from_slice(&row[..long]))?;
        Ok(to)
    }

    /// Calls with every row when it is here.
    pub fn rows(self, mut each: impl FnMut(usize, &[u8])) -> Result<()> {
        let to = self.to.as_ref().ok_or(E_POINTER)?;
        let mut waited = 0;
        while !self.wait(1000) {
            waited += 1;
            // SAFETY: a plain question.
            unsafe { self.card.device().GetDeviceRemovedReason()? };
            if waited == LONG {
                return Err(Error::new(DXGI_ERROR_DEVICE_REMOVED, "The card does not answer"));
            }
        }
        // SAFETY: what is lent is as long as the card says, and is given back
        // before `Unmap`.
        unsafe {
            self.card.device().GetDeviceRemovedReason()?;
            let mut is = D3D11_MAPPED_SUBRESOURCE::default();
            self.card.does().Map(to, 0, D3D11_MAP_READ, 0, Some(&mut is))?;
            let pitch = is.RowPitch as usize;
            let rows = self.size[1] as usize;
            let rows = if self.both { rows + rows / 2 } else { rows };
            let all = std::slice::from_raw_parts(is.pData.cast::<u8>(), pitch * rows);
            all.chunks_exact(pitch).enumerate().for_each(|(y, row)| each(y, row));
            self.card.does().Unmap(to, 0);
        }
        Ok(())
    }
}

impl Drop for Back {
    fn drop(&mut self) {
        if let Some(to) = self.to.take() {
            self.card.put_back(to);
        }
    }
}
