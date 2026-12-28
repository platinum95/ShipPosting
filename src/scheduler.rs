//! Decides which screen to show, and when to refresh it.
//!
//! This is pure logic. The caller passes in the app time and says what has
//! happened, so the same events at the same times always give the same result.
//!
//! The caller asks [`Scheduler::poll`] what to do. To draw, it calls
//! [`Scheduler::start`], and then [`Scheduler::finished`] once the refresh is
//! over. If the image turns out to be the same as before, it skips the refresh
//! and doesn't call `finished`. It must not poll during a refresh.

use std::time::Duration;

use crate::output::RefreshMode;
use crate::render::Screen;

/// When messages start or come back, wait this long before showing them, so
/// that the screen has more than one ship on it.
const SIGNAL_SETTLE: Duration = Duration::from_secs(30);
/// Details can come in two messages. This is long enough to catch both.
const DETAILS_SETTLE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// How long a geofence entry stays on the display.
    pub geofence_hold: Duration,
    /// How long one entry stays before a newer one can replace it.
    pub geofence_min_show: Duration,
    /// How long the table and the map each stay.
    pub switch_every: Duration,
    /// Time between refreshes that only show new ages, positions and speeds.
    pub update_every: Duration,
    /// Say that there is no signal after this long without a message.
    pub no_signal_after: Duration,
    /// Shortest time from the end of a refresh to the start of a full one.
    pub min_gap_full: Duration,
    /// The same for a partial one.
    pub min_gap_partial: Duration,
    /// Partial refreshes in a row before a full one.
    pub max_partials: u32,
    /// Refresh at least this often, even if nothing has changed.
    pub max_gap: Duration,
}

/// Something to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub screen: Screen,
    /// The ship for the geofence screen.
    pub ship: Option<u32>,
    pub mode: RefreshMode,
    /// Refresh even if the image is the same as before.
    pub even_if_unchanged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Draw(Request),
    /// Nothing to do before this time, unless something happens.
    Wait(Duration),
}

/// What is on the display.
#[derive(Debug, Clone, Copy)]
struct Shown {
    screen: Screen,
    ship: Option<u32>,
    /// When this screen, with this ship, appeared.
    since: Duration,
    /// When its contents were last brought up to date.
    updated: Duration,
}

#[derive(Debug)]
pub struct Scheduler {
    settings: Settings,
    /// Always show this screen.
    held: Option<Screen>,
    shown: Option<Shown>,
    /// The latest geofence entry, until it is shown.
    entry: Option<u32>,
    /// The hold on the ship being shown counts from here.
    hold_from: Duration,
    /// The table or map, whichever is next.
    next_screen: Screen,
    last_message: Option<Duration>,
    /// Messages have just started or come back. Show them at this time.
    signal_at: Option<Duration>,
    /// Details of the ship being shown have arrived. Show them at this time.
    details_at: Option<Duration>,
    last_refresh: Option<Duration>,
    partials: u32,
}

impl Scheduler {
    /// `held` keeps one screen on the display, for testing.
    pub fn new(settings: Settings, held: Option<Screen>) -> Self {
        Self {
            settings,
            held,
            shown: None,
            entry: None,
            hold_from: Duration::ZERO,
            next_screen: Screen::Table,
            last_message: None,
            signal_at: None,
            details_at: None,
            last_refresh: None,
            partials: 0,
        }
    }

    /// A readable message arrived, whether or not it was about a ship.
    pub fn message(&mut self, now: Duration) {
        if self.last_message.is_none() || now >= self.no_signal_at() {
            self.signal_at = Some(now + SIGNAL_SETTLE);
        }
        self.last_message = Some(now);
    }

    pub fn last_message(&self) -> Option<Duration> {
        self.last_message
    }

    /// A ship entered the geofence.
    pub fn entered(&mut self, mmsi: u32, now: Duration) {
        if self.is_showing(mmsi) {
            self.hold_from = now;
        } else {
            self.entry = Some(mmsi);
        }
    }

