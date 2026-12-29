//! The composer's model picker on the phone: the same providers, accounts,
//! usage rings, models, favourites and efforts the desktop's popover shows
//! (`bhippi_ui::composer`), as data for the phone's sheet.

use std::collections::BTreeMap;

use bhippi_protocol::{LimitLevel, LimitsSnapshot, percent_floor};
use bhippi_ui::composer::{
    ComposerChoice, PickerState, ProviderOption, ProviderStatus, SWITCH_HINT, effort_label,
    favorite_key,
};
use bhippi_ui::limits;
use serde::Serialize;

/// What the app knows about a chat's choice.
#[derive(Debug, Clone)]
pub struct PickerInput {
    pub providers: Vec<ProviderOption>,
    pub choice: ComposerChoice,
    /// `bhippi_ui::favorite_key`s.
    pub favorites: Vec<String>,
    /// The chat has messages: another provider gets a summary of it.
    pub started: bool,
}

/// What the user picked on the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub agent: String,
    /// `None`: the agent's own default.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account: Option<String>,
}

/// A usage ring: how full, and its colour.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Ring {
    pub pct: u8,
    /// `normal` (blue), `warning` (amber, from 60 %) or `critical` (red, over 90 %).
    pub level: &'static str,
    /// "Weekly · all models 79% used · resets Sat 4:30 PM".
    pub hint: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Meter {
    pub label: String,
    pub pct: u8,
    pub level: &'static str,
    pub reset: String,
}

/// One logo of the rail.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Tile {
    pub agent: String,
    pub name: String,
    /// The account's id, its masked name and its number, when the agent has several.
    pub account: Option<String>,
    pub label: Option<String>,
    pub badge: Option<String>,
    /// `ready`, `missing`, `signed_out` or `error`.
    pub status: &'static str,
    /// Why it cannot be used, as the desktop says it.
    pub title: Option<String>,
    pub why: Option<String>,
    pub update: Option<String>,
    pub ring: Option<Ring>,
    pub meters: Vec<Meter>,
    /// Its logo among [`Picker::logos`], or the letters drawn instead.
    pub logo: Option<&'static str>,
    pub letters: String,
    /// The letters' tile colour, in degrees.
    pub hue: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub default: bool,
    pub efforts: Vec<String>,
    pub favorite: bool,
}

/// The pill in the composer.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Chip {
    pub model: String,
    pub effort: Option<String>,
    pub unavailable: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Picker {
    pub tiles: Vec<Tile>,
    /// Each agent's models; its accounts share them.
    pub models: BTreeMap<String, Vec<Model>>,
    /// The chat's tile.
    pub tile: Option<usize>,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub chip: Option<Chip>,
    /// Said under the list once the chat has started.
    pub note: Option<&'static str>,
    /// Logo name → (SVG, tile colour). Sent once to each phone.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub logos: BTreeMap<&'static str, (String, Option<String>)>,
}

fn level(pct: f64) -> &'static str {
    match LimitLevel::of(pct) {
        LimitLevel::Normal => "normal",
        LimitLevel::Warning => "warning",
        LimitLevel::Critical => "critical",
    }
}

fn ring(usage: &LimitsSnapshot, now: i64) -> Option<Ring> {
    let window = usage.most_used(now)?;
    let pct = window.used_at(now);
    Some(Ring { pct: percent_floor(pct), level: level(pct), hint: limits::ring_hint(window, now) })
}

fn meters(usage: &LimitsSnapshot, now: i64) -> Vec<Meter> {
    usage
        .windows
        .iter()
        .map(|w| Meter {
            label: w.label.clone(),
            pct: w.shown_pct(now),
            level: level(w.used_at(now)),
            reset: limits::reset_text_local(w.resets_at, now),
        })
        .collect()
}

/// The logos the desktop has, by the start of the provider's name.
const LOGOS: [&str; 7] =
    ["claude", "codex", "gemini", "kimi", "opencode", "open-models", "antigravity"];

