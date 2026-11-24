use std::time::Duration;

use crate::error::LocationError;

/// WGS84 coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

/// Ask Windows Location Services for the device position.
///
/// The first time an unpackaged app asks, Windows shows its own permission
/// prompt (or silently denies it, depending on privacy settings); this
/// function triggers no UI of its own. The work runs on a helper thread and
/// the call never blocks longer than `timeout`.
///
/// Errors: [`LocationError::PermissionDenied`] (access denied or Location
/// Services off), [`LocationError::TimedOut`], [`LocationError::Unavailable`].
pub fn current_location(timeout: Duration) -> Result<Coordinates, LocationError> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("bhippi-geolocator".into()).spawn(move || {
        // Receiver may be gone after a timeout; that is fine.
        let _ = tx.send(platform::locate(timeout));
    });
    if let Err(e) = spawned {
        return Err(LocationError::Unavailable(e.to_string()));
    }
    // Small grace period so the worker's own timeout reports first.
    match rx.recv_timeout(timeout + Duration::from_secs(1)) {
        Ok(r) => r,
        Err(_) => Err(LocationError::TimedOut),
    }
}

#[cfg(windows)]
mod platform {
    use std::time::{Duration, Instant};

    use windows::Devices::Geolocation::{
        GeolocationAccessStatus, Geolocator, PositionAccuracy, PositionStatus,
    };
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HRESULT;
    use windows_future::{AsyncStatus, IAsyncOperation};

    use super::Coordinates;
    use crate::error::LocationError;

    // E_ACCESSDENIED
    const E_ACCESSDENIED: HRESULT = HRESULT(0x8007_0005_u32 as i32);

    fn unavailable(e: windows::core::Error) -> LocationError {
        if e.code() == E_ACCESSDENIED {
            LocationError::PermissionDenied
        } else {
            LocationError::Unavailable(e.to_string())
        }
    }

    /// Poll an async operation until it finishes or the deadline passes.
    fn wait<T: windows::core::RuntimeType + 'static>(
        op: &IAsyncOperation<T>,
        deadline: Instant,
    ) -> Result<T, LocationError> {
        loop {
            match op.Status().map_err(unavailable)? {
                AsyncStatus::Completed => return op.GetResults().map_err(unavailable),
                AsyncStatus::Started => {}
                _ => {
                    // Error or Canceled: GetResults surfaces the HRESULT.
                    return match op.GetResults() {
                        Ok(v) => Ok(v),
                        Err(e) => Err(unavailable(e)),
                    };
                }
            }
            if Instant::now() >= deadline {
                let _ = op.Cancel();
                return Err(LocationError::TimedOut);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn locate(timeout: Duration) -> Result<Coordinates, LocationError> {
        let deadline = Instant::now() + timeout;
        // S_FALSE / RPC_E_CHANGED_MODE just mean COM is already initialised.
        // SAFETY: plain FFI call with a valid enum value.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };

        let access = wait(&Geolocator::RequestAccessAsync().map_err(unavailable)?, deadline)?;
        if access == GeolocationAccessStatus::Denied {
            return Err(LocationError::PermissionDenied);
        }

        let locator = Geolocator::new().map_err(unavailable)?;
        locator.SetDesiredAccuracy(PositionAccuracy::Default).map_err(unavailable)?;
        let status = locator.LocationStatus().map_err(unavailable)?;
        if status == PositionStatus::Disabled {
            return Err(LocationError::PermissionDenied);
        }
        if status == PositionStatus::NotAvailable {
            return Err(LocationError::Unavailable("no location provider".into()));
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        // TimeSpan is in 100 ns ticks.
        let ticks = |d: Duration| (d.as_nanos() / 100).min(i64::MAX as u128) as i64;
        let max_age = windows::Foundation::TimeSpan { Duration: ticks(Duration::from_secs(600)) };
        let to = windows::Foundation::TimeSpan { Duration: ticks(remaining) };
        let op = locator.GetGeopositionAsyncWithAgeAndTimeout(max_age, to).map_err(unavailable)?;
        let pos = wait(&op, deadline)?;
        let p = pos
            .Coordinate()
            .and_then(|c| c.Point())
            .and_then(|p| p.Position())
            .map_err(unavailable)?;
        Ok(Coordinates { latitude: p.Latitude, longitude: p.Longitude })
    }
}

#[cfg(not(windows))]
mod platform {
    use std::time::Duration;

    use super::Coordinates;
    use crate::error::LocationError;

    pub fn locate(_timeout: Duration) -> Result<Coordinates, LocationError> {
        Err(LocationError::Unavailable("only supported on Windows".into()))
    }
}
