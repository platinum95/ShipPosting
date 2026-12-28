# Step 7: E-paper output

**Goal:** a framebuffer from step 6 appears correctly on the panel.

Source: [Waveshare manual](https://www.waveshare.com/wiki/7.5inch_e-Paper_HAT_Manual).

## Identify the panel first

We assume the **V2, 800 x 480**. Check the label on the back: other 7.5" models have different resolutions
and drivers. Waveshare uses separate code for V2 panels sold before and after September 2023
(`epd7in5_V2_old.py` and `epd7in5_V2.py`).

## Wiring

The HAT plugs onto the 40-pin header. Also check the driver board's switches against its own manual.

| Signal | BCM | Board pin |
|---|---|---|
| DIN (MOSI) | 10 | 19 |
| CLK (SCLK) | 11 | 23 |
| CS (CE0) | 8 | 24 |
| DC | 25 | 22 |
| RST | 17 | 11 |
| BUSY | 24 | 18 |
| PWR | 18 | 12 |

## Refresh limits

| Mode | Waveshare's figure |
|---|---|
| Full | 4 s, flickers |
| Fast | 1.5 s |
| Partial | 0.4 s; needs a full refresh after several |

**Our minimum is 5 s between refreshes**, full or partial. This is the user's choice.

Waveshare recommends at least 180 s, and doesn't say whether partial refreshes are exempt. Short tests at closer gaps
looked fine, but the long-term effect is unknown. The panel is rated for 1,000,000 refreshes or 5 years, and a refresh every
5 s without a break would use those up in about 2 months. So refresh only when something worth showing has changed.

Waveshare also recommends at least one refresh every 24 hours, and putting the panel to sleep in between. After sleep it must
be initialised again before drawing.

The app warns below 5 s, and the config file doesn't accept less. [Step 8](08-automatic-app.md#how-often-to-refresh) decides
what is worth a refresh.

## Driver

Use [`epdsi`](https://github.com/melastmohican/epdsi) (0.10.7 when checked), inside the `epaper` output module from
step 4. Panel type `GDEY075T7`, controller `Uc8179Controller`, in the default blocking mode.

Its author tested it on a different maker's 7.5" panel and on microcontrollers. It also works on ours, on the Pi. Good to know:

- **Drive voltage: `epdsi` is right for our V2 panel.** It sends power setting `07 07 3F 3F`. By the register table in
  [Waveshare's V2 specification](https://files.waveshare.com/upload/6/60/7.5inch_e-Paper_V2_Specification.pdf), that is
  +15.0 V and -15.0 V. Waveshare's C, STM32 and Arduino R4 code sends the same. Only their Python code differs: a
  September 2024 change made it `28 17`, which is +10.4 V and -7.0 V, but its comments still say 15 V.
- The partial setup matches Waveshare's current V2 code (`E0 02`, `E5 6E`, then `50 A9 07` for each update).
- The refresh mode is applied at initialisation, so our module initialises again for every refresh.
- Linux limits one SPI transfer to 4,096 bytes, but `epdsi` sends a partial image in one go. Our module splits it.
- `epdsi` ignores a panel that never becomes busy, and doesn't handle the PWR pin. Our module does both.

**Fallback:** a small driver of our own, ported from Waveshare's `epd7in5_V2.py` or `epd7in5_V2_old.py`. It would sit
behind the same trait, so nothing else changes.

### Partial refresh

- The controller compares new and previous images, but forgets the previous one when it is switched off. Our module
  keeps the last frame and sends it again before the new one. If it has no last frame, as after a restart or an error, it
  does a full refresh instead.
- We always update the whole screen, as Waveshare's demo does. Smaller windows are possible; their x bounds must be
  multiples of 8.
- Do a full refresh after 5 partials (Waveshare's FAQ figure), then tune by eye.

### Sleep and errors

- The panel sleeps after every refresh, even one that failed, and is switched off once it has been idle for 2 s.
- Ctrl+C, or stopping the service, waits for the current refresh to finish.
- BUSY stuck for 30 s, or never active, is an error.
- **Never unplug the panel while it is powered.** The specification forbids it. Shut the Pi down and remove its power first.
- The app only warns about refreshes less than 5 s apart, and doesn't know about any before it started. Restarting it
  often therefore refreshes too often.

## Test pattern

On the Pi, `~/shipposting/shipposting --output epaper --test-pattern full,partial` shows one pattern for each mode listed,
180 s apart. `--pattern-gap` changes that. It works with the other outputs too, to compare with a PNG.

## Tasks

1. Run Waveshare's Python demo to prove the panel and wiring work before debugging our code. It also shows which
   version of their code, and whether partial refresh, works on our panel.
2. Show a test pattern from Rust: border, corner labels, text and a 1-pixel checkerboard. This catches wrong
   rotation, mirroring and inverted colours.
3. Rotate the portrait framebuffer to the panel's 800 x 480 (48,000 bytes) and display a step 6 screen.
4. Always sleep the panel after drawing, including on errors and shutdown.
5. Report an error instead of hanging if BUSY never clears. `epdsi` has a 60 s timeout on its delay-based wait.
6. Once full refresh works, add partial. Then photograph the ghosting after 1, 5, 10 and 20 partials.

## Done when

- [x] The drive voltage question is settled and recorded.
- [x] The panel matches the PNG preview exactly.
- [ ] Partial refresh works without flashing, and we have chosen a limit between full refreshes.
- [x] Repeated init, draw, sleep cycles work, including a partial refresh after sleep.
- [ ] Unplugging the panel produces an error, not a hang.

## Results

Tested on 2026-12-27.

| | |
|---|---|
| Panel | Waveshare 7.5" V2. Its only label says "V2" |
| Driver board switches | Display Config B, Interface Config 0 |
| Waveshare's demo | The current `epd7in5_V2` code works, including partial refresh |

| Refresh | Our code | Waveshare's demo |
|---|---|---|
| Full | 2.6 s | 2.5 s |
| Fast | Not tried | 1.4 s |
| Partial | 0.42 s | 0.34 s |

- The test pattern looked right after a full refresh, and after a partial one that followed sleep and power-off.
- One full and 29 partial refreshes, about 0.46 s apart with sleep in between, left little or no ghosting. Only a small part
  of the screen changed each time.
- The table screen with simulated ships works too. One partial refresh filled the empty table without flashing, in solid black,
  and the result matched the PNG by eye.
- With no display connected at all, the app gives an error after 32 s and exits. We skipped the test with the driver board
  fitted but its panel unplugged, where the BUSY pin may behave differently.
