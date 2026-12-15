# Mimic

Cross-platform desktop antidetect browser written in Rust for macOS, Windows, and Linux.

## Capabilities

- **Managed isolated browser runtime**: downloads and runs a dedicated Ungoogled Chromium build (`Mimic Browser`) stored inside Mimic's local data directory. System browsers are never used.
- **Fingerprint personas**: presets for Chrome, Safari, Edge, and Firefox across macOS, Windows, and Linux. Combines an MV3 `declarativeNetRequest` extension for HTTP header spoofing with early JS overrides (`navigator`, `userAgentData`, WebGL, Canvas, Audio, Intl/timezone, and WebRTC policy).
- **Per-profile filesystem sandbox**: each profile gets isolated `browser_data`, cache, `HOME`, `TMPDIR`, `XDG_*`, and downloads directories.
- **Per-profile proxy bridge**: local HTTP/CONNECT proxy per running profile forwarding through HTTP, HTTPS, or SOCKS5 upstream proxies with authentication, connectivity/external-IP checks, and single-line or bulk import.
- **SQLite profile & proxy store**: unlimited local profiles and reusable proxy presets with fast search and filtering.

## Workspace Layout

- `apps/mimic-desktop`: native desktop window shell (`tao` + `wry`), application icons, and macOS menu bar
- `crates/mimic-core`: domain types, OS/browser fingerprint presets, proxy string/bulk parser, validation, and sandbox paths
- `crates/mimic-store`: SQLite persistence, schema migrations, and fast profile/proxy queries
- `crates/mimic-fingerprint`: HTTP header normalizer, MV3 Chromium extension and Firefox bundle generation, JS spoofing modules
- `crates/mimic-proxy`: per-profile local proxy bridge (`HTTP`/`HTTPS`/`SOCKS5` upstreams) and proxy health/IP probe
- `crates/mimic-launcher`: managed Ungoogled Chromium provisioning, macOS bundle rebranding, profile sandbox setup, and process lifecycle
- `crates/mimic-ui`: UI state controller, JSON IPC protocol, and embedded HTML/CSS/JS assets
- `crates/mimic-tests`: integration, proxy isolation, fingerprint, scale, managed runtime, and codebase audit tests
- `scripts/package_macos.sh`: release build and `.app` bundle packager for macOS

## Build and Test

Requires a Rust toolchain supporting edition 2024.

Check the workspace:

```sh
cargo check --workspace
```

Run the test suite:

```sh
cargo test --workspace
```

Run the desktop application:

```sh
cargo run -p mimic-desktop
```

## macOS App Packaging

Build a release binary and install `/Applications/Mimic.app`:

```sh
./scripts/package_macos.sh
```

Options:

- `--dest <path>`: install bundle to a custom path instead of `/Applications/Mimic.app`
- `--skip-build`: package an existing `target/release/mimic-desktop` binary without rebuilding

## Configuration

- `MIMIC_DATA_DIR`: overrides the default local data directory (`<local_data>/Mimic`) used for `mimic.db`, `profiles/`, and `runtime/browser/`.
- `MIMIC_MANAGED_BROWSER_BIN`: overrides managed browser discovery with an explicit executable or `.app` bundle path.
- `MIMIC_VERSION`: version string written to `Info.plist` by `scripts/package_macos.sh` (default `0.1.0`).

Optional live end-to-end tests (`cargo test -p mimic-tests --test live_e2e -- --ignored`) read:

- `MIMIC_LIVE_PROXY_FILE`: path to a local proxy list file (never committed to the repository).
- `MIMIC_CDP_PROBE`: path to a Node.js CDP probe script.

## License

MIT. See [LICENSE](LICENSE).
