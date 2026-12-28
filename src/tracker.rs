//! What we know about nearby ships, and when they enter the geofence.
//!
//! This is pure logic. The caller passes in the app time, so the same messages
//! at the same times always give the same result.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use jiff::Timestamp;

use crate::config::{Geofence, Position};
use crate::message::{Message, ShipReport};

/// Forget a ship when it hasn't been heard for this long.
pub const FORGET_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// When there are more ships than this, forget the ones heard longest ago.
pub const MAX_SHIPS: usize = 1000;
/// Slower than this is moored or anchored.
pub const MOVING_KNOTS: f64 = 0.5;
/// After an entry, a ship must be outside or stopped for this long before it
/// can cause another.
pub const REENTRY_GAP: Duration = Duration::from_secs(2 * 60);

/// A ship started moving through the geofence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeofenceEntry {
    pub mmsi: u32,
}

/// Everything we have heard from one ship.
#[derive(Debug, Clone)]
pub struct Ship {
    /// The latest value of each field, from any message.
    pub report: ShipReport,
    /// App time of the last message.
    pub last_heard: Duration,
    /// App time of the last message with a position.
    pub last_position: Option<Duration>,
    presence: Presence,
}

/// Whether a ship is moving inside the geofence.
#[derive(Debug, Clone, Copy)]
enum Presence {
    /// It hasn't been since we first heard it.
    Never,
    Now,
    /// It was, but has been outside or stopped since this time.
    Until(Duration),
}

/// Where the GPS antenna is, in metres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Antenna {
    pub from_bow: u16,
    pub from_port: u16,
}

impl Ship {
    pub fn mmsi(&self) -> u32 {
        self.report.mmsi
    }

    /// The name, or the MMSI until we hear a name.
    pub fn label(&self) -> String {
        let name = self.report.name.clone();
        name.unwrap_or_else(|| format!("{:09}", self.mmsi()))
    }

    /// Metres.
    pub fn length(&self) -> Option<u16> {
        self.report.bow_stern.map(|(bow, stern)| bow + stern)
    }

    /// Metres.
    pub fn beam(&self) -> Option<u16> {
        self.report.port_starboard.map(|(port, side)| port + side)
    }

    pub fn antenna(&self) -> Option<Antenna> {
        let ((from_bow, _), (from_port, _)) =
            self.report.bow_stern.zip(self.report.port_starboard)?;
        // This is how a ship says that it only knows its size.
        let unknown = from_bow == 0 && from_port == 0;
        (!unknown).then_some(Antenna {
            from_bow,
            from_port,
        })
    }

    /// How many of the details that rarely change we know, such as the name.
    pub fn known_details(&self) -> usize {
        let report = &self.report;
        [
            report.name.is_some(),
            report.callsign.is_some(),
            report.shiptype.is_some(),
            report.destination.is_some(),
            report.bow_stern.is_some(),
            report.port_starboard.is_some(),
        ]
        .into_iter()
        .filter(|known| *known)
        .count()
    }

    /// Time since the last message.
    pub fn age(&self, now: Duration) -> Duration {
        now.saturating_sub(self.last_heard)
    }

    /// Adds what a message says. What it leaves out stays as it was.
    fn merge(&mut self, new: ShipReport) {
        fn update<T>(old: &mut Option<T>, new: Option<T>) {
            if new.is_some() {
                *old = new;
            }
        }
        // Lists every field, so that a new one can't be forgotten here.
        let ShipReport {
            mmsi: _,
            position,
            speed,
            course,
            heading,
            status,
            name,
            callsign,
            shiptype,
            destination,
            bow_stern,
            port_starboard,
        } = new;
        let old = &mut self.report;
        update(&mut old.position, position);
        update(&mut old.speed, speed);
        update(&mut old.course, course);
        update(&mut old.heading, heading);
        update(&mut old.status, status);
        update(&mut old.name, name);
        update(&mut old.callsign, callsign);
        update(&mut old.shiptype, shiptype);
        update(&mut old.destination, destination);
        update(&mut old.bow_stern, bow_stern);
        update(&mut old.port_starboard, port_starboard);
    }