fn logo_key(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase().replacen("open models", "open-models", 1);
    LOGOS.into_iter().find(|key| name.starts_with(key))
}

fn logos(tiles: &[Tile]) -> BTreeMap<&'static str, (String, Option<String>)> {
    tiles
        .iter()
        .filter_map(|tile| {
            let key = tile.logo?;
            let logo = bhippi_ui::logos::provider_logo(key)?;
            let tile = logo.tile.map(|c| crate::views::hex(c.r, c.g, c.b, c.a));
            Some((key, (logo.page_svg(), tile)))
        })
        .collect()
}

/// The letters drawn for a provider without a logo (as `provider_mark` does).
fn letters(name: &str) -> String {
    let lower = name.to_lowercase();
    for (start, mark) in [("grok", "Gk"), ("demo", "De")] {
        if lower.starts_with(start) {
            return mark.into();
        }
    }
    let mut out = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    match (out.next(), out.next()) {
        (Some(a), Some(b)) => format!("{}{}", a.to_uppercase(), b.to_lowercase()),
        (Some(a), None) => a.to_uppercase().to_string(),
        _ => "?".into(),
    }
}

/// A steady colour for each name, the desktop's.
fn hue(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)) % 360
}

/// The picker as the phone draws it. `with_logos`: this phone has none yet.
pub fn view(input: &PickerInput, now: i64, with_logos: bool) -> Picker {
    let mut state = PickerState::default();
    state.set_providers(input.providers.clone());
    state.set_choice(input.choice.clone());
    state.set_started(input.started);
    let shown: Vec<usize> = (0..input.providers.len()).filter(|ix| state.tab_shown(*ix)).collect();
    let tiles: Vec<Tile> = shown
        .iter()
        .map(|ix| {
            let p = &input.providers[*ix];
            let name = &p.name;
            let (status, title, why) = match &p.status {
                ProviderStatus::Ready if p.lacks_open_models() => (
                    "missing",
                    Some("No open models yet".into()),
                    Some("Get one on the PC, in Settings › Get models.".into()),
                ),
                ProviderStatus::Ready => ("ready", None, None),
                ProviderStatus::NotInstalled { .. } if p.is_open_models() => (
                    "missing",
                    Some("OpenCode is missing".into()),
                    Some(bhippi_ui::composer::OPEN_MODELS_NEED.into()),
                ),
                ProviderStatus::NotInstalled { install_page } => (
                    "missing",
                    Some(format!("{name} isn't installed")),
                    Some(format!("Get it from {install_page} on the PC.")),
                ),
                ProviderStatus::SignedOut => (
                    "signed_out",
                    Some(format!("{name} is signed out")),
                    Some(format!("Sign in to {name} from its Settings page on the PC.")),
                ),
                ProviderStatus::Error(message) => {
                    ("error", Some(format!("{name} isn't working")), Some(message.to_string()))
                }
            };
            let usage = p.usage.as_ref().map(|u| &u.0);
            Tile {
                agent: p.id.to_string(),
                name: name.to_string(),
                account: p.account.as_ref().map(|a| a.id.to_string()),
                label: p.account.as_ref().map(|a| a.label.to_string()),
                badge: p.account.as_ref().map(|a| a.badge.to_string()),
                status,
                title,
                why,
                update: p.update.as_ref().map(ToString::to_string),
                ring: usage.and_then(|u| ring(u, now)),
                meters: usage.map(|u| meters(u, now)).unwrap_or_default(),
                logo: logo_key(name),
                letters: letters(name),
                hue: hue(name),
            }
        })
        .collect();
    let mut models = BTreeMap::new();
    for ix in &shown {
        let p = &input.providers[*ix];
        models.entry(p.id.to_string()).or_insert_with(|| {
            p.models
                .iter()
                .map(|m| Model {
                    favorite: input.favorites.contains(&favorite_key(&p.id, &m.id)),
                    detail: m.description.clone().unwrap_or_else(|| m.id.clone()),
                    id: m.id.clone(),
                    name: m.display_name.clone(),
                    default: m.is_default,
                    efforts: m.reasoning_efforts.clone(),
                })
                .collect::<Vec<_>>()
        });
    }
    Picker {
        tile: state.current_provider().and_then(|ix| shown.iter().position(|s| *s == ix)),
        logos: if with_logos { logos(&tiles) } else { BTreeMap::new() },
        tiles,
        models,
        agent: input.choice.agent_id.to_string(),
        model: input.choice.model.clone(),
        effort: input.choice.effort.clone(),
        chip: state.chip().map(|c| Chip {
            model: c.model,
            effort: c.effort.as_deref().map(effort_label),
            unavailable: c.unavailable,
        }),
        note: input.started.then_some(SWITCH_HINT),
    }
}

