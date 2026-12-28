# MIRRORA Three-Apps Architecture & Design Plan

**Branch:** `feat/three-apps` (based on `origin/main` `32ed96d`)
**Backup:** `backup/local-work` (`4fc3735`)

## 1. Guiding Principles & Hard Constraints

- **Local network only:** No cloud, accounts, relays, or telemetry. Every Link connection passes post-DNS LAN checks (`is_local_ip` / `isLocalIp`).
- **Transport security:** Mutual TLS 1.3 only, ALPN `mirrora-link/1`, 0-RTT off, ECDSA P-256 self-signed certs, constant-time SHA-256 fingerprint pinning, per-IP rate limiting, and lockout counters.
- **No new heavy crypto/DB deps:** `rustls` stays on `ring` (no `aws-lc-rs`). No SQLCipher or OpenSSL. Local SQLite stays encrypted with pure-Rust AES-256-GCM (`dbenc:v1:`).
- **Backward compatibility:** Protocol version remains `1` on the wire during initial greeting; new features are advertised via an optional `capabilities: string[]` field in `Hello` and `PairResponse`. A peer that omits `capabilities` is treated as v1-basic (`["clipboard"]`).
- **Zero-trust receiving side:** Every new feature maps to an explicit per-device permission in `mirrora_core::Permission` (default OFF, revocable, audited). Privacy Lock immediately halts and denies every feature.
- **Licensing:** Only Apache-2.0, MIT, or BSD dependencies/references. No GPL code (no KDE Connect / Easycontrol).

## 2. Backup Port Decisions

- **Ported from `backup/local-work` (`4fc3735`):**
  - `AGENTS.md`: post-iteration Windows rebuild & DLL rule.
  - `apps/desktop/src-tauri/src/state.rs`: `credential_store_name()` helper for Windows/Linux/macOS.
  - `apps/desktop/src-tauri/src/lib.rs`: dynamic credential store name in startup audit log.
  - `apps/desktop/src-tauri/src/clipboard.rs`: dynamic credential store name in fail-closed error.
  - `apps/desktop/src-tauri/src/files.rs`: Linux/macOS `XDG_DOWNLOAD_DIR` / `$HOME/Downloads` fallback.
  - `apps/desktop/src-tauri/src/security.rs`: Linux `/proc/meminfo` memory telemetry.
- **Superseded by `origin/main` (v0.3.1):**
  - All `apps/android/**` edits from `backup/local-work` were replaced by GitHub `origin/main` v0.3.1, which already provides Keystore client certs (`MirroraKeyStore.kt`), offline QR scanning (`QrScanActivity.kt`), foreground service (`MirroraLinkService.kt`), persistent reconnect (`MirroraSessionManager.kt`), LAN discovery, clipboard history, Privacy Lock, HyperOS helper, error classifier, adaptive icon, and JUnit tests.

## 3. Protocol Foundation (M2)

### 3.1 Capability Strings
Advertised in optional `capabilities: Vec<String>` on `Hello` and `PairResponse`:
- `clipboard` (default assumed when `capabilities` is omitted)
- `file_transfer`
- `notifications`
- `remote_control`
- `device_status` (battery, ring, panic lock)
- `workflow_trigger`
- `incoming_pair` (peer can act as Link TLS 1.3 host)

### 3.2 Permission Mapping (reusing `mirrora_core::Permission`)
| Feature | `Permission` variant | Default | Enforced by |
| :--- | :--- | :--- | :--- |
| Clipboard sync | `Permission::Clipboard` | Off (granted on explicit pair opt-in or manual toggle) | Receiver |
| Link file transfer | `Permission::FileAccess` | Off (per-transfer confirm unless auto-accept granted) | Receiver |
| Phone notifications on PC | `Permission::Notifications` | Off | Both sender (allow list) and receiver |
| Trackpad / keyboard / media / presenter | `Permission::RemoteInput` | Off | Receiver (PC) |
| Run saved workflows / device status / ring | `Permission::PersistentSession` or `RemoteInput` (per command) | Off | Receiver |
| Panic lock (one-way lock only) | Always allowed from a **trusted, pinned** peer | Enabled on pair (never unlock) | Receiver |

### 3.3 New Frame Types (M2–M7, all JSON, capped at 256 KB)
- **File transfer (M3):**
  - `file_offer`: `{ id, name, size, mime, sha256, chunk_size }` (max `chunk_size` 128 KB so base64 fits well under 256 KB frame cap)
  - `file_accept`: `{ id, resume_offset }`
  - `file_reject`: `{ id, reason }`
  - `file_chunk`: `{ id, offset, data_b64 }`
  - `file_ack`: `{ id, next_offset }`
  - `file_pause`: `{ id }`
  - `file_cancel`: `{ id, reason }`
  - `file_complete`: `{ id, sha256, ok, error }`
