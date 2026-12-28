//! The user's settings, loaded from a TOML file and checked before use.

use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::output::{MAX_PARTIALS, MIN_GAP};
use crate::scheduler;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Address to receive AIS-catcher's JSON on.
    #[serde(default = "default_udp_listen")]
    pub udp_listen: SocketAddr,
    /// Position of the display.
    pub home: Position,
    pub geofence: Geofence,
    /// Map file from `scripts/make-map.py`. In the config file it is relative
    /// to the config file's folder. Without one, the map has no coastline.
    pub map: Option<PathBuf>,
    #[serde(default)]
    pub display: Display,
}

/// When the display changes. See `config.example.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Display {
    pub geofence_hold_min: u32,
    pub geofence_min_show_s: u32,
    pub switch_min: u32,
    pub update_min: u32,
    pub no_signal_min: u32,
    pub min_gap_full_s: u32,
    pub min_gap_partial_s: u32,
    pub max_partials: u32,
    pub max_gap_h: u32,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            geofence_hold_min: 5,
            geofence_min_show_s: 30,
            switch_min: 5,
            update_min: 5,
            no_signal_min: 15,
            min_gap_full_s: 5,
            min_gap_partial_s: 5,
            max_partials: 5,
            max_gap_h: 24,
        }
    }
}

/// A position in decimal degrees.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geofence {
    /// Corners in order around the edge. The last joins back to the first.
    pub points: Vec<Position>,
}

fn default_udp_listen() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 10110))
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let wrap = |problem| ConfigError {
            path: path.to_owned(),
            problem,
        };
        let text = std::fs::read_to_string(path).map_err(|e| wrap(Problem::Read(e)))?;
        let mut config = Self::parse(&text).map_err(wrap)?;
        if let (Some(map), Some(folder)) = (&mut config.map, path.parent()) {
            *map = folder.join(&map);
        }
        Ok(config)
    }

    fn parse(text: &str) -> Result<Self, Problem> {
        let config: Self = toml::from_str(text).map_err(Problem::Parse)?;
        config.validate().map_err(Problem::Invalid)?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), String> {
        self.home.validate("home")?;
        self.display.validate()?;
        let points = &self.geofence.points;
        for (i, point) in points.iter().enumerate() {
            point.validate(&format!("geofence point {}", i + 1))?;
        }
        if points.len() < 3 {
            return Err(format!(
                "geofence needs at least 3 points, but has {}",
                points.len()
            ));
        }
        if self.geofence.is_flat() {
            return Err("geofence points are all in a line, so it has no area".into());
        }
        Ok(())
    }
}

impl Display {
    fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("geofence_hold_min", self.geofence_hold_min),
            ("switch_min", self.switch_min),
            ("update_min", self.update_min),
            ("no_signal_min", self.no_signal_min),
        ] {
            if value == 0 {
                return Err(format!("display: {name} must be at least 1"));
            }
        }
        for (name, value) in [
            ("min_gap_full_s", self.min_gap_full_s),
            ("min_gap_partial_s", self.min_gap_partial_s),
        ] {
            if u64::from(value) < MIN_GAP.as_secs() {
                return Err(format!(
                    "display: {name} must be at least {}, to protect the panel",
                    MIN_GAP.as_secs()
                ));
            }
        }
        if self.max_partials > MAX_PARTIALS {
            return Err(format!(
                "display: max_partials must be at most {MAX_PARTIALS}, to protect the panel"
            ));
        }
        if !(1..=24).contains(&self.max_gap_h) {
            return Err("display: max_gap_h must be between 1 and 24".into());
        }
        Ok(())
    }

    pub fn settings(&self) -> scheduler::Settings {
        let seconds = |value: u32| Duration::from_secs(value.into());
        let minutes = |value: u32| Duration::from_secs(u64::from(value) * 60);
        scheduler::Settings {
            geofence_hold: minutes(self.geofence_hold_min),
            geofence_min_show: seconds(self.geofence_min_show_s),
            switch_every: minutes(self.switch_min),
            update_every: minutes(self.update_min),
            no_signal_after: minutes(self.no_signal_min),
            min_gap_full: seconds(self.min_gap_full_s),
            min_gap_partial: seconds(self.min_gap_partial_s),
            max_partials: self.max_partials,
            max_gap: Duration::from_secs(u64::from(self.max_gap_h) * 60 * 60),
        }
    }
}

impl Position {
    fn validate(&self, name: &str) -> Result<(), String> {
        // Written so that NaN fails too.
        if !(-90.0..=90.0).contains(&self.lat) {
            return Err(format!(
                "{name}: lat {} is not between -90 and 90",
                self.lat
            ));
        }
        if !(-180.0..=180.0).contains(&self.lon) {
            return Err(format!(
                "{name}: lon {} is not between -180 and 180",
                self.lon
            ));
        }
        Ok(())
    }
}

