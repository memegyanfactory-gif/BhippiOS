use super::*;

fn hourly(codes: &[u32], probs: &[f64]) -> Hourly {
    Hourly {
        time: (0..codes.len()).map(|i| format!("2026-01-01T{i:02}:00")).collect(),
        precipitation_probability: probs.iter().map(|p| Some(*p)).collect(),
        weather_code: codes.iter().map(|c| Some(*c)).collect(),
    }
}

#[test]
fn rain_starts_within_window() {
    let mut codes = vec![0; 24];
    codes[18] = 61;
    let h = hourly(&codes, &[0.0; 24]);
    let c = next_change("2026-01-01T10:30", 0, &h).unwrap();
    assert_eq!(c.text, "Light rain at 6 PM");
    assert_eq!(c.icon, IconKind::Rain);
    assert_eq!(c.at, "2026-01-01T18:00");
}

#[test]
fn rain_beyond_window_ignored() {
    let mut codes = vec![0; 24];
    codes[23] = 63;
    let h = hourly(&codes, &[0.0; 24]);
    assert!(next_change("2026-01-01T08:00", 0, &h).is_none());
}

#[test]
fn high_probability_counts_as_likely_rain() {
    let mut probs = [0.0; 24];
    probs[15] = 80.0;
    let h = hourly(&[3; 24], &probs);
    let c = next_change("2026-01-01T09:10", 3, &h).unwrap();
    assert_eq!(c.text, "Rain likely at 3 PM");
}

#[test]
fn clearing_when_currently_wet() {
    let mut codes = vec![63; 24];
    for c in codes.iter_mut().skip(14) {
        *c = 2;
    }
    let mut probs = vec![70.0; 14];
    probs.extend([5.0; 10]);
    let h = hourly(&codes, &probs);
    let c = next_change("2026-01-01T11:00", 63, &h).unwrap();
    assert_eq!(c.text, "Clearing at 2 PM");
    assert_eq!(c.icon, IconKind::Clear);
}

#[test]
fn nothing_changes() {
    let h = hourly(&[0; 24], &[0.0; 24]);
    assert!(next_change("2026-01-01T09:00", 0, &h).is_none());
}

#[test]
fn hour_formatting() {
    assert_eq!(format_hour("2026-01-01T00:00").as_deref(), Some("12 AM"));
    assert_eq!(format_hour("2026-01-01T12:00").as_deref(), Some("12 PM"));
    assert_eq!(format_hour("2026-01-01T09:00").as_deref(), Some("9 AM"));
    assert_eq!(format_hour("2026-01-01T23:00").as_deref(), Some("11 PM"));
    assert_eq!(format_hour("bad"), None);
}

#[test]
fn parses_recorded_delhi_forecast() {
    let body = include_str!("../tests/fixtures/forecast_delhi.json");
    let w = parse_forecast(body).unwrap();
    assert_eq!(w.timezone, "Asia/Kolkata");
    assert!(w.high_c >= w.low_c);
    assert!((-10.0..55.0).contains(&w.temperature_c));
    assert_eq!(w.observed_at, "2026-11-24T23:30");
    assert!(!w.is_day);
    assert_eq!(w.condition, "Clear");
    assert_eq!(w.icon, IconKind::Clear);
}

#[test]
fn rejects_garbage() {
    assert!(matches!(parse_forecast("{\"nope\":1}"), Err(ServiceError::Parse(_))));
}
