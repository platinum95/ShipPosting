#!/usr/bin/env python3
"""Runs the app for a long time on made-up ships, and records its memory use and
number of refreshes. Run it on the Pi; see docs/steps/08-automatic-app.md.

It sends the messages over UDP on this machine, as AIS-catcher does. The app's
log goes to RAM with a size limit. Only one short line per sample goes to disk.
"""

import argparse
import datetime
import os
import re
import signal
import socket
import subprocess
import sys
import time

MAX_LOG_BYTES = 5_000_000


def memory(pid):
    """Resident memory now and at its highest, in kB."""
    with open(f"/proc/{pid}/status") as status:
        fields = dict(line.split(":", 1) for line in status)
    return [int(fields[key].split()[0]) for key in ("VmRSS", "VmHWM")]


def read_messages(path):
    """Yields the time and text of each message, over and over."""
    offset = 0.0
    while True:
        with open(path) as file:
            for line in file:
                seconds, tab, text = line.rstrip("\n").partition("\t")
                if tab:
                    yield offset + float(seconds), text
                else:
                    offset += float(seconds)


class Log:
    """Counts refreshes and warnings in the app's log as it grows."""

    def __init__(self, path):
        self.path, self.position = path, 0
        self.refreshes, self.warnings = 0, 0

    def update(self):
        with open(self.path, errors="replace") as file:
            file.seek(self.position)
            for line in file:
                if found := re.search(r"\] refresh (\d+): ", line):
                    self.refreshes = int(found[1])
                # The scenarios include bad messages on purpose.
                elif re.search(r"(WARN|ERROR)", line) and "bad message" not in line:
                    self.warnings += 1
            self.position = file.tell()
        if self.position > MAX_LOG_BYTES:
            # The app appends, so it carries on from the start.
            os.truncate(self.path, 0)
            self.position = 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--messages", required=True, help="from the scenario-messages example")
    parser.add_argument("--port", type=int, default=10111, help="udp_listen's port in the config")
    parser.add_argument("--hours", type=float, default=24)
    parser.add_argument("--every-min", type=float, default=10, help="time between samples")
    parser.add_argument("--log", default="/tmp/shipposting-soak.log", help="should be in RAM")
    parser.add_argument("--results", required=True, help="CSV file for the samples")
    parser.add_argument("app", nargs="+", help="the app and its options, after --")
    args = parser.parse_args()

    # Keep going when the SSH session ends.
    signal.signal(signal.SIGHUP, signal.SIG_IGN)
    stopping = []
    signal.signal(signal.SIGTERM, lambda *_: stopping.append(True))

    open(args.log, "w").close()
    with open(args.log, "a") as log_file:
        app = subprocess.Popen(
            args.app,
            stdin=subprocess.DEVNULL,
            stdout=log_file,
            stderr=log_file,
            # The app stops on SIGHUP, so keep it away from the SSH session's.
            start_new_session=True,
        )
    log = Log(args.log)
    results = open(args.results, "w", buffering=1)
    print("time,hours,memory_kb,peak_memory_kb,refreshes,warnings,messages,app", file=results)

    udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    start = time.monotonic()
    end = start + args.hours * 3600
    next_sample = start + 5
    sent = 0

    def sample(state):
        log.update()
        try:
            now_kb, peak_kb = memory(app.pid)
        except (OSError, KeyError):
            now_kb = peak_kb = ""
        clock = datetime.datetime.now().isoformat(timespec="seconds")
        hours = (time.monotonic() - start) / 3600
        print(
            f"{clock},{hours:.2f},{now_kb},{peak_kb},{log.refreshes},{log.warnings},{sent},{state}",
            file=results,
        )

    time.sleep(1)  # Let it start listening.
    messages = read_messages(args.messages)
    due, text = next(messages)
    while not stopping and time.monotonic() < end and app.poll() is None:
        now = time.monotonic()
        if now >= start + due:
            try:
                udp.sendto(text.encode(), ("127.0.0.1", args.port))
                sent += 1
            except ConnectionRefusedError:
                pass
            due, text = next(messages)
            continue
        if now >= next_sample:
            sample("running")
            next_sample += args.every_min * 60
        time.sleep(min(1, start + due - now, max(0, next_sample - now)))

    if app.poll() is None:
        sample("stopping")
        # The app finishes its refresh and puts the panel to sleep.
        app.send_signal(signal.SIGTERM)
        try:
            app.wait(60)
        except subprocess.TimeoutExpired:
            print("the app didn't stop in 60 s", file=sys.stderr)
    log.update()
    sample(f"exited with {app.poll()}")


if __name__ == "__main__":
    main()
