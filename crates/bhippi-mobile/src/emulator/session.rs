//! One run of an emulator, on its worker thread: start, wait for Android,
//! stream the screen, pass input on, and shut down.

use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedReceiver;
use tonic::metadata::{Ascii, MetadataValue};
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status};

use super::process::Emulator;
use super::sdk::Sdk;
use super::{Command, SharedRef, lock};
use crate::{Adb, DeviceSpec, DeviceState, Frame, Input, Key, Screenshot};

#[allow(clippy::all, clippy::pedantic, missing_docs)]
mod pb {
    tonic::include_proto!("android.emulation.control");
}

use pb::emulator_controller_client::EmulatorControllerClient;
use pb::image_format::ImgFormat;
use pb::keyboard_event::KeyEventType;
use pb::physical_model_value::{Interpolation, PhysicalType};
use pb::vm_run_state::RunState;
use pb::{
    ImageFormat, KeyboardEvent, ParameterValue, PhysicalModelValue, Touch, TouchEvent, VmRunState,
};

/// A first start makes the device's disk and boots cold: over a minute on
/// a fast PC. Past this it is not coming.
const BOOT_LIMIT: Duration = Duration::from_secs(300);
/// Saving the device's state on the way out took about 20 s when measured.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(45);
/// One frame at full size is about 10 MB.
const MAX_FRAME_BYTES: usize = 96 << 20;

/// Puts the run's token on every call.
#[derive(Clone)]
struct Auth(MetadataValue<Ascii>);

impl Interceptor for Auth {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        request.metadata_mut().insert("authorization", self.0.clone());
        Ok(request)
    }
}

type Client = EmulatorControllerClient<InterceptedService<Channel, Auth>>;

/// Runs the device until it is stopped or lost, and leaves the final state.
pub(crate) fn run(
    sdk: &Sdk,
    spec: &DeviceSpec,
    shared: &SharedRef,
    inbox: UnboundedReceiver<Command>,
) {
    let outcome = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Could not start: {e}"))
        .and_then(|runtime| runtime.block_on(session(sdk, spec, shared, inbox)));
    let mut shared = lock(shared);
    shared.frame = None;
    shared.serial = None;
    shared.state = match outcome {
        Ok(()) => DeviceState::Off,
        Err(why) => DeviceState::Lost(why),
    };
}

