# Step 4: Testbed

**Goal:** run the real app on the development PC with any mix of real or fake signals and displays.

The testbed is not a separate program. It is the same app with different modules plugged in at its two edges,
so what we test is what ships.

## Combinations

Input and output are chosen independently at startup, for example `--input sim --output window`.

| | Window (emulator) | PNG files | Real e-paper |
|---|---|---|---|
| **Simulated ships** | PC: everyday UI work | PC or Pi: automated tests | Pi: display work with no radio |
| **Recording** | PC: repeatable real data | PC or Pi | Pi |
| **Live radio** | PC: real ships, emulated screen | PC or Pi | Pi: the finished product |

The e-paper needs the Pi's SPI and GPIO pins, so it can't be driven from the PC. The window needs a desktop, so
it isn't built for the Pi.

## Input modules

All of them deliver the same thing: AIS-catcher-style JSON text, one message at a time, into a channel.
The simulator emits JSON rather than ready-made ship records, so our parser is always exercised.

- **`udp`**: live messages from AIS-catcher. The app doesn't care which machine sent them.
- **`replay`**: a recording, at real or faster speed. Recordings therefore need a receive time per message:
  AIS-catcher's `rxuxtime`, added by `-M T`. Lines without one follow straight after the line before.
- **`sim`**: ships generated from a scenario file.

### Live radio on the PC

Simplest: leave the SDR on the Pi and add a second AIS-catcher UDP output pointing at the PC's address. The app on
the PC then listens on the LAN instead of localhost. The PC's firewall may need to allow the port.

Alternatively, plug the SDR into the PC and run AIS-catcher there. Its installer doesn't list Manjaro/Arch as
supported, so that probably means building from source or using Docker. **Verify** only if we need it.

### Simulator scenarios

TOML files in `scenarios/`, using a made-up location so they can be committed. Each ship has an MMSI, optional
details, a route of waypoints with speeds and stops, a start time, and Class A or B. `[[raw]]` entries send any text as
it is. Randomness uses a fixed seed.
Messages follow roughly real timing: frequent positions, with details only every few minutes.

Starting set:

| Scenario | Checks |
|---|---|
| `passing-ship` | Geofence entry and exit |
| `busy-port` | 40+ ships: full table, crowded map labels, moored ships |
| `awkward-data` | No name, no size, longest names, details arriving late, malformed messages, things that aren't ships |
| `moored-ships` | A ship moored in the geofence, and a ferry that arrives, stops and leaves |
| `silence` | Signal stops, then returns |
| `two-at-once` | A second entry while the first is showing |

## Output modules

One trait, `DisplayOutput`: show this frame using this refresh mode (full, fast or partial), and return when done
or failed. The caller picks the mode, so refresh rules are tested the same way everywhere.

`output::run` tells the core when each refresh has finished, and the core sends at most one frame at a time. So
frames never queue up, and the gap between refreshes is measured from the end of the last one. It also logs a
warning, for every output, when the app breaks a refresh limit.

- **`epaper`**: the real panel (step 7).
- **`png`**: one numbered file per refresh, with time and refresh mode in the filename. Each run gets its own folder
  in `out/`.
- **`window`**: the emulator, using `minifb`. It works on this PC's Wayland session with no extra packages.

### What the emulator imitates

- Exact pixels, at 1x or 2x scale, in e-paper-like grey and off-black.
- Refresh time: about 4 s full, 1.5 s fast and 0.4 s partial, blocking new frames as the real panel does.
- A flash on full refresh, and none on partial.
- Rough ghosting that builds up with partial refreshes and clears on a full one.
- A status line outside the panel area: mode, time since last refresh, and partials since the last full.

`--instant` turns timing and flashing off for quick UI work. Ghosting is only a reminder. How real partial refreshes
look, and how much ghosting is acceptable, must be judged on the panel.

## Time

The app takes time from one clock object, never directly from the system. Simulated and replayed runs can go faster,
for example `--speed 60`, and every timeout, age and refresh limit scales with it. Live input always runs at 1x.
Emulated refreshes speed up too, so above about 60x they are too quick to see.

## Commands

`--config config.example.toml` can be left out once you have a `config.toml`.

| Command | Does |
|---|---|
| `cargo run -- --config config.example.toml --input sim --output window --speed 60` | Simulated ships in the emulator |
| `cargo run -- --config config.example.toml --input replay --recording FILE --output window` | A recording in the emulator |
| `cargo run -- --config config.example.toml --input udp --output window --refresh-gap 10` | Live messages, updating more often than the real panel should |
| `cargo run -- --config config.example.toml --input sim --output png --speed 1000` | Save PNGs quickly |

Close the window or press Escape to quit. `cargo run -- --help` lists the rest.

## Tasks

1. Define the input and output traits, frame type and clock.
2. Build `png`, then `window`, showing a test pattern.
3. Build `replay` and `udp`.
4. Build `sim` with `passing-ship`, then add the other scenarios as later steps need them.
5. Add a temporary text screen listing messages received, to prove the whole path works. (Replaced in step 5.)

## Done when

- [x] `sim` and `replay` both drive the window and PNG outputs on the PC.
- [ ] The same binary options work on the Pi with PNG output.
- [x] The same scenario and seed always produce the same messages.
- [ ] Live messages from the Pi appear in the window on the PC.

## Results

- Inputs `udp`, `replay` and `sim`, and outputs `png` and `window`, all work on the PC. UDP was tested with messages
  sent from the PC itself, not from the Pi or a real radio.
- The `passing-ship`, `awkward-data` and `moored-ships` scenarios exist. Add the others with the steps that need them;
  `silence` needs a new scenario setting.
- The tests also pass as a Pi build under emulation, but nothing has run on the Pi yet.
- `src/app.rs` is temporary: a message list at first, and a ship list since step 5. Steps 6 and 8 replace it, keeping its one-frame-at-a-time logic.
- The `--refresh-gap` option is temporary too, until step 8 adds refresh settings.
