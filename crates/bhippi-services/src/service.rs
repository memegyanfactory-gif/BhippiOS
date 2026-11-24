use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use crate::error::{LocationError, ServiceError};
use crate::forecast::{Weather, forecast};
use crate::geocode::{Place, geocode};
use crate::location::{Coordinates, current_location};

/// Recommended interval between `refresh()` calls.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// How long to wait for the device location before falling back to the city.
const LOCATION_TIMEOUT: Duration = Duration::from_secs(10);

/// User settings for the weather widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherConfig {
    /// Fallback / default city, e.g. "Delhi, India".
    pub city: String,
    /// Try Windows Location Services first.
    pub use_device_location: bool,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self { city: "Delhi, India".into(), use_device_location: false }
    }
}

/// Where the coordinates in a report came from.
#[derive(Debug, Clone, PartialEq)]
pub enum ReportSource {
    /// Device location succeeded.
    Device,
    /// Device location was not requested; the configured city was used.
    City,
    /// Device location was requested but failed; the configured city was used.
    CityFallback(LocationError),
}

/// A weather result together with its provenance.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherReport {
    /// City name, or "Current location" for device coordinates.
    pub place_name: String,
    pub country: Option<String>,
    pub source: ReportSource,
    pub weather: Weather,
    pub fetched_at: SystemTime,
}

#[derive(Default)]
struct State {
    config: WeatherConfig,
    place: Option<(String, Place)>,
    last: Option<WeatherReport>,
}

/// Ties geocoding, device location and forecast together, with a cache.
/// Thread-safe; share it in an `Arc` and call `refresh` on a background thread.
pub struct WeatherService {
    state: Mutex<State>,
}

impl WeatherService {
    pub fn new(config: WeatherConfig) -> Self {
        Self { state: Mutex::new(State { config, ..State::default() }) }
    }

    pub fn config(&self) -> WeatherConfig {
        self.lock().config.clone()
    }

    /// Replace the configuration. The cached report is kept until the next
    /// successful refresh.
    pub fn set_config(&self, config: WeatherConfig) {
        self.lock().config = config;
    }

    /// The last successful report, if any.
    pub fn last_report(&self) -> Option<WeatherReport> {
        self.lock().last.clone()
    }

    /// Fetch fresh weather. On failure the previous cached report is untouched.
    pub fn refresh(&self) -> Result<WeatherReport, ServiceError> {
        let config = self.config();
        let report = if config.use_device_location {
            match current_location(LOCATION_TIMEOUT) {
                Ok(coords) => WeatherReport {
                    place_name: "Current location".into(),
                    country: None,
                    source: ReportSource::Device,
                    weather: forecast(coords)?,
                    fetched_at: SystemTime::now(),
                },
                Err(why) => self.city_report(&config.city, ReportSource::CityFallback(why))?,
            }
        } else {
            self.city_report(&config.city, ReportSource::City)?
        };
        self.lock().last = Some(report.clone());
        Ok(report)
    }

    fn city_report(&self, city: &str, source: ReportSource) -> Result<WeatherReport, ServiceError> {
        let cached = self.lock().place.as_ref().filter(|(c, _)| c == city).map(|(_, p)| p.clone());
        let place = match cached {
            Some(p) => p,
            None => {
                let p = geocode(city)?;
                self.lock().place = Some((city.to_string(), p.clone()));
                p
            }
        };
        let weather =
            forecast(Coordinates { latitude: place.latitude, longitude: place.longitude })?;
        Ok(WeatherReport {
            place_name: place.name,
            country: Some(place.country).filter(|c| !c.is_empty()),
            source,
            weather,
            fetched_at: SystemTime::now(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}
