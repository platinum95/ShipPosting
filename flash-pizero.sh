#!/usr/bin/env bash
#
# Flash Raspberry Pi OS Lite (64-bit arm64, Debian Trixie) onto an SD card for
# a Raspberry Pi Zero 2 W and pre-configure it for headless use:
#   - SSH enabled (password + optional public key auth)
#   - Wi-Fi connected
#   - login user created, with passwordless sudo
#   - pi-setup.sh copied to the card, to run after the first boot
#
# Usage:
#   sudo ./flash-pizero.sh [options] <device>
#
# Anything needed but not given is asked for. The Wi-Fi password is always asked for,
# so it stays out of the shell history. Don't put real names or passwords in this file:
# the repo is public.
#
# Options:
#   -s SSID      Wi-Fi network name, 2.4 GHz     (default: prompt)
#   -c CC        Wi-Fi regulatory country code   (default: prompt)
#   -u USER      login username                  (default: the user running sudo)
#   -p PASSWORD  login password                  (default: prompt)
#   -k FILE      SSH public key to authorize     (default: invoking user's ~/.ssh/*.pub)
#   -H HOSTNAME  hostname, reachable as HOSTNAME.local (default: pizero)
#   -i IMAGE     path to .img.xz image           (default: newest raspios arm64 lite
#                                                 image next to this script, else download)
#   -y           don't ask for confirmation before wiping the device
#
# Example:
#   sudo ./flash-pizero.sh -H myship /dev/sdX

set -euo pipefail

IMAGE_INDEX="https://downloads.raspberrypi.com/raspios_lite_arm64/images/"

SSID=""
LOGIN_USER="${SUDO_USER:-pi}"
LOGIN_PASS=""
PUBKEY_FILE=""
HOSTNAME_="pizero"
COUNTRY=""
IMAGE=""
ASSUME_YES=0

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MNT=""

die() { echo "error: $*" >&2; exit 1; }
log() { echo "==> $*"; }

usage() {
    sed -n '2,/^$/{s/^# \{0,1\}//;p}' "$0"
    exit "${1:-1}"
}

cleanup() {
    if [[ -n "$MNT" ]]; then
        mountpoint -q "$MNT" && umount "$MNT" || true
        rmdir "$MNT" 2>/dev/null || true
    fi
}
trap cleanup EXIT

# Escape a string for use inside a double-quoted YAML scalar.
yaml_quote() {
    local s=$1
    s=${s//\\/\\\\}
    s=${s//\"/\\\"}
    printf '"%s"' "$s"
}

while getopts ":s:u:p:k:H:c:i:yh" opt; do
    case $opt in
        s) SSID=$OPTARG ;;
        u) LOGIN_USER=$OPTARG ;;
        p) LOGIN_PASS=$OPTARG ;;
        k) PUBKEY_FILE=$OPTARG ;;
        H) HOSTNAME_=$OPTARG ;;
        c) COUNTRY=${OPTARG^^} ;;
        i) IMAGE=$OPTARG ;;
        y) ASSUME_YES=1 ;;
        h) usage 0 ;;
        :) die "option -$OPTARG requires an argument" ;;
        *) die "unknown option -$OPTARG (see -h)" ;;
    esac
