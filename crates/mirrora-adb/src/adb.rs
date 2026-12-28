use crate::parse::*;
use crate::{
    resolve_tool, AdbDeviceSnapshot, AdbEntry, AdbError, AppInfo, MdnsService, RemoteEntry,
    RemoteStat, Result,
};
use mirrora_core::{BatteryInfo, DeviceKind, ScreenInfo, StorageInfo};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::Command;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);
const SHELL_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

impl ShellOutput {
    pub fn ok(&self) -> bool {
        self.exit_code == 0
    }
    pub fn combined(&self) -> String {
        match (self.stdout.trim().is_empty(), self.stderr.trim().is_empty()) {
            (false, false) => format!("{}\n{}", self.stdout.trim_end(), self.stderr.trim_end()),
            (false, true) => self.stdout.trim_end().to_string(),
            (true, false) => self.stderr.trim_end().to_string(),
            (true, true) => String::new(),
        }
    }
}

#[derive(Clone)]
pub struct AdbClient {
    binary: PathBuf,
}

impl Default for AdbClient {
    fn default() -> Self {
        Self::discover()
    }
}

impl AdbClient {
    pub fn new(binary: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
        }
    }

    pub fn discover() -> Self {
        let binary = resolve_tool("adb", "MIRRORA_ADB").unwrap_or_else(|| PathBuf::from("adb"));
        Self { binary }
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW: avoid flashing console windows for every background adb invocation.
            cmd.creation_flags(0x0800_0000);
        }
        cmd
    }

    async fn run_raw(&self, args: &[&str], timeout: Duration) -> Result<std::process::Output> {
        let mut cmd = self.command();
        cmd.args(args);
        let child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                AdbError::ToolNotFound(self.binary.display().to_string())
            } else {
                AdbError::Io(e)
            }
        })?;
        match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(out)) => Ok(out),
            Ok(Err(e)) => Err(AdbError::Io(e)),
            Err(_) => Err(AdbError::Timeout(timeout.as_secs())),
        }
    }

    fn failed(args: &[&str], out: &std::process::Output) -> AdbError {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        let detail: String = detail.chars().take(500).collect();
        AdbError::CommandFailed(format!(
            "adb {}: {}",
            args.join(" "),
            if detail.is_empty() {
                format!("exit code {:?}", out.status.code())
            } else {
                detail
            }
        ))
    }

    pub async fn version(&self) -> Result<String> {
        let out = self.run_raw(&["version"], Duration::from_secs(8)).await?;
        if !out.status.success() {
            return Err(Self::failed(&["version"], &out));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(text.lines().next().unwrap_or("adb").trim().to_string())
    }

    pub async fn start_server(&self) -> Result<()> {
        let out = self
            .run_raw(&["start-server"], Duration::from_secs(20))
            .await?;
        if out.status.success() {
            Ok(())
        } else {
            Err(Self::failed(&["start-server"], &out))
        }
    }

    pub async fn list_devices(&self) -> Result<Vec<AdbEntry>> {
        let out = self.run_raw(&["devices", "-l"], DEFAULT_TIMEOUT).await?;
        if !out.status.success() {
            return Err(Self::failed(&["devices", "-l"], &out));
        }
        Ok(parse_adb_devices(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Raw `adb connect <addr>` output. Success is determined by output text, since adb has
    /// historically returned exit code 0 even for "failed to connect".
    pub async fn connect(&self, address: &str) -> Result<String> {
        validate_host_port(address)?;
        let out = self
            .run_raw(&["connect", address], Duration::from_secs(20))
            .await?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string();
        let lower = text.to_ascii_lowercase();
        if !out.status.success()
            || lower.contains("failed to connect")
            || lower.contains("unable to connect")
            || lower.contains("cannot connect")
        {
            return Err(AdbError::DeviceError(if text.is_empty() {
                "adb connect failed".into()
            } else {
                text
            }));
        }
        Ok(text)
    }

    /// Official Android 11+ encrypted Wireless Debugging pairing (TLS 1.3 + SPAKE2+).
    pub async fn pair(&self, address: &str, code: &str) -> Result<String> {
        validate_host_port(address)?;
        let trimmed = code.trim();
        validate_pairing_code(trimmed)?;
        let out = self
            .run_raw(&["pair", address, trimmed], Duration::from_secs(25))
            .await?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string();
        let lower = text.to_ascii_lowercase();
        if !out.status.success()
            || lower.contains("failed")
            || lower.contains("unable to pair")
            || lower.contains("protocol fault")
        {
            return Err(AdbError::DeviceError(if text.is_empty() {
                "adb pair failed".into()
            } else {
                text
            }));
        }
        Ok(text)
    }

    /// Official Android 11+ encrypted Wireless Debugging pairing using a QR password (TLS 1.3 + SPAKE2+).
    pub async fn pair_qr(&self, address: &str, password: &str) -> Result<String> {
        validate_host_port(address)?;
        let trimmed = password.trim();
        validate_qr_password(trimmed)?;
        let out = self
            .run_raw(&["pair", address, trimmed], Duration::from_secs(25))
            .await?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string();
        let lower = text.to_ascii_lowercase();
        if !out.status.success()
            || lower.contains("failed")
            || lower.contains("unable to pair")
            || lower.contains("protocol fault")
        {
            return Err(AdbError::DeviceError(if text.is_empty() {
                "adb pair failed".into()
            } else {
                text
            }));
        }
        Ok(text)
    }

    pub async fn disconnect(&self, address: Option<&str>) -> Result<String> {
        let mut args = vec!["disconnect"];
        if let Some(a) = address {
            validate_host_port(a)?;
            args.push(a);
        }
        let out = self.run_raw(&args, Duration::from_secs(10)).await?;
        Ok(format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string())
    }

    /// Enable ADB over TCP/IP on an already USB-connected, authorized device.
    pub async fn tcpip(&self, serial: &str, port: u16) -> Result<String> {
        if port == 0 {
            return Err(AdbError::InvalidArgument(
                "TCP/IP port must be between 1 and 65535".into(),
            ));
        }
        let port_s = port.to_string();
        let args = ["-s", serial, "tcpip", &port_s];
        let out = self.run_raw(&args, Duration::from_secs(15)).await?;
        if !out.status.success() {
            return Err(Self::failed(&args, &out));
        }
        Ok(format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string())
    }

    pub async fn mdns_services(&self) -> Result<Vec<MdnsService>> {
        let out = self
            .run_raw(&["mdns", "services"], Duration::from_secs(12))
            .await?;
        if !out.status.success() {
            return Err(Self::failed(&["mdns", "services"], &out));
        }
        Ok(parse_mdns_services(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Run a device-side shell fragment. Callers must construct `script` from constants,
    /// validated values, or `shell_quote`d arguments.
    pub async fn shell_script(
        &self,
        serial: &str,
        script: &str,
        timeout: Duration,
    ) -> Result<ShellOutput> {
        let args = ["-s", serial, "shell", script];
        let out = self.run_raw(&args, timeout).await?;
        let code = out.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        if code != 0
            && stdout.is_empty()
            && stderr.to_ascii_lowercase().contains("device")
            && (stderr.to_ascii_lowercase().contains("not found")
                || stderr.to_ascii_lowercase().contains("offline"))
        {
            return Err(AdbError::DeviceUnavailable(stderr.trim().to_string()));
        }
        Ok(ShellOutput {
            stdout,
            stderr,
            exit_code: code,
        })
    }

    pub async fn shell_ok(&self, serial: &str, script: &str, timeout: Duration) -> Result<String> {
        let out = self.shell_script(serial, script, timeout).await?;
        if out.exit_code != 0 {
            let msg = out.combined();
            return Err(AdbError::DeviceError(if msg.is_empty() {
                format!("device command failed with exit code {}", out.exit_code)
            } else {
                msg
            }));
        }
        Ok(out.stdout)
    }

    /// Binary-safe `adb exec-out`.
    pub async fn exec_out(
        &self,
        serial: &str,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let args = ["-s", serial, "exec-out", command];
        let out = self.run_raw(&args, timeout).await?;
        if !out.status.success() {
            return Err(Self::failed(&args, &out));
        }
        Ok(out.stdout)
    }

    /// Measures a real ADB shell round trip (not video latency).
    pub async fn round_trip_ms(&self, serial: &str) -> Option<u32> {
        let start = Instant::now();
        let ok = self
            .shell_script(serial, "echo mirrora", Duration::from_secs(6))
            .await
            .ok()
            .filter(|o| o.exit_code == 0 && o.stdout.trim() == "mirrora");
        ok.map(|_| (start.elapsed().as_millis().max(1)) as u32)
    }

    /// Gather a complete snapshot from one online device. Fatal only if `getprop` itself fails.
    pub async fn fetch_snapshot(&self, serial: &str) -> Result<AdbDeviceSnapshot> {
        let (props, battery, wm_size, wm_density, df, rtt) = tokio::join!(
            self.shell_ok(serial, "getprop", Duration::from_secs(12)),
            self.shell_script(serial, "dumpsys battery", Duration::from_secs(10)),
            self.shell_script(serial, "wm size", Duration::from_secs(8)),
            self.shell_script(serial, "wm density", Duration::from_secs(8)),
            self.shell_script(serial, "df -k /data", Duration::from_secs(8)),
            self.round_trip_ms(serial),
        );
        let props_output = props?;
        let props = parse_getprop(&props_output);
        let get = |key: &str| {
            props
                .get(key)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        let battery: Option<BatteryInfo> = battery
            .ok()
            .filter(|o| o.exit_code == 0)
            .and_then(|o| parse_battery(&o.stdout, mirrora_core::now_ms()));
        let size = wm_size
            .ok()
            .filter(|o| o.exit_code == 0)
            .and_then(|o| parse_wm_size(&o.stdout));
        let density = wm_density
            .ok()
            .filter(|o| o.exit_code == 0)
            .and_then(|o| parse_wm_density(&o.stdout))
            .unwrap_or(0);
        let screen = size.map(|(width, height)| ScreenInfo {
            width,
            height,
            density_dpi: density,
        });
        let storage: Option<StorageInfo> = df
            .ok()
            .filter(|o| o.exit_code == 0)
            .and_then(|o| parse_df_kb(&o.stdout));

        let model =
            get("ro.product.model").or_else(|| serial.split(':').next().map(|s| s.to_string()));
        let name = get("ro.product.market_name")
            .or_else(|| get("ro.product.model"))
            .unwrap_or_else(|| serial.to_string());
        let characteristics = get("ro.build.characteristics")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let kind = classify_kind(&characteristics, screen.as_ref());
        let sdk = get("ro.build.version.sdk").and_then(|v| v.parse::<u32>().ok());

        Ok(AdbDeviceSnapshot {
            serial: serial.to_string(),
            name,
            model,
            manufacturer: get("ro.product.manufacturer"),
            android_version: get("ro.build.version.release"),
            sdk,
            abi: get("ro.product.cpu.abi"),
            kind,
            battery,
            screen,
            storage,
            adb_round_trip_ms: rtt,
            props,
        })
    }

    pub async fn remote_stat(&self, serial: &str, remote_path: &str) -> Result<Option<RemoteStat>> {
        let path = normalize_remote_path(remote_path)?;
        let script = format!("stat -c '%F|%s|%Y' -- {}", shell_quote(&path));
        let out = self.shell_script(serial, &script, SHELL_TIMEOUT).await?;
        if out.exit_code != 0 {
            return Ok(None);
        }
        let mut parts = out.stdout.trim().splitn(3, '|');
        let (Some(kind), Some(size), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
            return Ok(None);
        };
        let lower = kind.to_ascii_lowercase();
        let is_dir = lower.contains("directory");
        let is_file = lower.contains("regular") || lower == "file";
        Ok(Some(RemoteStat {
            is_dir,
            is_file,
            size: size.parse::<u64>().unwrap_or(0),
        }))
    }

    /// `stat -c %s` without failing hard when the file disappears between calls.
    pub async fn remote_size(&self, serial: &str, remote_path: &str) -> Result<Option<u64>> {
        let path = normalize_remote_path(remote_path)?;
        let script = format!("stat -c %s -- {}", shell_quote(&path));
        let out = self.shell_script(serial, &script, SHELL_TIMEOUT).await?;
        if out.exit_code != 0 {
            return Ok(None);
        }
        Ok(out.stdout.trim().parse::<u64>().ok())
    }

    pub async fn remote_exists(&self, serial: &str, remote_path: &str) -> Result<bool> {
        let path = normalize_remote_path(remote_path)?;
        let script = format!(
            "if [ -e {} ] || [ -L {} ]; then echo yes; else echo no; fi",
            shell_quote(&path),
            shell_quote(&path)
        );
        let out = self.shell_script(serial, &script, SHELL_TIMEOUT).await?;
        Ok(out.exit_code == 0 && out.stdout.trim() == "yes")
    }

    pub async fn remote_sha256(&self, serial: &str, remote_path: &str) -> Option<String> {
        let path = normalize_remote_path(remote_path).ok()?;
        let script = format!("sha256sum -- {}", shell_quote(&path));
        let out = self
            .shell_script(serial, &script, Duration::from_secs(60))
            .await
            .ok()?;
        if out.exit_code != 0 {
            return None;
        }
        parse_sha256sum(&out.stdout)
    }

    pub async fn list_dir(
        &self,
        serial: &str,
        remote_path: &str,
    ) -> Result<(String, Vec<RemoteEntry>)> {
        let path = normalize_remote_path(remote_path)?;
        // The glob loop mirrors `ls -A` (including dotfiles) while emitting a robust, machine-readable
        // format. Filenames containing newlines are rare and intentionally ignored by line parsing.
        let q = shell_quote(&path);
        let script = format!(
            "cd {q} 2>/dev/null || {{ echo '__MIRRORA_NO_DIR__' >&2; exit 2; }}; for f in * .[!.]* ..?*; do [ -e \"$f\" ] || [ -L \"$f\" ] || continue; case \"$f\" in *$'\\n'*) continue;; esac; stat -c '%F|%s|%Y|%n' \"$f\" 2>/dev/null; done"
        );
        let out = self
            .shell_script(serial, &script, Duration::from_secs(25))
            .await?;
        if out.exit_code != 0 {
            let reason = out.combined();
            return Err(AdbError::DeviceError(
                if reason.contains("__MIRRORA_NO_DIR__") || reason.trim().is_empty() {
                    format!("Remote directory is not accessible: {path}")
                } else {
                    reason
                },
            ));
        }
        Ok((path, parse_remote_list(&out.stdout)))
    }

    pub async fn storage_info(&self, serial: &str) -> Result<Option<StorageInfo>> {
        let out = self
            .shell_script(serial, "df -k /data", Duration::from_secs(8))
            .await?;
        if out.exit_code != 0 {
            return Ok(None);
        }
        Ok(parse_df_kb(&out.stdout))
    }

    pub async fn local_sha256_placeholder(&self) -> Option<()> {
        None
    }

    pub async fn screenshot_png(&self, serial: &str) -> Result<Vec<u8>> {
        let bytes = self
            .exec_out(serial, "screencap -p", Duration::from_secs(25))
            .await?;
        if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(AdbError::DeviceError(
                "The device did not return a valid PNG screenshot.".into(),
            ));
        }
        Ok(bytes)
    }

    /// Install an APK. Uses `install -r` only after the caller's confirmation; never downgrades silently.
    pub async fn install_apk(&self, serial: &str, local_path: &Path) -> Result<String> {
        if !local_path.is_file() {
            return Err(AdbError::InvalidArgument("APK file does not exist.".into()));
        }
        if local_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| !e.eq_ignore_ascii_case("apk"))
            .unwrap_or(true)
        {
            return Err(AdbError::InvalidArgument(
                "Only .apk files can be installed.".into(),
            ));
        }
        let path_s = local_path.to_string_lossy().to_string();
        let args = ["-s", serial, "install", "-r", &path_s];
        let out = self.run_raw(&args, Duration::from_secs(180)).await?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string();
        if !out.status.success() || !text.contains("Success") {
            return Err(AdbError::DeviceError(if text.is_empty() {
                "adb install failed".into()
            } else {
                text
            }));
        }
        Ok(text)
    }

    pub async fn list_apps(&self, serial: &str, include_system: bool) -> Result<Vec<AppInfo>> {
        let all_out = self
            .shell_script(serial, "pm list packages -f", Duration::from_secs(30))
            .await?;
        if all_out.exit_code != 0 {
            return Err(AdbError::DeviceError(format!(
                "Unable to list packages: {}",
                all_out.combined()
            )));
        }
        let all = parse_packages(&all_out.stdout, false);
        let user_out = self
            .shell_script(serial, "pm list packages -3", Duration::from_secs(20))
            .await?;
        let user: HashSet<String> = user_out
            .stdout
            .lines()
            .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.to_string()))
            .collect();
        let mut apps: Vec<AppInfo> = all
            .into_iter()
            .filter(|a| include_system || user.contains(&a.package))
            .map(|mut a| {
                a.is_system = !user.contains(&a.package);
                a
            })
            .collect();
        apps.sort_by(|a, b| a.package.cmp(&b.package));
        Ok(apps)
    }

    pub async fn launch_app(&self, serial: &str, package: &str) -> Result<String> {
        validate_package(package)?;
        let script = format!(
            "monkey -p {} -c android.intent.category.LAUNCHER 1",
            shell_quote(package)
        );
        let out = self
            .shell_script(serial, &script, Duration::from_secs(15))
            .await?;
        let combined = out.combined();
        if out.exit_code != 0
            || combined.contains("No activities found")
            || combined.contains("monkey aborted")
        {
            return Err(AdbError::DeviceError(if combined.is_empty() {
                "App could not be launched (no launcher activity).".into()
            } else {
                combined
            }));
        }
        Ok(combined)
    }

    pub async fn force_stop(&self, serial: &str, package: &str) -> Result<String> {
        validate_package(package)?;
        let script = format!("am force-stop {}", shell_quote(package));
        let out = self
            .shell_script(serial, &script, Duration::from_secs(12))
            .await?;
        if out.exit_code != 0 {
            return Err(AdbError::DeviceError(out.combined()));
        }
        Ok(out.combined())
    }

    pub async fn uninstall(&self, serial: &str, package: &str) -> Result<String> {
        validate_package(package)?;
        let args = ["-s", serial, "uninstall", package];
        let out = self.run_raw(&args, Duration::from_secs(40)).await?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string();
        if !out.status.success() || !text.contains("Success") {
            return Err(AdbError::DeviceError(if text.is_empty() {
                "adb uninstall failed".into()
            } else {
                text
            }));
        }
        Ok(text)
    }

    pub async fn keyevent(&self, serial: &str, keycode: u32) -> Result<String> {
        if keycode == 0 || keycode > 1000 {
            return Err(AdbError::InvalidArgument("Unsupported key code.".into()));
        }
        let script = format!("input keyevent {keycode}");
        let out = self
            .shell_script(serial, &script, Duration::from_secs(8))
            .await?;
        if out.exit_code != 0 {
            return Err(AdbError::DeviceError(out.combined()));
        }
        Ok(out.combined())
    }

    pub async fn open_url(&self, serial: &str, url: &str, mime: &str) -> Result<String> {
        validate_media_url(url)?;
        validate_mime(mime)?;
        let script = format!(
            "am start -a android.intent.action.VIEW -d {} -t {} -f 0x10000000",
            shell_quote(url),
            shell_quote(mime)
        );
        let out = self
            .shell_script(serial, &script, Duration::from_secs(20))
            .await?;
        let combined = out.combined();
        let lower = combined.to_ascii_lowercase();
        if out.exit_code != 0
            || lower.contains("error:")
            || lower.contains("exception")
            || lower.contains("does not exist")
        {
            return Err(AdbError::DeviceError(if combined.is_empty() {
                "No activity accepted the media intent.".into()
            } else {
                combined
            }));
        }
        Ok(combined)
    }

    pub async fn logcat(&self, serial: &str, lines: u32, filter: Option<&str>) -> Result<String> {
        let lines = lines.clamp(10, 3000);
        let script = format!("logcat -d -v threadtime -t {lines}");
        let out = self
            .shell_script(serial, &script, Duration::from_secs(20))
            .await?;
        if out.exit_code != 0 {
            return Err(AdbError::DeviceError(out.combined()));
        }
        let filter = filter
            .map(|f| f.trim().to_ascii_lowercase())
            .filter(|f| !f.is_empty());
        let text = match filter {
            None => out.stdout,
            Some(needle) => out
                .stdout
                .lines()
                .filter(|l| l.to_ascii_lowercase().contains(&needle))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        Ok(text)
    }

    /// Parse `ip addr` + `ip route` into JSON-ish text for diagnostics.
    pub async fn network_summary(&self, serial: &str) -> Result<HashMap<String, String>> {
        let mut map = HashMap::new();
        for (key, script) in [
            ("interfaces", "ip -o addr show 2>/dev/null || ip addr"),
            ("routes", "ip route"),
            ("dns", "getprop | grep -E 'dns|net\\.' | head -n 40"),
        ] {
            let out = self
                .shell_script(serial, script, Duration::from_secs(10))
                .await?;
            map.insert(key.to_string(), out.stdout.trim().to_string());
        }
        Ok(map)
    }
}

pub fn classify_kind(characteristics_lower: &str, screen: Option<&ScreenInfo>) -> DeviceKind {
    if characteristics_lower.contains("tv") || characteristics_lower.contains("television") {
        return DeviceKind::AndroidTv;
    }
    if characteristics_lower.contains("tablet") {
        return DeviceKind::AndroidTablet;
    }
    if let Some(s) = screen {
        if s.density_dpi > 0 {
            let w_dp = s.width as f64 * 160.0 / s.density_dpi as f64;
            let h_dp = s.height as f64 * 160.0 / s.density_dpi as f64;
            if w_dp.min(h_dp) >= 600.0 {
                return DeviceKind::AndroidTablet;
            }
        }
    }
    DeviceKind::AndroidPhone
}

pub fn validate_package(package: &str) -> Result<()> {
    if package.is_empty() || package.len() > 200 {
        return Err(AdbError::InvalidArgument("Invalid package name.".into()));
    }
    let ok = package
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        && package.contains('.')
        && !package.starts_with('.')
        && !package.ends_with('.')
        && !package.contains("..");
    if !ok {
        return Err(AdbError::InvalidArgument("Invalid package name.".into()));
    }
    Ok(())
}

pub fn validate_qr_password(password: &str) -> Result<()> {
    let trimmed = password.trim();
    if !(12..=64).contains(&trimmed.len()) || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(AdbError::InvalidArgument(
            "QR pairing password must be 12-64 alphanumeric characters.".into(),
        ));
    }
    Ok(())
}

pub fn validate_pairing_code(code: &str) -> Result<()> {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AdbError::InvalidArgument(
            "Wireless debugging pairing code must be exactly 6 digits.".into(),
        ));
    }
    Ok(())
}

pub fn validate_host_port(value: &str) -> Result<()> {
    let value = value.trim();
    if value.is_empty()
        || value.len() > 255
        || value
            .chars()
            .any(|c| c.is_whitespace() || c == ';' || c == '&' || c == '|')
    {
        return Err(AdbError::InvalidArgument(
            "Enter a host and port such as 192.168.1.20:5555.".into(),
        ));
    }
    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        rest.split_once("]:").ok_or_else(|| {
            AdbError::InvalidArgument("IPv6 endpoints must look like [address]:port.".into())
        })?
    } else {
        value.rsplit_once(':').ok_or_else(|| {
            AdbError::InvalidArgument("Enter a host and port such as 192.168.1.20:5555.".into())
        })?
    };
    let port: u16 = port.parse().map_err(|_| {
        AdbError::InvalidArgument("Port must be a number between 1 and 65535.".into())
    })?;
    if port == 0 || host.is_empty() {
        return Err(AdbError::InvalidArgument(
            "Port must be a number between 1 and 65535.".into(),
        ));
    }
    let host_ok = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':' || c == '_');
    if !host_ok {
        return Err(AdbError::InvalidArgument(
            "Host contains unsupported characters.".into(),
        ));
    }
    Ok(())
}

