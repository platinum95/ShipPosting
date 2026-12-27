//! Turns AIS-catcher's JSON into the messages we use.
//!
//! Anyone with a radio can send AIS, so nothing in a message is trusted: a
//! field that is missing, out of range or of the wrong type is left out, and
//! the rest of the message is still used.

use std::fmt;
use std::ops::RangeInclusive;

use jiff::Timestamp;
use serde_json::Value;

use crate::config::Position;

/// The longest text in the messages we use: a name or destination.
const MAX_TEXT_CHARS: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Types 1, 2, 3, 5, 18, 19 and 24.
    Ship(ShipReport),
    /// UTC, from types 4 and 11.
    Time(Timestamp),
}

/// What one message says about a ship. `None` means that it doesn't say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShipReport {
    pub mmsi: u32,
    pub position: Option<Position>,
    /// Knots.
    pub speed: Option<f64>,
    /// Direction of movement, in degrees from north.
    pub course: Option<f64>,
    /// Direction of the bow, in degrees from north.
    pub heading: Option<f64>,
    /// AIS navigation status number, such as 5 for moored.
    pub status: Option<u8>,
    pub name: Option<String>,
    pub callsign: Option<String>,
    /// AIS ship type number, such as 70 for cargo.
    pub shiptype: Option<u8>,
    pub destination: Option<String>,
    /// Metres from the GPS antenna to the bow and to the stern. Never both 0.
    pub bow_stern: Option<(u16, u16)>,
    /// Metres from the GPS antenna to each side. Never both 0.
    pub port_starboard: Option<(u16, u16)>,
}

/// Why a message couldn't be used.
#[derive(Debug)]
pub enum ParseError {
    Json(serde_json::Error),
    /// This field is missing or makes no sense.
    Field(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "not valid JSON: {e}"),
            Self::Field(name) => write!(f, "missing or bad {name}"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Reads one JSON object. Returns `None` for message types that we don't use.
pub fn parse(text: &str) -> Result<Option<Message>, ParseError> {
    let json: Value = serde_json::from_str(text).map_err(ParseError::Json)?;
    let kind = json["type"].as_u64().ok_or(ParseError::Field("type"))?;
    Ok(match kind {
        1 | 2 | 3 | 5 | 18 | 19 | 24 => Some(Message::Ship(ship_report(&json)?)),
        4 | 11 => {
            // A station that doesn't know the time sends one that can't exist.
            let time = json["timestamp"].as_str().and_then(|t| t.parse().ok());
            time.map(Message::Time)
        }
        _ => None,
    })
}

/// Every type is read in the same way, because AIS-catcher only includes the
/// fields that belong to the type (and, for type 24, the part).
fn ship_report(json: &Value) -> Result<ShipReport, ParseError> {
    let mmsi = json["mmsi"]
        .as_u64()
        .filter(|mmsi| *mmsi <= 999_999_999)
        .ok_or(ParseError::Field("mmsi"))? as u32;
    let position = number(json, "lat", -90.0..=90.0)
        .zip(number(json, "lon", -180.0..=180.0))
        .map(|(lat, lon)| Position { lat, lon });
    Ok(ShipReport {
        mmsi,
        position,
        // The highest real value is 102.2, and 102.3 means unknown.
        speed: number(json, "speed", 0.0..=102.25),
        course: number(json, "course", 0.0..=359.99),
        heading: number(json, "heading", 0.0..=359.99),
        // 15 means unknown.
        status: number(json, "status", 0.0..=14.0).map(|v| v as u8),
        name: text(json, "shipname"),
        callsign: text(json, "callsign"),
        // 0 means unknown.
        shiptype: number(json, "shiptype", 1.0..=255.0).map(|v| v as u8),
        destination: text(json, "destination"),
        bow_stern: distances(json, "to_bow", "to_stern"),
        port_starboard: distances(json, "to_port", "to_starboard"),
    })
}

fn number(json: &Value, key: &str, range: RangeInclusive<f64>) -> Option<f64> {
    json[key].as_f64().filter(|value| range.contains(value))
}

fn text(json: &Value, key: &str) -> Option<String> {
    // AIS ends short text with "@".
    let text = json[key].as_str()?.split('@').next()?;
    let text: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT_CHARS)
        .collect();
    (!text.is_empty()).then_some(text)
}

/// Two distances that add up to a length or beam. Both 0 means unknown.
fn distances(json: &Value, first: &str, second: &str) -> Option<(u16, u16)> {
    let metres = |key| number(json, key, 0.0..=511.0).map(|v| v as u16);
    metres(first)
        .zip(metres(second))
        .filter(|pair| *pair != (0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ship(text: &str) -> ShipReport {
        match parse(text) {
            Ok(Some(Message::Ship(report))) => report,
            other => panic!("expected a ship, got {other:?}"),
        }
    }

    #[test]
    fn reads_a_position() {
        for kind in [1, 2, 3, 18] {
            let report = ship(&format!(
                r#"{{"type":{kind},"mmsi":235000001,"lat":40.5,"lon":-40.25,"speed":12.3,
                "course":90.1,"heading":91,"status":0,"status_text":"Under way"}}"#
            ));
            let expected = ShipReport {
                mmsi: 235_000_001,
                position: Some(Position {
                    lat: 40.5,
                    lon: -40.25,
                }),
                speed: Some(12.3),
                course: Some(90.1),
                heading: Some(91.0),
                status: Some(0),
                ..ShipReport::default()
            };
            assert_eq!(report, expected);
        }
    }

    #[test]
    fn reads_details() {
        let report = ship(
            r#"{"type":5,"mmsi":1,"shipname":"EXAMPLE","callsign":"EXMP1","shiptype":70,
            "destination":"SOMEWHERE","to_bow":120,"to_stern":30,"to_port":0,"to_starboard":24}"#,
        );
        let expected = ShipReport {
            mmsi: 1,
            name: Some("EXAMPLE".into()),
            callsign: Some("EXMP1".into()),
            shiptype: Some(70),
            destination: Some("SOMEWHERE".into()),
            bow_stern: Some((120, 30)),
            port_starboard: Some((0, 24)),
            ..ShipReport::default()
        };
        assert_eq!(report, expected);
    }