    /// Notes whether the ship is moving inside the geofence. Returns true if
    /// that is an entry.
    fn update_presence(&mut self, present: bool, now: Duration) -> bool {
        match (self.presence, present) {
            (Presence::Never, true) => {
                self.presence = Presence::Now;
                true
            }
            (Presence::Until(since), true) => {
                self.presence = Presence::Now;
                now.saturating_sub(since) >= REENTRY_GAP
            }
            (Presence::Now, false) => {
                self.presence = Presence::Until(now);
                false
            }
            (Presence::Now, true) | (Presence::Never | Presence::Until(_), false) => false,
        }
    }
}

pub struct Tracker {
    geofence: Geofence,
    ships: HashMap<u32, Ship>,
    /// The last UTC time we heard, and the app time when we did.
    utc: Option<(Timestamp, Duration)>,
}

impl Tracker {
    pub fn new(geofence: Geofence) -> Self {
        Self {
            geofence,
            ships: HashMap::new(),
            utc: None,
        }
    }

    /// Takes in one message, received at app time `now`.
    pub fn apply(&mut self, message: Message, now: Duration) -> Option<GeofenceEntry> {
        self.ships.retain(|_, ship| ship.age(now) < FORGET_AFTER);
        match message {
            Message::Time(utc) => {
                self.utc = Some((utc, now));
                None
            }
            Message::Ship(report) if is_ship(report.mmsi) => self.apply_report(report, now),
            Message::Ship(_) => None,
        }
    }

    fn apply_report(&mut self, report: ShipReport, now: Duration) -> Option<GeofenceEntry> {
        let mmsi = report.mmsi;
        if self.ships.len() >= MAX_SHIPS && !self.ships.contains_key(&mmsi) {
            let oldest = self.ships.values().min_by_key(|s| (s.last_heard, s.mmsi()));
            if let Some(oldest) = oldest.map(Ship::mmsi) {
                self.ships.remove(&oldest);
            }
        }
        let ship = self.ships.entry(mmsi).or_insert_with(|| Ship {
            report: ShipReport {
                mmsi,
                ..ShipReport::default()
            },
            last_heard: now,
            last_position: None,
            presence: Presence::Never,
        });
        let position = report.position;
        ship.merge(report);
        ship.last_heard = now;

        // Without a new position, we don't know where it is now.
        let position = position?;
        ship.last_position = Some(now);
        // If it never says its speed, show it rather than miss it.
        let moving = ship.report.speed.is_none_or(|knots| knots >= MOVING_KNOTS);
        let present = moving && is_inside(&self.geofence, position);
        ship.update_presence(present, now)
            .then_some(GeofenceEntry { mmsi })
    }

    /// The ships heard in the last 24 hours, latest first.
    pub fn ships(&self, now: Duration) -> Vec<&Ship> {
        let current = self.ships.values().filter(|s| s.age(now) < FORGET_AFTER);
        let mut ships: Vec<&Ship> = current.collect();
        ships.sort_by_key(|ship| (Reverse(ship.last_heard), ship.mmsi()));
        ships
    }

    pub fn ship(&self, mmsi: u32, now: Duration) -> Option<&Ship> {
        let ship = self.ships.get(&mmsi)?;
        (ship.age(now) < FORGET_AFTER).then_some(ship)
    }

    /// The real time, if we have ever heard it.
    pub fn utc(&self, now: Duration) -> Option<Timestamp> {
        let (utc, heard) = self.utc?;
        utc.checked_add(now.saturating_sub(heard)).ok()
    }
}

/// Whether an MMSI can belong to a ship. Other things sometimes send the same
/// message types as ships, and their MMSIs start with fixed digits.
fn is_ship(mmsi: u32) -> bool {
    !matches!(
        mmsi,
        // Base stations: 00.
        0..=9_999_999
        // Search and rescue aircraft: 111.
        | 111_000_000..=111_999_999
        // Emergency beacons: 97.
        | 970_000_000..=979_999_999
        // Navigation aids: 99.
        | 990_000_000..
    )
}

