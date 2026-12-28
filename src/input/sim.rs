//! Made-up ships, described by a scenario file.
//!
//! The same scenario always produces the same messages. They use
//! AIS-catcher's JSON, so the app parses them like real ones.

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{InputError, MessageInput, MessageSink};
use crate::clock::Clock;

/// Unix time at which every scenario starts: 2026-01-01 00:00 UTC.
const START_UNIX_TIME: f64 = 1_767_225_600.0;
/// Class A ships send their details this often. We use it for Class B too.
const DETAILS_INTERVAL_S: f64 = 360.0;
const METRES_PER_DEGREE: f64 = 111_320.0;
const METRES_PER_SECOND_PER_KNOT: f64 = 1852.0 / 3600.0;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Varies the timing and the small position errors.
    #[serde(default)]
    pub seed: u64,
    pub duration_min: f64,
    #[serde(rename = "ship")]
    pub ships: Vec<Ship>,
    /// Messages to send exactly as written, for testing odd ones.
    #[serde(default)]
    pub raw: Vec<Raw>,
    /// Times when nothing is received, as if the antenna were unplugged.
    #[serde(default)]
    pub silence: Vec<Silence>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Silence {
    pub from_min: f64,
    pub to_min: f64,
}

impl Silence {
    fn contains(&self, seconds: f64) -> bool {
        (self.from_min * 60.0..self.to_min * 60.0).contains(&seconds)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Raw {
    pub at_min: f64,
    /// Can be anything, not just JSON.
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ship {
    pub mmsi: u32,
    pub class: Class,
    pub name: Option<String>,
    pub callsign: Option<String>,
    /// AIS ship type number, such as 70 for cargo.
    pub shiptype: Option<u8>,
    /// Class A only.
    pub destination: Option<String>,
    pub size: Option<ShipSize>,
    /// Which way it points while moored. Class A only: like most real Class B
    /// ships, ours never send a heading.
    #[serde(default)]
    pub moored_heading: u16,
    /// When it is first heard.
    #[serde(default)]
    pub start_min: f64,
    /// How long after that it first sends its name and other details.
    #[serde(default)]
    pub details_after_min: f64,
    /// It is no longer heard after the last point. A ship with only one point
    /// stays there, moored.
    pub route: Vec<Waypoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum Class {
    A,
    B,
}

/// Distances from the GPS antenna, in metres.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShipSize {
    pub to_bow: u16,
    pub to_stern: u16,
    pub to_port: u16,
    pub to_starboard: u16,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waypoint {
    pub lat: f64,
    pub lon: f64,
    /// Speed from here to the next point. Not used on the last point.
    #[serde(default)]
    pub knots: f64,
    /// How long it stays here, moored, before leaving. Not used on the last
    /// point.
    #[serde(default)]
    pub wait_min: f64,
}

/// Where a ship is and what it is doing.
struct Motion {
    lat: f64,
    lon: f64,
    knots: f64,
    course: f64,
}

impl Scenario {
    pub fn load(path: &Path) -> Result<Self, String> {
        std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| Self::parse(&text))
            .map_err(|e| format!("can't use scenario {}: {e}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let scenario: Self = toml::from_str(text).map_err(|e| format!("\n{e}"))?;
        // Written so that NaN fails too.
        if !(0.0..=100_000.0).contains(&scenario.duration_min) {
            return Err("duration_min must be between 0 and 100000".into());
        }
        for ship in &scenario.ships {
            ship.validate()
                .map_err(|e| format!("ship {}: {e}", ship.mmsi))?;
        }
        for (i, raw) in scenario.raw.iter().enumerate() {
            check_minutes("at_min", raw.at_min).map_err(|e| format!("raw {}: {e}", i + 1))?;
        }
        for (i, silence) in scenario.silence.iter().enumerate() {
            check_minutes("from_min", silence.from_min)
                .and_then(|()| check_minutes("to_min", silence.to_min))
                .map_err(|e| format!("silence {}: {e}", i + 1))?;
            if silence.from_min >= silence.to_min {
                return Err(format!("silence {}: it ends before it starts", i + 1));
            }
        }
        Ok(scenario)
    }

    /// Every message, with the time it is received, in order.
    pub fn messages(&self) -> Vec<(Duration, String)> {
        let end = self.duration_min * 60.0;
        let mut messages: Vec<(f64, String)> = self
            .ships
            .iter()
            .flat_map(|ship| ship.messages(self.seed, end))
            .map(|(time, message)| (time, message.to_string()))
            .collect();
        let raw = self.raw.iter().map(|raw| (raw.at_min * 60.0, &raw.text));
        messages.extend(
            raw.filter(|(time, _)| *time < end)
                .map(|(time, text)| (time, text.clone())),
        );
        // Ships carry on in silence, so they have moved when we hear them again.
        messages.retain(|(time, _)| !self.silence.iter().any(|s| s.contains(*time)));
        messages.sort_by(|a, b| a.0.total_cmp(&b.0));
        messages
            .into_iter()
            .map(|(time, message)| (Duration::from_secs_f64(time), message))
            .collect()
    }
}

impl Ship {
    fn validate(&self) -> Result<(), String> {
        if self.route.is_empty() {
            return Err("route needs at least 1 point".into());
        }
        check_minutes("start_min", self.start_min)?;
        check_minutes("details_after_min", self.details_after_min)?;
        for (i, point) in self.route.iter().enumerate() {
            let n = i + 1;
            // Close to the poles, longitude is too squashed for our sums.
            if !(-85.0..=85.0).contains(&point.lat) || !(-180.0..=180.0).contains(&point.lon) {
                return Err(format!("route point {n} is out of range"));
            }
            if n < self.route.len() && !(0.1..=102.2).contains(&point.knots) {
                return Err(format!("route point {n} needs knots from 0.1 to 102.2"));
            }
            check_minutes("wait_min", point.wait_min)
                .map_err(|e| format!("route point {n}: {e}"))?;
        }
        Ok(())
    }

    fn messages(&self, seed: u64, end: f64) -> Vec<(f64, Value)> {
        // Seeded per ship, so that editing one doesn't change the others.
        let mut random = Random(seed ^ (u64::from(self.mmsi) << 32));
        let start = self.start_min * 60.0;
        let mut messages = Vec::new();

        let mut time = start + random.between(0.0, 5.0);
        while time < end
            && let Some(motion) = self.motion(time - start)
        {
            messages.push((time, self.position_message(time, &motion, &mut random)));
            time += self.position_interval(motion.knots) * random.between(0.9, 1.1);
        }

        let first_details = start + self.details_after_min * 60.0;
        let mut time = first_details + random.between(0.0, DETAILS_INTERVAL_S);
        while time < end && self.motion(time - start).is_some() {
            messages.extend(self.details(time).into_iter().map(|m| (time, m)));
            time += DETAILS_INTERVAL_S;
        }
        messages
    }

    /// Where the ship is `elapsed` seconds after it starts, or `None` once it
    /// has finished its route.
    fn motion(&self, mut elapsed: f64) -> Option<Motion> {
        let moored_at = |point: Waypoint| {
            Some(Motion {
                lat: point.lat,
                lon: point.lon,
                knots: 0.0,
                course: 0.0,
            })
        };
        if let [mooring] = self.route[..] {
            return moored_at(mooring);
        }
        for leg in self.route.windows(2) {
            let (from, to) = (leg[0], leg[1]);
            if elapsed < from.wait_min * 60.0 {
                return moored_at(from);
            }
            elapsed -= from.wait_min * 60.0;
            let squash = ((from.lat + to.lat) / 2.0).to_radians().cos();
            let north = (to.lat - from.lat) * METRES_PER_DEGREE;
            let east = (to.lon - from.lon) * METRES_PER_DEGREE * squash;
            let duration = north.hypot(east) / (from.knots * METRES_PER_SECOND_PER_KNOT);
            if elapsed < duration {
                let part = elapsed / duration;
                return Some(Motion {
                    lat: from.lat + (to.lat - from.lat) * part,
                    lon: from.lon + (to.lon - from.lon) * part,
                    knots: from.knots,
                    course: east.atan2(north).to_degrees().rem_euclid(360.0),
                });
            }
            elapsed -= duration;
        }
        None
    }

    /// Seconds between position reports, close to what the AIS standard asks.
    fn position_interval(&self, knots: f64) -> f64 {
        match self.class {
            Class::A if knots <= 0.0 => 180.0,
            Class::A if knots <= 14.0 => 10.0,
            Class::A if knots <= 23.0 => 6.0,
            Class::A => 2.0,
            Class::B if knots <= 2.0 => 180.0,
            Class::B => 30.0,
        }
    }

    fn position_message(&self, time: f64, motion: &Motion, random: &mut Random) -> Value {
        // Up to 5 m of GPS error.
        let error = 5.0 / METRES_PER_DEGREE;
        let moving = motion.knots > 0.0;
        let knots = if moving {
            (motion.knots + random.between(-0.2, 0.2)).max(0.0)
        } else {
            0.0
        };
        let mut message = self.message(if self.class == Class::A { 1 } else { 18 }, time);
        if self.class == Class::A {
            message.insert("status".into(), json!(if moving { 0 } else { 5 }));
        }
        let lat = motion.lat + random.between(-error, error);
        let lon = motion.lon + random.between(-error, error);
        message.insert("lat".into(), json!(round(lat, 6)));
        message.insert("lon".into(), json!(round(lon, 6)));
        message.insert("speed".into(), json!(round(knots, 1)));
        // 360 means "not available".
        message.insert("course".into(), json!(round(motion.course, 1) % 360.0));
        if self.class == Class::A {
            let heading = if moving {
                motion.course.round() as u16
            } else {
                self.moored_heading
            };
            message.insert("heading".into(), json!(heading % 360));
        }
        message.into()
    }

    /// Name and other details: one message for Class A, two for Class B.
    fn details(&self, time: f64) -> Vec<Value> {
        let name = ("shipname", self.name.as_ref().map(|v| json!(v)));
        let mut rest = vec![
            ("callsign", self.callsign.as_ref().map(|v| json!(v))),
            ("shiptype", self.shiptype.map(|v| json!(v))),
        ];
        if let Some(size) = self.size {
            rest.extend([
                ("to_bow", Some(json!(size.to_bow))),
                ("to_stern", Some(json!(size.to_stern))),
                ("to_port", Some(json!(size.to_port))),
                ("to_starboard", Some(json!(size.to_starboard))),
            ]);
        }
        let with = |kind, fields: Vec<(&str, Option<Value>)>| {
            let mut message = self.message(kind, time);
            message.extend(
                fields
                    .into_iter()
                    .filter_map(|(key, value)| Some((key.to_owned(), value?))),
            );
            Value::from(message)
        };
        match self.class {
            Class::A => {
                rest.push(name);
                rest.push(("destination", self.destination.as_ref().map(|v| json!(v))));
                vec![with(5, rest)]
            }
            Class::B => {
                rest.push(("partno", Some(json!(1))));
                vec![
                    with(24, vec![("partno", Some(json!(0))), name]),
                    with(24, rest),
                ]
            }
        }
    }

    /// The fields that every message has.
    fn message(&self, kind: u8, time: f64) -> Map<String, Value> {
        let Value::Object(message) = json!({
            "class": "AIS",
            "device": "AIS-catcher",
            "rxuxtime": round(START_UNIX_TIME + time, 3),
            "type": kind,
            "mmsi": self.mmsi,
        }) else {
            unreachable!("it is an object")
        };
        message
    }
}

fn check_minutes(name: &str, value: f64) -> Result<(), String> {
    // Written so that NaN fails too.
    if (0.0..=100_000.0).contains(&value) {
        Ok(())
    } else {
        Err(format!("{name} must be between 0 and 100000"))
    }
}

fn round(value: f64, decimals: i32) -> f64 {
    let scale = 10_f64.powi(decimals);
    (value * scale).round() / scale
}

/// The SplitMix64 generator. Written out here so that a library update can't
/// change what a scenario produces.
struct Random(u64);

impl Random {
    fn between(&mut self, low: f64, high: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        low + (high - low) * (z >> 11) as f64 / (1_u64 << 53) as f64
    }
}

pub struct SimInput {
    messages: Vec<(Duration, String)>,
    end: Duration,
}

impl SimInput {
    pub fn new(scenario: &Scenario) -> Self {
        Self {
            messages: scenario.messages(),
            end: Duration::from_secs_f64(scenario.duration_min * 60.0),
        }
    }
}

impl MessageInput for SimInput {
    fn run(self: Box<Self>, clock: &Clock, sink: &MessageSink) -> Result<(), InputError> {
        let start = clock.now();
        for (time, message) in self.messages {
            clock.sleep_until(start + time);
            sink.send(message)?;
        }
        // It may end in silence.
        clock.sleep_until(start + self.end);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const PASSING_SHIP: &str = include_str!("../../scenarios/passing-ship.toml");

    fn passing_ship() -> Vec<(Duration, Value)> {
        Scenario::parse(PASSING_SHIP)
            .unwrap()
            .messages()
            .into_iter()
            .map(|(time, text)| (time, serde_json::from_str(&text).unwrap()))
            .collect()
    }

    fn of_type(messages: &[(Duration, Value)], kind: u8) -> Vec<&Value> {
        messages
            .iter()
            .map(|(_, message)| message)
            .filter(|message| message["type"] == kind)
            .collect()
    }

    #[test]
    fn same_scenario_gives_same_messages() {
        let mut scenario = Scenario::parse(PASSING_SHIP).unwrap();
        let messages = scenario.messages();
        assert_eq!(messages, scenario.messages());
        assert!(messages.is_sorted_by_key(|(time, _)| *time));
        scenario.seed += 1;
        assert_ne!(messages, scenario.messages());
    }

    #[test]
    fn passing_ship_crosses_the_example_geofence() {
        let config: Config = toml::from_str(include_str!("../../config.example.toml")).unwrap();
        // The example geofence is a rectangle.
        let points = &config.geofence.points;
        let inside = |message: &Value| {
            let within = |key: &str, values: Vec<f64>| {
                let value = message[key].as_f64().unwrap();
                values.iter().any(|v| *v < value) && values.iter().any(|v| *v > value)
            };
            within("lat", points.iter().map(|p| p.lat).collect())
                && within("lon", points.iter().map(|p| p.lon).collect())
        };
        let messages = passing_ship();
        let mut visits: Vec<bool> = of_type(&messages, 1).into_iter().map(inside).collect();
        visits.dedup();
        assert_eq!(visits, [false, true, false]);
        assert!(!of_type(&messages, 18).into_iter().any(inside));
    }

    #[test]
    fn ship_moves_at_the_speed_it_reports() {
        let messages = passing_ship();
        let positions: Vec<_> = messages.iter().filter(|(_, m)| m["type"] == 1).collect();
        let ((t0, first), (t1, last)) = (positions[0], positions[positions.len() - 1]);
        let metres = (last["lon"].as_f64().unwrap() - first["lon"].as_f64().unwrap())
            * METRES_PER_DEGREE
            * 40.015_f64.to_radians().cos();
        let knots = metres / (*t1 - *t0).as_secs_f64() / METRES_PER_SECOND_PER_KNOT;
        assert!((knots - 12.0).abs() < 0.1, "{knots}");
        assert_eq!(first["course"], 90.0);
        assert!((first["speed"].as_f64().unwrap() - 12.0).abs() <= 0.2);
    }

    #[test]
    fn details_match_the_class() {
        let messages = passing_ship();
        let class_a = of_type(&messages, 5)[0];
        assert_eq!(class_a["shipname"], "EXAMPLE TRADER");
        assert_eq!(class_a["to_bow"], 120);
        let class_b = of_type(&messages, 24);
        assert_eq!(
            (&class_b[0]["partno"], &class_b[1]["partno"]),
            (&json!(0), &json!(1))
        );
        assert!(class_b[0].get("callsign").is_none());
        assert!(class_b[1].get("shipname").is_none());
    }

    #[test]
    fn waits_before_leaving_and_sends_details_late() {
        let scenario = r#"
            duration_min = 60
            [[ship]]
            mmsi = 1
            class = "A"
            name = "LATE"
            details_after_min = 20
            route = [
                { lat = 40, lon = -40, knots = 6, wait_min = 30 },
                { lat = 40.1, lon = -40 },
            ]
            [[raw]]
            at_min = 10
            text = "not JSON"
            [[raw]]
            at_min = 61
            text = "after the end"
        "#;
        let messages = Scenario::parse(scenario).unwrap().messages();
        let minutes = |time: Duration| time.as_secs_f64() / 60.0;
        let mut raw = 0;
        for (time, text) in messages {
            let Ok(message) = serde_json::from_str::<Value>(&text) else {
                assert_eq!((minutes(time), text.as_str()), (10.0, "not JSON"));
                raw += 1;
                continue;
            };
            if message["type"] == 5 {
                assert!(minutes(time) >= 20.0);
            } else {
                let moving = message["speed"].as_f64().unwrap() > 0.0;
                assert_eq!(moving, minutes(time) >= 30.0);
            }
        }
        assert_eq!(raw, 1);
    }

    #[test]
    fn silence_drops_messages() {
        let mut scenario = Scenario::parse(PASSING_SHIP).unwrap();
        let all = scenario.messages();
        let (from_min, to_min) = (5.0, 10.0);
        scenario.silence = vec![Silence { from_min, to_min }];
        let heard = scenario.messages();
        let quiet = |time: &Duration| (300..600).contains(&time.as_secs());
        assert!(all.iter().any(|(time, _)| quiet(time)));
        // The others are exactly the same as without it.
        let others = all.into_iter().filter(|(time, _)| !quiet(time));
        assert_eq!(heard, others.collect::<Vec<_>>());
    }

    #[test]
    fn rejects_bad_scenarios() {
        let ship = "duration_min = 1\n[[ship]]\nmmsi = 1\nclass = \"A\"\n";
        let error = |route: &str| Scenario::parse(&format!("{ship}route = {route}")).unwrap_err();
        assert!(error("[]").contains("ship 1: route needs"));
        let stopped = "[{ lat = 1, lon = 1 }, { lat = 2, lon = 1 }]";
        assert!(error(stopped).contains("route point 1 needs knots"));
        assert!(error("[{ lat = 99, lon = 1 }]").contains("out of range"));
        let wait = "[{ lat = 1, lon = 1, knots = 1, wait_min = -1 }, { lat = 2, lon = 1 }]";
        assert!(error(wait).contains("route point 1: wait_min"));
        let raw = "[{ lat = 1, lon = 1 }]\n[[raw]]\nat_min = nan\ntext = \"\"";
        assert!(error(raw).contains("raw 1: at_min"));
        let silence = "[{ lat = 1, lon = 1 }]\n[[silence]]\nfrom_min = 2\nto_min = 1";
        assert!(error(silence).contains("silence 1: it ends before"));
    }
}