    /// We learned something new about a ship, such as its name or size.
    pub fn details(&mut self, mmsi: u32, now: Duration) {
        if self.is_showing(mmsi) && self.details_at.is_none() {
            self.details_at = Some(now + DETAILS_SETTLE);
        }
    }

    pub fn poll(&self, now: Duration) -> Action {
        let (screen, ship) = self.wanted(now);
        let same = self
            .shown
            .filter(|shown| (shown.screen, shown.ship) == (screen, ship));
        let overdue_at = self.last_refresh.map(|last| last + self.settings.max_gap);
        let overdue = overdue_at.is_some_and(|at| now >= at);

        let due = match same {
            None => now,
            Some(shown) => {
                let mut due = shown.updated + self.settings.update_every;
                if matches!(screen, Screen::Table | Screen::Map) {
                    due = due.min(self.signal_at.unwrap_or(due));
                }
                due = due.min(self.details_at.unwrap_or(due));
                due.min(overdue_at.unwrap_or(due))
            }
        };
        let full = same.is_none() || overdue || self.partials >= self.settings.max_partials;
        let (mode, gap) = if full {
            (RefreshMode::Full, self.settings.min_gap_full)
        } else {
            (RefreshMode::Partial, self.settings.min_gap_partial)
        };
        let due = due.max(self.last_refresh.map_or(Duration::ZERO, |last| last + gap));
        if now >= due {
            return Action::Draw(Request {
                screen,
                ship,
                mode,
                even_if_unchanged: overdue,
            });
        }

        // What we want may change before then.
        let since = self.shown.map_or(Duration::ZERO, |shown| shown.since);
        let changes = [
            Some(since + self.settings.geofence_min_show),
            Some(self.hold_from + self.settings.geofence_hold),
            Some(since + self.settings.switch_every),
            Some(self.no_signal_at()),
            self.signal_at,
        ];
        let next = changes.into_iter().flatten().filter(|at| *at > now).min();
        Action::Wait(next.map_or(due, |at| at.min(due)))
    }

    /// The caller has drawn this, with everything known at `now`.
    pub fn start(&mut self, request: &Request, now: Duration) {
        let Request { screen, ship, .. } = *request;
        let same = self
            .shown
            .filter(|shown| (shown.screen, shown.ship) == (screen, ship));
        if same.is_none() && screen == Screen::Geofence {
            self.hold_from = now;
        }
        self.shown = Some(Shown {
            screen,
            ship,
            since: same.map_or(now, |shown| shown.since),
            updated: now,
        });
        if self.entry == ship {
            self.entry = None;
        }
        self.details_at = None;
        self.signal_at = self.signal_at.filter(|at| *at > now);
        self.next_screen = match screen {
            Screen::Table => Screen::Map,
            Screen::Map | Screen::NoSignal => Screen::Table,
            Screen::Geofence => self.next_screen,
        };
    }

    /// The refresh is over. The display shows the request now.
    pub fn finished(&mut self, request: &Request, now: Duration) {
        self.last_refresh = Some(now);
        self.partials = match request.mode {
            RefreshMode::Partial => self.partials + 1,
            RefreshMode::Full | RefreshMode::Fast => 0,
        };
        // Count from when people can see it.
        if let Some(shown) = &mut self.shown {
            // True only if this refresh was the one that switched to it.
            if shown.since == shown.updated {
                shown.since = now;
                self.hold_from = self.hold_from.max(now);
            }
            shown.updated = now;
        }
    }

