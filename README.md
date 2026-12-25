<p align="center">
  <img src="docs/assets/mirrora-icon.png" alt="MIRRORA Icon" width="96" height="96" />
</p>

<h1 align="center">MIRRORA</h1>

<p align="center"><strong>Your Devices. One Connected Ecosystem.</strong></p>

<p align="center">
  <a href="https://pjraowarrior021-gif.github.io/mirrora/"><strong>Download &amp; Installer Hub</strong></a> ·
  <a href="https://github.com/pjraowarrior021-gif/mirrora/releases">Releases</a> ·
  <a href="#security-model">Security Model</a>
</p>

<p align="center">
  <img src="docs/assets/mirrora-banner.png" alt="MIRRORA Ecosystem Banner" width="100%" />
</p>

MIRRORA is a local-first, security-focused desktop application for connecting, mirroring, controlling, and transferring files across Android phones, tablets, TVs, and Windows PCs. Built with Tauri 2, React, TypeScript, Tailwind CSS, and Rust.

No cloud dependency is required for local connectivity.

## Core Workspaces

| Workspace | Capabilities |
|---|---|
| **Overview** | Ecosystem health, connected devices, quick actions, and live activity |
| **Devices** | Device identities, trust states, telemetry, and per-device permissions |
| **Connectivity** | USB/Wi-Fi ADB, MIRRORA Link (TLS 1.3 pairing), and connection capability matrix |
| **Mirror Studio** | `scrcpy`-backed screen mirroring, profiles, screenshots, audio, and control options |
| **Multi-Screen Studio** | Multi-device layouts and saved MIRRORA Spaces |
| **TV Studio** | Android TV / Google TV remote controls and URL casting (capability-gated) |
| **File Hub** | Two-way ADB file browser, SHA-256 verified transfer queue, and encrypted Vault |
| **Universal Clipboard** | Opt-in text clipboard history and sharing over MIRRORA Link |
| **Audio Studio** | Audio forwarding profile controls (Android 11+ via `scrcpy`) |
| **Recording Studio** | Local MP4/MKV capture and recordings manager |
| **Automation Studio** | Trigger-condition-action workflow builder, templates, JSON import/export, and run history |
| **Developer Console** | Diagnostics, latency check, Logcat viewer, app manager, APK install, and approval queue |
| **Security Center** | Emergency Privacy Lock (Argon2id PIN/passphrase), session kill-switch, revocation, and audit log |
| **Settings** | Dark/light themes, low-resource mode, storage paths, and detected toolchain versions |

## Security Model

- **Zero-trust local-first design:** MIRRORA Link listens only after explicit opt-in and configures no UPnP forwarding.
- **LAN-only network guards:** Both incoming MIRRORA Link connections and outgoing Wi-Fi ADB TCP connections enforce loopback, RFC1918 LAN, link-local, or `.local` addresses before handshake.
- **End-to-end encryption:** MIRRORA Link uses TLS 1.3 only (0-RTT disabled) with mandatory mutual authentication and SHA-256 certificate pinning.
- **Pairing protection:** Short-lived single-use pairing windows with constant-time code verification, 5-attempt lockout, and revoked-peer rejection before state mutation.
- **Encrypted local storage:** MIRRORA Vault uses chunked AES-256-GCM with per-chunk nonces, header-bound AAD, full SHA-256 verification, and atomic writes.
- **Privacy Lock:** Protected by Argon2id (4 to 64 character PIN or passphrase) with 5-attempt lockout; engaging lock terminates mirrors, pauses transfers, stops Link, and disables clipboard sync.
- **Least-privilege desktop shell:** Strict Tauri CSP (`default-src 'self'; script-src 'self'`) and minimal window/dialog/clipboard capabilities.

## Architecture

```text
MIRRORA/
├── apps/
│   └── desktop/
│       ├── src/            # React 19 + TypeScript + Tailwind CSS frontend (14 pages)
│       └── src-tauri/      # Tauri 2 Rust backend, SQLite, security & IPC surface
├── crates/
│   ├── mirrora-core/       # Shared domain models, permissions & capability matrix
│   ├── mirrora-adb/        # ADB client, parsers, validators & scrcpy profile builder
│   ├── mirrora-net/        # Ed25519 identity, TLS 1.3 pinning & LAN discovery
│   ├── mirrora-transfer/   # Verified transfer engine & AES-256-GCM Vault
│   └── mirrora-automation/ # Trigger-condition-action workflow engine
└── docs/assets/            # App icon and hero banner
```

## Development

### Prerequisites

- Node.js 20+ and npm
- Rust toolchain (`cargo`, `rustc`)
- `adb` and `scrcpy` on `PATH` (for Android device features)

### Frontend

```bash
cd apps/desktop
npm install
npm run typecheck
npm run build
```

### Rust Tests

```bash
cargo test --workspace --exclude mirrora-desktop
```

> **Windows note:** If your workspace path contains spaces and you use the GNU `windres` toolchain, set a space-free target directory when building `mirrora-desktop`:
>
> ```powershell
> $env:CARGO_TARGET_DIR = "C:\mirrora-target"
> cargo check -p mirrora-desktop
> cargo test -p mirrora-desktop --lib
> ```

## License & Attribution

Licensed under the [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) license. Screen mirroring builds on upstream [scrcpy](https://github.com/Genymobile/scrcpy) (Apache-2.0) and Android Debug Bridge (`adb`).
