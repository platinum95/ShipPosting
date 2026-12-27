# Step 2: AIS reception

**Goal:** AIS-catcher reliably decodes real ships on the Pi, and we have a recording for development.

## Antenna

AIS uses 161.975 and 162.025 MHz. Ours is a JCD402 433 MHz SMA antenna, so it is badly mismatched.
Being close to the sea may make up for that, so test it before buying anything.

- Check it is SMA and not RP-SMA; the two screw together but may not make contact.
- Test upright, at the window facing the water, away from the Pi and its power supply.
- Fallback: a half-wave dipole for 162 MHz, with two arms of roughly 45 cm. Cheap to make or buy.

## Install

`scripts/pi-setup.sh` does all of this; see [step 1](01-pi-setup.md#setup-script). It uses the
[official installer](https://jvde-github.github.io/AIS-catcher-docs/installation/ubuntu-debian/)
with its pre-built package option (`-p`), then:

- **Turns off community sharing.** The default config sends everything received to aiscatcher.org, which would reveal
  our approximate location.
- Sends full JSON with receive times to our app.
- Starts the service and enables it at boot. The installer alone does neither.

Service: `ais-catcher.service`. Config: `/etc/AIS-catcher/config.json` and `config.cmd`. The script changes only its own
settings, so gain set by hand in `config.json` survives a rerun.

## Tasks

1. Stop the service while testing by hand; only one process can use the SDR.
2. List devices with `AIS-catcher -l`, then run `AIS-catcher -v 10 -o 5` for full JSON on stdout.
3. Compare a few tuner gains, starting at `-gr tuner auto rtlagc on`. Very close ships can overload the
   receiver, so more gain is not always better.
4. Check CPU use, temperature and "buffer overrun" messages. If it can't keep up, try `-s 288K`.
5. Run for at least an hour and save the JSON as a recording.
   Include `-M T`, which adds the receive time to each message; step 4's replay needs it.
6. Compare the ships heard against a public AIS map, by eye.
7. Set the service to send full JSON to our app. The setup script does this in `config.json`. By hand, the equivalent is
   `-u 127.0.0.1 10110 msgformat JSON_FULL -M T`
   ([UDP docs](https://jvde-github.github.io/AIS-catcher-docs/configuration/output/UDP/)).

The built-in web viewer (`-N 8100`) helps during testing. Turn it off for the final setup.

## Privacy

Recordings reveal our approximate location. Keep them in a gitignored `recordings/` folder; test
fixtures that get committed must be synthetic or have shifted positions.

## Done when

The open checks need the Pi at its final location, near the sea.

- [ ] Ships visible from the window are decoded while they pass.
- [x] One hour runs with no buffer overruns.
- [ ] A recording is saved, including types 5 and 24 (names and dimensions).
- [ ] We know whether base station messages (type 4) are heard.
- [x] JSON arrives on UDP port 10110.

## Results

### Away from the sea, 2026-12-27

This proves the software and hardware work, and says nothing about the antenna. No ships were heard, as expected.

One hour by hand with `AIS-catcher -v 10 -o 5 -M T`, automatic tuner gain, `rtlagc` on:

| | |
|---|---|
| Version | 0.71~3924, 32-bit package |
| Messages | 0 |
| Buffer overruns | 0 |
| CPU | 31% of one of the four cores |
| Temperature | 40 °C average, 44 °C highest |
| AIS-catcher memory | 20 MB |
| Power | `0x0` in all 365 samples |

- That hour was on the 32-bit OS. On the 64-bit OS since, the same version uses about 15% of one core and 22 MB, at 40 °C.
  That was a 45-second check, not another hour.
- The default 1536K sample rate keeps up, so `-s 288K` isn't needed.
- The JSON output was tested with published sample messages of types 1, 4 and 5 read from a file, through both the command-line
  form and the service's own config. All arrived on port 10110 with `rxuxtime`, and names and dimensions for type 5.
  Nothing from the radio has gone through it yet.

### At the final location

_None yet. Record antenna position, gain, messages per minute, furthest ship, and CPU with real traffic._