pub fn validate_media_url(value: &str) -> Result<()> {
    let value = value.trim();
    if value.len() > 2048 {
        return Err(AdbError::InvalidArgument("URL is too long.".into()));
    }
    let lower = value.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(AdbError::InvalidArgument(
            "Only http:// and https:// media URLs are supported.".into(),
        ));
    }
    if value
        .chars()
        .any(|c| c.is_whitespace() || c == '\'' || c == '"' || c.is_control())
    {
        return Err(AdbError::InvalidArgument(
            "URL contains whitespace, quotes or control characters.".into(),
        ));
    }
    let remainder = value.split_once("://").map(|(_, r)| r).unwrap_or("");
    if remainder.is_empty() || remainder.starts_with('/') {
        return Err(AdbError::InvalidArgument("URL must include a host.".into()));
    }
    Ok(())
}

pub fn validate_mime(value: &str) -> Result<()> {
    let ok = !value.is_empty()
        && value.len() <= 100
        && value
            .split_once('/')
            .map(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+-./".contains(c))
            })
            .unwrap_or(false);
    if !ok {
        return Err(AdbError::InvalidArgument(
            "MIME type must look like video/mp4.".into(),
        ));
    }
    Ok(())
}

/// Normalise an absolute POSIX remote path and reject NUL/newline injection.
pub fn normalize_remote_path(path: &str) -> Result<String> {
    let path = path.trim();
    if path.is_empty() || !path.starts_with('/') {
        return Err(AdbError::InvalidArgument(
            "Remote path must be absolute (start with /).".into(),
        ));
    }
    if path.len() > 4096 || path.contains('\0') || path.contains('\n') || path.contains('\r') {
        return Err(AdbError::InvalidArgument(
            "Remote path contains unsupported characters.".into(),
        ));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirrora_core::ScreenInfo;

    #[test]
    fn classifies_tv_tablet_and_phone() {
        assert_eq!(classify_kind("tv,9000", None), DeviceKind::AndroidTv);
        assert_eq!(
            classify_kind("tablet,9000", None),
            DeviceKind::AndroidTablet
        );
        assert_eq!(
            classify_kind(
                "nosdcard",
                Some(&ScreenInfo {
                    width: 1600,
                    height: 2560,
                    density_dpi: 320
                })
            ),
            DeviceKind::AndroidTablet
        );
        assert_eq!(
            classify_kind(
                "nosdcard",
                Some(&ScreenInfo {
                    width: 1080,
                    height: 2400,
                    density_dpi: 420
                })
            ),
            DeviceKind::AndroidPhone
        );
        assert_eq!(classify_kind("", None), DeviceKind::AndroidPhone);
    }

    #[test]
    fn validates_package_names() {
        assert!(validate_package("com.example.app").is_ok());
        assert!(validate_package("com.example_app2").is_ok());
        for bad in [
            "",
            "foo",
            ".com.x",
            "com.x.",
            "com..x",
            "com.x; rm -rf /",
            "com.x y",
            "com.x/y",
        ] {
            assert!(validate_package(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn validates_host_port() {
        for good in [
            "192.168.1.5:5555",
            "phone.local:37000",
            "[fe80::1]:5555",
            "localhost:45823",
        ] {
            assert!(validate_host_port(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "192.168.1.5",
            ":5555",
            "host:0",
            "host:70000",
            "host:abc",
            "host name:5555",
            "host;rm:5555",
            "host:55 5",
        ] {
            assert!(validate_host_port(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn validates_media_urls_and_mime() {
        assert!(validate_media_url("https://example.com/video.mp4?x=1&y=2").is_ok());
        assert!(validate_media_url("http://192.168.1.4:8080/a.mp4").is_ok());
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https://a b",
            "https://x/'",
            "ftp://host/file",
        ] {
            assert!(validate_media_url(bad).is_err(), "{bad}");
        }
        assert!(validate_mime("video/mp4").is_ok());
        assert!(validate_mime("video/x-matroska").is_ok());
        for bad in ["video", "video/", "/mp4", "video/mp4; rm", ""] {
            assert!(validate_mime(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn normalizes_remote_paths() {
        assert_eq!(
            normalize_remote_path("/sdcard/Download/").unwrap(),
            "/sdcard/Download"
        );
        assert_eq!(
            normalize_remote_path("/sdcard//./a/../DCIM").unwrap(),
            "/sdcard/DCIM"
        );
        assert_eq!(normalize_remote_path("/").unwrap(), "/");
        assert!(normalize_remote_path("relative/path").is_err());
        assert!(normalize_remote_path("/sdcard/a\nb").is_err());
        assert!(normalize_remote_path("").is_err());
    }

    #[test]
    fn validates_pairing_code() {
        assert!(validate_pairing_code("123456").is_ok());
        assert!(validate_pairing_code(" 048291 ").is_ok());
        assert!(validate_pairing_code("12345").is_err());
        assert!(validate_pairing_code("1234567").is_err());
        assert!(validate_pairing_code("12ab56").is_err());
        assert!(validate_pairing_code("123456;rm").is_err());
    }

    #[test]
    fn validates_qr_password() {
        assert!(validate_qr_password("AbCdEfGhIjKl123456").is_ok());
        assert!(validate_qr_password("short").is_err());
        assert!(validate_qr_password("bad;password!12345").is_err());
    }
}
