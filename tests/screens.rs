//! Compares each screen with an approved image in `tests/images`.
//!
//! After changing a screen on purpose, run
//! `UPDATE_IMAGES=1 cargo test --test screens` and look at what changed.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use shipposting::coast::CoastMap;
use shipposting::config::Config;
use shipposting::frame::Frame;
use shipposting::input::sim::Scenario;
use shipposting::message;
use shipposting::output::png::save;
use shipposting::render::{MapSettings, Screen, Snapshot, draw};
use shipposting::tracker::Tracker;

const MINUTE: u64 = 60;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Draws a screen after these messages, at `now` seconds.
fn draw_after(screen: Screen, messages: &[(Duration, String)], now: u64) -> Frame {
    let config = Config::load(&root().join("config.example.toml")).unwrap();
    let map = MapSettings {
        coast: CoastMap::load(&config.map.unwrap()).unwrap(),
        home: config.home,
        geofence: config.geofence.clone(),
    };
    let now = Duration::from_secs(now);
    let mut tracker = Tracker::new(config.geofence);
    let mut entered = None;
    let mut last_message = None;
    for (time, text) in messages.iter().filter(|(time, _)| *time <= now) {
        // Some are malformed on purpose.
        let Ok(message) = message::parse(text) else {
            continue;
        };
        last_message = Some(*time);
        if let Some(message) = message
            && let Some(entry) = tracker.apply(message, *time)
        {
            entered = Some(entry.mmsi);
        }
    }
    draw(
        screen,
        &Snapshot::new(&tracker, entered, last_message, now),
        &map,
    )
}

fn after_scenario(screen: Screen, name: &str, now: u64) -> Frame {
    let path = root().join("scenarios").join(format!("{name}.toml"));
    draw_after(screen, &Scenario::load(&path).unwrap().messages(), now)
}

/// Messages that all arrive at the start.
fn at_start(messages: &[&str]) -> Vec<(Duration, String)> {
    let messages = messages.iter();
    messages
        .map(|text| (Duration::ZERO, (*text).into()))
        .collect()
}

fn load(path: &Path) -> Vec<bool> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
    // One byte for each pixel.
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut data).unwrap();
    data.iter().map(|brightness| *brightness == 0).collect()
}

#[track_caller]
fn check(name: &str, frame: &Frame) {
    let expected = root().join("tests/images").join(format!("{name}.png"));
    if std::env::var_os("UPDATE_IMAGES").is_some() {
        fs::create_dir_all(expected.parent().unwrap()).unwrap();
        save(frame, &expected).unwrap();
        return;
    }
    assert!(expected.exists(), "there is no {}", expected.display());
    let different = load(&expected)
        .into_iter()
        .zip(frame.pixels())
        .filter(|(old, new)| old != new)
        .count();
    if different > 0 {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let actual = folder.join(format!("{name}.png"));
        save(frame, &actual).unwrap();
        panic!(
            "{different} pixels of {name} changed. See {}",
            actual.display()
        );
    }
}

#[test]
fn geofence_normal() {
    let frame = after_scenario(Screen::Geofence, "passing-ship", 12 * MINUTE);
    check("geofence-normal", &frame);
}

#[test]
fn geofence_with_time() {
    let frame = after_scenario(Screen::Geofence, "busy-port", 39 * MINUTE);
    check("geofence-with-time", &frame);
}

#[test]
fn geofence_empty() {
    check("geofence-empty", &draw_after(Screen::Geofence, &[], 0));
}

