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
- Only ships appear on screen: exclude base stations, navigation aids (type 21) and aircraft (type 9).
- Position and details arrive separately, and Class A details only about every 6 minutes. A ship may be
  tracked for a while without a name, so fall back to showing its MMSI.
- Trim names and destinations. Treat blank as missing.
- Length = `to_bow + to_stern`; beam = `to_port + to_starboard`, in metres. A zero total means unknown.
  If `to_bow` and `to_port` are both 0 but the size is known, the antenna position is unknown: draw no dot.
- Remove ships unheard for 24 hours, and cap the total count.

## Geofence

A polygon of lat/lon points in the config. An **entry** is a ship moving from outside (or unknown) to inside.

- Ignore moored or anchored ships: speed below about 0.5 knots. If one starts moving inside, count that as an entry.
- To stop GPS jitter causing repeats, a ship must be outside for 2 minutes before it can enter again.
- Draw the polygon wider than the actual view, towards approaching traffic, to allow for display delay.

## Interface

The tracker is pure logic: `apply(message, now)` returns any geofence events, and queries take `now`.
Nothing in it reads a clock, which makes replay and tests deterministic.

## Done when

- [ ] Tests cover merging, two-part type 24, missing fields, expiry, geofence entry, jitter and moored ships.
- [ ] Replaying the step 2 recording gives a believable ship list.

## Results

_None yet._