async fn session(
    sdk: &Sdk,
    spec: &DeviceSpec,
    shared: &SharedRef,
    mut inbox: UnboundedReceiver<Command>,
) -> Result<(), String> {
    let avd = sdk.ensure_avd(spec).map_err(|e| format!("Could not make the device: {e}"))?;
    let mut emulator =
        Emulator::launch(sdk, &avd).map_err(|e| format!("Could not start the emulator: {e}"))?;
    let log = emulator.log.display().to_string();
    let mut view = (0, 0);
    let mut visible = true;
    let mut turned = false;

    // Until Android is up: watch for the emulator dying and for Stop.
    let started = Instant::now();
    let mut client: Option<Client> = None;
    loop {
        tokio::select! {
            command = inbox.recv() => match command {
                Some(Command::ViewSize(w, h)) => view = (w, h),
                Some(Command::Visible(on)) => visible = on,
                Some(Command::Turn(on)) => turned = on,
                Some(Command::Screenshot(_, reply)) => {
                    let _ = reply.send(Err("The device is still starting.".into()));
                }
                Some(Command::Input(_)) => {}
                Some(Command::Stop) | None => {
                    shut_down(&mut emulator, client.as_mut()).await;
                    return Ok(());
                }
            },
            () = tokio::time::sleep(Duration::from_millis(400)) => {}
        }
        if emulator.has_exited() {
            return Err(format!("The emulator closed while starting. Its output is in {log}"));
        }
        if started.elapsed() > BOOT_LIMIT {
            emulator.kill();
            return Err(format!(
                "Android did not start in time. The emulator's output is in {log}"
            ));
        }
        if client.is_none() {
            client = match emulator.discover() {
                Some(found) => connect(emulator.grpc_port, &found.token).await,
                None => None,
            };
        }
        if let Some(client) = client.as_mut()
            && let Ok(status) = client.get_status(()).await
            && status.into_inner().booted
        {
            break;
        }
    }
    let Some(mut client) = client else { return Err("The emulator did not answer.".into()) };
    let mut input_client = client.clone();

    let adb = Adb { exe: sdk.adb_exe(), serial: format!("emulator-{}", emulator.console_port) };
    // The model's own screen shape (camera cut-out, corners, status bar),
    // switched on in the system before the phone is shown.
    let shape = {
        let (adb, spec) = (adb.clone(), spec.clone());
        tokio::task::spawn_blocking(move || crate::apply_shape(&adb, &spec)).await.ok().flatten()
    };
    {
        let mut shared = lock(shared);
        shared.serial = Some(adb.serial.clone());
        shared.shape = shape;
        shared.state = DeviceState::Running;
    }
    let mut size = (spec.width, spec.height);
    let mut auto_rotate = false;
    if turned {
        turn(&mut input_client, true).await;
        size = (spec.height, spec.width);
    }
    // The screen stream runs only while the pane is showing.
    let watch = |view| tokio::spawn(stream_frames(client.clone(), view, shared.clone()));
    let mut stream = visible.then(|| watch(view));
    let stopped = loop {
        tokio::select! {
            command = inbox.recv() => match command {
                // Text goes through Android's own typing command, in turn
                // with the other input so a following Enter comes after it.
                Some(Command::Input(Input::Text(text))) => {
                    let adb = adb.clone();
                    if crate::typeable(&text) {
                        let _ = tokio::task::spawn_blocking(move || adb.type_text(&text)).await;
                    } else {
                        // Other alphabets, accents and emoji cannot be typed
                        // key by key: they are pasted. (This replaces what
                        // was on the phone's clipboard.)
                        let clip = pb::ClipData { text };
                        if input_client.set_clipboard(clip).await.is_ok() {
                            let _ = tokio::task::spawn_blocking(move || adb.paste()).await;
                        }
                    }
                }
                Some(Command::Input(Input::Key(
                    key @ (Key::Notifications | Key::QuickSettings),
                ))) => {
                    let adb = adb.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        adb.open_panel(key == Key::Notifications)
                    })
                    .await;
                }
                Some(Command::Input(input)) => send_input(&mut input_client, input).await,
                Some(Command::ViewSize(w, h)) => {
                    if view != (w, h) {
                        view = (w, h);
                        if let Some(old) = stream.take() {
                            old.abort();
                            stream = Some(watch(view));
                        }
                    }
                }
                Some(Command::Visible(on)) => {
                    if on != stream.is_some() {
                        match stream.take() {
                            Some(old) => old.abort(),
                            None => stream = Some(watch(view)),
                        }
                    }
                }
                Some(Command::Screenshot(max_side, reply)) => {
                    let _ = reply.send(screenshot(&mut input_client, size, max_side).await);
                }
                Some(Command::Turn(on)) => {
                    // Android only follows the turn with auto-rotate on.
                    if !auto_rotate {
                        auto_rotate = true;
                        let adb = adb.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            adb.run(
                                &["shell", "settings put system accelerometer_rotation 1"],
                                Duration::from_secs(15),
                            )
                        })
                        .await;
                    }
                    turn(&mut input_client, on).await;
                    size = if on { (spec.height, spec.width) } else { (spec.width, spec.height) };
                }
                Some(Command::Stop) | None => break true,
            },
            () = tokio::time::sleep(Duration::from_secs(1)) => {
                if emulator.has_exited() {
                    break false;
                }
            }
        }
    };
    if let Some(stream) = stream.take() {
        stream.abort();
    }
    if !stopped {
        return Err(format!("Android stopped by itself. The emulator's output is in {log}"));
    }
    shut_down(&mut emulator, Some(&mut client)).await;
    Ok(())
}

async fn connect(port: u16, token: &str) -> Option<Client> {
    let auth = Auth(format!("Bearer {token}").parse().ok()?);
    let channel = Endpoint::from_shared(format!("http://127.0.0.1:{port}"))
        .ok()?
        .connect_timeout(Duration::from_secs(2))
        .connect()
        .await
        .ok()?;
    Some(
        EmulatorControllerClient::with_interceptor(channel, auth)
            .max_decoding_message_size(MAX_FRAME_BYTES),
    )
}

