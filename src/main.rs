use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use clap::{Parser, ValueEnum};
use log::{error, info};
use shipposting::app::{self, Event, View};
use shipposting::clock::Clock;
use shipposting::coast::CoastMap;
use shipposting::config::Config;
use shipposting::input::replay::ReplayInput;
use shipposting::input::sim::{Scenario, SimInput};
use shipposting::input::udp::UdpInput;
use shipposting::input::{InputError, MessageInput, MessageSink};
use shipposting::output::png::PngOutput;
use shipposting::output::{self, DisplayOutput, OutputError, RefreshMode};
use shipposting::pattern;
use shipposting::render::{MapSettings, Screen};
use shipposting::tracker::Tracker;

/// Shows nearby ships on an e-paper display using AIS.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Settings file
    #[arg(long, default_value = "config.toml")]
    config: PathBuf,

    /// Where AIS messages come from
    #[arg(long, value_enum, default_value_t = Input::Udp)]
    input: Input,

    /// Recording to play, for --input replay
    #[arg(long, value_name = "FILE", required_if_eq("input", "replay"))]
    recording: Option<PathBuf>,

    /// Scenario to simulate, for --input sim
    #[arg(
        long,
        value_name = "FILE",
        default_value = "scenarios/passing-ship.toml"
    )]
    scenario: PathBuf,

    /// Where to show the screen
    #[arg(long, value_enum)]
    output: Output,

    /// Which screen to show
    #[arg(long, value_enum, default_value_t = ScreenArg::Table)]
    screen: ScreenArg,

    /// Folder for --output png. Each run gets its own subfolder
    #[arg(long, value_name = "FOLDER", default_value = "out")]
    png_dir: PathBuf,

    /// Double the size of the window
    #[cfg(feature = "window")]
    #[arg(long)]
    double_size: bool,

    /// Skip the refresh time and flashing in the window
    #[cfg(feature = "window")]
    #[arg(long)]
    instant: bool,

    /// Run faster than real time. Not for --input udp
    #[arg(long, default_value_t = 1.0, value_parser = parse_speed)]
    speed: f64,

    /// Seconds between refreshes. Below 5 is too often for the real panel, and
    /// a long run of short gaps wears it out
    #[arg(long, value_name = "SECONDS", default_value_t = 180)]
    refresh_gap: u64,

    /// Show a test pattern instead of ships, once for each refresh mode listed
    #[arg(long, value_name = "MODES", value_enum, value_delimiter = ',')]
    test_pattern: Vec<RefreshMode>,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Input {
    /// Live messages from AIS-catcher
    Udp,
    /// A recording
    Replay,
    /// Made-up ships
    Sim,
}

#[derive(Clone, Copy, ValueEnum)]
enum Output {
    /// PNG files
    Png,
    /// A window that imitates the panel
    #[cfg(feature = "window")]
    Window,
    /// The real panel
    #[cfg(feature = "epaper")]
    Epaper,
}

#[derive(Clone, Copy, ValueEnum)]
enum ScreenArg {
    /// The latest ship to enter the geofence
    Geofence,
    /// The 20 ships heard most recently
    Table,
    /// Ships in the last 5 minutes
    Map,
}

impl From<ScreenArg> for Screen {
    fn from(screen: ScreenArg) -> Self {
        match screen {
            ScreenArg::Geofence => Self::Geofence,
            ScreenArg::Table => Self::Table,
            ScreenArg::Map => Self::Map,
        }
    }
}

fn parse_speed(text: &str) -> Result<f64, String> {
    match text.parse() {
        Ok(speed) if (0.1..=1000.0).contains(&speed) => Ok(speed),
        _ => Err("must be a number from 0.1 to 1000".into()),
    }
}

fn main() -> ExitCode {
    // Logs go to stderr. Set RUST_LOG=debug for more detail.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), String> {
    if !args.test_pattern.is_empty() {
        return show_test_pattern(args);
    }
    let config = Config::load(&args.config).map_err(|e| e.to_string())?;
    if args.input == Input::Udp && args.speed != 1.0 {
        return Err("--speed only works with --input replay or sim".into());
    }
    let coast = match &config.map {
        Some(path) => CoastMap::load(path)?,
        None => CoastMap::blank(config.home),
    };
    let input = open_input(args, &config)?;
    let clock = Clock::new(args.speed);
    let mut output = open_output(args, clock)?;

    let (event_sender, events) = mpsc::channel();
    let (frame_sender, frames) = mpsc::channel();

    let input_events = event_sender.clone();
    thread::spawn(move || {
        match input.run(&clock, &MessageSink::new(input_events.clone())) {
            Ok(()) => info!("no more messages"),
            Err(InputError::Stopped) => return,
            Err(InputError::Failed(e)) => error!("{e}"),
        }
        // Fails only if the app is stopping anyway.
        let _ = input_events.send(Event::InputEnded);
    });
    let min_gap = Duration::from_secs(args.refresh_gap);
    let view = View {
        screen: args.screen.into(),
        map: MapSettings {
            coast,
            home: config.home,
            geofence: config.geofence.clone(),
        },
    };
    let tracker = Tracker::new(config.geofence);
    thread::spawn(move || app::run(&events, &frame_sender, &clock, min_gap, tracker, &view));

    match output::run(output.as_mut(), &frames, &event_sender, &clock) {
        Ok(()) | Err(OutputError::Closed) => Ok(()),
        Err(OutputError::Failed(e)) => Err(e),
    }
}

fn show_test_pattern(args: &Args) -> Result<(), String> {
    let clock = Clock::new(args.speed);
    let mut output = open_output(args, clock)?;
    let (event_sender, events) = mpsc::channel();
    let (frame_sender, frames) = mpsc::channel();
    let modes = args.test_pattern.clone();
    let gap = Duration::from_secs(args.refresh_gap);
    thread::spawn(move || pattern::run(&modes, &frame_sender, &events, &clock, gap));
    match output::run(output.as_mut(), &frames, &event_sender, &clock) {
        Ok(()) | Err(OutputError::Closed) => Ok(()),
        Err(OutputError::Failed(e)) => Err(e),
    }
}

fn open_input(args: &Args, config: &Config) -> Result<Box<dyn MessageInput>, String> {
    Ok(match args.input {
        Input::Udp => {
            let address = config.udp_listen;
            let input = UdpInput::bind(address)
                .map_err(|e| format!("can't listen for UDP on {address}: {e}"))?;
            info!("listening for UDP on {address}");
            Box::new(input)
        }
        Input::Replay => {
            let path = args.recording.as_ref().expect("clap requires it");
            let input = ReplayInput::open(path)
                .map_err(|e| format!("can't open recording {}: {e}", path.display()))?;
            Box::new(input)
        }
        Input::Sim => Box::new(SimInput::new(&Scenario::load(&args.scenario)?)),
    })
}

fn open_output(args: &Args, clock: Clock) -> Result<Box<dyn DisplayOutput>, String> {
    Ok(match args.output {
        Output::Png => {
            let output = PngOutput::create(&args.png_dir, clock)
                .map_err(|e| format!("can't save to {}: {e}", args.png_dir.display()))?;
            Box::new(output)
        }
        #[cfg(feature = "window")]
        Output::Window => {
            use shipposting::output::window::WindowOutput;
            match WindowOutput::open(clock, args.double_size, args.instant) {
                Ok(output) => Box::new(output),
                Err(OutputError::Failed(e)) => return Err(e),
                Err(OutputError::Closed) => return Err("the window closed".into()),
            }
        }
        #[cfg(feature = "epaper")]
        Output::Epaper => Box::new(output::epaper::EpaperOutput::open()?),
    })
}