/// Counts the edges that a line going east from `position` crosses. It is odd
/// if we start inside. Doesn't support geofences across the 180° meridian.
fn is_inside(geofence: &Geofence, position: Position) -> bool {
    let points = &geofence.points;
    let mut inside = false;
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        if (a.lat > position.lat) != (b.lat > position.lat) {
            let part = (position.lat - a.lat) / (b.lat - a.lat);
            if position.lon < a.lon + part * (b.lon - a.lon) {
                inside = !inside;
            }
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    const MMSI: u32 = 235_000_001;
    const INSIDE: (f64, f64) = (40.5, -39.5);
    const OUTSIDE: (f64, f64) = (41.5, -39.5);

    fn fence(points: &[(f64, f64)]) -> Geofence {
        let points = points.iter().map(|&(lat, lon)| Position { lat, lon });
        Geofence {
            points: points.collect(),
        }
    }

    /// A tracker with a square geofence, and shorthand for sending messages.
    struct Test(Tracker);

    impl Test {
        fn new() -> Self {
            let corners = [(40.0, -40.0), (41.0, -40.0), (41.0, -39.0), (40.0, -39.0)];
            Self(Tracker::new(fence(&corners)))
        }

        fn send(&mut self, second: u64, report: ShipReport) -> bool {
            let mmsi = report.mmsi;
            let entry = self.0.apply(Message::Ship(report), secs(second));
            assert!(entry.is_none_or(|entry| entry == GeofenceEntry { mmsi }));
            entry.is_some()
        }

        /// Sends a position from `MMSI`. Returns whether it was an entry.
        fn at(&mut self, second: u64, place: (f64, f64), knots: f64) -> bool {
            self.send(second, position(place, Some(knots)))
        }

        fn ship(&self, second: u64) -> &Ship {
            self.0.ship(MMSI, secs(second)).unwrap()
        }
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn position((lat, lon): (f64, f64), speed: Option<f64>) -> ShipReport {
        ShipReport {
            mmsi: MMSI,
            position: Some(Position { lat, lon }),
            speed,
            ..ShipReport::default()
        }
    }

    fn from(mmsi: u32) -> ShipReport {
        ShipReport {
            mmsi,
            ..ShipReport::default()
        }
    }

    fn json(text: &str) -> ShipReport {
        match crate::message::parse(text) {
            Ok(Some(Message::Ship(report))) => report,
            other => panic!("expected a ship, got {other:?}"),
        }
    }

    #[test]
    fn merges_position_and_details() {
        let mut test = Test::new();
        test.at(0, OUTSIDE, 9.0);
        assert_eq!(test.ship(0).label(), "235000001");
        let details = r#"{"type":5,"mmsi":235000001,"shipname":"EXAMPLE","callsign":"EXMP1",
            "shiptype":70,"destination":"EAST","to_bow":9,"to_stern":3,"to_port":2,"to_starboard":1}"#;
        test.send(10, json(details));
        test.at(20, INSIDE, 8.0);

        let ship = test.ship(20);
        assert_eq!(ship.label(), "EXAMPLE");
        assert_eq!(ship.report.callsign.as_deref(), Some("EXMP1"));
        assert_eq!(ship.report.destination.as_deref(), Some("EAST"));
        assert_eq!(ship.report.speed, Some(8.0));
        assert_eq!(ship.report.position.unwrap().lat, INSIDE.0);
        assert_eq!((ship.length(), ship.beam()), (Some(12), Some(3)));
        assert_eq!(test.0.ships(secs(20)).len(), 1);
    }

    #[test]
    fn missing_fields_erase_nothing() {
        let mut test = Test::new();
        let full = r#"{"type":19,"mmsi":235000001,"lat":40.5,"lon":-39.5,"speed":5,"course":10,
            "heading":20,"status":0,"shipname":"KEPT","callsign":"KEPT1","shiptype":36,
            "destination":"KEPT","to_bow":9,"to_stern":3,"to_port":2,"to_starboard":1}"#;
        test.send(0, json(full));
        let before = test.ship(0).report.clone();
        test.send(10, from(MMSI));
        let blank = r#"{"type":5,"mmsi":235000001,"shipname":"   ","callsign":"","shiptype":0,
            "destination":"","to_bow":0,"to_stern":0,"to_port":0,"to_starboard":0}"#;
        test.send(20, json(blank));

        let ship = test.ship(20);
        assert_eq!(ship.report, before);
        // The position isn't as fresh as the ship.
        assert_eq!(ship.last_heard, secs(20));
        assert_eq!(ship.last_position, Some(secs(0)));
    }

    #[test]
    fn merges_type_24_parts_in_either_order() {
        let a = r#"{"type":24,"mmsi":235000001,"partno":0,"shipname":"YACHT"}"#;
        let b = r#"{"type":24,"mmsi":235000001,"partno":1,"callsign":"EXMP2","shiptype":36,
            "to_bow":8,"to_stern":4,"to_port":2,"to_starboard":2}"#;
        for parts in [[a, b], [b, a]] {
            let mut test = Test::new();
            test.send(0, json(parts[0]));
            test.send(1, json(parts[1]));
            let ship = test.ship(1);
            assert_eq!(ship.label(), "YACHT");
            assert_eq!(ship.report.callsign.as_deref(), Some("EXMP2"));
            assert_eq!(ship.report.shiptype, Some(36));
            assert_eq!(ship.length(), Some(12));
        }
    }

    #[test]
    fn size_and_antenna() {
        let sized = |bow_stern, port_starboard| {
            let mut test = Test::new();
            let report = ShipReport {
                bow_stern,
                port_starboard,
                ..from(MMSI)
            };
            test.send(0, report);
            let ship = test.ship(0);
            let antenna = ship.antenna().map(|a| (a.from_bow, a.from_port));
            (ship.length(), ship.beam(), antenna)
        };
        let all = sized(Some((120, 30)), Some((14, 10)));
        assert_eq!(all, (Some(150), Some(24), Some((120, 14))));
        // An antenna right at the bow, or on the port side, is possible...
        let at_bow = sized(Some((0, 150)), Some((14, 10)));
        assert_eq!(at_bow, (Some(150), Some(24), Some((0, 14))));
        // ...but both together mean unknown.
        let no_antenna = sized(Some((0, 150)), Some((0, 24)));
        assert_eq!(no_antenna, (Some(150), Some(24), None));
        assert_eq!(sized(Some((120, 30)), None), (Some(150), None, None));
        assert_eq!(sized(None, None), (None, None, None));
    }

    #[test]
    fn only_tracks_ships() {
        let mut test = Test::new();
        for mmsi in [
            0,
            2_350_001,
            111_235_001,
            970_123_456,
            992_351_001,
            999_999_999,
        ] {
            test.send(0, from(mmsi));
        }
        assert!(test.0.ships(secs(0)).is_empty());
        // The last two are a handheld radio and a ship's boat.
        for mmsi in [235_000_001, 823_500_001, 982_350_001] {
            test.send(0, from(mmsi));
        }
        assert_eq!(test.0.ships(secs(0)).len(), 3);
    }

    #[test]
    fn lists_latest_first() {
        let mut test = Test::new();
        for (second, mmsi) in [(0, 200_000_003), (1, 200_000_002), (1, 200_000_001)] {
            test.send(second, from(mmsi));
        }
        test.send(2, from(200_000_003));
        let ships = test.0.ships(secs(5));
        let order: Vec<_> = ships.iter().map(|s| s.mmsi() % 10).collect();
        assert_eq!(order, [3, 1, 2]);
        assert_eq!(ships[0].age(secs(5)), secs(3));
    }

    #[test]
    fn forgets_ships_after_24_hours() {
        const DAY: u64 = 24 * 60 * 60;
        let mut test = Test::new();
        assert!(test.at(0, INSIDE, 9.0));
        test.send(100, from(200_000_002));
        assert_eq!(test.0.ships(secs(DAY - 1)).len(), 2);
        // Queries leave it out even if no message has arrived since.
        assert_eq!(test.0.ships(secs(DAY)).len(), 1);
        assert!(test.0.ship(MMSI, secs(DAY)).is_none());
        // It starts again from nothing, so this is an entry.
        assert!(test.at(DAY, INSIDE, 9.0));
        // Any message clears the old ones out.
        test.at(DAY + 100, INSIDE, 9.0);
        assert_eq!(test.0.ships.len(), 1);
    }

    #[test]
    fn too_many_ships_drops_the_oldest() {
        let mut test = Test::new();
        let first = 200_000_000;
        let max = MAX_SHIPS as u32;
        for i in 0..max {
            test.send(u64::from(i), from(first + i));
        }
        let now = u64::from(max);
        // Already known, so nothing is dropped.
        test.send(now, from(first));
        assert_eq!(test.0.ships.len(), MAX_SHIPS);
        test.send(now, from(first + max));
        assert_eq!(test.0.ships.len(), MAX_SHIPS);
        assert!(test.0.ship(first, secs(now)).is_some());
        assert!(test.0.ship(first + 1, secs(now)).is_none());
        assert!(test.0.ship(first + max, secs(now)).is_some());
    }

    #[test]
    fn entering_is_one_event() {
        let mut test = Test::new();
        assert!(!test.at(0, OUTSIDE, 9.0));
        assert!(test.at(10, INSIDE, 9.0));
        assert!(!test.at(20, INSIDE, 9.0));
        assert!(!test.at(30, OUTSIDE, 9.0));
    }

    #[test]
    fn first_heard_inside_is_an_entry() {
        assert!(Test::new().at(0, INSIDE, 9.0));
    }

    #[test]
    fn jitter_at_the_edge_does_not_repeat() {
        let mut test = Test::new();
        assert!(test.at(0, INSIDE, 9.0));
        for i in 1..100 {
            assert!(!test.at(i * 20, OUTSIDE, 9.0));
            assert!(!test.at(i * 20 + 10, INSIDE, 9.0));
        }
    }

    #[test]
    fn can_enter_again_after_two_minutes_outside() {
        for (gap, enters) in [(119, false), (120, true)] {
            let mut test = Test::new();
            assert!(test.at(0, INSIDE, 9.0));
            assert!(!test.at(100, OUTSIDE, 9.0));
            assert!(!test.at(150, OUTSIDE, 9.0));
            assert_eq!(test.at(100 + gap, INSIDE, 9.0), enters);
            assert!(!test.at(110 + gap, INSIDE, 9.0));
        }
    }

    #[test]
    fn moored_ships_do_not_enter_until_they_move() {
        let mut test = Test::new();
        for i in 0..10 {
            assert!(!test.at(i * 180, INSIDE, 0.4));
        }
        assert!(test.at(1800, INSIDE, 0.5));
        assert!(!test.at(1810, INSIDE, 3.0));
    }

    #[test]
    fn stopping_inside_and_leaving_later_is_a_new_entry() {
        let mut test = Test::new();
        assert!(test.at(0, INSIDE, 9.0));
        // A brief stop isn't.
        assert!(!test.at(60, INSIDE, 0.0));
        assert!(!test.at(120, INSIDE, 1.0));
        assert!(!test.at(180, INSIDE, 0.0));
        assert!(!test.at(360, INSIDE, 0.0));
        assert!(test.at(3600, INSIDE, 4.0));
    }

    #[test]
    fn entry_without_a_speed() {
        let mut test = Test::new();
        assert!(test.send(0, position(INSIDE, None)));
        // The last known speed counts.
        let mut test = Test::new();
        assert!(!test.at(0, OUTSIDE, 0.0));
        assert!(!test.send(10, position(INSIDE, None)));
    }

    #[test]
    fn details_alone_never_enter() {
        let mut test = Test::new();
        assert!(!test.at(0, INSIDE, 0.0));
        let speed_only = ShipReport {
            speed: Some(9.0),
            ..from(MMSI)
        };
        assert!(!test.send(10, speed_only));
    }

    #[test]
    fn geofence_can_have_any_shape() {
        // An L, with its missing corner in the north-east.
        let mut points = [
            (0.0, 0.0),
            (0.0, 4.0),
            (1.0, 4.0),
            (1.0, 1.0),
            (4.0, 1.0),
            (4.0, 0.0),
        ];
        for _ in 0..2 {
            let inside = |lat, lon| is_inside(&fence(&points), Position { lat, lon });
            assert!(inside(0.5, 0.5) && inside(0.5, 3.5) && inside(3.5, 0.5));
            // Level with a corner.
            assert!(inside(1.0, 0.5));
            assert!(!inside(2.0, 2.0) && !inside(1.0, -1.0) && !inside(4.0, -1.0));
            assert!(!inside(0.5, 5.0) && !inside(0.5, -1.0) && !inside(5.0, 0.5));
            // The order of the corners can go either way round.
            points.reverse();
        }
    }

    #[test]
    fn keeps_utc_running() {
        let mut test = Test::new();
        assert_eq!(test.0.utc(secs(5)), None);
        let start = Timestamp::from_second(1_767_225_600).unwrap();
        test.0.apply(Message::Time(start), secs(10));
        let later = test.0.utc(secs(70)).unwrap();
        assert_eq!(later.to_string(), "2026-01-01T00:01:00Z");
        assert!(test.0.ships(secs(70)).is_empty());
    }
}
