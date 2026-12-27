# Step 2: AIS reception

**Goal:** AIS-catcher reliably decodes real ships on the Pi, and we have a recording for development.

## Antenna

AIS uses 161.975 and 162.025 MHz. Ours is a JCD402 433 MHz SMA antenna, so it is badly mismatched.
Being close to the sea may make up for that, so test it before buying anything.

- Check it is SMA and not RP-SMA; the two screw together but may not make contact.
- Test upright, at the window facing the water, away from the Pi and its power supply.
- Fallback: a half-wave dipole for 162 MHz, with two arms of roughly 45 cm. Cheap to make or buy.

## Install

The [official installer](https://jvde-github.github.io/AIS-catcher-docs/installation/ubuntu-debian/)
has a pre-built package option (`-p`):

```bash
curl -fsSL https://raw.githubusercontent.com/jvde-github/AIS-catcher/main/scripts/aiscatcher-install -o aiscatcher-install
```

Read the script, then run it:

```bash
sudo bash aiscatcher-install -p
```

Service: `ais-catcher.service`. Config: `/etc/AIS-catcher/config.json` and `config.cmd`.

## Tasks

1. Stop the service while testing by hand; only one process can use the SDR.
2. List devices with `AIS-catcher -l`, then run `AIS-catcher -v 10 -o 5` for full JSON on stdout.
3. Compare a few tuner gains, starting at `-gr tuner auto rtlagc on`. Very close ships can overload the
   receiver, so more gain is not always better.
4. Check CPU use, temperature and "buffer overrun" messages. If it can't keep up, try `-s 288K`.
5. Run for at least an hour and save the JSON as a recording.
   Include `-M T`, which adds the receive time to each message; step 4's replay needs it.
6. Compare the ships heard against a public AIS map, by eye.
7. Set the service to send full JSON to our app. **Verify** the syntax, which is inferred from the
   [UDP docs](https://jvde-github.github.io/AIS-catcher-docs/configuration/output/UDP/):
   `-u 127.0.0.1 10110 msgformat JSON_FULL`

The built-in web viewer (`-N 8100`) helps during testing. Turn it off for the final setup.

## Privacy

Recordings reveal our approximate location. Keep them in a gitignored `recordings/` folder; test
fixtures that get committed must be synthetic or have shifted positions.

## Done when

- [ ] Ships visible from the window are decoded while they pass.
- [ ] One hour runs with no buffer overruns.
- [ ] A recording is saved, including types 5 and 24 (names and dimensions).
- [ ] We know whether base station messages (type 4) are heard.
- [ ] JSON arrives on UDP port 10110.

## Results

_None yet. Record antenna position, gain, messages per minute, furthest ship, CPU and temperature._
