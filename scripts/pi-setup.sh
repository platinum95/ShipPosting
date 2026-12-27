#!/usr/bin/env bash
# Sets up a freshly flashed Pi for ShipPosting: package updates, SPI, AIS-catcher and
# its service. Runs on the Pi, on 32-bit or 64-bit Raspberry Pi OS, and is safe to rerun.
#
# flash-pizero.sh puts a copy on the card:
#   ssh -t user@host bash /boot/firmware/pi-setup.sh --slim
#
# Options:
#   --slim                  Also turn off services and hardware a headless Pi doesn't need
#   --update-ais-catcher    Reinstall AIS-catcher even if it is already there
#   --accept-new-installer  Run AIS-catcher's installer even if it has changed since we read it
#
# It never reboots and leaves Wi-Fi alone. See docs/steps/01-pi-setup.md.
set -euo pipefail

INSTALLER_URL=https://raw.githubusercontent.com/jvde-github/AIS-catcher/main/scripts/aiscatcher-install
# The version we have read. If it changes, read the new one, then update this.
INSTALLER_SHA256=924b9268a67c20b4b972d2266547307b05929909576694a451443e016f917702
AIS_CONFIG=/etc/AIS-catcher/config.json
BOOT_CONFIG=/boot/firmware/config.txt

slim=false update_ais=false accept_new=false
for arg in "$@"; do
    case "$arg" in
        --slim) slim=true ;;
        --update-ais-catcher) update_ais=true ;;
        --accept-new-installer) accept_new=true ;;
        -h|--help) sed -n '2,/^set /{/^set /!s/^# \{0,1\}//p}' "$0"; exit 0 ;;
        *) echo "Unknown option: $arg (try --help)" >&2; exit 2 ;;
    esac
done

step() { printf '\n== %s\n' "$*"; }
die() { echo "Error: $*" >&2; exit 1; }

[ "$EUID" -ne 0 ] || die "run this as your normal user; it uses sudo where needed"
grep -qa 'Raspberry Pi' /proc/device-tree/model 2>/dev/null || die "this isn't a Raspberry Pi"
command -v raspi-config >/dev/null || die "raspi-config is missing; is this Raspberry Pi OS?"

# On a new card, let the first-boot configuration finish before changing anything.
if command -v cloud-init >/dev/null; then
    cloud-init status --wait >/dev/null || echo "Warning: first-boot setup reported a problem; see: cloud-init status --long"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

step "Updating packages"
export DEBIAN_FRONTEND=noninteractive
sudo apt-get update
sudo -E apt-get -y -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold full-upgrade

step "Enabling SPI"
sudo raspi-config nonint do_spi 0

if $slim; then
    step "Turning off what a headless Pi doesn't need"
    # Reversible: services are disabled, not removed, and config.txt is backed up.
    sudo touch /etc/cloud/cloud-init.disabled
    for unit in bluetooth.service apt-daily.timer apt-daily-upgrade.timer man-db.timer \
        NetworkManager-wait-online.service rpi-eeprom-update.service keyboard-setup.service \
        console-setup.service getty@tty1.service e2scrub_all.timer e2scrub_reap.service; do
        if systemctl cat "$unit" >/dev/null 2>&1; then
            sudo systemctl disable --now "$unit"
        fi
    done
    sudo systemctl mask --now udisks2.service  # started on demand, so disabling isn't enough

    sed -e 's/^dtoverlay=vc4-kms-v3d/#&/' \
        -e 's/^dtparam=audio=on/dtparam=audio=off/' \
        -e 's/^camera_auto_detect=1/camera_auto_detect=0/' \
        -e 's/^display_auto_detect=1/display_auto_detect=0/' \
        "$BOOT_CONFIG" > "$work/config.txt"
    # The file ends in an [all] section, so these apply to every board.
    grep -q '^gpu_mem=' "$work/config.txt" || echo 'gpu_mem=16' >> "$work/config.txt"
    grep -q '^dtoverlay=disable-bt' "$work/config.txt" || echo 'dtoverlay=disable-bt' >> "$work/config.txt"
    if ! cmp -s "$BOOT_CONFIG" "$work/config.txt"; then
        sudo cp "$BOOT_CONFIG" "$BOOT_CONFIG.bak-$(date +%Y%m%d-%H%M%S)"
        sudo cp "$work/config.txt" "$BOOT_CONFIG"
        sudo touch /run/reboot-required
    fi
fi

if $update_ais || ! command -v AIS-catcher >/dev/null; then
    step "Installing AIS-catcher"
    curl -fsSL "$INSTALLER_URL" -o "$work/aiscatcher-install"
    if ! $accept_new && ! echo "$INSTALLER_SHA256  $work/aiscatcher-install" | sha256sum --check --status; then
        die "AIS-catcher's installer has changed since we read it. Read it at $INSTALLER_URL,
       then update INSTALLER_SHA256 in this script or pass --accept-new-installer."
    fi
    sudo bash "$work/aiscatcher-install" -p
else
    step "AIS-catcher is already installed"
fi

step "Configuring AIS-catcher"
# Changes only our own settings, so gain and other tuning done by hand survive a rerun.
sudo cat "$AIS_CONFIG" > "$work/old.json"
python3 - "$work/old.json" "$work/new.json" <<'PY'
import json, sys

with open(sys.argv[1]) as f:
    config = json.load(f)
# Sharing sends what we hear to aiscatcher.org, which would reveal roughly where we are.
config["sharing"] = False
# Our app listens here. Outputs to other addresses, such as a development PC, are kept.
ours = {"host": "127.0.0.1", "port": "10110", "msgformat": "JSON_FULL"}
others = [u for u in config.get("udp", [])
          if (u.get("host"), str(u.get("port"))) != (ours["host"], ours["port"])]
config["udp"] = [ours] + others
# Adds the receive time to each message, like -M T.
config["meta"] = "T"
with open(sys.argv[2], "w") as f:
    json.dump(config, f, indent=2)
    f.write("\n")
PY
if ! cmp -s "$work/old.json" "$work/new.json"; then
    sudo install -o aiscatcher -g aiscatcher -m 640 "$work/new.json" "$AIS_CONFIG"
    sudo systemctl restart ais-catcher.service
fi
sudo systemctl enable --now ais-catcher.service

step "Result"
sleep 5
printf '%-14s %s\n' \
    "OS" "$(. /etc/os-release; echo "$PRETTY_NAME"), $(getconf LONG_BIT)-bit, $(uname -m)" \
    "SPI" "$([ -e /dev/spidev0.0 ] && echo present || echo 'missing; try a reboot')" \
    "SDR" "$(lsusb -d 0bda: | grep -E '0bda:283[28]' || echo 'not found; check the OTG adapter')" \
    "Power" "$(vcgencmd get_throttled) (0x0 is good)" \
    "AIS-catcher" "$(dpkg-query -W -f '${Version}' ais-catcher 2>/dev/null || echo 'not from a package')" \
    "Service" "$(systemctl is-active ais-catcher.service || true), $(systemctl is-enabled ais-catcher.service || true) at boot"
newest_kernel=$(find /lib/modules -mindepth 1 -maxdepth 1 -name "*$(uname -r | sed 's/.*+rpt//')" -printf '%f\n' | sort -V | tail -1)
if [ -e /run/reboot-required ] || [ "$newest_kernel" != "$(uname -r)" ]; then
    echo "Reboot to finish: sudo reboot"
fi