    /// The screen we would show now, and its ship.
    fn wanted(&self, now: Duration) -> (Screen, Option<u32>) {
        if let Some(held) = self.held.filter(|held| *held != Screen::Geofence) {
            return (held, None);
        }
        let settings = &self.settings;
        // The ship on the geofence screen, and since when.
        let current = self.shown.filter(|shown| shown.screen == Screen::Geofence);
        let current = current.and_then(|shown| Some((shown.ship?, shown.since)));

        if let Some(entry) = self.entry {
            return match current {
                Some((ship, since)) if now < since + settings.geofence_min_show => {
                    (Screen::Geofence, Some(ship))
                }
                _ => (Screen::Geofence, Some(entry)),
            };
        }
        let ship = current.map(|(ship, _)| ship);
        if self.held.is_some() || (ship.is_some() && now < self.hold_from + settings.geofence_hold)
        {
            return (Screen::Geofence, ship);
        }

        let settling = self.signal_at.is_some_and(|at| now < at);
        match self.shown {
            _ if now >= self.no_signal_at() => (Screen::NoSignal, None),
            Some(shown) if shown.screen == Screen::NoSignal && settling => (shown.screen, None),
            Some(shown)
                if matches!(shown.screen, Screen::Table | Screen::Map)
                    && now < shown.since + settings.switch_every =>
            {
                (shown.screen, None)
            }
            _ => (self.next_screen, None),
        }
    }

    fn no_signal_at(&self) -> Duration {
        // Until the first message, count from startup.
        self.last_message.unwrap_or_default() + self.settings.no_signal_after
    }

