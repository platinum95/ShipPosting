# Step 9: Unattended deployment

**Goal:** plug it in and forget it, with networking off.

## Services

- Our app gets its own systemd service, starting at boot and restarting on failure, as an unprivileged user
  with access only to SPI and GPIO.
- AIS-catcher keeps its own service. Neither needs the other to start first.
- Neither service may wait for `network-online.target`, which may never be reached offline.

## Power cuts

The display is always on, so the main risk is SD card damage from sudden power loss.

- Keep logs in RAM (`Storage=volatile` for journald), with a size limit.
- Once everything is stable, enable the read-only overlay filesystem in `raspi-config`. Changes then need it
  switched off first. Document how here.
- Ship state is lost on restart and rebuilds from the radio. That is acceptable.

## Disabling networking

Do this last, after the 24-hour test, and **test recovery before relying on it**. Our only USB port is used by
the SDR, so the way back in is to edit the SD card on the PC.

1. Back up the SD card image.
2. Disable the network services, then Wi-Fi and Bluetooth with `dtoverlay=disable-wifi` and
   `dtoverlay=disable-bt` in `/boot/firmware/config.txt`. That file is on a partition the PC can edit.
3. Write down the exact steps to undo it. Re-enabling the radio alone is not enough if the services are off.

## Boot time

A nice-to-have, since the display is always on. Measure with `systemd-analyze blame` and
`critical-chain`, and change one thing at a time. Likely candidates: network waiting, cloud-init,
`camera_auto_detect=0`, `display_auto_detect=0`, and `quiet` on the kernel command line. See Raspberry Pi's
[boot-time paper](https://pip-assets.raspberrypi.com/categories/685-app-notes-guides-whitepapers/documents/RP-010196-WP-1-Optimising%20boot%20time%20on%20Raspberry%20Pi%20single-board%20computers.pdf),
which mainly targets the Pi 4 and 5.

## Done when

- [ ] It recovers on its own from 10 abrupt power cuts.
- [ ] It runs for a week with networking off.
- [ ] Killing either process leads to automatic recovery.
- [ ] Re-enabling SSH using only the SD card has been tested and documented.

## Results

_None yet. Record boot time before and after._
