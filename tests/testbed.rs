//! Runs the inputs, the core and the PNG output together.

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use shipposting::app::{self, Event, View};
use shipposting::clock::Clock;
use shipposting::coast::CoastMap;
use shipposting::config::Config;
use shipposting::input::replay::ReplayInput;
use shipposting::input::sim::{Scenario, SimInput};
use shipposting::input::udp::UdpInput;
use shipposting::input::{InputError, MessageInput, MessageSink};
use shipposting::message;
use shipposting::output;
use shipposting::output::png::PngOutput;
use shipposting::render::{MapSettings, Screen};
use shipposting::tracker::Tracker;

/// An empty folder that is deleted afterwards.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("shipposting-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scenario() -> Scenario {
    Scenario::parse(include_str!("../scenarios/passing-ship.toml")).unwrap()
}

fn config() -> Config {
    toml::from_str(include_str!("../config.example.toml")).unwrap()
}

/// A tracker with the example config's geofence.
fn tracker() -> Tracker {
    Tracker::new(config().geofence)
}

/// Tracks a whole scenario, without waiting. Returns the tracker, the time of
/// the last message, and the minute and ship of each geofence entry.
fn track(scenario: &str) -> (Tracker, Duration, Vec<(u64, u32)>) {
    let mut tracker = tracker();
    let mut now = Duration::ZERO;
    let mut entries = Vec::new();
    for (time, text) in Scenario::parse(scenario).unwrap().messages() {
        now = time;
        if let Ok(Some(message)) = message::parse(&text)
            && let Some(entry) = tracker.apply(message, now)
        {
            entries.push((now.as_secs() / 60, entry.mmsi));
        }
    }
    (tracker, now, entries)
}

