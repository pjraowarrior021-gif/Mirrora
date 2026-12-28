# MIRRORA Repository Rules

## Post-Iteration Windows App Update (Mandatory)

After completing any code, UI, or configuration iteration in this repository:

1. Verify the change passes relevant checks (`npm run typecheck`, `npm run build` for frontend; `cargo test` for Rust crates).
2. Rebuild and update the installed Windows app at `C:\Users\PJ\AppData\Local\MIRRORA\` (`mirrora-desktop.exe` **and** `WebView2Loader.dll`, or run the generated NSIS installer) so the installed desktop app on Windows always reflects the latest iteration and never fails with a missing DLL.
3. If `MIRRORA` is currently running, close it cleanly before replacing the binary or running the NSIS installer, and confirm the updated `mirrora-desktop.exe` timestamp/version.
4. On Windows paths with spaces (when using GNU `windres`), set `$env:CARGO_TARGET_DIR = "C:\mirrora-target"` before building `mirrora-desktop`.
