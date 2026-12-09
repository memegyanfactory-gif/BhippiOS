//! Generates the client for the Android emulator's control port from the
//! interface file the emulator ships (`proto/emulator_controller.proto`,
//! copied unchanged from Android Emulator 37.3.10; Apache-2.0).

fn main() {
    println!("cargo:rerun-if-changed=proto/emulator_controller.proto");
    let protoc = protoc_bin_vendored::protoc_bin_path().expect("a protobuf compiler for this OS");
    // SAFETY: a build script is single-threaded here.
    unsafe { std::env::set_var("PROTOC", protoc) };
    tonic_build::configure()
        .build_server(false)
        .compile_protos(&["proto/emulator_controller.proto"], &["proto"])
        .expect("emulator_controller.proto compiles");
}
