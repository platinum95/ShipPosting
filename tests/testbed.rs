//! Runs the inputs, the core and the PNG output together.

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use shipposting::app::{self, Core, Event, Next};
use shipposting::clock::Clock;
use shipposting::coast::CoastMap;
use shipposting::config::Config;
use shipposting::input::replay::ReplayInput;
use shipposting::input::sim::{Class, Scenario, Ship, SimInput, Waypoint};
use shipposting::input::udp::UdpInput;
use shipposting::input::{InputError, MessageInput, MessageSink};
use shipposting::message;
use shipposting::output;
use shipposting::output::RefreshMode;
use shipposting::output::png::PngOutput;
use shipposting::render::MapSettings;
use shipposting::scheduler::Scheduler;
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

/// The app's core, with the example config.
fn core() -> Core {
    let map = MapSettings {
        coast: CoastMap::blank(config().home),
        home: config().home,
        geofence: config().geofence,
    };
    let scheduler = Scheduler::new(config().display.settings(), None);
    Core::new(tracker(), scheduler, map)
}

/// Runs the core through a whole scenario in virtual time. Checks the refresh
/// limits, and returns when each refresh started and how it was done.
fn refreshes(scenario: &Scenario) -> Vec<(Duration, RefreshMode)> {
    let end = Duration::from_secs_f64(scenario.duration_min * 60.0);
    let mut messages = scenario.messages().into_iter().peekable();
    let mut core = core();
    let mut refreshes: Vec<(Duration, RefreshMode)> = Vec::new();
    let mut finished: Option<Duration> = None;
    let mut partials = 0;
    let mut now = Duration::ZERO;
    while now < end {
        while let Some((time, text)) = messages.next_if(|(time, _)| *time <= now) {
            core.receive(&text, time);
        }
        if core.is_showing() && finished.is_some_and(|at| at <= now) {
            core.shown(now);
        }
        let wake = if core.is_showing() {
            finished.unwrap()
        } else {
            match core.next(now) {
                Next::Wait(until) => until,
                Next::Show(_, mode) => {
                    if let Some(finished) = finished {
                        assert!(now - finished >= output::MIN_GAP, "too soon at {now:?}");
                    }
                    partials = if mode == RefreshMode::Partial {
                        partials + 1
                    } else {
                        0
                    };
                    assert!(partials <= output::MAX_PARTIALS, "at {now:?}");
                    refreshes.push((now, mode));
                    finished = Some(now + mode.duration());
                    now + mode.duration()
                }
            }
        };
        assert!(wake > now);
        now = messages
            .peek()
            .map_or(wake, |(time, _)| wake.min(*time))
            .max(now);
    }
    refreshes
}

/// A day with some ships moored in port, and others that each pass through the
/// geofence once, evenly spread.
fn day(moored: u32, passing: u32) -> Scenario {
    const DAY_MIN: f64 = 24.0 * 60.0;
    let point = |lat, lon, knots| Waypoint {
        lat,
        lon,
        knots,
        wait_min: 0.0,
    };
    let ship = |mmsi: u32, start_min, route| Ship {
        mmsi,
        class: if mmsi.is_multiple_of(3) {
            Class::B
        } else {
            Class::A
        },
        name: Some(format!("SHIP {mmsi}")),
        callsign: Some("EXMP".into()),
        shiptype: Some(70),
        destination: None,
        size: None,
        moored_heading: 0,
        start_min,
        details_after_min: 0.0,
        route,
    };
    let moored = (0..moored).map(|i| {
        let lon = -40.0 + f64::from(i) * 0.001;
        ship(235_100_000 + i, 0.0, vec![point(40.03, lon, 0.0)])
    });
    let passing = (0..passing).map(|i| {
        let start = (f64::from(i) + 0.5) * DAY_MIN / f64::from(passing);
        let route = vec![point(40.015, -40.06, 12.0), point(40.015, -39.94, 0.0)];
        ship(235_200_000 + i, start, route)
    });
    Scenario {
        seed: 7,
        duration_min: DAY_MIN,
        ships: moored.chain(passing).collect(),
        raw: Vec::new(),
        silence: Vec::new(),
    }
}

/// The figures that we chose the refresh settings by. The panel is rated for
/// about 548 a day. See docs/steps/08-automatic-app.md.
#[test]
fn refreshes_in_a_day() {
    let count = |moored, passing| {
        let count = refreshes(&day(moored, passing)).len();
        println!("{passing} ships passing: {count} refreshes a day");
        count
    };
    assert!((280..=310).contains(&count(5, 10)));
    assert!((400..=548).contains(&count(40, 240)));
    assert!((400..=548).contains(&count(40, 480)));
    // Nothing is heard all day: it only has to say for how long.
    assert!((24..=35).contains(&count(0, 0)));
}

#[test]
fn every_scenario_keeps_to_the_limits() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/scenarios");
    let mut count = 0;
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension == "toml")
        {
            assert!(refreshes(&Scenario::load(&path).unwrap()).len() > 3);
            count += 1;
        }
    }
    assert_eq!(count, 6);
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
    thread::spawn(move || app::run(&events, &frame_sender, &clock, core()));
    output::run(&mut output, &frames, &event_sender, &clock).unwrap();

    let mut names: Vec<String> = std::fs::read_dir(output.dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    // 30 minutes. A slow computer can be late, because time runs 1000 times
    // faster here, so the exact times are tested in virtual time below.
    assert!((4..=12).contains(&names.len()), "{names:?}");
    assert!(names[0].ends_with("-full.png"), "{names:?}");
    let times: Vec<u32> = names.iter().map(|n| n[5..11].parse().unwrap()).collect();
    assert!(times.windows(2).all(|t| t[1] - t[0] >= 5), "{names:?}");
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

#[test]
fn two_ships_enter_close_together() {
    let (_, _, entries) = track(include_str!("../scenarios/two-at-once.toml"));
    let ships: Vec<u32> = entries.iter().map(|(_, mmsi)| *mmsi).collect();
    assert_eq!(
        ships,
        [235_000_041, 235_000_042, 235_000_043],
        "{entries:?}"
    );
}

#[test]
fn silence_hides_a_ship() {
    let (_, now, entries) = track(include_str!("../scenarios/silence.toml"));
    let ships: Vec<u32> = entries.iter().map(|(_, mmsi)| *mmsi).collect();
    assert_eq!(ships, [235_000_032, 235_000_034], "{entries:?}");
    assert!(now < Duration::from_secs(125 * 60));
}
