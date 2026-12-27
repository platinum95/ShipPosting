#!/usr/bin/env bash
# Builds for the Pi, copies the binary to ~/shipposting there, and restarts the
# service if it is installed.
#
#   SHIPPOSTING_PI=user@host scripts/deploy.sh
set -euo pipefail

: "${SHIPPOSTING_PI:?set this to the Pi, for example user@host}"
target=aarch64-unknown-linux-musl

cd "$(dirname "$0")/.."
cargo build --release --no-default-features --features epaper --target "$target" --target-dir target/pi

# rsync replaces the file in one step, so this works while the app is running.
rsync -z --mkpath "target/pi/$target/release/shipposting" "$SHIPPOSTING_PI:shipposting/shipposting"

ssh "$SHIPPOSTING_PI" '
    set -e
    ~/shipposting/shipposting --version
    [ -e ~/shipposting/config.toml ] || echo "Note: there is no ~/shipposting/config.toml on the Pi yet."
    if systemctl cat shipposting.service >/dev/null 2>&1; then
        sudo systemctl restart shipposting.service
        echo "Service restarted."
    fi
'
