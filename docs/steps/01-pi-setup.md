# Step 1: Pi setup

**Goal:** a Pi we can reach over SSH, with SPI enabled and the SDR detected.

## Hardware checklist

- Pi Zero 2 W, microSD card and a reliable 5 V supply. The SDR is powered through the Pi.
- Micro-USB OTG adapter. The Zero 2 W has one USB data port, and the SDR needs it.
- A 40-pin header on the Pi. The plain Zero 2 W ships without one; the HAT needs it.

## Tasks

1. Flash **Raspberry Pi OS Lite, 64-bit** with the flash script below.
2. Confirm SSH from the PC, and connect the SDR.
3. Run the setup script below, and reboot if it says to.
4. Record baselines below: OS version, `uname -m`, `free -h`, `systemd-analyze`.

Keep Wi-Fi on until step 9. Don't store Wi-Fi details or keys in the project.

The Pi currently runs the 32-bit OS it was already flashed with, and will be reflashed later. Until then, builds from
step 3 won't run on it, because they are 64-bit.

## Flash script

`flash-pizero.sh` writes the 64-bit OS to an SD card and sets up the user, SSH keys and Wi-Fi. It **erases the card**, so
copy anything you want to keep off it first. Use `lsblk` to find the card's device name:

```bash
sudo ./flash-pizero.sh -H HOSTNAME /dev/sdX
```

It asks for the Wi-Fi details and login password, checks the image's checksum, and refuses internal drives. It also puts
a copy of the setup script on the card. Raspberry Pi Imager works too.

Status: its options, refusals and the files it writes were tested against an image file. **Verify** it on a real card
and Pi.

## Setup script

`scripts/pi-setup.sh` updates packages, enables SPI, and installs and configures AIS-catcher (step 2). It is written
for both 32-bit and 64-bit Raspberry Pi OS, is safe to rerun, and never reboots or touches Wi-Fi.

```bash
ssh -t user@host bash /boot/firmware/pi-setup.sh --slim
```

On a new card it first waits for the first-boot configuration to finish. If the card was made another way, or the script
has changed since, copy it over with `scp scripts/pi-setup.sh user@host:` and run `./pi-setup.sh` instead.

`--slim` is optional. It turns off Bluetooth, audio, HDMI graphics, background update timers and other things a
headless Pi doesn't need.

The script stops if AIS-catcher's installer has changed since we read it. Read the new one, then update the checksum
in the script. The AIS-catcher package itself is always the latest development build, so its version can differ after
a reflash.

## Done when

- [x] SSH works with a key after a reboot.
- [ ] `uname -m` prints `aarch64`.
- [x] `/dev/spidev0.0` exists and `lsusb` lists the SDR.
- [x] `vcgencmd get_throttled` reports `0x0` with the SDR attached.

## Results

Measured 2026-12-27 on a Pi Zero 2 W Rev 1.0, after running the setup script with `--slim` and rebooting.

| | |
|---|---|
| OS | Raspbian 13 (trixie), 32-bit, kernel 6.18 |
| `uname -m` | `armv7l`, so the `aarch64` check stays open until the reflash |
| Memory | 472 MB total, 350 MB available with AIS-catcher running |
| Boot | 22.9 s (5.8 s kernel, 17.1 s userspace) |
| SDR | Detected as `0bda:2838`, RTL2838 with an R820T tuner |
| Power | `0x0` throughout an hour of reception, and after the reboot |

- SSH, SPI, the SDR and the AIS-catcher service all came back after the reboot without help.
- The setup script has only been run on the 32-bit OS, which already had SPI and the `--slim` changes. **Verify** it on
  a fresh 64-bit card.
- One session on 2026-12-14 ended without a clean shutdown, cause unknown. Suspect the power supply if it happens again.
