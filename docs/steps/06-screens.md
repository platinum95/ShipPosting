# Step 6: Screens

**Goal:** all three screens render on the PC as PNGs that look right in pure black and white.

## Drawing

- Draw into our own 480 x 800, 1-bit framebuffer implementing `embedded-graphics`' `DrawTarget`. Every
  output module consumes it, so the emulator and PNGs match the panel pixel for pixel.
- Use bitmap fonts (`u8g2-fonts`): crisp in 1-bit, where thresholded anti-aliased text looks rough. Licences are in
  [third-party.md](../third-party.md).
- Develop against the emulator window with step 4's scenarios.
- Render functions take a snapshot and return a framebuffer. They do no I/O.
- Header on geofence and table: ship icon, title, and date/time only when known (see overview).

## Geofence

Top to bottom, as in the original: header, boxed blueprint, large ship name, then rows for MMSI, callsign,
vessel type, destination and speed.

- Under the name, show when it was last heard, because the latest ship can be hours old. Added to the spec.
- Blueprint: hull pointing right with a pointed bow, dimension lines for length and beam, and a dot at the
  antenna. Facing right, port is the top edge.
- Use one scale for both axes, so proportions are true. Label in metres (`31 m`). The original's photos label
  a tug 312 x 122, which cannot be metres, so check ours against known ships.
- Unknown size: generic outline marked "size unknown". If only the length or beam is known, assume the usual 6:1
  shape and label the other `? m`.
- No ship yet: say so, rather than leaving the screen blank.

## Table

Up to 20 rows: name, type, last seen as an age. Newest first. Shorten long text to fit its column.

## Map

- Coastline source: [OpenStreetMap land polygons](https://osmdata.openstreetmap.de/data/land-polygons.html)
  (WGS84). A PC-side script clips and simplifies them to our area; only the small result is shipped.
- **Verify** the detail is good enough. Rivers above the coastline limit and docks may need OSM water areas too.
- Projection: scale longitude by the cosine of the centre latitude. That is accurate enough at this size.
- Land white, water in a light dot pattern, ships as solid markers pointing along heading, or course if absent.
  Draw a circle if there is neither. Ignore the course of a stopped ship, which is only GPS noise.
- Show ships whose *position* is at most 5 minutes old. One heard since, but without a position, may have moved.
- Label ships by name. Move labels to avoid overlaps, and drop the least recent if they don't fit.
- Show the home position as a house and the geofence as a dashed outline.
- The data is under the ODbL: show "© OpenStreetMap contributors" on the map. The text comes from the map file, so
  that the made-up coastline doesn't claim it.
- The generated map file reveals our area. Keep it gitignored, with the script committed.

## Done when

- [x] Image comparison tests cover each screen: normal, empty, missing data and very long names.
- [ ] Replayed real data looks good for all three screens.
- [x] The user has approved the layouts from the PNGs.
- [ ] The map shows the real coastline of our area.

## Results

- All three screens work on the PC, in `src/render/`. `--screen geofence`, `table` or `map` picks one until step 8.
- **Only tested with simulated ships and a made-up coastline.** There is no recording yet, because reception needs the
  final location. Nothing has run on the Pi or the panel, but the tests, including the images, pass as a Pi build under
  emulation.
- **The real map isn't made yet.** It needs `config.toml`, the map area and a 930 MB download. `scripts/make-map.py`
  was tested on a small file in the same format as the download, made from the made-up coastline.
- `tests/screens.rs` compares screens with the images in `tests/images/`. After a deliberate change, run
  `UPDATE_IMAGES=1 cargo test --test screens` and look at what changed.
- The `busy-port` scenario has 45 ships. Simulated Class B ships no longer send a heading, like most real ones.
- Most text has capitals 14 to 35 pixels tall, or about 3 to 7 mm. **Verify** on the panel that it can be read from a
  metre or two. The map credit is the smallest, at about 2 mm.
- Times are in UTC and say so, because the app doesn't know the local time zone.
- In a crowded dock, most ships have no label.

### Making the map

1. Download `land-polygons-split-4326.zip` into `map-data/`.
2. Run `scripts/make-map.py --land map-data/land-polygons-split-4326.zip --width-km 20`. Add `--east-km` and
   `--north-km` to move the centre away from home.
3. Set `map = "map.json"` in `config.toml`. The path is relative to the config file. Without it, the map is all sea.
