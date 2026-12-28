# Step 3: Rust project and dev workflow

**Goal:** one command builds on the PC and runs on the Pi.

## Structure

One package with a library and a thin binary:

```text
src/main.rs        arguments, config, starting threads
src/app.rs         connects input to output
src/config.rs      typed config and validation
src/coast.rs       map file for the map screen
src/clock.rs       real or sped-up time
src/frame.rs       the black and white image every output shows
src/input/         input trait; udp, replay and sim modules
src/message.rs     JSON parsing
src/tracker.rs     ship state and geofence
src/scheduler.rs   what to show, and when
src/render/        one module per screen
src/pattern.rs     test pattern for checking a display
src/output/        output trait; epaper, window and png modules
scenarios/         simulated ship scenarios
examples/          prints a scenario's messages, for long runs
config.example.toml
```

Core modules must not depend on anything in `input/` or `output/` beyond their shared types. See step 4.

In use: `clap`, `embedded-graphics`, `env_logger`, `log`, `png`, `serde`, `serde_json`, `toml`,
`u8g2-fonts`.

Two Cargo features keep each machine's build free of what it can't use:

| Feature | Adds | Built for |
|---|---|---|
| `epaper` | `epdsi`, `embedded-hal`, `linux-embedded-hal`, `signal-hook` | Pi |
| `window` (on by default) | `minifb` | PC |

Pi builds therefore need `--no-default-features --features epaper`.

## Cross-compiling

Don't compile on the Pi: it has only 512 MB of RAM. The PC runs Manjaro, whose glibc may be newer than
the Pi's, so we build a static binary for `aarch64-unknown-linux-musl` instead.

Rust's bundled linker (`rust-lld`) handles this by itself, including the `epaper` crates, so Docker and `cross` aren't
needed. This works while every dependency is pure Rust; a crate that compiles C code would need a C cross-compiler.

`.cargo/config.toml` sets the linker, and uses `qemu-aarch64` to run Pi builds on the PC.

## Commands

| Command | Does |
|---|---|
| `cargo test` | Tests on the PC |
| `cargo test --no-default-features --features epaper --target aarch64-unknown-linux-musl --target-dir target/pi` | Same tests as a Pi build, emulated |
| `cargo clippy --all-targets -- -D warnings` | Lint |
| See [step 4](04-testbed.md) | Run on the PC |
| `SHIPPOSTING_PI=user@host scripts/deploy.sh` | Build, copy to `~/shipposting/` on the Pi, restart the service if installed |

Set `RUST_LOG=debug` for more logging.

## Tasks

1. Create the `shipposting` package in the existing repo. `.gitignore` already covers `target/`, `config.toml` and `recordings/`.
2. Add config loading, logging to stderr, and `config.example.toml` with a made-up location.
3. Get a "hello" binary cross-compiled and running on the Pi.
4. Add `scripts/deploy.sh`: build, copy with `rsync`, restart the service if present. The Pi's address
   comes from an environment variable.

## Done when

- [x] `cargo test` and `cargo clippy` pass on the PC.
- [x] The deploy script puts a working binary on the Pi.
- [x] A bad config gives a clear error.

## Results

- The static Pi build works and passes the tests under `qemu-aarch64`. The binary is about 1.6 MB.
- The deploy script works on the Pi. **Verify** that the Pi's user can run `sudo systemctl` without a password once the
  service exists (step 9).
- The config has the home position, geofence and UDP address so far. Later steps add their own settings.
