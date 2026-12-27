# Step 6: Screens

**Goal:** all three screens render on the PC as PNGs that look right in pure black and white.

## Drawing

- Draw into our own 480 x 800, 1-bit framebuffer implementing `embedded-graphics`' `DrawTarget`. Every
  output module consumes it, so the emulator and PNGs match the panel pixel for pixel.
- Use bitmap fonts (`u8g2-fonts`): crisp in 1-bit, where thresholded anti-aliased text looks rough.
- Develop against the emulator window with step 4's scenarios.
- Render functions take a snapshot and return a framebuffer. They do no I/O.
- Header on geofence and table: ship icon, title, and date/time only when known (see overview).

## Geofence

Top to bottom, as in the original: header, boxed blueprint, large ship name, then rows for MMSI, callsign,
vessel type, destination and speed.

- Blueprint: hull pointing right with a pointed bow, dimension lines for length and beam, and a dot at the
  antenna. Facing right, port is the top edge.
- Use one scale for both axes, so proportions are true. Label in metres (`31 m`). The original's photos label
  a tug 312 x 122, which cannot be metres, so check ours against known ships.
- Unknown size: generic outline marked "size unknown".
- No ship yet: say so, rather than leaving the screen blank.

## Table

Up to 20 rows: name, type, last seen as an age. Newest first. Shorten long text to fit its column.

## Map

- Coastline source: [OpenStreetMap land polygons](https://osmdata.openstreetmap.de/data/land-polygons.html)
  (WGS84). A PC-side script clips and simplifies them to our area; only the small result is shipped.
- **Verify** the detail is good enough. Rivers above the coastline limit and docks may need OSM water areas too.
- Projection: scale longitude by the cosine of the centre latitude. That is accurate enough at this size.
- Land white, water in a light dot pattern, ships as solid markers pointing along heading, or course if absent.
- Label ships by name. Move labels to avoid overlaps, and drop the least recent if they don't fit.
- Show the home position and geofence outline if they help.
- The data is under the ODbL: show "© OpenStreetMap contributors" on the map.
- The generated map file reveals our area. Keep it gitignored, with the script committed.

## Done when

- [ ] Image comparison tests cover each screen: normal, empty, missing data and very long names.
- [ ] Replayed real data looks good for all three screens.
- [ ] The user has approved the layouts from the PNGs.

## Results

_None yet._
