use serde::Deserialize;

use crate::error::ServiceError;
use crate::http::{get_text, parse_json};
use crate::location::Coordinates;
use crate::wmo::{IconKind, describe_code};

const ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";
/// Hours ahead scanned for the next notable change.
const LOOKAHEAD_HOURS: usize = 12;
/// Precipitation probability (%) at or above which an hour counts as wet.
const WET_PROBABILITY: f64 = 60.0;
/// Probability (%) below which a dry-code hour counts as clearing.
const DRY_PROBABILITY: f64 = 40.0;

/// A notable upcoming change in conditions.
#[derive(Debug, Clone, PartialEq)]
pub struct NextChange {
    /// Local time of the change, `YYYY-MM-DDTHH:MM` in the location's timezone.
    pub at: String,
    /// Human text such as "Rain at 6 PM" or "Clearing at 9 PM".
    pub text: String,
    /// Icon for the new condition (the precipitation kind, or `Clear` when clearing).
    pub icon: IconKind,
}

/// Current conditions and today's outlook. All times are local to the location.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub temperature_c: f64,
    pub apparent_c: f64,
    pub weather_code: u32,
    /// Short label such as "Light rain".
    pub condition: String,
    pub icon: IconKind,
    pub is_day: bool,
    pub high_c: f64,
    pub low_c: f64,
    pub next_change: Option<NextChange>,
    /// IANA timezone reported by Open-Meteo.
    pub timezone: String,
    /// Observation time, `YYYY-MM-DDTHH:MM` local.
    pub observed_at: String,
}

#[derive(Debug, Deserialize)]
struct ForecastResponse {
    #[serde(default)]
    timezone: String,
    current: Current,
    hourly: Hourly,
    daily: Daily,
}

#[derive(Debug, Deserialize)]
struct Current {
    time: String,
    temperature_2m: f64,
    apparent_temperature: f64,
    weather_code: u32,
    is_day: u8,
}

#[derive(Debug, Deserialize)]
struct Hourly {
    time: Vec<String>,
    #[serde(default)]
    precipitation_probability: Vec<Option<f64>>,
    #[serde(default)]
    weather_code: Vec<Option<u32>>,
}

#[derive(Debug, Deserialize)]
struct Daily {
    temperature_2m_max: Vec<Option<f64>>,
    temperature_2m_min: Vec<Option<f64>>,
}

/// Fetch current conditions and today's forecast for `coords` (Open-Meteo,
/// `timezone=auto`).
pub fn forecast(coords: Coordinates) -> Result<Weather, ServiceError> {
    let body = get_text(
        ENDPOINT,
        &[
            ("latitude", format!("{:.4}", coords.latitude)),
            ("longitude", format!("{:.4}", coords.longitude)),
            ("current", "temperature_2m,apparent_temperature,weather_code,is_day".into()),
            ("hourly", "precipitation_probability,weather_code".into()),
            ("daily", "temperature_2m_max,temperature_2m_min,weather_code".into()),
            ("timezone", "auto".into()),
            ("forecast_days", "2".into()),
        ],
    )?;
    parse_forecast(&body)
}

pub(crate) fn parse_forecast(body: &str) -> Result<Weather, ServiceError> {
    let r: ForecastResponse = parse_json(body)?;
    let high = r.daily.temperature_2m_max.first().copied().flatten();
    let low = r.daily.temperature_2m_min.first().copied().flatten();
    let (Some(high_c), Some(low_c)) = (high, low) else {
        return Err(ServiceError::Parse("missing daily high/low".into()));
    };
    let (condition, icon) = describe_code(r.current.weather_code);
    let next_change = next_change(&r.current.time, r.current.weather_code, &r.hourly);
    Ok(Weather {
        temperature_c: r.current.temperature_2m,
        apparent_c: r.current.apparent_temperature,
        weather_code: r.current.weather_code,
        condition: condition.to_string(),
        icon,
        is_day: r.current.is_day != 0,
        high_c,
        low_c,
        next_change,
        timezone: r.timezone,
        observed_at: r.current.time,
    })
}

/// Format `YYYY-MM-DDTHH:MM` as e.g. "6 PM".
pub(crate) fn format_hour(iso: &str) -> Option<String> {
    let hour: u32 = iso.get(11..13)?.parse().ok()?;
    if hour > 23 {
        return None;
    }
    let (h12, suffix) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    Some(format!("{h12} {suffix}"))
}

fn next_change(now: &str, current_code: u32, h: &Hourly) -> Option<NextChange> {
    // ISO timestamps in one timezone sort lexically. Find the hour containing "now".
    let idx = h.time.iter().rposition(|t| t.as_str() <= now)?;
    let currently_wet = describe_code(current_code).1.is_precipitation();
    let end = (idx + 1 + LOOKAHEAD_HOURS).min(h.time.len());
    for i in (idx + 1)..end {
        let code = h.weather_code.get(i).copied().flatten();
        let prob = h.precipitation_probability.get(i).copied().flatten();
        let kind = code.map(|c| describe_code(c).1);
        let wet_code = kind.is_some_and(IconKind::is_precipitation);
        let at = h.time[i].clone();
        let hour = format_hour(&at)?;
        if !currently_wet {
            if wet_code || prob.is_some_and(|p| p >= WET_PROBABILITY) {
                let (label, icon) = match code {
                    Some(c) if wet_code => {
                        let (l, k) = describe_code(c);
                        (l.to_string(), k)
                    }
                    _ => ("Rain likely".to_string(), IconKind::Rain),
                };
                return Some(NextChange { at, text: format!("{label} at {hour}"), icon });
            }
        } else if !wet_code && prob.is_none_or(|p| p < DRY_PROBABILITY) && code.is_some() {
            return Some(NextChange {
                at,
                text: format!("Clearing at {hour}"),
                icon: IconKind::Clear,
            });
        }
    }
    None
}

#[cfg(test)]
#[path = "forecast_tests.rs"]
mod tests;