/// Asks Android to shut down (it saves its state for a quick next start)
/// and waits for the emulator to go; ends it if it will not.
async fn shut_down(emulator: &mut Emulator, client: Option<&mut Client>) {
    let asked = match client {
        Some(client) => {
            let state = VmRunState { state: RunState::Shutdown as i32 };
            client.set_vm_state(state).await.is_ok()
        }
        None => false,
    };
    if asked {
        let until = Instant::now() + SHUTDOWN_LIMIT;
        while !emulator.has_exited() && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    emulator.kill();
}

/// Keeps the newest frame in `shared`, asking again if the stream ends.
/// Frames only arrive when the screen changes, so a still screen costs
/// nothing.
async fn stream_frames(mut client: Client, view: (u32, u32), shared: SharedRef) {
    loop {
        let format = ImageFormat {
            format: ImgFormat::Rgba8888 as i32,
            width: view.0,
            height: view.1,
            ..Default::default()
        };
        if let Ok(response) = client.stream_screenshot(format).await {
            let mut images = response.into_inner();
            while let Ok(Some(image)) = images.message().await {
                let Some(format) = image.format else { continue };
                let mut pixels = image.image;
                if format.width == 0
                    || pixels.len() != format.width as usize * format.height as usize * 4
                {
                    continue;
                }
                rgba_to_bgra(&mut pixels);
                let mut shared = lock(&shared);
                shared.seq += 1;
                shared.frame = Some(Frame {
                    width: format.width,
                    height: format.height,
                    bgra: pixels,
                    seq: shared.seq,
                });
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Turns the virtual phone on its side (its top to the left) or upright,
/// as if it were turned in the hand.
async fn turn(client: &mut Client, landscape: bool) {
    let value = PhysicalModelValue {
        target: PhysicalType::Rotation as i32,
        value: Some(ParameterValue { data: vec![0., 0., if landscape { 90. } else { 0. }] }),
        interpolation: Interpolation::Step as i32,
        ..Default::default()
    };
    let _ = client.set_physical_model(value).await;
}

/// The whole screen as a PNG, scaled by the emulator so its long side is
/// at most `max_side`.
async fn screenshot(
    client: &mut Client,
    size: (u32, u32),
    max_side: u32,
) -> Result<Screenshot, String> {
    let scale = (max_side.max(1) as f32 / size.0.max(size.1) as f32).min(1.);
    let format = ImageFormat {
        format: ImgFormat::Png as i32,
        // Both are needed: a width alone is ignored.
        width: (size.0 as f32 * scale).round() as u32,
        height: (size.1 as f32 * scale).round() as u32,
        ..Default::default()
    };
    let image = client
        .get_screenshot(format)
        .await
        .map_err(|e| format!("The screen could not be read: {}", e.message()))?
        .into_inner();
    let format = image.format.unwrap_or_default();
    if image.image.is_empty() {
        return Err("The screen could not be read.".into());
    }
    Ok(Screenshot { width: format.width, height: format.height, png: image.image })
}

/// Swaps red and blue in place and makes every pixel opaque.
pub(super) fn rgba_to_bgra(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
}

async fn send_input(client: &mut Client, input: Input) {
    let touch = |x: i32, y: i32, pressure: i32| TouchEvent {
        touches: vec![Touch {
            x,
            y,
            identifier: 1,
            pressure,
            touch_major: 10,
            touch_minor: 10,
            ..Default::default()
        }],
        display: 0,
    };
    let press = |key: &str| KeyboardEvent {
        event_type: KeyEventType::Keypress as i32,
        key: key.to_string(),
        ..Default::default()
    };
    // A failed call means the emulator is going; the watch loop reports it.
    let _ = match input {
        Input::Down { x, y } | Input::Move { x, y } => client.send_touch(touch(x, y, 1)).await,
        Input::Up { x, y } => client.send_touch(touch(x, y, 0)).await,
        Input::Key(key) => client.send_key(press(key_name(key))).await,
        // Typed by the caller, through adb.
        Input::Text(_) => return,
    };
}

/// The emulator's names for the buttons around a screen.
pub(super) fn key_name(key: Key) -> &'static str {
    match key {
        Key::Back => "GoBack",
        Key::Home => "GoHome",
        Key::Recents => "AppSwitch",
        Key::Enter => "Enter",
        Key::VolumeUp => "AudioVolumeUp",
        Key::VolumeDown => "AudioVolumeDown",
        Key::Power => "Power",
        // Done through Android's own command, not as a key.
        Key::Notifications | Key::QuickSettings => "",
    }
}
