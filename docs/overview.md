# Project overview

Project name: **ShipPosting**. Repo: <https://github.com/platinum95/ShipPosting>.

A self-contained e-paper display that shows nearby ships, using AIS radio signals received
directly from them. It needs no internet connection in normal use.

## How to use these docs

- Read this file first, then the file for the step you are working on.
- This file owns the goals, shared decisions and step status. Step files own implementation detail.
- When you finish or change something, update the step file, and the status table here.
- Record a changed decision by editing it in place and saying why. Don't leave contradictory text.
- Items marked **Verify** have not been checked on our hardware. Replace them with the result once tested.
- Never commit the home location: exact coordinates live only in the gitignored `config.toml`.

## Motivation

Inspired by [a Reddit project](https://old.reddit.com/r/raspberry_pi/comments/1ng9k67/an_epaper_display_to_show_which_ships_are_sailing/)
(also covered by [Raspberry Pi Official Magazine](https://magazine.raspberrypi.com/articles/e-ink-shipping-monitor)).
Its maker could glimpse ships between buildings and wanted to know what they were and where they were going.

| | Original | Ours |
|---|---|---|
| Computer | Pi Zero 2 W | Pi Zero 2 W |
| Receiver | Wegmatt dAISy Mini (decodes AIS itself) | NooElec NESDR SMART (generic SDR) + AIS-catcher |
| Display | Pimoroni Inky Impression 7.3" (colour, has buttons) | Waveshare 7.5" black/white (no buttons) |
| Application | Python | Rust |
| Screen changes | Not stated | Automatic |

We use an SDR because it is cheaper and the dAISy has a long lead time. The cost is that the Pi has
to do the radio decoding.

## End goals

1. **Geofence screen:** the latest ship to enter a user-defined area, normally what is visible from the
   window. Shows a to-scale blueprint with length, beam and a dot for the GPS antenna, plus name, MMSI,
   callsign, type, destination and speed.
2. **Table screen:** the 20 most recently heard ships, with name, type and last seen.
3. **Map screen:** ships heard in the last 5 minutes, drawn over a local coastline.
4. Screens change automatically, and a ship entering the geofence takes priority.
5. Starts unattended after power-on or a power cut, and runs indefinitely with networking disabled.

Out of scope for now: buttons or other input, ship photos, online lookups, battery power, enclosure.

## Architecture

```text
     INPUT MODULE                     CORE                      OUTPUT MODULE
  udp    (live radio)     |                              |   epaper (real panel, Pi only)
  replay (recording)      +-> tracker -> scheduler ------+-> window (emulator, PC only)
  sim    (fake ships)     |              -> renderer     |   png    (files, anywhere)

Live radio: antenna -> NESDR SMART -> AIS-catcher (own service) -> JSON over UDP -> udp module
```

Input and output are separate, swappable modules, picked independently at startup. The core doesn't know which
are in use. This lets us run the real app on the PC with real or fake data and an emulated display; see
[step 4](steps/04-testbed.md).

## Decisions

| Decision | Reason |
|---|---|
| AIS-catcher decodes; our app never touches the SDR | Mature, and handles the hard part |
| UDP between the two | Either process can restart without breaking the other, and the Pi can feed the app on the PC during development. Localhost only in the finished product |
| Swappable input and output modules | Any mix of real or fake signal and display, on Pi or PC |
| `epdsi` crate drives the panel, with partial refresh | Supports full, fast and partial. `epd-waveshare` has no partial refresh for this panel. Fallback: our own driver |
| Rust app, plain threads and channels, no async runtime | User's choice of language; the workload is tiny |
| Always powered on | User's choice. Boot time is a nice-to-have; surviving power cuts still matters |
| Automatic screen switching, no input hardware | User's choice, to keep the first version simple |
| Portrait layout, 480 x 800 | Matches the original. **Verify** it suits our map area |
| Bundled offline map data | No internet at runtime |
| Elapsed time from the monotonic clock | The Pi has no battery-backed clock; see below |

### Time without a network

With networking off, the Pi can't fetch the time and its clock may be wrong after a power cut.

- Ship ages and timeouts always use the monotonic clock.
- "Last seen" is shown as an age ("2 min ago"), not a clock time as in the original.
- AIS base stations broadcast UTC (message types 4 and 11). If we hear one, the header can show the
  real time. Otherwise it shows none. An RTC module is the fallback if this proves unreliable.

## Steps and status

| # | Step | Needs | Status |
|---|---|---|---|
| 1 | [Pi setup](steps/01-pi-setup.md) | Pi | Done |
| 2 | [AIS reception](steps/02-ais-reception.md) | 1 | Software working; antenna, reception and recording need the final location |
| 3 | [Rust project and dev workflow](steps/03-rust-project.md) | 1 for deploying | Done |
| 4 | [Testbed](steps/04-testbed.md) | 3 | Done, except live messages from the Pi to the PC |
| 5 | [Ship tracker](steps/05-ship-tracker.md) | 4; real data from 2 is helpful | Done with simulated data; check with a real recording |
| 6 | [Screens](steps/06-screens.md) | 4, 5 | Done with simulated data; check with a real recording |
| 7 | [E-paper output](steps/07-epaper-output.md) | 1, 4 | Works on the panel; unplugged test and partial limit open |
| 8 | [Automatic app](steps/08-automatic-app.md) | 5, 6 (7 for the real panel) | Works on the panel with simulated ships; 24-hour run not started, real ship needs the final location |
| 9 | [Unattended deployment](steps/09-deployment.md) | 7, 8 | Not started |

Steps 3 to 6, and most of 8, need only the PC.
Do step 2 early. Reception with our antenna is the biggest unknown, and nothing else matters without it.

## Open questions

- [x] Home location, map area and geofence: set in `config.toml`. Adjust the geofence once we see real traffic.
- [x] Exact display revision: 7.5" V2, and Waveshare's current V2 code suits it (step 7).
- [ ] Is the 433 MHz antenna good enough? Needs the final location. (step 2)
- [x] How often may we refresh? At most every 5 s, full or partial. User's choice; see [step 7](steps/07-epaper-output.md#refresh-limits).