    #[test]
    fn type_19_has_a_position_and_details() {
        let report = ship(r#"{"type":19,"mmsi":1,"lat":1,"lon":2,"shipname":"BOTH"}"#);
        assert!(report.position.is_some());
        assert_eq!(report.name.as_deref(), Some("BOTH"));
    }

    #[test]
    fn unknown_and_bad_values_are_left_out() {
        let nothing = ShipReport {
            mmsi: 1,
            ..ShipReport::default()
        };
        for fields in [
            // AIS's own values for "unknown".
            r#""lat":91,"lon":181,"speed":102.3,"course":360,"heading":511,"status":15"#,
            r#""shiptype":0,"to_bow":0,"to_stern":0,"to_port":0,"to_starboard":0"#,
            r#""shipname":"  ","callsign":"","destination":"@@@@""#,
            // Things that AIS-catcher should never send.
            r#""lat":1,"speed":-1,"course":"north","heading":null,"status":[]"#,
            r#""shipname":7,"to_bow":10,"to_port":-4,"to_starboard":9,"shiptype":1e300"#,
        ] {
            assert_eq!(ship(&format!(r#"{{"type":1,"mmsi":1,{fields}}}"#)), nothing);
        }
    }

    #[test]
    fn cleans_up_text() {
        let name = |name: &str| ship(&format!(r#"{{"type":5,"mmsi":1,"shipname":"{name}"}}"#)).name;
        assert_eq!(name("  TWO WORDS   ").unwrap(), "TWO WORDS");
        assert_eq!(name("SHORT@@@@@").unwrap(), "SHORT");
        assert_eq!(name(r"A\n\u0000B").unwrap(), "AB");
        assert_eq!(name(&"é".repeat(5000)).unwrap(), "é".repeat(20));
    }

    #[test]
    fn reads_the_time() {
        for kind in [4, 11] {
            let json =
                format!(r#"{{"type":{kind},"mmsi":2350001,"timestamp":"2026-01-01T00:00:10Z"}}"#);
            let expected = Timestamp::from_second(1_767_225_610).unwrap();
            assert_eq!(parse(&json).unwrap(), Some(Message::Time(expected)));
        }
        let unknown = r#"{"type":4,"mmsi":2350001,"timestamp":"0000-00-00T24:60:60Z"}"#;
        assert_eq!(parse(unknown).unwrap(), None);
        assert_eq!(parse(r#"{"type":4,"mmsi":2350001}"#).unwrap(), None);
    }

    #[test]
    fn ignores_other_types() {
        for kind in [0, 6, 8, 9, 21, 27, 28, 999] {
            let json = format!(r#"{{"type":{kind},"mmsi":1,"lat":1,"lon":1}}"#);
            assert_eq!(parse(&json).unwrap(), None);
        }
    }

    #[test]
    fn malformed_messages_are_errors() {
        let good = r#"{"type":5,"mmsi":235000001,"shipname":"É","to_bow":1}"#;
        // Cut short at every point.
        for (end, _) in good.char_indices() {
            assert!(parse(&good[..end]).is_err());
        }
        let deep = "[".repeat(100_000);
        for bad in [
            "null",
            "7",
            "[]",
            "{}",
            "not json",
            deep.as_str(),
            r#"{"type":"1","mmsi":1}"#,
            r#"{"type":-1,"mmsi":1}"#,
            r#"{"type":1}"#,
            r#"{"type":1,"mmsi":"235000001"}"#,
            r#"{"type":1,"mmsi":-5}"#,
            r#"{"type":1,"mmsi":1000000000}"#,
            r#"{"type":1,"mmsi":1,"lat":1e999}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad:.50}");
        }
    }
}