- **Notifications (M5):**
  - `notification`: `{ id, package_name, app_name, title, text, timestamp, redacted }`
  - `notification_dismiss`: `{ id }`
  - `notification_clear_all`: `{}`
- **Remote control (M6):**
  - `remote_pointer`: `{ dx, dy, button, action }` (action: `move` | `down` | `up` | `click` | `scroll`)
  - `remote_key`: `{ action }` (fixed allow list only: `play_pause`, `next`, `prev`, `vol_up`, `vol_down`, `mute`, `slide_next`, `slide_prev`, `slide_start`, `slide_end`, `enter`, `escape`, `backspace`, `tab`, `space`, `up`, `down`, `left`, `right`)
  - `remote_text`: `{ text }` (typed text, capped, never passed to a shell)
  - `remote_workflow`: `{ workflow_id }` (runs only saved, enabled local workflow IDs)
  - `remote_ack`: `{ ok, error }`
- **Device extras (M7):**
  - `device_status`: `{ battery_pct, charging, platform, app_version }`
  - `ring_request`: `{ action }` (`start` | `stop`)
  - `panic_lock`: `{ reason }` (one-way lock only; never unlocks)

### 3.4 Shared Test Vectors
Stored at `crates/mirrora-net/tests/protocol_vectors.json` and asserted by both:
- Rust tests in `crates/mirrora-net`
- Kotlin tests in `apps/android/app/src/test/java/app/mirrora/companion/LinkProtocolTest.kt`

## 4. Module Plans

- **M3 (File transfer):** Sanitize filenames (strip separators, `..`, control chars, Windows reserved names, length cap). Atomic temp file `.mirrora-part` -> SHA-256 verify -> atomic rename. Free-space check before accepting. Pause/resume via `resume_offset`.
- **M4 (Android sharing shortcuts):** `ShareReceiveActivity` for `ACTION_SEND` / `ACTION_SEND_MULTIPLE` (text, links, files via SAF URI). `ClipboardTileService` opens brief translucent foreground activity to satisfy Android 10+ background clipboard restrictions. Opt-in `PhotoDropWorker` / `ContentObserver` using `MediaStore` with no broad storage permission.
- **M5 (Notifications):** `MirroraNotificationListener` extending `NotificationListenerService`, per-app allow list, dismiss sync, Privacy Lock hide, zero content logging, pre-permission rationale dialog, `redacted` flag handling.
- **M6 (Remote control):** Fixed allow list in Rust (`src-tauri/src/remote.rs`). No shell execution, no Developer Console, no Vault access. Windows uses `SendInput` (via safe Win32 calls), Linux notes X11 (`xdotool`) vs Wayland portal/restriction honestly. Visible "being controlled" banner on desktop with one-click stop.
- **M7 (Parity & extras):** Android `MirroraLinkServer` for incoming pairing/connections with fingerprint approval dialog; Kotlin `VaultV2.kt` matching `crates/mirrora-transfer/src/vault.rs` format byte-for-byte with cross-platform test vector; Android ring/battery/panic-lock; desktop UI states (empty/loading/error).
- **M8 (Android mirroring controller):** Reference Apache-2.0 `Miuzarte/ScrcpyForAndroid` patterns where appropriate (no GPL). Prototype wireless debugging pairing + single scrcpy video stream design first:
  - **Pairing layer:** Android 11+ Wireless Debugging (`adb pair` TLS 1.3 + SPAKE2+) over LAN with mDNS `_adb-tls-pairing._tcp` / `_adb-tls-connect._tcp` discovery.
  - **Transport & Stream:** Push `scrcpy-server.jar` (Apache-2.0) to `/data/local/tmp/mirrora-scrcpy-server.jar` over encrypted ADB; launch via `app_process` with `video=true`, `audio=true`, `control=true`.
  - **Video/Audio Decode:** Render H.264/H.265 stream directly into an Android `SurfaceView` via hardware `MediaCodec`, and play Opus/AAC audio via `AudioTrack`.
  - **Input & TV Remote:** Translate touch events and fixed TV D-pad/media keycodes into scrcpy control protocol binary frames (Apache-2.0 protocol spec).
  - **Status:** Architecture recorded; full on-device binary prototype is blocked locally because no Android SDK Gradle binary or physical target/controller phones are attached in this environment.
- **M9 (Polish):** Responsive Android (bottom nav, single column, large touch targets, light/dark, landscape/tablet) and Desktop (`1080x700` minimum). Docs/README/website accuracy pass.

## 5. Dependency Ledger

New dependencies will be recorded here with license and justification before adding.

| Package | Ecosystem | License | Milestone | Justification |
| :--- | :--- | :--- | :--- | :--- |
| *(none added yet)* | | | | |