done
shift $((OPTIND - 1))
[[ $# -eq 1 ]] || usage 1

DEVICE=$1

# ---------------------------------------------------------------- sanity checks
[[ $EUID -eq 0 ]] || die "must be run as root (use sudo)"
for cmd in xz dd lsblk findmnt partprobe openssl mount umount curl sha256sum; do
    command -v "$cmd" >/dev/null || die "required command not found: $cmd"
done

[[ -b "$DEVICE" ]] || die "$DEVICE is not a block device"
[[ "$(lsblk -dno TYPE "$DEVICE")" == "disk" ]] || die "$DEVICE is not a whole disk (pass e.g. /dev/sdb, not /dev/sdb1)"
# Internal drives are refused outright: a mistyped device name must not wipe one.
[[ "$(lsblk -dno RM "$DEVICE" | tr -d ' ')" == "1" || "$(lsblk -dno TRAN "$DEVICE")" =~ ^(usb|mmc)$ ]] \
    || die "$DEVICE isn't removable, so it isn't an SD card"
(( $(lsblk -bdno SIZE "$DEVICE") > 0 )) || die "$DEVICE has no card in it"
[[ -r "$SCRIPT_DIR/scripts/pi-setup.sh" ]] || die "scripts/pi-setup.sh not found next to this script"
[[ "$LOGIN_USER" =~ ^[a-z_][a-z0-9_-]*$ ]] || die "invalid username: $LOGIN_USER"
[[ "$HOSTNAME_" =~ ^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$ ]] || die "invalid hostname: $HOSTNAME_"

# Refuse to touch the disk holding the running system.
root_src=$(findmnt -no SOURCE / || true)
if [[ -n "$root_src" ]] && lsblk -lnpso NAME,TYPE "$root_src" 2>/dev/null | awk '$2=="disk"{print $1}' | grep -qx "$DEVICE"; then
    die "$DEVICE holds the running root filesystem"
fi

# --------------------------------------------------------------- Wi-Fi
[[ -n "$SSID" ]] || read -rp "Wi-Fi network name (2.4 GHz): " SSID
[[ -n "$SSID" ]] || die "Wi-Fi network name must not be empty"
if [[ -z "$COUNTRY" ]]; then
    read -rp "Wi-Fi country code (two letters, for example GB): " COUNTRY
    COUNTRY=${COUNTRY^^}
fi
[[ "$COUNTRY" =~ ^[A-Z]{2}$ ]] || die "invalid country code: $COUNTRY"
read -rsp "Wi-Fi password: " WIFI_PASS; echo
(( ${#WIFI_PASS} >= 8 && ${#WIFI_PASS} <= 63 )) || die "WPA2 passphrase must be 8-63 characters"

# --------------------------------------------------------------- login password
if [[ -z "$LOGIN_PASS" ]]; then
    read -rsp "Password for login user '$LOGIN_USER': " LOGIN_PASS; echo
    read -rsp "Confirm password: " confirm; echo
    [[ "$LOGIN_PASS" == "$confirm" ]] || die "passwords do not match"
fi
[[ -n "$LOGIN_PASS" ]] || die "login password must not be empty"
PASS_HASH=$(openssl passwd -6 -stdin <<<"$LOGIN_PASS")

# ---------------------------------------------------------------- SSH pubkeys
PUBKEYS=()
if [[ -n "$PUBKEY_FILE" ]]; then
    [[ -r "$PUBKEY_FILE" ]] || die "cannot read $PUBKEY_FILE"
    mapfile -t PUBKEYS < <(grep -E '^(ssh-|ecdsa-|sk-)' "$PUBKEY_FILE")
else
    invoker_home=$(getent passwd "${SUDO_USER:-root}" | cut -d: -f6)
    for f in "$invoker_home"/.ssh/*.pub; do
        [[ -r "$f" ]] && mapfile -t -O "${#PUBKEYS[@]}" PUBKEYS < <(grep -E '^(ssh-|ecdsa-|sk-)' "$f")
    done
fi

# -------------------------------------------------------------------- image
if [[ -z "$IMAGE" ]]; then
    IMAGE=$(ls -1 "$SCRIPT_DIR"/*-raspios-*-arm64-lite.img.xz 2>/dev/null | sort | tail -n1 || true)
fi
if [[ -z "$IMAGE" ]]; then
    log "No local image found, fetching latest Raspberry Pi OS Lite (arm64)"
    latest=$(curl -fsSL "$IMAGE_INDEX" | grep -o 'raspios_lite_arm64-[0-9-]*' | sort -u | tail -n1)
    [[ -n "$latest" ]] || die "could not determine latest image"
    name=$(curl -fsSL "$IMAGE_INDEX$latest/" | grep -o '[^"]*-lite\.img\.xz' | head -n1)
    IMAGE="$SCRIPT_DIR/$name"
    # The image gets its final name last, so an interrupted download is never used.
    curl -fsSL -o "$IMAGE.sha256" "$IMAGE_INDEX$latest/$name.sha256"
    curl -fL --progress-bar -o "$IMAGE.part" "$IMAGE_INDEX$latest/$name"
    mv "$IMAGE.part" "$IMAGE"
fi
[[ -r "$IMAGE" ]] || die "image not found: $IMAGE"
if [[ -r "$IMAGE.sha256" ]]; then
    log "Verifying $(basename "$IMAGE")"
    (cd "$(dirname "$IMAGE")" && sha256sum --quiet -c "$(basename "$IMAGE").sha256") || die "checksum mismatch"
else
    echo "WARNING: no $(basename "$IMAGE").sha256, so the image can't be checked"
fi

# ---------------------------------------------------------------- confirm
echo
lsblk -o NAME,SIZE,MODEL,TRAN,MOUNTPOINTS "$DEVICE"
echo
echo "Image:    $(basename "$IMAGE")"
echo "Target:   $DEVICE  (ALL DATA WILL BE DESTROYED)"
echo "User:     $LOGIN_USER   Hostname: $HOSTNAME_.local   Wi-Fi: $SSID ($COUNTRY)"
echo "SSH keys: ${#PUBKEYS[@]}"
if (( ! ASSUME_YES )); then
    read -rp "Type 'yes' to continue: " answer
    [[ "$answer" == "yes" ]] || die "aborted"
fi

# ------------------------------------------------------------------ flash
log "Unmounting any mounted partitions on $DEVICE"
lsblk -lnpo NAME,MOUNTPOINTS "$DEVICE" | awk 'NF>1{print $1}' | while read -r part; do
    umount "$part"
done

log "Writing image (this takes a while on an SD card)"
xz -dc "$IMAGE" | dd of="$DEVICE" bs=4M conv=fsync iflag=fullblock status=progress
sync
partprobe "$DEVICE" 2>/dev/null || blockdev --rereadpt "$DEVICE" || true
udevadm settle 2>/dev/null || sleep 2

if [[ "$DEVICE" =~ [0-9]$ ]]; then BOOT_PART="${DEVICE}p1"; else BOOT_PART="${DEVICE}1"; fi
for _ in {1..10}; do [[ -b "$BOOT_PART" ]] && break; sleep 1; done
[[ -b "$BOOT_PART" ]] || die "boot partition $BOOT_PART did not appear"

# --------------------------------------------------------------- configure
MNT=$(mktemp -d)
mount "$BOOT_PART" "$MNT"
[[ -f "$MNT/user-data" && -f "$MNT/network-config" ]] \
    || die "image has no cloud-init seed files; this script needs a Trixie (or later) Raspberry Pi OS image"

log "Writing cloud-init configuration"

# Legacy SSH switch, honoured by sshswitch.service, as a belt-and-braces alongside enable_ssh.
touch "$MNT/ssh"

{
    echo "#cloud-config"
    echo "hostname: $HOSTNAME_"
    echo "manage_etc_hosts: true"
    echo
    echo "users:"
    echo "  - name: $LOGIN_USER"
    echo "    groups: users,adm,dialout,audio,netdev,video,plugdev,cdrom,games,input,gpio,spi,i2c,render,sudo"
    echo "    shell: /bin/bash"
    echo "    sudo: ALL=(ALL) NOPASSWD:ALL"
    echo "    lock_passwd: false"
    echo "    passwd: '$PASS_HASH'"
    if (( ${#PUBKEYS[@]} )); then
        echo "    ssh_authorized_keys:"
        for k in "${PUBKEYS[@]}"; do echo "      - $(yaml_quote "$k")"; done
    fi
    echo
    echo "enable_ssh: true"
    echo "ssh_pwauth: true"
    echo
    echo "runcmd:"
    echo "  # Don't leave the Wi-Fi passphrase lying around on the FAT boot partition"
    echo "  - [ sed, -i, '/password:/d', /boot/firmware/network-config ]"
    echo
    echo "# Wi-Fi only connects from the second boot on, so restart once when the first one is done."
    echo "power_state:"
    echo "  mode: reboot"
} > "$MNT/user-data"

cat > "$MNT/network-config" <<EOF
network:
  version: 2
  renderer: NetworkManager
  wifis:
    wlan0:
      dhcp4: true
      regulatory-domain: "$COUNTRY"
      access-points:
        $(yaml_quote "$SSID"):
          # Probe for the network by name, in case it doesn't broadcast it. Harmless if it does.
          hidden: true
          password: $(yaml_quote "$WIFI_PASS")
      optional: true
EOF

# Set the regulatory domain early in boot too, so Wi-Fi isn't rfkill-blocked.
if ! grep -q 'cfg80211.ieee80211_regdom=' "$MNT/cmdline.txt"; then
    sed -i "1s/\$/ cfg80211.ieee80211_regdom=$COUNTRY/" "$MNT/cmdline.txt"
fi

cp "$SCRIPT_DIR/scripts/pi-setup.sh" "$MNT/pi-setup.sh"

sync
umount "$MNT"
rmdir "$MNT"
MNT=""

log "Done. Insert the card into the Pi Zero 2 W and power it on."
echo "    First boot takes a few minutes (filesystem resize + cloud-init), then it restarts by itself."
echo "    If it isn't on the network after 5 minutes, unplug it and plug it back in once."
echo "    If this PC knew the old card, forget its SSH host key first:"
echo "        ssh-keygen -R $HOSTNAME_.local"
echo "    Then finish the setup, with the SDR connected:"
echo "        ssh -t $LOGIN_USER@$HOSTNAME_.local bash /boot/firmware/pi-setup.sh --slim"
