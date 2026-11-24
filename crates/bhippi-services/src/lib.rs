//! Network and system services for the Bhippi OS desktop: weather, location, and
//! agent CLI update checks.
//!
//! All functions are blocking; call them from a background thread.

mod cli_updates;
mod error;
mod forecast;
mod geocode;
mod http;
mod location;
mod service;
mod wmo;

pub use cli_updates::{
    CLI_SOURCES, CliSource, UpdateStatus, check_update, cli_source, compare_versions,
    latest_npm_version, parse_version, update_with_npm,
};
pub use error::{LocationError, ServiceError};
pub use forecast::{NextChange, Weather, forecast};
pub use geocode::{Place, geocode};
pub use location::{Coordinates, current_location};
pub use service::{REFRESH_INTERVAL, ReportSource, WeatherConfig, WeatherReport, WeatherService};
pub use wmo::{IconKind, describe_code};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_labels() {
        assert_eq!(describe_code(0), ("Clear", IconKind::Clear));
        assert_eq!(describe_code(2), ("Partly cloudy", IconKind::PartlyCloudy));
        assert_eq!(describe_code(3), ("Cloudy", IconKind::Cloudy));
        assert_eq!(describe_code(45).1, IconKind::Fog);
        assert_eq!(describe_code(53).1, IconKind::Drizzle);
        assert_eq!(describe_code(61), ("Light rain", IconKind::Rain));
        assert_eq!(describe_code(73).1, IconKind::Snow);
        assert_eq!(describe_code(95).1, IconKind::Thunder);
        assert_eq!(describe_code(99).1, IconKind::Thunder);
        assert_eq!(describe_code(1234), ("Unknown", IconKind::Cloudy));
    }

    #[test]
    fn every_documented_code_is_known() {
        for c in [
            0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82,
            85, 86, 95, 96, 97, 99,
        ] {
            assert_ne!(describe_code(c).0, "Unknown", "code {c}");
        }
    }

    const DELHI: &str = include_str!("../tests/fixtures/geocode_delhi.json");

    #[test]
    fn geocode_city_country_prefers_india() {
        let p = geocode::parse_geocode(DELHI, "Delhi, India").unwrap();
        assert_eq!(p.name, "Delhi");
        assert_eq!(p.country, "India");
        assert_eq!(p.timezone, "Asia/Kolkata");
        assert!((p.latitude - 28.65).abs() < 0.1);
    }

    #[test]
    fn geocode_country_code_and_us_variant() {
        let p = geocode::parse_geocode(DELHI, "Delhi, IN").unwrap();
        assert_eq!(p.country, "India");
        let us = geocode::parse_geocode(DELHI, "delhi, usa").unwrap();
        assert_eq!(us.country, "United States");
    }

    #[test]
    fn geocode_unmatched_country_is_not_found() {
        assert!(matches!(
            geocode::parse_geocode(DELHI, "Delhi, Narnia"),
            Err(ServiceError::NotFound(_))
        ));
    }

    #[test]
    fn geocode_empty_results() {
        assert!(matches!(
            geocode::parse_geocode("{\"generationtime_ms\":0.1}", "Zzz"),
            Err(ServiceError::NotFound(_))
        ));
    }

    #[test]
    fn geocode_empty_input() {
        assert!(matches!(geocode(" , India"), Err(ServiceError::InvalidInput(_))));
    }

    #[test]
    fn service_starts_with_empty_cache() {
        let s = WeatherService::new(WeatherConfig::default());
        assert!(s.last_report().is_none());
        assert_eq!(s.config().city, "Delhi, India");
    }

    /// Hits the real Open-Meteo APIs.
    #[test]
    #[ignore]
    fn live_delhi() {
        let place = geocode("Delhi, India").unwrap();
        assert_eq!(place.country, "India");
        let w =
            forecast(Coordinates { latitude: place.latitude, longitude: place.longitude }).unwrap();
        println!("{place:?}\n{w:#?}");
        let svc = WeatherService::new(WeatherConfig::default());
        let r = svc.refresh().unwrap();
        assert_eq!(r.source, ReportSource::City);
        assert!(svc.last_report().is_some());
    }

    /// Asks Windows for the device location; result depends on machine settings.
    #[test]
    #[ignore]
    fn live_location() {
        println!("{:?}", current_location(std::time::Duration::from_secs(10)));
    }
}