/// Whether `pick` is something the picker offers: a ready provider, one of
/// its accounts, and one of its models and efforts (any model id where the
/// CLI lists none, as on the desktop).
pub fn check(input: &PickerInput, pick: &Pick) -> Result<(), String> {
    let mut tiles = input.providers.iter().filter(|p| p.id.as_ref() == pick.agent);
    let tile = tiles
        .find(|p| p.account.as_ref().map(|a| a.id.as_ref()) == pick.account.as_deref())
        .ok_or("That provider is not set up on the PC.")?;
    if !tile.status.is_ready() || tile.lacks_open_models() {
        return Err(format!("{} can't be used right now.", tile.name));
    }
    if pick.model.as_ref().is_some_and(|m| m.trim().is_empty() || m.len() > 200) {
        return Err("That is not a model id.".into());
    }
    if tile.models.is_empty() {
        return Ok(());
    }
    let model = match &pick.model {
        Some(id) => tile.models.iter().find(|m| m.id == *id),
        None => tile.models.iter().find(|m| m.is_default),
    };
    let Some(model) = model else {
        // "Default" of a CLI that marks none.
        return if pick.model.is_none() && pick.effort.is_none() {
            Ok(())
        } else {
            Err(format!("{} has no such model any more.", tile.name))
        };
    };
    match &pick.effort {
        Some(effort) if !bhippi_protocol::effort_offered(&model.reasoning_efforts, effort) => {
            Err(format!("{} has no effort \"{effort}\".", model.display_name))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
pub mod tests {
    use bhippi_protocol::{LimitWindow, ModelInfo, PermissionMode};
    use bhippi_ui::composer::{ProviderAccount, TileUsage};

    use super::*;

    fn model(id: &str, name: &str, efforts: &[&str], is_default: bool) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            display_name: name.into(),
            description: Some(format!("{name} · for tests")),
            reasoning_efforts: efforts.iter().map(|e| (*e).to_string()).collect(),
            is_default,
            default_effort: None,
        }
    }

    fn tile(
        agent: &str,
        name: &str,
        account: Option<(&str, &str)>,
        pct: Option<f64>,
    ) -> ProviderOption {
        ProviderOption {
            id: agent.to_string().into(),
            name: name.to_string().into(),
            status: ProviderStatus::Ready,
            update: None,
            models: vec![
                model("big", "Big 5.5", &["low", "high"], true),
                model("small", "Small 4", &[], false),
            ],
            account: account.map(|(id, badge)| ProviderAccount {
                id: id.to_string().into(),
                label: format!("Account {badge}").into(),
                badge: badge.to_string().into(),
            }),
            usage: pct.map(|used_pct| {
                TileUsage(LimitsSnapshot {
                    agent_id: agent.into(),
                    plan: None,
                    windows: vec![
                        LimitWindow {
                            kind: "five_hour".into(),
                            label: "5-hour limit".into(),
                            used_pct: used_pct / 2.,
                            resets_at: None,
                        },
                        LimitWindow {
                            kind: "weekly".into(),
                            label: "Weekly · all models".into(),
                            used_pct,
                            resets_at: None,
                        },
                    ],
                    updated_at_ms: 1,
                })
            }),
        }
    }

    pub fn input() -> PickerInput {
        let mut gone = tile("kimi", "Kimi Code", None, None);
        gone.status = ProviderStatus::NotInstalled { install_page: "kimi.com".into() };
        let mut out = tile("grok", "Grok Build", None, None);
        out.status = ProviderStatus::SignedOut;
        PickerInput {
            providers: vec![
                tile("claude", "Claude Code", Some(("a1", "1")), Some(59.9)),
                tile("claude", "Claude Code", Some(("a2", "2")), Some(60.)),
                tile("codex", "Codex", None, Some(90.5)),
                gone,
                out,
            ],
            choice: ComposerChoice {
                agent_id: "claude".into(),
                model: None,
                effort: Some("high".into()),
                mode: PermissionMode::Ask,
                account: Some("a2".into()),
            },
            favorites: vec![favorite_key("claude", "small")],
            started: true,
        }
    }

    #[test]
    fn the_phone_gets_the_desktops_tiles_rings_and_chip() {
        let p = view(&input(), 0, true);
        let names: Vec<_> = p.tiles.iter().map(|t| (t.name.as_str(), t.badge.as_deref())).collect();
        assert_eq!(
            names,
            [
                ("Claude Code", Some("1")),
                ("Claude Code", Some("2")),
                ("Codex", None),
                ("Grok Build", None)
            ],
            "what is not installed is left out, as on the desktop"
        );
        let rings: Vec<_> =
            p.tiles.iter().map(|t| t.ring.as_ref().map(|r| (r.pct, r.level))).collect();
        assert_eq!(
            rings,
            [Some((59, "normal")), Some((60, "warning")), Some((90, "critical")), None]
        );
        assert_eq!(p.tiles[0].ring.as_ref().unwrap().hint, "Weekly · all models 59% used");
        assert_eq!(p.tile, Some(1));
        let chip = p.chip.unwrap();
        assert_eq!((chip.model.as_str(), chip.effort.as_deref()), ("Big 5.5", Some("High")));
        assert_eq!(
            p.models["claude"].iter().map(|m| m.favorite).collect::<Vec<_>>(),
            [false, true]
        );
        assert_eq!(p.note, Some(SWITCH_HINT));
        assert_eq!(p.tiles[3].status, "signed_out");
        assert_eq!(p.tiles[3].letters, "Gk");
        assert!(p.logos["claude"].0.contains("<svg"));
        assert_eq!(p.logos["claude"].1.as_deref(), Some("#d97757"));
        assert!(view(&input(), 0, false).logos.is_empty());
    }

    #[test]
    fn only_what_is_offered_can_be_picked() {
        let pick =
            |agent: &str, model: Option<&str>, effort: Option<&str>, account: Option<&str>| {
                let some = |s: Option<&str>| s.map(str::to_string);
                check(
                    &input(),
                    &Pick {
                        agent: agent.into(),
                        model: some(model),
                        effort: some(effort),
                        account: some(account),
                    },
                )
            };
        assert!(pick("claude", Some("big"), Some("low"), Some("a1")).is_ok());
        assert!(pick("claude", None, Some("low"), Some("a1")).is_ok(), "the default model");
        assert!(pick("codex", Some("small"), None, None).is_ok());
        assert!(pick("codex", Some("small"), Some("high"), None).is_err(), "it has no efforts");
        assert!(pick("codex", Some("gone"), None, None).is_err());
        assert!(pick("claude", Some("big"), None, Some("someone-else")).is_err());
        assert!(pick("claude", Some("big"), None, None).is_err(), "an account has to be named");
        assert!(pick("grok", None, None, None).is_err(), "signed out");
        assert!(pick("nobody", None, None, None).is_err());
    }
}
