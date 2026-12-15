# Mimic

Cross-platform desktop antidetect browser written in Rust for macOS, Windows, and Linux.

## Capabilities

- **Managed isolated browser runtime**: downloads and runs a dedicated Ungoogled Chromium build (`Mimic Browser`) stored inside Mimic's local data directory. System browsers are never used.
- **Fingerprint personas**: presets for Chrome, Safari, Edge, and Firefox across macOS, Windows, and Linux. Combines an MV3 `declarativeNetRequest` extension for HTTP header spoofing with early JS overrides (`navigator`, `userAgentData`, WebGL, Canvas, Audio, Intl/timezone, and WebRTC policy).
- **Per-profile filesystem sandbox**: each profile gets isolated `browser_data`, cache, `HOME`, `TMPDIR`, `XDG_*`, and downloads directories.
- **Per-profile proxy bridge**: local HTTP/CONNECT proxy per running profile forwarding through HTTP, HTTPS, or SOCKS5 upstream proxies with authentication, connectivity/external-IP checks, and single-line or bulk import.
- **SQLite profile & proxy store**: unlimited local profiles and reusable proxy presets with fast search and filtering.
- **Built-in MCP server (`mimic-mcp`)**: stdio JSON-RPC 2.0 Model Context Protocol server sharing Mimic's SQLite database for managing profiles/proxies and driving live browser sessions over loopback CDP.

## Workspace Layout

- `apps/mimic-desktop`: native desktop window shell (`tao` + `wry`), application icons, and macOS menu bar
- `crates/mimic-core`: domain types, OS/browser fingerprint presets, proxy string/bulk parser, validation, and sandbox paths
- `crates/mimic-store`: SQLite persistence, schema migrations, and fast profile/proxy queries
- `crates/mimic-fingerprint`: HTTP header normalizer, MV3 Chromium extension and Firefox bundle generation, JS spoofing modules
- `crates/mimic-proxy`: per-profile local proxy bridge (`HTTP`/`HTTPS`/`SOCKS5` upstreams) and proxy health/IP probe
- `crates/mimic-launcher`: managed Ungoogled Chromium provisioning, macOS bundle rebranding, profile sandbox setup, and process lifecycle
- `crates/mimic-mcp`: stdio MCP server binary (`mimic-mcp`) and loopback CDP client for profile management and browser automation
- `crates/mimic-ui`: UI state controller, JSON IPC protocol, and embedded HTML/CSS/JS assets
- `crates/mimic-tests`: integration, proxy isolation, fingerprint, scale, managed runtime, MCP E2E, and codebase audit tests
- `scripts/package_macos.sh`: release build and `.app` bundle packager for macOS (`mimic-desktop` and `mimic-mcp`)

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

## MCP Server

Mimic bundles a stdio MCP server at `/Applications/Mimic.app/Contents/MacOS/mimic-mcp` (or `cargo run -p mimic-mcp` during development). It uses the same `mimic.db` and `MIMIC_DATA_DIR` as the desktop app and stops any browsers it launched when the client disconnects.

Add it to an MCP client configuration (Claude Desktop, Cursor, Windsurf, etc.):

```json
{
  "mcpServers": {
    "mimic": {
      "command": "/Applications/Mimic.app/Contents/MacOS/mimic-mcp"
    }
  }
}
```

Available tools:

- **Runtime and profiles**: `runtime_status`, `list_profiles`, `get_profile`, `create_profile`, `update_profile`, `delete_profile`, `launch_profile`, `stop_profile`
- **Proxies**: `list_proxies`, `save_proxy`, `check_proxy`
- **Tabs and navigation**: `browser_tabs`, `browser_new_tab`, `browser_switch_tab`, `browser_close_tab`, `browser_navigate`, `browser_history`
- **Page inspection and interaction**: `browser_snapshot`, `browser_click`, `browser_hover`, `browser_type`, `browser_select`, `browser_press_key`, `browser_scroll`, `browser_wait_for`, `browser_eval`, `browser_screenshot`, `browser_cookies_get`, `browser_cookies_set`

## macOS App Packaging

Build release binaries (`mimic-desktop` and `mimic-mcp`) and install `/Applications/Mimic.app`:

```sh
./scripts/package_macos.sh
```

Options:

- `--dest <path>`: install bundle to a custom path instead of `/Applications/Mimic.app`
- `--skip-build`: package existing `target/release/mimic-desktop` and `target/release/mimic-mcp` binaries without rebuilding

## Configuration

- `MIMIC_DATA_DIR`: overrides the default local data directory (`<local_data>/Mimic`) used for `mimic.db`, `profiles/`, and `runtime/browser/`.
- `MIMIC_MANAGED_BROWSER_BIN`: overrides managed browser discovery with an explicit executable or `.app` bundle path.
- `MIMIC_VERSION`: version string written to `Info.plist` by `scripts/package_macos.sh` (default `0.1.0`).

Optional live end-to-end tests (`cargo test -p mimic-tests --test live_e2e -- --ignored`) read:

- `MIMIC_LIVE_PROXY_FILE`: path to a local proxy list file (never committed to the repository).
- `MIMIC_CDP_PROBE`: path to a Node.js CDP probe script.

## License

MIT. See [LICENSE](LICENSE).
