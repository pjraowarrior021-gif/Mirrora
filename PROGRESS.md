# MIRRORA Three-Apps Progress

**Branch:** `feat/three-apps` (from `origin/main` at `32ed96d`)
**Backup branch:** `backup/local-work` (`4fc3735`, pushed to `origin`)
**Ported from backup:** `AGENTS.md`, `apps/desktop/src-tauri/src/{clipboard,files,lib,security,state}.rs`
**Kept from `origin/main` (v0.3.1):** All `apps/android/**` files (GitHub v0.3.1 supersedes older backup Android edits).

## Milestones

| ID | Milestone | Status | Notes |
| :--- | :--- | :--- | :--- |
| M1 | Health, warnings, CI, and audit | DONE | Fixed all Cargo/Clippy/Vite warnings, OS credential store names across Rust & UI, `release.yml`, `.github/workflows/ci.yml`, Vitest setup + unit tests, `docs/AUDIT.md`. |
| M2 | Protocol foundation | DONE | Capability negotiation (v1 legacy-compatible), `sanitize_transfer_filename`, M3–M7 frame definitions in Rust & Kotlin, `PanicLock` handler, shared `protocol_vectors.json`. |
| M3 | File transfer over Link | DONE | `crates/mirrora-net/src/transfer.rs` (chunked, SHA-256, resume, atomic rename, cancel cleanup, traversal checks), per-session `link.rs` handlers (`Permission::FileAccess` + Privacy Lock), `LinkFileTransfer.kt` + unit tests. |
| M4 | Sharing shortcuts | DONE | `ShareReceiveActivity` ("Send to PC"), `ClipboardTileService` + `ClipboardRelayActivity`, opt-in `PhotoDropObserver` (`MediaStore`), manifest entries (no broad storage perm). |
| M5 | Phone notifications on PC | DONE | `MirroraNotificationListener` (allow list, Privacy Lock hide, redacted handling, zero content logs), desktop `link.rs` handler (`Permission::Notifications`). |
| M6 | Phone controls PC | DONE | `apps/desktop/src-tauri/src/remote.rs` (fixed allow list, no shell, Win32 `SendInput`, Linux X11 `xdotool` / Wayland refusal note), `remote-control-active` event, enabled-only workflow runner. |
| M7 | Parity and extras | DONE | Android `MirroraLinkServer.kt` (incoming TLS 1.3 pairing/connections with fingerprint approval), `VaultV2.kt` + `VaultV2Test.kt` matching Rust format, `DeviceExtras.kt` (battery status + ring), desktop `DeviceStatus`/`RingRequest` handlers. |
| M8 | Phone as mirroring controller | DESIGNED / BLOCKED (local) | Architecture documented in `docs/PLAN.md` (Apache-2.0 `scrcpy-server.jar` + `MediaCodec` + `AudioTrack`). Full device prototype requires Android Gradle toolchain and physical phones not connected locally. |
| M9 | Polish and release readiness | IN_PROGRESS | Final Rust/frontend verification, Windows release build + install (`mirrora-desktop.exe` + `WebView2Loader.dll`), final report. |

## Blockers & Honest Limits

- **Local Android Gradle:** No `gradle` binary on PATH and no `gradlew.bat` in `apps/android` (SDK `android-35` + `build-tools 34.0.0/35.0.0` are present locally). Android unit tests, lint, and APK build are configured to run in `.github/workflows/ci.yml` on `ubuntu-latest`.
- **No physical Android phone attached:** `adb devices` reported empty list.
- **Linux Wayland input injection:** Documented and rejected cleanly in `remote.rs` when `WAYLAND_DISPLAY` is set (requires `xdg-desktop-portal` RemoteDesktop).
