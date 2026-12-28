#!/usr/bin/env bash
# Starts a 24-hour run on the Pi with made-up ships. It carries on after SSH
# disconnects, but not after a restart. Run scripts/deploy.sh first.
#
#   SHIPPOSTING_PI=user@host scripts/start-soak.sh
#
# HOURS, EVERY_MIN and OUTPUT change the length, the time between samples, and
# the display.
set -euo pipefail

: "${SHIPPOSTING_PI:?set this to the Pi, for example user@host}"
hours=${HOURS:-24} every_min=${EVERY_MIN:-10} output=${OUTPUT:-epaper}

cd "$(dirname "$0")/.."
# Also stops here if the Pi can't be reached.
if [ -n "$(ssh "$SHIPPOSTING_PI" 'pgrep -x shipposting || true')" ]; then
    echo "The app is already running on the Pi." >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/scenarios"
cp scenarios/made-up-coast.json "$work/scenarios/"
cp scripts/soak.py "$work/"
# Its own port, so that real messages from AIS-catcher don't mix in.
sed 's/^udp_listen = .*/udp_listen = "127.0.0.1:10111"/' config.example.toml > "$work/soak.toml"
cargo run --quiet --example scenario-messages \
    scenarios/{passing-ship,busy-port,two-at-once,moored-ships,awkward-data,silence}.toml > "$work/messages.tsv"

rsync -rpz --mkpath "$work/" "$SHIPPOSTING_PI:shipposting/soak/"
ssh "$SHIPPOSTING_PI" "
    cd ~/shipposting/soak
    nohup setsid python3 soak.py --messages messages.tsv --results results.csv \
        --hours $hours --every-min $every_min -- \
        ../shipposting --config soak.toml --input udp --output $output --png-dir /tmp/soak-png \
        > soak.out 2>&1 < /dev/null &
"
echo "Started. To check it:"
echo "  ssh $SHIPPOSTING_PI 'tail -n 3 ~/shipposting/soak/results.csv; tail -n 5 /tmp/shipposting-soak.log'"
