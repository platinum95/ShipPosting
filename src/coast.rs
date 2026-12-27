//! The coastline and area of the map screen, made by `scripts/make-map.py`.

use std::path::Path;

use serde::Deserialize;

use crate::config::Position;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoastMap {
    /// Who made the data. Shown on the map, as its licence may require.
    pub attribution: String,
    pub centre: Position,
    /// Distance from the left edge of the screen to the right.
    pub width_km: f64,
    /// Areas of land. Each is an outline followed by any holes in it.
    pub land: Vec<Vec<Ring>>,
}

/// Corners as (longitude, latitude), the order that GeoJSON uses.
pub type Ring = Vec<(f64, f64)>;

impl CoastMap {
    /// Open sea, for when there is no map file.
    pub fn blank(centre: Position) -> Self {
        Self {
            attribution: "No map file".into(),
            centre,
            width_km: 20.0,
            land: Vec::new(),
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| Self::parse(&text))
            .map_err(|e| format!("can't use map {}: {e}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let map: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        // Written so that NaN fails too. Close to the poles, longitude is too
        // squashed for the way we draw maps.
        if !(-85.0..=85.0).contains(&map.centre.lat) || !(-180.0..=180.0).contains(&map.centre.lon)
        {
            return Err("centre is out of range".into());
        }
        if !(0.1..=1000.0).contains(&map.width_km) {
            return Err("width_km must be between 0.1 and 1000".into());
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_checks() {
        let text = |lat: f64, width: f64| {
            format!(
                r#"{{"attribution":"Us","centre":{{"lat":{lat},"lon":2}},"width_km":{width},
                "land":[[[[1.5,1],[2,1],[2,2]]]]}}"#
            )
        };
        let map = CoastMap::parse(&text(1.0, 10.0)).unwrap();
        assert_eq!(map.land[0][0][0], (1.5, 1.0));
        assert!(
            CoastMap::parse(&text(89.0, 10.0))
                .unwrap_err()
                .contains("centre")
        );
        assert!(
            CoastMap::parse(&text(1.0, 0.0))
                .unwrap_err()
                .contains("width_km")
        );
        assert!(CoastMap::parse("{}").is_err());
    }
}
