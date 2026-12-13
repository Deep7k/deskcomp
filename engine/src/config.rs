//! `%APPDATA%\DeskComp\config.json`. The engine only reads it.
//!
//! Missing fields get defaults and unknown ones are ignored, so a config from a
//! newer or older manager still works.

use std::collections::HashSet;
use std::error::Error;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::personality::Personality;
use crate::reminders;

pub const DEFAULT_PACK: &str = "orange-cream-cat";
/// The limits of a pet's size and speed. The manager's sliders match.
const SIZE_AND_SPEED: (f32, f32) = (0.5, 1.5);

#[derive(Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Config {
    pub general: General,
    /// Absent means "one default pet"; empty means none at all.
    pets: Option<Vec<PetConfig>>,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    pub hide_on_fullscreen: bool,
    pub paused: bool,
    /// How often a moving pet is updated: smoother costs more CPU.
    pub move_fps: u32,
    pub reminders: reminders::Settings,
}

impl Default for General {
    fn default() -> General {
        General {
            hide_on_fullscreen: true,
            paused: false,
            move_fps: 30,
            reminders: reminders::Settings::default(),
        }
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct PetConfig {
    /// Tells the engine which pet is which across reloads.
    pub id: String,
    pub pack: String,
    pub scale: f32,
    /// "primary", or a monitor number starting at 1.
    monitor: Value,
    pub behaviour: Behaviour,
}

impl Default for PetConfig {
    fn default() -> PetConfig {
        PetConfig {
            id: String::new(),
            pack: DEFAULT_PACK.into(),
            scale: 1.0,
            monitor: Value::Null,
            behaviour: Behaviour::default(),
        }
    }
}

impl PetConfig {
    /// Index into the monitor list, where 0 is the primary.
    pub fn monitor_index(&self) -> usize {
        let number = match &self.monitor {
            Value::Number(number) => number.as_u64(),
            Value::String(text) => text.parse().ok(),
            _ => None,
        };
        number.map_or(0, |n| n.saturating_sub(1) as usize)
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct Behaviour {
    pub speed: f32,
    pub chase: bool,
    #[serde(deserialize_with = "personality")]
    pub personality: Personality,
}

fn personality<'de, D: Deserializer<'de>>(from: D) -> Result<Personality, D::Error> {
    String::deserialize(from).map(|name| Personality::from_name(&name))
}

impl Default for Behaviour {
    fn default() -> Behaviour {
        Behaviour {
            speed: 1.0,
            chase: true,
            personality: Personality::Balanced,
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, serde_json::Error> {
        // Some editors start the file with a byte order mark.
        let mut config: Config = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        let pets = config
            .pets
            .get_or_insert_with(|| vec![PetConfig::default()]);
        let mut ids = HashSet::new();
        config.general.move_fps = config.general.move_fps.clamp(10, 60);
        for (number, pet) in pets.iter_mut().enumerate() {
            pet.scale = pet.scale.clamp(SIZE_AND_SPEED.0, SIZE_AND_SPEED.1);
            pet.behaviour.speed = pet
                .behaviour
                .speed
                .clamp(SIZE_AND_SPEED.0, SIZE_AND_SPEED.1);
            // Every pet needs its own id.
            while pet.id.is_empty() || !ids.insert(pet.id.clone()) {
                pet.id = format!("{}#{number}", pet.id);
            }
        }
        Ok(config)
    }

    /// A missing file is normal and gives the defaults.
    pub fn load(path: &Path) -> Result<Config, Box<dyn Error>> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => "{}".into(),
            Err(error) => return Err(format!("{}: {error}", path.display()).into()),
        };
        Config::parse(&text).map_err(|error| format!("{}: {error}", path.display()).into())
    }

    pub fn pets(&self) -> &[PetConfig] {
        self.pets.as_deref().unwrap_or_default()
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA").unwrap_or_default();
        PathBuf::from(base).join("DeskComp").join("config.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_config_is_one_default_pet() {
        let config = Config::parse("{}").unwrap();
        assert!(config.general.hide_on_fullscreen);
        assert!(!config.general.paused);
        let [pet] = config.pets() else {
            panic!("expected one pet")
        };
        assert_eq!((pet.pack.as_str(), pet.scale), (DEFAULT_PACK, 1.0));
        assert_eq!(pet.behaviour, Behaviour::default());
    }

    #[test]
    fn missing_fields_get_defaults_and_unknown_ones_are_ignored() {
        let text = "\u{feff}{ \"version\": 9, \"general\": { \"startWithWindows\": true, \"paused\": true },
            \"pets\": [ { \"name\": \"Biscuit\", \"scale\": 40, \"monitor\": 2, \"hat\": 1,
                          \"behaviour\": { \"chase\": false } } ] }";
        let config = Config::parse(text).unwrap();
        assert!(config.general.paused && config.general.hide_on_fullscreen);
        let pet = &config.pets()[0];
        assert_eq!((pet.scale, pet.monitor_index()), (1.5, 1));
        assert!(!pet.behaviour.chase);
        assert_eq!(pet.behaviour.speed, 1.0);
    }

    #[test]
    fn no_pets_is_allowed_and_ids_are_made_unique() {
        assert!(
            Config::parse(r#"{ "pets": [] }"#)
                .unwrap()
                .pets()
                .is_empty()
        );
        let config = Config::parse(r#"{ "pets": [ {"id":"a"}, {"id":"a"}, {} ] }"#).unwrap();
        let ids: HashSet<_> = config.pets().iter().map(|p| &p.id).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn the_movement_rate_is_kept_within_limits() {
        for (given, used) in [("15", 15), ("1", 10), ("500", 60)] {
            let text = format!(r#"{{ "general": {{ "moveFps": {given} }} }}"#);
            assert_eq!(Config::parse(&text).unwrap().general.move_fps, used);
        }
    }

    #[test]
    fn personalities_are_read_by_name_and_unknown_ones_are_balanced() {
        for (given, used) in [
            ("grumpy", Personality::Grumpy),
            ("robot", Personality::Balanced),
        ] {
            let text =
                format!(r#"{{ "pets": [ {{ "behaviour": {{ "personality": "{given}" }} }} ] }}"#);
            let config = Config::parse(&text).unwrap();
            assert_eq!(config.pets()[0].behaviour.personality, used);
        }
    }

    #[test]
    fn broken_json_is_an_error() {
        assert!(Config::parse("{ \"pets\": [").is_err());
    }
}
