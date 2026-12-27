# Step 8: Automatic app

**Goal:** the parts run together and choose what to show without any input.

## Threads

- **Input:** runs the chosen input module and forwards messages over a channel.
- **Core:** owns the tracker and scheduler, and renders.
- **Output:** runs the chosen output module and draws the newest frame. Keep it on the main thread, which
  window libraries can require. A refresh takes seconds, so it must not block the core. The core
  sends one frame at a time and waits to hear that it is shown (built in step 4).

## Screen rules

Starting values, all configurable:

1. A geofence entry shows the geofence screen and holds it for 5 minutes. A newer entry replaces it.
2. Otherwise alternate table and map every 5 minutes.
3. Use a full refresh when switching screens, and a partial one for changes within a screen, such as positions,
   speeds, ages or a name arriving late. After 5 partials in a row, make the next one full.
4. Full and partial have separate minimum gaps. Both start at 180 s (Waveshare's recommendation). An update
   blocked by a gap happens as soon as it ends, using the latest data.
5. Skip a refresh when the image is unchanged, but do one at least every 24 hours.
6. If no AIS messages arrive for 15 minutes, show "no signal" with the time since the last one.

**Open decision:** rule 4 means a passing ship can appear up to 3 minutes late. First try enlarging the
geofence so ships trigger it before they are visible. If that isn't enough, decide with the user whether
to shorten either gap. Partial refresh makes frequent updates look good, but Waveshare doesn't say it is exempt from
the 180 s, so the effect on panel life is unknown.

The scheduler is pure logic like the tracker: it takes time and events, and returns what to draw.

## Done when

- [ ] Scheduler tests cover each rule using simulated time.
- [ ] Every step 4 scenario behaves sensibly in the emulator, with no refresh limit warnings.
- [ ] A real ship passing the window appears on the panel.
- [ ] A 24-hour run on the Pi shows no crashes or memory growth.

## Results

_None yet._
