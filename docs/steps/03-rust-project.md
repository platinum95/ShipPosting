# Step 3: Rust project and dev workflow

**Goal:** one command builds on the PC and runs on the Pi.

## Structure

One package with a library and a thin binary:

```text
src/main.rs        arguments, config, starting threads
src/config.rs      typed config and validation
src/clock.rs       real or sped-up time
src/input/         input trait; udp, replay and sim modules
src/message.rs     JSON parsing
src/tracker.rs     ship state and geofence
src/scheduler.rs   what to show, and when
src/render/        framebuffer and one module per screen
src/output/        output trait; epaper, window and png modules
scenarios/         simulated ship scenarios
config.example.toml
```

Core modules must not depend on anything in `input/` or `output/` beyond the traits. Step 4 defines those.

Starting crates: `serde`, `serde_json`, `toml`, `embedded-graphics`, `u8g2-fonts` and `png`.

Two Cargo features keep each machine's build free of what it can't use:

| Feature | Adds | Built for |
|---|---|---|
| `epaper` | `epdsi`, `linux-embedded-hal` | Pi |
| `window` | `minifb` | PC |

## Cross-compiling

Don't compile on the Pi: it has only 512 MB of RAM. The PC runs Manjaro, whose glibc may be newer than
the Pi's, so a normally linked binary could fail to start there. Preferred: a static build for
`aarch64-unknown-linux-musl` using [`cross`](https://github.com/cross-rs/cross), which uses Docker.
Docker is installed on the PC; `cross` and the ARM target are not. **Verify** this works with the hardware crates.

## Tasks

1. Create the `shipposting` package in the existing repo. `.gitignore` already covers `target/`, `config.toml` and `recordings/`.
2. Add config loading, logging to stderr, and `config.example.toml` with a made-up location.
3. Get a "hello" binary cross-compiled and running on the Pi.
4. Add `scripts/deploy.sh`: build, copy with `rsync`, restart the service if present. The Pi's address
   comes from an environment variable.

## Done when

- [ ] `cargo test` and `cargo clippy` pass on the PC.
- [ ] The deploy script puts a working binary on the Pi.
- [ ] A bad config gives a clear error.

## Results

_None yet._
