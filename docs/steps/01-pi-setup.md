# Step 1: Pi setup

**Goal:** a Pi we can reach over SSH, with SPI enabled and the SDR detected.

## Hardware checklist

- Pi Zero 2 W, microSD card and a reliable 5 V supply. The SDR is powered through the Pi.
- Micro-USB OTG adapter. The Zero 2 W has one USB data port, and the SDR needs it.
- A 40-pin header on the Pi. The plain Zero 2 W ships without one; the HAT needs it.

## Tasks

1. Flash **Raspberry Pi OS Lite, 64-bit** with Raspberry Pi Imager. Set hostname, user, Wi-Fi and SSH key there.
2. Confirm SSH from the PC, then update packages.
3. Enable SPI with `sudo raspi-config`, reboot, and check that `/dev/spidev0.0` exists.
4. Connect the SDR and check it appears in `lsusb`.
5. Record baselines below: OS version, `uname -m`, `free -h`, `systemd-analyze`.

Keep Wi-Fi on until step 9. Don't store Wi-Fi details or keys in the project.

## Done when

- [ ] SSH works with a key after a reboot.
- [ ] `uname -m` prints `aarch64`.
- [ ] `/dev/spidev0.0` exists and `lsusb` lists the SDR.
- [ ] `vcgencmd get_throttled` reports `0x0` with the SDR attached.

## Results

_None yet._