#[test]
fn geofence_missing_data() {
    let messages = at_start(&[r#"{"type":1,"mmsi":235000021,"lat":40.015,"lon":-40.0}"#]);
    let frame = draw_after(Screen::Geofence, &messages, 5 * MINUTE);
    check("geofence-missing-data", &frame);
}

#[test]
fn geofence_missing_beam() {
    let messages = at_start(&[
        r#"{"type":1,"mmsi":235000021,"lat":40.015,"lon":-40.0,"speed":9}"#,
        r#"{"type":5,"mmsi":235000021,"shipname":"HALF KNOWN","to_bow":60,"to_stern":20}"#,
    ]);
    let frame = draw_after(Screen::Geofence, &messages, 0);
    check("geofence-missing-beam", &frame);
}

/// The longest text and largest size that AIS can carry.
#[test]
fn geofence_long_text() {
    let messages = at_start(&[
        r#"{"type":1,"mmsi":235000023,"lat":40.015,"lon":-40.0,"speed":102.2}"#,
        r#"{"type":5,"mmsi":235000023,"shipname":"WWWWWWWWWWWWWWWWWWWW","callsign":"WWWWWWW",
        "destination":"MMMMMMMMMMMMMMMMMMMM","shiptype":41,
        "to_bow":511,"to_stern":511,"to_port":63,"to_starboard":63}"#,
    ]);
    let frame = draw_after(Screen::Geofence, &messages, 23 * 60 * MINUTE);
    check("geofence-long-text", &frame);
}

/// A quieter day: ships heard from moments to hours ago, and too many to fit.
#[test]
fn table_normal() {
    let now = 6 * 60 * MINUTE;
    let path = root().join("scenarios/busy-port.toml");
    let ships = Scenario::load(&path).unwrap().ships.into_iter().rev();
    let messages: Vec<(Duration, String)> = ships
        .filter_map(|ship| Some((ship.name?, ship.shiptype?, ship.mmsi)))
        .take(22)
        .zip(0..)
        .map(|((name, shiptype, mmsi), i)| {
            let text =
                format!(r#"{{"type":5,"mmsi":{mmsi},"shipname":"{name}","shiptype":{shiptype}}}"#);
            (Duration::from_secs(now - i * i * 45), text)
        })
        .collect();
    check("table-normal", &draw_after(Screen::Table, &messages, now));
}

#[test]
fn table_busy() {
    let frame = after_scenario(Screen::Table, "busy-port", 39 * MINUTE);
    check("table-busy", &frame);
}

#[test]
fn table_empty() {
    check("table-empty", &draw_after(Screen::Table, &[], 0));
}

/// A ship with no details, and one with the longest name.
#[test]
fn table_awkward_data() {
    let frame = after_scenario(Screen::Table, "awkward-data", 100 * MINUTE);
    check("table-awkward-data", &frame);
}

#[test]
fn map_normal() {
    let frame = after_scenario(Screen::Map, "passing-ship", 12 * MINUTE);
    check("map-normal", &frame);
}

#[test]
fn map_busy() {
    let frame = after_scenario(Screen::Map, "busy-port", 39 * MINUTE);
    check("map-busy", &frame);
}

#[test]
fn map_empty() {
    check("map-empty", &draw_after(Screen::Map, &[], 0));
}

/// Ships with no details, and one with the longest name.
#[test]
fn map_awkward_data() {
    let frame = after_scenario(Screen::Map, "awkward-data", 8 * MINUTE);
    check("map-awkward-data", &frame);
}

#[test]
fn map_leaves_out_old_positions() {
    let mut messages = at_start(&[
        r#"{"type":1,"mmsi":235000001,"lat":40.015,"lon":-40.0,"speed":9,"course":90}"#,
    ]);
    // Heard again, but without a position.
    let details = r#"{"type":5,"mmsi":235000001,"shipname":"SOMEWHERE"}"#;
    messages.push((Duration::from_secs(290), details.into()));
    let empty = draw_after(Screen::Map, &[], 0);
    assert!(draw_after(Screen::Map, &messages, 300) != empty);
    assert!(draw_after(Screen::Map, &messages, 301) == empty);
}

#[test]
fn no_signal() {
    let messages = at_start(&[r#"{"type":4,"mmsi":2350001,"timestamp":"2026-01-01T00:05:00Z"}"#]);
    let frame = draw_after(Screen::NoSignal, &messages, 20 * MINUTE);
    check("no-signal", &frame);
    // It has to refresh only when the text changes.
    assert!(draw_after(Screen::NoSignal, &messages, 29 * MINUTE) == frame);
    assert!(draw_after(Screen::NoSignal, &messages, 30 * MINUTE) != frame);
}

#[test]
fn no_signal_since_starting() {
    let frame = draw_after(Screen::NoSignal, &[], 3 * 60 * MINUTE);
    check("no-signal-since-starting", &frame);
}