impl Geofence {
    /// True if every corner is on one line.
    fn is_flat(&self) -> bool {
        // About 1 cm squared, in degrees squared.
        const TINY: f64 = 1e-14;
        let Some((first, rest)) = self.points.split_first() else {
            return true;
        };
        let offset = |p: &Position| (p.lon - first.lon, p.lat - first.lat);
        rest.iter().map(offset).all(|(ax, ay)| {
            rest.iter()
                .map(offset)
                .all(|(bx, by)| (ax * by - ay * bx).abs() < TINY)
        })
    }
}

/// Why a config file couldn't be used.
#[derive(Debug)]
pub struct ConfigError {
    path: PathBuf,
    problem: Problem,
}

#[derive(Debug)]
enum Problem {
    Read(std::io::Error),
    Parse(toml::de::Error),
    Invalid(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match &self.problem {
            Problem::Read(e) => {
                write!(f, "can't read config {path}: {e}")?;
                if e.kind() == std::io::ErrorKind::NotFound {
                    write!(f, "\nCopy config.example.toml to {path} and edit it.")?;
                }
                Ok(())
            }
            Problem::Parse(e) => write!(f, "config {path} is not valid:\n{e}"),
            Problem::Invalid(e) => write!(f, "config {path} is not valid: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../config.example.toml");

    /// The example config with one piece of text replaced.
    fn edited(from: &str, to: &str) -> Result<Config, Problem> {
        assert!(EXAMPLE.contains(from), "{from:?} is not in the example");
        Config::parse(&EXAMPLE.replacen(from, to, 1))
    }

    fn invalid(result: Result<Config, Problem>) -> String {
        match result {
            Err(Problem::Invalid(message)) => message,
            other => panic!("expected an invalid config, got {other:?}"),
        }
    }

    fn with_points(points: &str) -> Result<Config, Problem> {
        Config::parse(&format!(
            "home = {{ lat = 1, lon = 2 }}\n[geofence]\npoints = [{points}]"
        ))
    }

    #[test]
    fn example_is_valid() {
        let config = Config::parse(EXAMPLE).unwrap();
        assert_eq!(config.udp_listen, default_udp_listen());
        assert_eq!(config.geofence.points.len(), 4);
        assert!(config.map.is_some());
        // It lists every display setting, with its default.
        assert_eq!(config.display, Display::default());
        let listed = EXAMPLE.split("[display]").nth(1).unwrap();
        let listed = listed.lines().filter(|line| line.contains(" = ")).count();
        assert_eq!(listed, 9);
    }

    #[test]
    fn map_is_relative_to_the_config() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let config = Config::load(&root.join("config.example.toml")).unwrap();
        assert_eq!(config.map, Some(root.join("scenarios/made-up-coast.json")));
    }

    #[test]
    fn udp_listen_is_optional() {
        let config = edited("udp_listen = \"127.0.0.1:10110\"", "").unwrap();
        assert_eq!(config.udp_listen, default_udp_listen());
    }

    #[test]
    fn display_is_optional() {
        let config =
            with_points("{ lat = 1, lon = 1 }, { lat = 1, lon = 2 }, { lat = 2, lon = 2 }");
        assert_eq!(config.unwrap().display, Display::default());
    }

    #[test]
    fn rejects_display_settings_that_harm_the_panel() {
        let gap = |name: &str| invalid(edited(&format!("{name} = 5"), &format!("{name} = 4")));
        assert!(gap("min_gap_full_s").contains("min_gap_full_s must be at least 5"));
        assert!(gap("min_gap_partial_s").contains("min_gap_partial_s must be at least 5"));
        let partials = invalid(edited("max_partials = 5", "max_partials = 6"));
        assert!(partials.contains("at most 5"));
        assert!(invalid(edited("max_gap_h = 24", "max_gap_h = 25")).contains("max_gap_h"));
        assert!(invalid(edited("switch_min = 5", "switch_min = 0")).contains("switch_min"));
    }

    #[test]
    fn rejects_out_of_range_positions() {
        assert!(invalid(edited("lat = 40.0\n", "lat = 91.0\n")).contains("home: lat 91"));
        assert!(invalid(edited("lat = 40.0\n", "lat = nan\n")).contains("home: lat NaN"));
        let message = invalid(edited("lon = -39.98", "lon = -181.0"));
        assert!(message.contains("geofence point 2: lon -181"), "{message}");
    }

    #[test]
    fn rejects_geofences_without_an_area() {
        let two = "{ lat = 1, lon = 1 }, { lat = 2, lon = 2 }";
        assert!(invalid(with_points(two)).contains("at least 3 points, but has 2"));
        let line = format!("{two}, {{ lat = 3, lon = 3 }}");
        assert!(invalid(with_points(&line)).contains("no area"));
        let repeated_first = "{ lat = 1, lon = 1 }, { lat = 1, lon = 1 }, { lat = 2, lon = 3 }";
        assert!(invalid(with_points(repeated_first)).contains("no area"));
    }

    #[test]
    fn rejects_misspelled_settings() {
        let result = edited("udp_listen", "udp_lisen");
        assert!(matches!(result, Err(Problem::Parse(e)) if e.to_string().contains("udp_lisen")));
    }
}
