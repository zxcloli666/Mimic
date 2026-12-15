# Mimic

Cross-platform desktop antidetect browser written in Rust for macOS, Windows, and Linux.

## Capabilities

- **Managed isolated browser runtime**: downloads and runs a dedicated Ungoogled Chromium build (`Mimic Browser`) stored inside Mimic's local data directory. System browsers are never used. Third-party Chrome extensions can be installed alongside Mimic's bundled extension.
- **Fingerprint personas**: presets for Chrome, Safari, Edge, and Firefox across macOS, Windows, and Linux. Combines an MV3 `declarativeNetRequest` extension for HTTP header spoofing with early JS overrides (`navigator`, `userAgentData`, WebGL, Canvas, Audio, Intl/timezone, and WebRTC policy).
- **Per-profile filesystem sandbox**: each profile gets isolated `browser_data`, cache, `HOME`, `TMPDIR`, `XDG_*`, and downloads directories.
- **Per-profile proxy bridge**: local HTTP/CONNECT proxy per running profile forwarding through HTTP, HTTPS, or SOCKS5 upstream proxies with authentication, connectivity/external-IP checks, and single-line or bulk import.
- **Built-in KeePass (`.kdbx`) password manager**: pure-Rust KDBX 3.1 encrypted local vault (`vault/mimic.kdbx`) managed directly inside Mimic without system Keychain prompts. Includes a `Пароли` view in the desktop app, `.kdbx` import/export, CSPRNG password generation, and an isolated in-browser password manager over a token-authenticated loopback bridge featuring automatic save/update prompts across redirects and 2-step logins, on-demand inline autofill (key icon + picker with inline unlock), and a browser toolbar popup.
- **Simultaneous desktop and MCP control**: `Mimic.app` and `mimic-mcp` share SQLite storage (`mimic.db`) and a cross-process session registry (`sessions/<profile_id>.json`). Profiles launched from `Mimic.app` expose loopback CDP so `mimic-mcp` attaches to the same open window without `SingletonLock` conflicts, and disconnecting or sending `SIGTERM`/`SIGINT` to `mimic-mcp` stops only MCP-owned windows while leaving `Mimic.app` windows open.
- **SQLite profile & proxy store**: unlimited local profiles and reusable proxy presets with fast search and filtering.

## Workspace Layout

- `apps/mimic-desktop`: native desktop window shell (`tao` + `wry`), application icons, and macOS menu bar
- `crates/mimic-core`: domain types, OS/browser fingerprint presets, proxy string/bulk parser, validation, and sandbox paths
- `crates/mimic-store`: SQLite persistence, schema migrations, and fast profile/proxy queries
- `crates/mimic-fingerprint`: HTTP header normalizer, MV3 Chromium extension (header/JS spoofing + isolated vault autofill UI) and Firefox bundle generation
- `crates/mimic-vault`: pure-Rust KeePass KDBX 3.1 encrypted vault (`AES-256`, `Salsa20`), `VaultManager`, and token-authenticated loopback `VaultBridgeServer`
- `crates/mimic-proxy`: per-profile local proxy bridge (`HTTP`/`HTTPS`/`SOCKS5` upstreams) and proxy health/IP probe
- `crates/mimic-launcher`: managed Ungoogled Chromium provisioning, macOS bundle rebranding, profile sandbox setup, cross-process session registry, and process lifecycle
- `crates/mimic-mcp`: stdio MCP server binary (`mimic-mcp`) and loopback CDP client for profile, vault, and browser automation
- `crates/mimic-ui`: UI state controller, JSON IPC protocol, and embedded HTML/CSS/JS assets (profiles, proxies, and KeePass vault views)
- `crates/mimic-tests`: integration, proxy isolation, fingerprint, scale, managed runtime, shared session, vault, MCP E2E, and codebase audit tests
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

Mimic bundles a stdio MCP server at `/Applications/Mimic.app/Contents/MacOS/mimic-mcp` (or `cargo run -p mimic-mcp` during development). It shares `mimic.db`, `sessions/`, and `vault/mimic.kdbx` inside `MIMIC_DATA_DIR` with `Mimic.app`.

When a profile is already open in `Mimic.app`, calling `launch_profile` from `mimic-mcp` attaches directly to that running window over loopback CDP (`attached: true`) instead of spawning a conflicting browser process. When the MCP client disconnects (stdin EOF) or receives `SIGTERM`/`SIGINT`, `mimic-mcp` stops only browser windows that it launched itself and keeps all `Mimic.app`-owned windows running.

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

- **Runtime and profiles**: `runtime_status`, `list_profiles`, `get_profile`, `create_profile` (supports custom `timezone`, `locale`, `accept_language`, screen dimensions, `webrtc`, canvas/audio noise), `update_profile`, `delete_profile`, `launch_profile`, `stop_profile`
- **Proxies**: `list_proxies`, `save_proxy`, `check_proxy`
- **KeePass vault**: `vault_status`, `vault_unlock`, `vault_lock`, `vault_list_entries`, `vault_save_entry`, `vault_generate_password`
- **Tabs and navigation**: `browser_tabs`, `browser_new_tab`, `browser_switch_tab`, `browser_close_tab`, `browser_navigate`, `browser_history`
- **Page inspection and interaction** (supports open Shadow DOM and same-origin `iframe` piercing): `browser_snapshot`, `browser_click`, `browser_hover`, `browser_type`, `browser_select`, `browser_press_key` (with modifier arrays and combos such as `Cmd+A`, `Ctrl+V`, `Shift+Enter`), `browser_scroll`, `browser_wait_for`, `browser_upload_file`, `browser_handle_dialog`, `browser_eval`, `browser_screenshot`, `browser_cookies_get`, `browser_cookies_set`

## macOS App Packaging

Build stripped release binaries (`mimic-desktop` and `mimic-mcp`) and install `/Applications/Mimic.app`:

```sh
./scripts/package_macos.sh
```

Options:

- `--dest <path>`: install bundle to a custom path instead of `/Applications/Mimic.app`
- `--skip-build`: package existing `target/release/mimic-desktop` and `target/release/mimic-mcp` binaries without rebuilding

## Configuration

- `MIMIC_DATA_DIR`: overrides the default local data directory (`<local_data>/Mimic`) used for `mimic.db`, `profiles/`, `sessions/`, `vault/mimic.kdbx`, and `runtime/browser/`.
- `MIMIC_MANAGED_BROWSER_BIN`: overrides managed browser discovery with an explicit executable or `.app` bundle path.
- `MIMIC_VERSION`: version string written to `Info.plist` by `scripts/package_macos.sh` (default `0.1.0`).

Optional live end-to-end tests:

- `cargo test -p mimic-tests --test shared_and_vault_e2e -- --ignored --test-threads=1`
- `cargo test -p mimic-tests --test mcp_live_e2e -- --ignored`
- `cargo test -p mimic-tests --test live_e2e -- --ignored` (reads `MIMIC_LIVE_PROXY_FILE` and `MIMIC_CDP_PROBE`)

## License

MIT. See [LICENSE](LICENSE).
