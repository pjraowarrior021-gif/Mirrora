<div align="center">

<img src="docs/assets/hero-banner.jpg" alt="MIRRORA: Local-First Device Ecosystem" width="100%" />

# MIRRORA

**Your Devices. One Connected Ecosystem.** Local-first, TLS 1.3 secured desktop hub for mirroring, controlling, and transferring files across Android phones, tablets, TVs, and Windows PCs.

[![Tauri 2](https://img.shields.io/badge/Tauri-2.0-24C8D8?style=for-the-badge&logo=tauri&logoColor=white)](https://tauri.app/)
[![React](https://img.shields.io/badge/React-19-61DAFB?style=for-the-badge&logo=react&logoColor=black)](https://react.dev/)
[![Rust](https://img.shields.io/badge/Rust-Workspace-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-Apache_2.0-blue?style=for-the-badge)](https://www.apache.org/licenses/LICENSE-2.0)

[Releases](https://github.com/pjraowarrior021-gif/mirrora/releases) · [Installer Site (`docs/site/`)](docs/site/) · [Workspaces](#workspaces) · [Security](#security) · [Development](#development)

</div>

---

## Workspaces

14 local-first studios inside one Tauri 2 desktop shell. No cloud account required.

| Area | Included Workspaces |
| :--- | :--- |
| **Core & Devices** | **Overview** (health, live activity), **Devices** (identities, permissions), **Connectivity** (USB/Wi-Fi ADB, MIRRORA Link) |
| **Mirroring & Media** | **Mirror Studio** (`scrcpy`), **Multi-Screen Studio**, **TV Studio** (Android/Google TV remote), **Audio Studio** (Android 11+), **Recording Studio** (MP4/MKV) |
| **Data & Sharing** | **File Hub** (two-way ADB, SHA-256 queue, encrypted Vault), **Universal Clipboard** (opt-in over Link) |
| **Power & Safety** | **Automation Studio** (trigger-condition-action JSON workflows), **Developer Console** (Logcat, APK install), **Security Center** (Privacy Lock, audit log), **Settings** |

## Security

- **LAN-only & opt-in:** MIRRORA Link binds only after explicit opt-in with no UPnP forwarding. Loopback, RFC1918, link-local, and `.local` guards run before handshake.
- **TLS 1.3 mutual auth:** 0-RTT disabled, SHA-256 certificate pinning, single-use pairing codes with constant-time checks, and 5-attempt lockout.
- **Encrypted Vault & Privacy Lock:** Chunked AES-256-GCM with per-chunk nonces and Argon2id lock (4 to 64 char PIN/passphrase) that kills mirrors, transfers, and clipboard sync.
- **Strict shell CSP:** `default-src 'self'; script-src 'self'` with minimal Tauri capabilities.

## Architecture

```text
apps/desktop/              React 19 + TypeScript + Tailwind UI (14 pages) & Tauri 2 shell
crates/mirrora-core/       Shared models, permissions, and capability matrix
crates/mirrora-adb/        ADB client, parsers, and scrcpy profile builder
crates/mirrora-net/        Ed25519 identity, TLS 1.3 pinning, and LAN discovery
crates/mirrora-transfer/   Verified transfer queue and AES-256-GCM Vault
crates/mirrora-automation/ Trigger-condition-action workflow engine
docs/site/                 Self-contained installer website (HTML/CSS/JS)
```

## Development

Requires **Node.js 20+**, **Rust**, and `adb` / `scrcpy` on `PATH` for Android features.

```bash
# Frontend
cd apps/desktop && npm install && npm run typecheck && npm run build

# Rust workspace tests
cargo test --workspace --exclude mirrora-desktop
```

> **Windows note:** If your path has spaces and uses GNU `windres`, set `$env:CARGO_TARGET_DIR = "C:\mirrora-target"` before running `cargo check -p mirrora-desktop` or `cargo test -p mirrora-desktop --lib`.

## License

[Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0). Built on upstream [scrcpy](https://github.com/Genymobile/scrcpy) and Android Debug Bridge (`adb`).
