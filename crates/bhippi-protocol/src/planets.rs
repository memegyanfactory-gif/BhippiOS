/// Chat names, handed out in this order.
pub const PLANET_NAMES: &[&str] = &[
    "Sun",
    "Mercury",
    "Venus",
    "Earth",
    "Mars",
    "Jupiter",
    "Saturn",
    "Uranus",
    "Neptune",
    "Pluto",
    "Luna",
    "Titan",
    "Europa",
    "Io",
    "Ganymede",
    "Callisto",
    "Triton",
    "Enceladus",
    "Phobos",
    "Deimos",
    "Ceres",
    "Eris",
    "Sirius",
    "Vega",
    "Orion",
    "Rigel",
    "Altair",
    "Polaris",
    "Antares",
    "Andromeda",
];

/// First name in the pool not used by an active chat.
///
/// Once the pool is exhausted, names repeat with a number: "Sun 2", "Mercury 2", ...
pub fn next_planet_name<I, S>(in_use: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let taken: std::collections::HashSet<String> =
        in_use.into_iter().map(|name| name.as_ref().to_lowercase()).collect();

    for round in 1usize.. {
        for base in PLANET_NAMES {
            let candidate =
                if round == 1 { (*base).to_string() } else { format!("{base} {round}") };
            if !taken.contains(&candidate.to_lowercase()) {
                return candidate;
            }
        }
    }
    unreachable!("the name space is unbounded")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_sun() {
        assert_eq!(next_planet_name(Vec::<String>::new()), "Sun");
    }

    #[test]
    fn skips_names_in_use_case_insensitively() {
        assert_eq!(next_planet_name(["sun", "Mercury"]), "Venus");
    }

    #[test]
    fn reuses_a_freed_name_before_moving_on() {
        assert_eq!(next_planet_name(["Sun", "Venus"]), "Mercury");
    }

    #[test]
    fn numbers_names_once_the_pool_is_exhausted() {
        assert_eq!(next_planet_name(PLANET_NAMES), "Sun 2");
        let mut used: Vec<String> = PLANET_NAMES.iter().map(|s| s.to_string()).collect();
        used.push("Sun 2".into());
        assert_eq!(next_planet_name(&used), "Mercury 2");
    }
}
