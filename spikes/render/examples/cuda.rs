//! RT0.3. Standalone driver smoke probe. Never used by CPU or automatic renders.
//! rustc --edition=2024 spikes/render/examples/cuda.rs -o target/cuda-check.exe
#[cfg(not(windows))]
fn main() {
    println!("Windows driver probe only");
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    use std::ffi::{c_char, c_void};
    use std::ptr::null_mut;
    type Ptr = *mut c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
        fn GetProcAddress(module: Ptr, name: *const c_char) -> Ptr;
    }
    // No driver import library. Restrict the DLL search to System32.
    let name: Vec<u16> = "nvcuda.dll\0".encode_utf16().collect();
    let dll = unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), 0x800) };
    if dll.is_null() {
        return Err("No CUDA driver".into());
    }
    macro_rules! load {
        ($symbol:literal,$ty:ty) => {{
            let p = unsafe { GetProcAddress(dll, concat!($symbol, "\0").as_ptr().cast()) };
            if p.is_null() {
                return Err(format!("Missing {}", $symbol));
            }
            // The signatures here follow the versioned CUDA driver entry points.
            unsafe { std::mem::transmute::<Ptr, $ty>(p) }
        }};
    }
    let init = load!("cuInit", extern "system" fn(u32) -> i32);
    let count = load!("cuDeviceGetCount", extern "system" fn(*mut i32) -> i32);
    let device = load!("cuDeviceGet", extern "system" fn(*mut i32, i32) -> i32);
    let label = load!("cuDeviceGetName", extern "system" fn(*mut c_char, i32, i32) -> i32);
    let context = load!("cuCtxCreate_v2", extern "system" fn(*mut Ptr, u32, i32) -> i32);
    let release = load!("cuCtxDestroy_v2", extern "system" fn(Ptr) -> i32);
    let module = load!("cuModuleLoadData", extern "system" fn(*mut Ptr, *const c_char) -> i32);
    let kernel =
        load!("cuModuleGetFunction", extern "system" fn(*mut Ptr, Ptr, *const c_char) -> i32);
    let alloc = load!("cuMemAlloc_v2", extern "system" fn(*mut u64, usize) -> i32);
    let download = load!("cuMemcpyDtoH_v2", extern "system" fn(*mut f32, u64, usize) -> i32);
    let launch = load!(
        "cuLaunchKernel",
        extern "system" fn(Ptr, u32, u32, u32, u32, u32, u32, u32, Ptr, *mut Ptr, *mut Ptr) -> i32
    );
    macro_rules! check {
        ($f:expr) => {{
            let code = $f;
            if code != 0 {
                return Err(format!("{} failed with CUDA status {}", stringify!($f), code));
            }
        }};
    }
    check!(init(0));
    let mut n = 0;
    check!(count(&mut n));
    if n == 0 {
        return Err("No CUDA devices".into());
    }
    let mut dev = 0;
    check!(device(&mut dev, 0));
    let mut buf = [0i8; 256];
    check!(label(buf.as_mut_ptr(), 256, dev));
    println!(
        "{} device(s): {}",
        n,
        unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy()
    );
    if !std::env::args().any(|a| a == "--tiny") {
        return Ok(());
    }
    let mut ctx = null_mut();
    check!(context(&mut ctx, 0, dev));
    // One orthographic sphere, 256 x 256 rays. Output is the cosine with
    // a head-on light, zero for misses. No third-party device code.
    let result = (|| -> Result<(), String> {
        let src = std::ffi::CString::new(
            r#"
.version 6.4
.target sm_52
.address_size 64
.visible .entry ball(.param .u64 output) {
.reg .u32 x,y,i;
.reg .u64 addr,base;
.reg .f32 a,b,z;
mov.u32 x,%tid.x;
mov.u32 y,%ctaid.x;
mad.lo.u32 i,y,256,x;
cvt.rn.f32.u32 a,x;
cvt.rn.f32.u32 b,y;
sub.f32 a,a,0f43000000;
sub.f32 b,b,0f43000000;
mul.f32 a,a,a;
fma.rn.f32 a,b,b,a;
sub.f32 z,0f46100000,a;
max.f32 z,z,0f00000000;
sqrt.rn.f32 z,z;
div.rn.f32 z,z,0f42C00000;
ld.param.u64 base,[output];
mul.wide.u32 addr,i,4;
add.u64 addr,base,addr;
st.global.f32 [addr],z;
ret;
}"#,
        )
        .unwrap();
        let (mut m, mut k) = (null_mut(), null_mut());
        check!(module(&mut m, src.as_ptr()));
        check!(kernel(&mut k, m, c"ball".as_ptr()));
        let mut pixels = vec![f32::NAN; 65536];
        let mut mem = 0;
        check!(alloc(&mut mem, 65536 * 4));
        let mut args = [std::ptr::addr_of_mut!(mem).cast()];
        check!(launch(k, 256, 1, 1, 256, 1, 1, 0, null_mut(), args.as_mut_ptr(), null_mut()));
        check!(download(pixels.as_mut_ptr(), mem, 65536 * 4));
        for (i, z) in pixels.iter().enumerate() {
            let x = (i % 256) as f32 - 128.;
            let y = (i / 256) as f32 - 128.;
            let expected = (9216. - x * x - y * y).max(0.).sqrt() / 96.;
            if !z.is_finite() || (expected - z).abs() > 1e-6 {
                return Err(format!("mismatch at pixel {i}"));
            }
        }
        let mut image = b"P5\n256 256\n255\n".to_vec();
        image.extend(pixels.iter().map(|v| (255. * v) as u8));
        std::fs::write("target/cuda-check.pgm", image).map_err(|e| e.to_string())?;
        println!("65536/65536 CUDA sphere pixels agree with CPU within 1e-6");
        Ok(())
    })();
    // Context teardown also frees the allocation and unloads the module.
    check!(release(ctx));
    result
}
