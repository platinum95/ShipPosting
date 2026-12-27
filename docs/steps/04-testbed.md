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
  either AIS-catcher's `rxuxtime` (added by `-M T`) or one added by our own recorder.
- **`sim`**: ships generated from a scenario file.

### Live radio on the PC

Simplest: leave the SDR on the Pi and add a second AIS-catcher UDP output pointing at the PC's address. The app on
the PC then listens on the LAN instead of localhost. The PC's firewall may need to allow the port.

Alternatively, plug the SDR into the PC and run AIS-catcher there. Its installer doesn't list Manjaro/Arch as
supported, so that probably means building from source or using Docker. **Verify** only if we need it.

### Simulator scenarios

TOML files in `scenarios/`, using a made-up location so they can be committed. Each ship has an MMSI, optional
details, a route of waypoints with speeds, a start time, and Class A or B. Randomness uses a fixed seed.
Messages follow roughly real timing: frequent positions, with details only every few minutes.

Starting set:

| Scenario | Checks |
|---|---|
| `passing-ship` | Geofence entry and exit |
| `busy-port` | 40+ ships: full table, crowded map labels, moored ships |
| `awkward-data` | No name, no size, longest names, details arriving late, malformed messages |
| `silence` | Signal stops, then returns |
| `two-at-once` | A second entry while the first is showing |

## Output modules

One trait, `DisplayOutput`: show this frame using this refresh mode (full, fast or partial), then report when done
or failed. The caller picks the mode, so refresh rules are tested the same way everywhere.

- **`epaper`**: the real panel (step 7).
- **`png`**: one numbered file per refresh, with time and refresh mode in the filename.
- **`window`**: the emulator, using `minifb`. **Verify** it works on this PC's Wayland session.

### What the emulator imitates

- Exact pixels, at 1x or 2x scale, in e-paper-like grey and off-black.
- Refresh time: about 4 s full, 1.5 s fast and 0.4 s partial, blocking new frames as the real panel does.
- A flash on full refresh, and none on partial.
- Rough ghosting that builds up with partial refreshes and clears on a full one.
- A status line outside the panel area: mode, time since last refresh, and partials since the last full.
- A warning in the log when the app breaks a refresh limit.

Timing and flashing can be turned off for quick UI work. Ghosting is only a reminder. How real partial refreshes
look, and how much ghosting is acceptable, must be judged on the panel.

## Time

The app takes time from one clock object, never directly from the system. Simulated and replayed runs can go faster,
for example `--speed 20`, and every timeout, age and refresh limit scales with it. Live input always runs at 1x.

## Tasks

1. Define the input and output traits, frame type and clock.
2. Build `png`, then `window`, showing a test pattern.
3. Build `replay` and `udp`.
4. Build `sim` with `passing-ship`, then add the other scenarios as later steps need them.
5. Add a temporary text screen listing messages received, to prove the whole path works.

## Done when

- [ ] `sim` and `replay` both drive the window and PNG outputs on the PC.
- [ ] The same binary options work on the Pi with PNG output.
- [ ] The same scenario and seed always produce the same messages.
- [ ] Live messages from the Pi appear in the window on the PC.

## Results

_None yet._
