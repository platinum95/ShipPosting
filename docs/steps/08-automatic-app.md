# Step 8: Automatic app

**Goal:** the parts run together and choose what to show without any input.

## Threads

- **Input:** runs the chosen input module and forwards messages over a channel.
- **Core:** owns the tracker and scheduler, and renders.
- **Output:** runs the chosen output module and draws the newest frame. Keep it on the main thread, which
  window libraries can require. A refresh takes seconds, so it must not block the core. The core
  sends one frame at a time and waits to hear that it is shown (built in step 4).

## Screen rules

Default values. All are settings in the `[display]` part of the config file:

1. A geofence entry shows the geofence screen and holds it for 5 minutes. A newer entry replaces it, but
   not before the first ship has been shown for 30 s.
2. Otherwise alternate table and map every 5 minutes.
3. Use a full refresh when switching screens or ships, and a partial one for changes within a screen. After 5 partials in a
   row, make the next one full.
   - Missing details of the ship on the geofence screen, such as its name, show after 5 s.
   - New ages, positions and speeds show at most every 5 minutes.
4. Full and partial have separate minimum gaps. Both start at 5 s ([why](07-epaper-output.md#refresh-limits)). An update
   blocked by a gap happens as soon as it ends, using the latest data.
5. Skip a refresh when the image is unchanged, but do one at least every 24 hours.
6. If no AIS messages arrive for 15 minutes, show "no signal" with the time since the last one. When they return, wait
   30 s before showing the table, so that it has more than one ship. A geofence entry doesn't wait.

### How often to refresh

The panel is rated for 1,000,000 refreshes or 5 years, which is about 548 a day. In busy traffic something changes nearly all
the time, so only a geofence entry and late details refresh at once. The user chose 5 minutes for everything else.

| Simulated day | Refreshes | 1,000,000 would last |
|---|---|---|
| No signal at all | 29 | Far over 5 years |
| Quiet: 10 ships pass | 292 | 9 years |
| Busy port: 240 ships pass | 480 | 6 years |

Entries at random times add more than these evenly spaced ones: a rough model gave 674 a day for 480 entries, or 4 years.
With 3 minutes instead of 5, even a quiet day would need about 580.

The scheduler is pure logic like the tracker: it takes time and events, and returns what to draw.

## Done when

- [x] Scheduler tests cover each rule using simulated time.
- [x] Every step 4 scenario behaves sensibly in the emulator, with no refresh limit warnings.
- [ ] A real ship passing the window appears on the panel.
- [ ] A 24-hour run on the Pi shows no crashes or memory growth.

## Results

Tested on 2026-12-28, **only with simulated ships**. The real ship has to wait for the final location.

- `src/scheduler.rs` has the rules, with a test for each. `Core` in `src/app.rs` uses it without reading a clock, so
  `tests/testbed.rs` can run whole days and every scenario in virtual time, and check the refresh limits.
- All 6 scenarios ran through the real app with PNG output, not the window. The order, timing and images were right, with no
  limit warnings.
- On the Pi and panel, a 6-minute run with shortened times showed every screen correctly, with 5 full switches after the
  first screen, late details and "no signal". It gave no warnings. The Pi can also save PNGs.
- **The 24-hour run hasn't been started yet.** It is ready; see below.

### Choices

- **30 s for each entry** (user's choice). The spec let a newer ship replace one after about 5 s. If a third enters
  meanwhile, the one in the middle is never shown.
- **After a geofence entry, the other screen comes next**, not the one it interrupted. Otherwise frequent entries could keep the
  map from ever showing.
- **The same ship entering again only extends the hold.** There is nothing new to show.
- **Any readable message counts as signal**, even from a buoy or base station. So "no signal" can also mean that nothing is
  in range, and the screen says "if ships are about".
- **"No signal" rounds its time down** ("over 30 min"), so it stays true and needs only 4 refreshes in the first hour and
  then 1 an hour. It has no clock, which would go out of date.
- **The config rejects settings that break the refresh limits**, such as gaps below 5 s.
- `--screen` holds one screen, and never shows "no signal". `--refresh-gap` is gone; `--pattern-gap` is only for test patterns.

### The 24-hour run

The PC starts it, and it carries on without SSH:

```bash
SHIPPOSTING_PI=user@host scripts/deploy.sh
```

```bash
SHIPPOSTING_PI=user@host scripts/start-soak.sh
```

`scripts/soak.py` on the Pi sends the app all the scenarios in a loop over UDP, as AIS-catcher would. Expect about 330
refreshes. Don't restart the Pi or unplug the panel meanwhile. To check it:

```bash
ssh user@host 'tail -n 3 ~/shipposting/soak/results.csv; tail -n 5 /tmp/shipposting-soak.log'
```

- `results.csv` gets memory use and the refresh count every 10 minutes, about 10 kB in all. The log is in RAM, at most about
  5 MB, and is lost on a restart.
- It passed if the last line says `exited with 0` after 24 hours, `warnings` is 0, and memory stops growing after the first loop
  of about 6 hours.
- The script has been tried only on the PC with PNG output, including closing the terminal that started it.
