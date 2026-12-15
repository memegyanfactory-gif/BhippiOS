//! Bluetooth headset microphones that are asleep. A headset often connects
//! for music only: Windows then keeps its microphone endpoint but marks it
//! unplugged, and no app (nor `cpal`) lists it. [`wake`] asks the Bluetooth
//! audio driver to connect the hands-free link, what Windows' own "Connect"
//! button does, after which the microphone is there. Nothing is recorded.
//! It can interrupt the headset's music, so it is done once, and only when
//! the user starts talking.

use std::time::Duration;

/// How long a headset gets to connect its microphone.
pub const WAKE_WAIT: Duration = Duration::from_secs(4);

/// Which of the sleeping microphones to wake, best first: the one the user
/// chose, or all of them when nothing was chosen. A chosen device that is
/// not among them wakes any headset (better than no microphone at all) only
/// when `none_active`.
pub fn to_wake(asleep: &[String], chosen: Option<&str>, none_active: bool) -> Vec<usize> {
    if let Some(ix) = crate::capture::pick_device(asleep, chosen) {
        return vec![ix];
    }
    if none_active { (0..asleep.len()).collect() } else { Vec::new() }
}

/// The names of Bluetooth microphones that exist but are not connected.
pub fn asleep() -> Vec<String> {
    imp::asleep()
}

/// Connects a sleeping headset's microphone (see [`to_wake`]) and waits for
/// it, up to [`WAKE_WAIT`]. True when one is ready. Blocks: not for the UI.
pub fn wake(chosen: Option<&str>, none_active: bool) -> bool {
    imp::wake(chosen, none_active)
}

#[cfg(windows)]
mod imp {
    use std::time::Instant;

    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED, IDeviceTopology, IMMDevice,
        IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
    };
    use windows::Win32::Media::KernelStreaming::{
        IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_RECONNECT,
        KSPROPERTY_TYPE_GET, KSPROPSETID_BtAudio,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ,
    };
    use windows::core::{PWSTR, Result};

    use super::{Duration, WAKE_WAIT, to_wake};

    /// COM on this thread while it lives (a thread already set up another
    /// way is used as it is).
    struct Com(bool);

    impl Com {
        fn new() -> Self {
            // SAFETY: balanced by `drop` when it succeeded.
            Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: balances the successful call in `new`.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// A string COM allocated, copied and freed.
    fn take(text: PWSTR) -> String {
        // SAFETY: `text` is a valid string from COM that this now owns.
        unsafe {
            let copy = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0.cast_const().cast()));
            copy
        }
    }

    struct Sleeping {
        name: String,
        device: IMMDevice,
        /// The Bluetooth driver's side of it, which takes the request.
        driver: String,
    }

    /// The driver behind an endpoint, when it is a Bluetooth one.
    fn bluetooth_driver(device: &IMMDevice) -> Option<String> {
        // SAFETY: plain COM calls on live interfaces.
        let id = unsafe {
            let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None).ok()?;
            take(topology.GetConnector(0).ok()?.GetDeviceIdConnectedTo().ok()?)
        };
        id.to_ascii_lowercase().contains("bthhfenum").then_some(id)
    }

    fn name_of(device: &IMMDevice) -> Option<String> {
        // SAFETY: plain COM calls on live interfaces.
        unsafe {
            let store = device.OpenPropertyStore(STGM_READ).ok()?;
            let name = store.GetValue(&PKEY_Device_FriendlyName).ok()?.to_string();
            (!name.is_empty()).then_some(name)
        }
    }

    fn sleeping(all: &IMMDeviceEnumerator) -> Result<Vec<Sleeping>> {
        let mut found = Vec::new();
        // SAFETY: plain COM calls on live interfaces.
        unsafe {
            let list = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_UNPLUGGED)?;
            for ix in 0..list.GetCount()? {
                let device = list.Item(ix)?;
                let Some(driver) = bluetooth_driver(&device) else { continue };
                let Some(name) = name_of(&device) else { continue };
                found.push(Sleeping { name, device, driver });
            }
        }
        Ok(found)
    }

    fn enumerator() -> Result<IMMDeviceEnumerator> {
        // SAFETY: COM is set up by the callers.
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
    }

    pub fn asleep() -> Vec<String> {
        let _com = Com::new();
        let list = enumerator().and_then(|all| sleeping(&all)).unwrap_or_default();
        list.into_iter().map(|s| s.name).collect()
    }

    /// Asks the driver to connect; it answers at once and connects after.
    fn connect(all: &IMMDeviceEnumerator, driver: &str) -> Result<()> {
        let request = KSIDENTIFIER {
            Anonymous: KSIDENTIFIER_0 {
                Anonymous: KSIDENTIFIER_0_0 {
                    Set: KSPROPSETID_BtAudio,
                    Id: KSPROPERTY_ONESHOT_RECONNECT.0 as u32,
                    Flags: KSPROPERTY_TYPE_GET,
                },
            },
        };
        let mut returned = 0;
        // SAFETY: `request` outlives the call and no data buffer is passed.
        unsafe {
            let filter = all.GetDevice(&windows::core::HSTRING::from(driver))?;
            let control: IKsControl = filter.Activate(CLSCTX_ALL, None)?;
            control.KsProperty(
                &request,
                size_of::<KSIDENTIFIER>() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
            )
        }
    }

    pub fn wake(chosen: Option<&str>, none_active: bool) -> bool {
        let _com = Com::new();
        let Ok(all) = enumerator() else { return false };
        let mut list = sleeping(&all).unwrap_or_default();
        let names: Vec<String> = list.iter().map(|s| s.name.clone()).collect();
        let wanted = to_wake(&names, chosen, none_active);
        let mut ix = 0;
        list.retain(|s| {
            let keep = wanted.contains(&ix) && connect(&all, &s.driver).is_ok();
            ix += 1;
            keep
        });
        let until = Instant::now() + WAKE_WAIT;
        while !list.is_empty() && Instant::now() < until {
            // SAFETY: plain COM calls on live interfaces.
            if list.iter().any(|s| unsafe { s.device.GetState() } == Ok(DEVICE_STATE_ACTIVE)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn asleep() -> Vec<String> {
        Vec::new()
    }

    pub fn wake(_: Option<&str>, _: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_headset_is_woken_else_any_when_there_is_no_mic() {
        let asleep = ["Headset (Rockerz)", "Headset (Other)"].map(String::from).to_vec();
        assert_eq!(to_wake(&asleep, Some("headset (other)"), false), [1]);
        assert_eq!(to_wake(&asleep, None, true), [0, 1]);
        assert_eq!(to_wake(&asleep, Some("USB mic"), true), [0, 1]);
        // Another microphone works: headsets are left alone.
        assert!(to_wake(&asleep, None, false).is_empty());
        assert!(to_wake(&asleep, Some("USB mic"), false).is_empty());
        assert!(to_wake(&[], None, true).is_empty());
    }
}
