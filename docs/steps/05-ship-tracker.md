# Step 5: Ship tracker

**Goal:** turn a stream of AIS messages into an accurate picture of nearby ships.

## Input

One JSON object per UDP datagram or recording line. Field names below are from the
[AIS-catcher JSON reference](https://jvde-github.github.io/AIS-catcher-docs/references/JSON-decoding/).

| Types | Used for | Fields |
|---|---|---|
| 1, 2, 3 | Class A position | `lat`, `lon`, `speed`, `course`, `heading`, `status` |
| 18, 19 | Class B position (19 also has name, type and dimensions) | `lat`, `lon`, `speed`, `course`, `heading` |
| 5 | Class A details | `shipname`, `callsign`, `shiptype`, `destination`, `to_bow`, `to_stern`, `to_port`, `to_starboard` |
| 24 | Class B details, in two parts (`partno`) | `shipname`, `shiptype`, `callsign`, dimensions |
| 4, 11 | UTC time from base stations | `timestamp` |

Every message has `type` and `mmsi`. AIS-catcher omits unavailable values, so all other fields are optional.
Ignore other types, and never crash on malformed input.

## Rules

- Key ships by MMSI. Merge new values into the record; a missing field never erases a known one.
- Only ships appear on screen: exclude base stations, navigation aids (type 21) and aircraft (type 9). They sometimes
  send a ship's message types too, so also exclude their MMSIs: starting 00, 99 and 111, and 97 for emergency beacons.
- Position and details arrive separately, and Class A details only about every 6 minutes. A ship may be
  tracked for a while without a name, so fall back to showing its MMSI.
- Trim names and destinations. Treat blank as missing, and also ship type 0, which AIS uses for "unknown".
- Length = `to_bow + to_stern`; beam = `to_port + to_starboard`, in metres. A zero total means unknown.
  If `to_bow` and `to_port` are both 0 but the size is known, the antenna position is unknown: draw no dot.
- Remove ships unheard for 24 hours, and cap the total at 1000, dropping the ones heard longest ago.

## Geofence

A polygon of lat/lon points in the config. An **entry** is a ship moving from outside (or unknown) to inside.

- Ignore moored or anchored ships: speed below about 0.5 knots. If one starts moving inside, count that as an entry.
- To stop GPS jitter causing repeats, a ship must be outside for 2 minutes before it can enter again. Being stopped
  counts the same as being outside. So a ferry that enters, docks and later leaves causes two entries, but one whose
  speed wavers around 0.5 knots doesn't cause a stream of them.
- A ship that has never sent its speed counts as moving: better to show it than to miss it.
- Draw the polygon wider than the actual view, towards approaching traffic, to allow for display delay.

## Interface

The tracker is pure logic: `apply(message, now)` returns any geofence events, and queries take `now`.
Nothing in it reads a clock, which makes replay and tests deterministic.

## Done when

- [x] Tests cover merging, two-part type 24, missing fields, expiry, geofence entry, jitter and moored ships.
- [ ] Replaying the step 2 recording gives a believable ship list.

## Results

- `src/message.rs` parses the JSON and `src/tracker.rs` is the tracker and geofence. Every rule above has a test, and
  the tests also pass as a Pi build under emulation. Nothing has run on the Pi.
- **Only tested with simulated data.** There is no recording yet, because reception needs the final location.
- `src/app.rs` shows a plain list of ships until step 6, and logs geofence entries. It redraws only when a message
  arrives, so ages stand still if the signal stops. Step 8 fixes that.
- AIS-catcher's documentation and source confirm that it leaves out unknown values, except that it sends 0 for unknown
  ship type and size. The parser drops both, plus anything out of range, and keeps the rest of the message.
- For step 6, `Tracker` has `ships(now)` (latest first), `ship(mmsi, now)` and `utc(now)`. A ship's `last_position` can
  be older than its `last_heard`. UTC comes from the `jiff` crate, which the logger already used.

Check with the first real recording:

- Whether anchored ships drift faster than 0.5 knots and cause false entries. If so, use `status` as well (1 is anchored,
  5 is moored). We don't yet, because crews often forget to change it.
- Whether ships really send type 27 (long range) near us. We ignore it, as its positions are only good to about 200 m.
