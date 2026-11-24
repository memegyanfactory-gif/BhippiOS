use serde::Deserialize;

use crate::error::ServiceError;
use crate::http::{get_text, parse_json};

const ENDPOINT: &str = "https://geocoding-api.open-meteo.com/v1/search";

/// A named place with coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
    /// IANA timezone name, e.g. `Asia/Kolkata`.
    pub timezone: String,
}

#[derive(Debug, Deserialize)]
struct GeoResponse {
    #[serde(default)]
    results: Vec<GeoResult>,
}

#[derive(Debug, Deserialize)]
struct GeoResult {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    country: String,
    #[serde(default)]
    country_code: String,
    #[serde(default)]
    admin1: String,
    #[serde(default)]
    timezone: String,
}

/// Resolve a city name via Open-Meteo geocoding.
///
/// Accepts `"City"` or `"City, Country"` (country name, ISO code, or state
/// name). The city part is searched and results are filtered to the
/// qualifier; Open-Meteo orders results by relevance/population, so the
/// first match wins. If a qualifier is given but nothing matches it, this
/// returns `NotFound` rather than a place in the wrong country.
pub fn geocode(city: &str) -> Result<Place, ServiceError> {
    let (name, _) = split_query(city);
    if name.is_empty() {
        return Err(ServiceError::InvalidInput("city name is empty".into()));
    }
    let body = get_text(
        ENDPOINT,
        &[
            ("name", name.to_string()),
            ("count", "50".to_string()),
            ("language", "en".to_string()),
            ("format", "json".to_string()),
        ],
    )?;
    parse_geocode(&body, city)
}

fn split_query(q: &str) -> (&str, Option<&str>) {
    match q.split_once(',') {
        Some((c, rest)) => {
            let rest = rest.trim();
            (c.trim(), (!rest.is_empty()).then_some(rest))
        }
        None => (q.trim(), None),
    }
}

fn qualifier_matches(r: &GeoResult, q: &str) -> bool {
    let q = q.to_lowercase();
    let q = match q.as_str() {
        "usa" | "united states of america" => "united states".to_string(),
        "uk" | "great britain" | "england" => "united kingdom".to_string(),
        _ => q,
    };
    r.country.to_lowercase() == q
        || r.country_code.to_lowercase() == q
        || (!r.admin1.is_empty() && r.admin1.to_lowercase() == q)
        || (q == "united kingdom" && r.country_code == "GB")
}

/// Parse a geocoding response body for the original user `query`.
pub(crate) fn parse_geocode(body: &str, query: &str) -> Result<Place, ServiceError> {
    let resp: GeoResponse = parse_json(body)?;
    let (_, qualifier) = split_query(query);
    let hit = match qualifier {
        Some(q) => resp.results.into_iter().find(|r| qualifier_matches(r, q)),
        None => resp.results.into_iter().next(),
    };
    let r = hit.ok_or_else(|| ServiceError::NotFound(query.trim().to_string()))?;
    Ok(Place {
        name: r.name,
        country: r.country,
        latitude: r.latitude,
        longitude: r.longitude,
        timezone: r.timezone,
    })
}