    fn is_showing(&self, mmsi: u32) -> bool {
        self.shown
            .is_some_and(|shown| shown.screen == Screen::Geofence && shown.ship == Some(mmsi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Display;
    use RefreshMode::{Full, Partial};
    use Screen::{Geofence, Map, NoSignal, Table};

    const A: u32 = 235_000_001;
    const B: u32 = 235_000_002;
    const C: u32 = 235_000_003;

    #[derive(Debug, Clone, Copy)]
    enum Event {
        Message,
        Entered(u32),
        Details(u32),
    }
    use Event::{Details, Entered, Message};

    /// One refresh: when it started, and what it showed.
    type Refresh = (u64, Screen, Option<u32>, RefreshMode);

    /// Acts like the app, with refreshes that take 1 s.
    struct Test {
        settings: Settings,
        held: Option<Screen>,
        /// Whether the image differs from the last one.
        changes: bool,
        /// A message arrives this often, in seconds.
        message_every: Option<u64>,
    }

    impl Test {
        fn new() -> Self {
            Self {
                settings: Display::default().settings(),
                held: None,
                changes: true,
                message_every: Some(10),
            }
        }

        fn run(&self, until: u64, events: &[(u64, Event)]) -> Vec<Refresh> {
            let mut events = events.to_vec();
            if let Some(every) = self.message_every {
                events.extend((0..until).step_by(every as usize).map(|at| (at, Message)));
            }
            events.sort_by_key(|(at, _)| *at);
            let mut events = events.into_iter().map(|(at, event)| (secs(at), event));
            let mut next_event = events.next();

            let mut scheduler = Scheduler::new(self.settings.clone(), self.held);
            let mut refreshes = Vec::new();
            let mut showing: Option<(Request, Duration)> = None;
            let mut last = None;
            let mut now = Duration::ZERO;
            while now < secs(until) {
                while let Some((at, event)) = next_event.filter(|(at, _)| *at <= now) {
                    match event {
                        Message => scheduler.message(at),
                        Entered(mmsi) => scheduler.entered(mmsi, at),
                        Details(mmsi) => scheduler.details(mmsi, at),
                    }
                    next_event = events.next();
                }
                if let Some((request, _)) = showing.take_if(|(_, end)| *end <= now) {
                    scheduler.finished(&request, now);
                }
                let mut wake = showing.map(|(_, end)| end);
                if wake.is_none() {
                    match scheduler.poll(now) {
                        Action::Draw(request) => {
                            scheduler.start(&request, now);
                            let new = last != Some((request.screen, request.ship));
                            last = Some((request.screen, request.ship));
                            if new || self.changes || request.even_if_unchanged {
                                let Request {
                                    screen, ship, mode, ..
                                } = request;
                                refreshes.push((now.as_secs(), screen, ship, mode));
                                showing = Some((request, now + secs(1)));
                            }
                            // Poll again at once, or wait for the refresh.
                            wake = Some(showing.map_or(now, |(_, end)| end));
                        }
                        Action::Wait(at) => {
                            assert!(at > now, "it would wake up at once, for ever");
                            wake = Some(at);
                        }
                    }
                }
                let wake = wake.unwrap();
                now = next_event.map_or(wake, |(at, _)| at.min(wake)).max(now);
            }
            refreshes
        }
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn alternates_table_and_map() {
        // The first messages show after 30 s, without waiting for the switch.
        let refreshes = Test::new().run(1000, &[]);
        let expected = [
            (0, Table, None, Full),
            (30, Table, None, Partial),
            (301, Map, None, Full),
            (602, Table, None, Full),
            (903, Map, None, Full),
        ];
        assert_eq!(refreshes, expected);
    }

    #[test]
    fn entry_shows_at_once_and_holds() {
        let refreshes = Test::new().run(900, &[(100, Entered(A))]);
        // The table was interrupted, so the map is next.
        let expected = [
            (100, Geofence, Some(A), Full),
            (401, Map, None, Full),
            (702, Table, None, Full),
        ];
        assert_eq!(refreshes[2..], expected);
    }

    #[test]
    fn newer_entry_replaces_an_older_one() {
        let refreshes = Test::new().run(600, &[(100, Entered(A)), (200, Entered(B))]);
        let expected = [
            (100, Geofence, Some(A), Full),
            (200, Geofence, Some(B), Full),
            (501, Map, None, Full),
        ];
        assert_eq!(refreshes[2..], expected);
    }

    #[test]
    fn entry_stays_long_enough_to_read() {
        // B waits until A has been there for 30 s. C arrives before B appears.
        let events = [(100, Entered(A)), (110, Entered(B))];
        let refreshes = Test::new().run(200, &events);
        assert_eq!(
            refreshes[2..],
            [
                (100, Geofence, Some(A), Full),
                (131, Geofence, Some(B), Full),
            ]
        );
        let events = [(100, Entered(A)), (110, Entered(B)), (120, Entered(C))];
        let refreshes = Test::new().run(200, &events);
        assert_eq!(refreshes[3..], [(131, Geofence, Some(C), Full)]);
    }

    #[test]
    fn same_ship_entering_again_only_extends_the_hold() {
        let refreshes = Test::new().run(700, &[(100, Entered(A)), (300, Entered(A))]);
        // One ordinary update, because it is there for more than 5 minutes.
        let expected = [
            (100, Geofence, Some(A), Full),
            (401, Geofence, Some(A), Partial),
            (600, Map, None, Full),
        ];
        assert_eq!(refreshes[2..], expected);
    }

    #[test]
    fn late_details_show_soon() {
        // Both parts of the details need only one refresh, and other ships none.
        let events = [
            (100, Entered(A)),
            (150, Details(A)),
            (153, Details(A)),
            (170, Details(B)),
        ];
        let refreshes = Test::new().run(400, &events);
        let expected = [
            (100, Geofence, Some(A), Full),
            (155, Geofence, Some(A), Partial),
        ];
        assert_eq!(refreshes[2..], expected);
        // Not while another screen is showing.
        assert_eq!(Test::new().run(300, &[(150, Details(A))]).len(), 2);
    }

    #[test]
    fn updates_within_a_screen_are_partial() {
        let mut test = Test::new();
        test.settings.update_every = secs(120);
        let refreshes = test.run(560, &[]);
        let expected = [
            (0, Table, None, Full),
            (30, Table, None, Partial),
            (151, Table, None, Partial),
            (272, Table, None, Partial),
            (301, Map, None, Full),
            (422, Map, None, Partial),
            (543, Map, None, Partial),
        ];
        assert_eq!(refreshes, expected);
    }

    #[test]
    fn full_after_five_partials() {
        let mut test = Test::new();
        test.held = Some(Table);
        test.settings.update_every = secs(60);
        let modes: Vec<_> = test.run(800, &[]).into_iter().map(|r| r.3).collect();
        let five = [Partial; 5];
        assert_eq!(modes[0], Full);
        assert_eq!(modes[1..6], five);
        assert_eq!(modes[6], Full);
        assert_eq!(modes[7..12], five);
        assert_eq!(modes[12], Full);
    }

    #[test]
    fn blocked_refreshes_happen_when_the_gap_ends() {
        let mut test = Test::new();
        test.settings.min_gap_full = secs(20);
        test.settings.min_gap_partial = secs(10);
        // A full one: the first refresh ends at 1 s. The latest entry wins.
        let refreshes = test.run(25, &[(3, Entered(A)), (6, Entered(B))]);
        assert_eq!(refreshes[1..], [(21, Geofence, Some(B), Full)]);
        // A partial one: the ship appears at 100 to 101 s.
        let refreshes = test.run(200, &[(100, Entered(A)), (102, Details(A))]);
        assert_eq!(refreshes[3], (111, Geofence, Some(A), Partial));
    }

    #[test]
    fn skips_unchanged_images_except_once_a_day() {
        let mut test = Test::new();
        test.held = Some(Table);
        test.changes = false;
        const DAY: u64 = 24 * 60 * 60;
        let refreshes = test.run(2 * DAY + 600, &[]);
        let expected = [
            (0, Table, None, Full),
            (DAY + 1, Table, None, Full),
            (2 * DAY + 2, Table, None, Full),
        ];
        assert_eq!(refreshes, expected);
    }

    #[test]
    fn says_when_there_is_no_signal() {
        let mut test = Test::new();
        test.message_every = None;
        // The last message is at 100 s, and they come back at 2000 s.
        let events = [
            (0, Message),
            (100, Message),
            (2000, Message),
            (2010, Message),
        ];
        let refreshes = test.run(2300, &events);
        let expected = [
            (903, Map, None, Full),
            (1000, NoSignal, None, Full),
            (1301, NoSignal, None, Partial),
            (1602, NoSignal, None, Partial),
            (1903, NoSignal, None, Partial),
            (2030, Table, None, Full),
        ];
        assert_eq!(refreshes[4..], expected);
    }

    #[test]
    fn no_signal_counts_from_startup() {
        let mut test = Test::new();
        test.message_every = None;
        test.changes = false;
        let refreshes = test.run(2000, &[]);
        assert_eq!(refreshes.last(), Some(&(900, NoSignal, None, Full)));
    }

    #[test]
    fn entry_ends_no_signal_at_once() {
        let mut test = Test::new();
        test.message_every = None;
        let events = [(0, Message), (1200, Message), (1200, Entered(A))];
        let refreshes = test.run(1600, &events);
        let last = &refreshes[refreshes.len() - 2..];
        assert_eq!(
            last,
            [(1200, Geofence, Some(A), Full), (1501, Table, None, Full)]
        );
    }

    #[test]
    fn held_screen_never_changes() {
        for screen in [Table, Map] {
            let mut test = Test::new();
            test.held = Some(screen);
            test.message_every = None;
            let refreshes = test.run(3000, &[(0, Message), (100, Entered(A))]);
            assert!(refreshes.iter().all(|r| (r.1, r.2) == (screen, None)));
        }
        let mut test = Test::new();
        test.held = Some(Geofence);
        let refreshes = test.run(1500, &[(100, Entered(A)), (900, Entered(B))]);
        let mut ships: Vec<_> = refreshes.iter().map(|r| (r.1, r.2)).collect();
        ships.dedup();
        let expected = [(Geofence, None), (Geofence, Some(A)), (Geofence, Some(B))];
        assert_eq!(ships, expected);
    }
}
