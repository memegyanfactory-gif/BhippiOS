/// Coarse icon category for a weather condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

impl IconKind {
    /// True for kinds that mean falling precipitation.
    pub fn is_precipitation(self) -> bool {
        matches!(self, Self::Drizzle | Self::Rain | Self::Snow | Self::Thunder)
    }
}

/// Map a WMO weather interpretation code (as used by Open-Meteo) to a short
/// label and icon kind. Unknown codes map to ("Unknown", Cloudy).
pub fn describe_code(code: u32) -> (&'static str, IconKind) {
    use IconKind::*;
    match code {
        0 => ("Clear", Clear),
        1 => ("Mostly clear", Clear),
        2 => ("Partly cloudy", PartlyCloudy),
        3 => ("Cloudy", Cloudy),
        45 => ("Fog", Fog),
        48 => ("Freezing fog", Fog),
        51 => ("Light drizzle", Drizzle),
        53 => ("Drizzle", Drizzle),
        55 => ("Heavy drizzle", Drizzle),
        56 => ("Light freezing drizzle", Drizzle),
        57 => ("Freezing drizzle", Drizzle),
        61 => ("Light rain", Rain),
        63 => ("Rain", Rain),
        65 => ("Heavy rain", Rain),
        66 => ("Light freezing rain", Rain),
        67 => ("Freezing rain", Rain),
        71 => ("Light snow", Snow),
        73 => ("Snow", Snow),
        75 => ("Heavy snow", Snow),
        77 => ("Snow grains", Snow),
        80 => ("Light showers", Rain),
        81 => ("Showers", Rain),
        82 => ("Heavy showers", Rain),
        85 => ("Light snow showers", Snow),
        86 => ("Heavy snow showers", Snow),
        95 | 97 => ("Thunderstorm", Thunder),
        96 | 99 => ("Thunderstorm with hail", Thunder),
        _ => ("Unknown", Cloudy),
    }
}
