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

Waveshare recommends at least **180 s between refreshes**, at least one refresh every 24 hours, and putting
the panel to sleep in between. It doesn't say whether partial refreshes are exempt from the 180 s. After sleep it must be initialised again before drawing.

## Driver

Use [`epdsi`](https://github.com/melastmohican/epdsi) (0.10.7 when checked), inside the `epaper` output module from
step 4. Panel type `GDEY075T7`, controller `Uc8179Controller`, in the default blocking mode.

It is tested by its author on a different maker's 7.5" panel and on microcontrollers, not on ours or on a Pi. Points to check:

- **Drive voltages differ.** For a full refresh, `epdsi` sends power setting `07 07 3F 3F`. Waveshare's current V2 code
  sends `07 07 28 17`, which it comments as VDH=15V and VDL=-15V. Find out from the panel's specification which is right for
  ours **before the first `epdsi` refresh**. If it needs Waveshare's values, patch the crate or use our own driver.
- The partial setup matches Waveshare's current V2 code (`E0 02`, `E5 6E`, then `50 A9 07` for each update).
- V2 panels sold before about September 2023 use a different sequence. If ours is one, expect to need our own driver.
- `epdsi` handles the DC, RST and BUSY pins but not PWR. Drive BCM 18 high before initialising.
- The refresh mode is applied at initialisation, so changing mode means initialising again.

**Fallback:** a small driver of our own, ported from Waveshare's `epd7in5_V2.py` or `epd7in5_V2_old.py`. It would sit
behind the same trait, so nothing else changes.

### Partial refresh

- The controller compares new and previous images. After sleep, or when switching to partial mode, its copy of the
  previous image may be gone or wrong. Keep the last frame in our module and work out how to restore it. **Verify** on the panel.
- Start with whole-screen partial updates, as Waveshare's demo does. Smaller windows are an optimisation; their x
  bounds must be multiples of 8.
- Do a full refresh after 5 partials (Waveshare's FAQ figure), then tune by eye.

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

- [ ] The drive voltage question is settled and recorded.
- [ ] The panel matches the PNG preview exactly.
- [ ] Partial refresh works without flashing, and we have chosen a limit between full refreshes.
- [ ] Repeated init, draw, sleep cycles work, including a partial refresh after sleep.
- [ ] Unplugging the panel produces an error, not a hang.

## Results

_None yet. Record the panel revision and switch positions._
