<p align="center">
  <img src="docs/assets/hero-banner.jpg" alt="Mirrora — local-first device mirroring hub" width="100%" />
</p>

<h1 align="center">Mirrora</h1>

<p align="center">
  Mirror, control, and move files between your Android phone, tablet, TV, and Windows PC over your own Wi-Fi or USB — no cloud account needed.
</p>

<p align="center">
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2.0-24C8D8?style=flat-square&logo=tauri&logoColor=white" />
  <img alt="React 19" src="https://img.shields.io/badge/React-19-61DAFB?style=flat-square&logo=react&logoColor=black" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-Workspace-111827?style=flat-square&logo=rust&logoColor=white" />
  <a href="https://www.apache.org/licenses/LICENSE-2.0"><img alt="Apache-2.0 License" src="https://img.shields.io/badge/License-Apache_2.0-3B82F6?style=flat-square" /></a>
</p>

<p align="center">
  <a href="https://github.com/pjraowarrior021-gif/mirrora/releases">Releases</a> ·
  <a href="docs/site/">Installer Site</a> ·
  <a href="#what-is-inside">What's inside</a> ·
  <a href="#security-basics">Security</a> ·
  <a href="#getting-started">Setup</a>
</p>

---

## Why I built this

Most phone-mirroring tools want an account, route things through someone else's server, or split simple tasks across three different apps. Mirrora puts everything inside one local desktop app built with Tauri 2, React 19, and Rust — leaning on `scrcpy` and `adb` under the hood.

## What's inside

Everything lives in one shell with 14 focused pages:

| Area | Pages included |
| :--- | :--- |
| **Core & devices** | **Overview** (health & live activity), **Devices** (saved devices & permissions), **Connectivity** (USB/Wi-Fi ADB & Mirrora Link) |
| **Screen & audio** | **Mirror Studio** (`scrcpy`), **Multi-Screen Studio**, **TV Studio** (Android/Google TV remote), **Audio Studio** (Android 11+), **Recording Studio** (MP4/MKV) |
| **Files & clipboard** | **File Hub** (two-way ADB transfers, SHA-256 queue, encrypted Vault), **Universal Clipboard** (opt-in over Mirrora Link) |
| **Power tools** | **Automation Studio** (JSON trigger-condition-action workflows), **Developer Console** (Logcat & APK install), **Security Center** (Privacy Lock & audit log), **Settings** |

## Security basics

Nothing leaves your local network unless you ask for it:

- **LAN-only & opt-in:** Mirrora Link stays off until you enable it, with no UPnP port forwarding. Only loopback, RFC1918, link-local, and `.local` addresses are allowed before a handshake happens.
- **Mutual TLS 1.3:** 0-RTT is off, certificates are pinned with SHA-256, pairing codes are single-use with constant-time checks, and there is a 5-attempt lockout.
- **Encrypted Vault & Privacy Lock:** Files stored in the Vault use chunked AES-256-GCM with per-chunk nonces. Privacy Lock (Argon2id, 4–64 char PIN/passphrase) immediately cuts off active mirrors, transfers, and clipboard sync.
- **Locked-down webview:** Strict CSP (`default-src 'self'; script-src 'self'`) with minimal Tauri permissions.

## Folder layout

```text
apps/desktop/              React 19 + TypeScript + Tailwind UI (14 pages) & Tauri 2 shell
crates/mirrora-core/       Shared models, permissions, and capability matrix
crates/mirrora-adb/        ADB client, parsers, and scrcpy profile builder
crates/mirrora-net/        Ed25519 identity, TLS 1.3 pinning, and LAN discovery
crates/mirrora-transfer/   Verified transfer queue and AES-256-GCM Vault
crates/mirrora-automation/ Trigger-condition-action workflow engine
docs/site/                 Self-contained installer website (HTML/CSS/JS)
```

## Getting started

### What you'll need

- **Node.js 20+**
- **Rust** (`rustup` stable toolchain)
- **`adb` and `scrcpy`** on your `PATH` (needed for Android device features)

### Run locally

1. **Clone the repo**

   ```bash
   git clone https://github.com/pjraowarrior021-gif/mirrora.git
   cd mirrora
   ```

2. **Install dependencies, type-check, and build the frontend**

   ```bash
   cd apps/desktop
   npm install
   npm run typecheck
   npm run build
   ```

3. **Run the Rust workspace tests** (from the repo root)

   ```bash
   cargo test --workspace --exclude mirrora-desktop
   ```

> **Windows tip:** If your user folder path contains spaces and you're using GNU `windres`, set this before building the desktop crate:
>
> ```powershell
> $env:CARGO_TARGET_DIR = "C:\mirrora-target"
> cargo check -p mirrora-desktop
> ```

## License

Licensed under [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0). Powered by [scrcpy](https://github.com/Genymobile/scrcpy) and Android Debug Bridge (`adb`).
