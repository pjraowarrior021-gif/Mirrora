# MIRRORA Three-Apps Progress

**Branch:** `feat/three-apps` (from `origin/main` at `32ed96d`)
**Backup branch:** `backup/local-work` (`4fc3735`, pushed to `origin`)
**Ported from backup:** `AGENTS.md`, `apps/desktop/src-tauri/src/{clipboard,files,lib,security,state}.rs`
**Kept from `origin/main` (v0.3.1):** All `apps/android/**` files (GitHub v0.3.1 supersedes the older backup Android edits).

## Latest Verified Checks (after M1, 2026-12-28)

| Check | Status | Details |
| :--- | :--- | :--- |
| `cargo fmt --check` | PASS | Formatting clean across workspace. |
| `cargo clippy --workspace -- -D warnings` | PASS | Zero warnings, zero errors. |
| `cargo test --workspace` | PASS | 58/58 passed (`adb`: 22, `automation`: 6, `core`: 4, `desktop`: 11, `net`: 7, `transfer`: 8). |
| `npm run typecheck` | PASS | `tsc --noEmit` exit 0. |
| `npm test` (vitest) | PASS | 5/5 passed (`src/lib/format.test.ts`, added `src/test/setup.ts`). |
| `npm run build` (vite) | PASS | Zero warnings, built in 877ms. |
| Android `gradle test lint assembleDebug` | BLOCKED (local) | No `gradle` binary on PATH and no `gradlew.bat` in `apps/android`. SDK `android-35` + `build-tools 34.0.0/35.0.0` present locally; CI runs on `ubuntu-latest`. |
| Connected Android phone (`adb devices`) | NONE | No device currently attached over USB/Wi-Fi. |

## Milestones

| ID | Milestone | Status | Notes |
| :--- | :--- | :--- | :--- |
| M1 | Health, warnings, CI, and audit | DONE | Fixed all Cargo/Clippy/Vite warnings, OS credential store names across Rust & UI, `release.yml` dynamic filenames/notes, added `.github/workflows/ci.yml`, added Vitest setup + unit tests, wrote `docs/AUDIT.md`. |
| M2 | Protocol foundation | DONE | Capability negotiation (v1 legacy-compatible), `sanitize_transfer_filename`, M3–M7 frame definitions in Rust & Kotlin, `PanicLock` handler (trusted peers only, one-way), shared `protocol_vectors.json` verified in Rust (Kotlin test added, awaiting Gradle CI). |
| M3 | File transfer over Link | DONE | Added `crates/mirrora-net/src/transfer.rs` (chunked, SHA-256 verified, `.mirrora-part` resume, atomic rename, cancel cleanup, traversal checks), per-session `FileOffer`/`FileChunk`/`FilePause`/`FileCancel` handlers in `link.rs` (gated on `Permission::FileAccess` + Privacy Lock), `LinkFileTransfer.kt` + unit tests. Verified with clippy + `mirrora-net` (12/12) + `mirrora-desktop` (11/11). |
| M4 | Sharing shortcuts | DONE | Added `ShareReceiveActivity` (`ACTION_SEND` "Send to PC"), `ClipboardTileService` + `ClipboardRelayActivity` (foreground focus read), opt-in `PhotoDropObserver` (`MediaStore`), manifest entries (no broad storage permission). Gradle CI verification pending. |
| M5 | Phone notifications on PC | IN_PROGRESS | `NotificationListenerService`, per-app allow list, dismiss sync, Privacy Lock hide, no content in logs. |
| M6 | Phone controls PC | PENDING | Trackpad/keyboard, media keys, presenter, workflow runner, fixed allow list, "being controlled" banner + stop. |
| M7 | Parity and extras | PENDING | Android incoming pairing/server, Vault v2 cross-platform, phone automation, ring/battery/panic-lock, desktop UI states. |
| M8 | Phone as mirroring controller | PENDING | Android scrcpy controller prototype + pairing, stream, input, TV remote, apps, diagnostics (Apache-2.0/MIT/BSD only). |
| M9 | Polish and release readiness | PENDING | Responsive layouts (Android + Desktop 1080x700), README/site/docs, final review. |

## Next Step

Implement M2 (Link capability negotiation, per-device permission helpers, Privacy Lock checks, new frame definitions, and shared Rust/Kotlin protocol vectors).
