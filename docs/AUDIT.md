# MIRRORA Codebase Security & Reliability Audit (M1)

**Date:** 2026-12-28
**Branch:** `feat/three-apps`

## Findings & Fixes

| Severity | Area | File | Finding | Fix / Status |
| :--- | :--- | :--- | :--- | :--- |
| **Medium** | Cross-OS Accuracy | `apps/desktop/src-tauri/src/lib.rs`, `state.rs`, `clipboard.rs`, `Connectivity.tsx`, `Overview.tsx` | Startup audit log, error messages, and UI fallbacks hardcoded `"Windows Credential Manager"` even on Linux and macOS. | Added `credential_store_name()` in `state.rs` and updated all runtime strings, frontend fallbacks, and doc comments to name the actual OS credential store per platform. |
| **Medium** | Linux Compatibility | `apps/desktop/src-tauri/src/files.rs`, `security.rs` | `downloads_dir()` checked only `USERPROFILE` and `memory_info()` returned `(None, None)` on Linux. | Ported `XDG_DOWNLOAD_DIR`/`$HOME/Downloads` detection and `/proc/meminfo` parsing from `backup/local-work`. |
| **Medium** | Release Hygiene | `.github/workflows/release.yml` | Release notes hardcoded `0.1.0` filenames and falsely claimed "no background listeners, no dangerous permissions" despite v0.3.1 foreground service and optional camera QR scanner. | Release notes now derive exact artifact filenames and tag version dynamically and describe actual security properties and permissions. |
| **Medium** | CI Coverage | `.github/workflows/ci.yml` | No PR CI workflow existed to enforce fmt, clippy, unit tests, frontend checks, Android lint/build, or Linux bundles. | Added `.github/workflows/ci.yml` running Rust (`fmt`, `clippy -D warnings`, `test`), Frontend (`typecheck`, `test`, `build`), Android (`test`, `lint`, `assembleDebug`), and Linux Tauri bundles. |
| **Low** | Build Warnings | `Cargo.toml`, `crates/mirrora-{core,adb,automation,transfer}/Cargo.toml`, `crates/mirrora-adb/src/parse.rs`, `crates/mirrora-net/src/discovery.rs`, `crates/mirrora-transfer/src/vault.rs`, `apps/desktop/src-tauri/src/*.rs` | Unused workspace fields (`authors`, `repository`), unused `serde_json`/`thiserror` crate deps, 24+ Clippy warnings (`-D warnings`). | Cleaned all unused fields/deps and fixed all Clippy lints; workspace passes `cargo clippy --workspace -- -D warnings`. |
| **Low** | Frontend Warnings & Tests | `apps/desktop/vite.config.ts`, `Titlebar.tsx`, `src/test/setup.ts`, `src/lib/format.test.ts` | `__dirname` Vite deprecation warning, `INEFFECTIVE_DYNAMIC_IMPORT` for `src/lib/actions.ts`, and `npm test` failed with zero test files and missing `src/test/setup.ts`. | Switched to `import.meta.dirname`, made `engagePrivacyLock` a static import in `Titlebar.tsx`, added `setup.ts` and `format.test.ts`. Vite builds with zero warnings and Vitest passes. |

## Reviewed & Confirmed Clean

- **Panic safety (`.unwrap()`):** Checked all `.rs` files in `apps/desktop/src-tauri/src/`. Every `.unwrap()` occurrence is inside `#[cfg(test)]` unit tests; zero production `.unwrap()` calls found.
- **Shell execution:** Checked for `Command::new`, `sh -c`, `cmd.exe`, and `powershell` in `apps/desktop/src-tauri/src/`. Only `mirror.rs:397` invokes `Command::new(&scrcpy_bin)` directly with explicit argument arrays (no shell interpolation).
- **TLS & Pinning:** `rustls` stays on `ring`, TLS 1.3 only, 0-RTT off, constant-time fingerprint comparison on both desktop and Android.
- **Known Architectural Items (Tracked for M2–M8):**
  - Link protocol currently lacks capability negotiation (`capabilities` field) and per-device permission enforcement for new features (addressed in M2).
  - Android Link server for incoming connections is not yet implemented (addressed in M7).
  - Live media files (`.mp4`, `.mkv`, `.png`) remain plaintext on disk unless moved into Vault v2 (documented by design).
