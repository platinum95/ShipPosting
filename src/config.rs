//! The user's settings, loaded from a TOML file and checked before use.

use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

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