/// Runs an input until it ends, returning its messages and when they came.
fn collect(input: impl MessageInput, clock: Clock) -> Vec<(Duration, String)> {
    let (sender, events) = mpsc::channel();
    let reader = thread::spawn(move || {
        events
            .into_iter()
            .map(|event| match event {
                Event::Message(text) => (clock.now(), text),
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    });
    let input: Box<dyn MessageInput> = Box::new(input);
    input.run(&clock, &MessageSink::new(sender)).unwrap();
    reader.join().unwrap()
}

fn next_message(events: &Receiver<Event>) -> String {
    match events.recv_timeout(Duration::from_secs(10)).unwrap() {
        Event::Message(text) => text,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn simulation_reaches_the_pngs() {
    let dir = TempDir::new("pngs");
    let clock = Clock::new(1000.0);
    let (event_sender, events) = mpsc::channel();
    let (frame_sender, frames) = mpsc::channel();
    let mut output = PngOutput::create(&dir.0, clock).unwrap();

    let input_events = event_sender.clone();
    thread::spawn(move || {
        let input = Box::new(SimInput::new(&scenario()));
        input
            .run(&clock, &MessageSink::new(input_events.clone()))
            .unwrap();
        input_events.send(Event::InputEnded).unwrap();
    });
    let gap = Duration::from_secs(180);
    let view = View {
        screen: Screen::Table,
        map: MapSettings {
            coast: CoastMap::blank(config().home),
            home: config().home,
            geofence: config().geofence,
        },
    };
    thread::spawn(move || app::run(&events, &frame_sender, &clock, gap, tracker(), &view));
    output::run(&mut output, &frames, &event_sender, &clock).unwrap();

    let mut names: Vec<String> = std::fs::read_dir(output.dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    // 30 minutes at one refresh every 3 minutes, and the last messages. A slow
    // computer manages fewer, because time runs 1000 times faster here.
    assert!((3..=12).contains(&names.len()), "{names:?}");
    let times: Vec<u32> = names.iter().map(|n| n[5..11].parse().unwrap()).collect();
    assert!(times.windows(2).all(|t| t[1] - t[0] >= 180), "{names:?}");
    for (i, name) in names.iter().enumerate() {
        let mode = if i % 6 == 0 { "full" } else { "partial" };
        assert!(name.ends_with(&format!("-{mode}.png")), "{names:?}");
    }
    let png = std::fs::read(output.dir().join(&names[0])).unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (480, 800));
}

#[test]
fn replay_repeats_a_recording_with_its_timing() {
    let dir = TempDir::new("replay");
    let path = dir.0.join("recording.jsonl");
    let mut lines: Vec<String> = scenario().messages().into_iter().map(|(_, m)| m).collect();
    // Real recordings may have damaged lines and ones without a time.
    lines.insert(1, "{\"type\":".into());
    lines.insert(2, "{\"type\":4}".into());
    std::fs::write(&path, lines.join("\n") + "\n\n").unwrap();

    let clock = Clock::new(1000.0);
    let start = clock.now();
    let replayed = collect(ReplayInput::open(&path).unwrap(), clock);
    let texts: Vec<&String> = replayed.iter().map(|(_, text)| text).collect();
    assert_eq!(texts, lines.iter().collect::<Vec<_>>());
    let took = (replayed.last().unwrap().0 - start).as_secs();
    assert!((1600..2400).contains(&took), "took {took} s");
}

#[test]
fn udp_delivers_each_line() {
    let input = UdpInput::bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = input.local_addr().unwrap();
    let (sender, events) = mpsc::channel();
    let thread = thread::spawn(move || {
        let clock = Clock::new(1.0);
        Box::new(input).run(&clock, &MessageSink::new(sender))
    });
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.send_to(b"{\"type\":1}\n", address).unwrap();
    socket.send_to(b"one\r\n\ntwo \xff\n", address).unwrap();
    assert_eq!(next_message(&events), "{\"type\":1}");
    assert_eq!(next_message(&events), "one");
    assert_eq!(next_message(&events), "two \u{fffd}");

    // It stops once nobody is listening.
    drop(events);
    socket.send_to(b"three", address).unwrap();
    assert!(matches!(thread.join().unwrap(), Err(InputError::Stopped)));
}

#[test]
fn passing_ship_enters_once() {
    let (tracker, now, entries) = track(include_str!("../scenarios/passing-ship.toml"));
    // 3.4 km at 12 knots.
    assert_eq!(entries, [(9, 235_000_001)]);
    let ship = tracker.ship(235_000_001, now).unwrap();
    assert_eq!(ship.label(), "EXAMPLE TRADER");
    assert_eq!((ship.length(), ship.beam()), (Some(150), Some(24)));
    let yacht = tracker.ship(235_000_002, now).unwrap();
    assert_eq!(yacht.label(), "MADE UP YACHT");
    assert_eq!(yacht.report.callsign.as_deref(), Some("EXMP2"));
}

#[test]
fn moored_ships_enter_only_when_moving() {
    let (tracker, now, entries) = track(include_str!("../scenarios/moored-ships.toml"));
    let ships: Vec<u32> = entries.iter().map(|(_, mmsi)| *mmsi).collect();
    assert_eq!(ships, [235_000_012; 2], "{entries:?}");
    // It stays for 20 minutes.
    assert!(entries[1].0 - entries[0].0 >= 20, "{entries:?}");
    assert_eq!(tracker.ships(now).len(), 2);
}

#[test]
fn awkward_data_is_tracked_sensibly() {
    let (tracker, now, entries) = track(include_str!("../scenarios/awkward-data.toml"));
    let mut entered: Vec<u32> = entries.iter().map(|(_, mmsi)| *mmsi).collect();
    entered.sort();
    assert_eq!(entered, [235_000_021, 235_000_022], "{entries:?}");

    let mut ships = tracker.ships(now);
    ships.sort_by_key(|ship| ship.mmsi());
    let labels: Vec<String> = ships.iter().map(|ship| ship.label()).collect();
    let longest = "W".repeat(20);
    assert_eq!(
        labels,
        ["235000021", "LATE NAME", &longest, "NO SIZE", "NO ANTENNA"]
    );
    assert_eq!(ships[2].length(), Some(1022));
    assert_eq!(ships[3].length(), None);
    assert_eq!((ships[4].length(), ships[4].antenna()), (Some(40), None));
    // The simulation starts at midnight.
    let utc = tracker.utc(now).unwrap().to_string();
    assert!(utc.starts_with("2026-01-01T00:2"), "{utc}");
}
