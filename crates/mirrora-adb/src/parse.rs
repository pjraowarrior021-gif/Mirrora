//! Parsers for real `adb` and toybox output. Every parser is pure and unit tested with captured
//! formats; device-facing commands simply feed these functions.

use crate::{AdbEntry, AppInfo, MdnsService, RemoteEntry};
use std::collections::HashMap;

/// Parse `adb devices -l`.
pub fn parse_adb_devices(output: &str) -> Vec<AdbEntry> {
    let mut entries = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
            continue;
        }
        if let Some(entry) = parse_device_line(line) {
            entries.push(entry);
        }
    }
    entries
}

fn parse_device_line(line: &str) -> Option<AdbEntry> {
    let mut parts = line.split_whitespace();
    let serial = parts.next()?.to_string();
    let state = parts.next()?.to_string();
    let mut model = None;
    let mut product = None;
    let mut device = None;
    let mut transport_id = None;
    for token in parts {
        if let Some((k, v)) = token.split_once(':') {
            match k {
                "model" => model = Some(v.replace('_', " ")),
                "product" => product = Some(v.to_string()),
                "device" => device = Some(v.to_string()),
                "transport_id" => transport_id = Some(v.to_string()),
                _ => {}
            }
        }
    }
    Some(AdbEntry {
        serial,
        state,
        model,
        product,
        device,
        transport_id,
    })
}

/// Parse one line of `adb track-devices` output (`<serial>\t<state>`).
pub fn parse_track_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split_whitespace();
    let serial = parts.next()?.to_string();
    let state = parts.next()?.to_string();
    // `adb track-devices` never prints a header; guard against accidental header capture.
    if serial == "List" || serial == "*" {
        return None;
    }
    Some((serial, state))
}

/// Parse `adb mdns services`. Only `_adb-tls-connect._tcp` endpoints are connectable with
/// `adb connect`; other services (for example `_googlecast._tcp`) are reported as discovered-only.
pub fn parse_mdns_services(output: &str) -> Vec<MdnsService> {
    let mut out = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("List of") || line.starts_with('*') {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        // The address is the final token and looks like host:port (IPv4) or [ipv6]:port.
        let address = tokens[tokens.len() - 1];
        if !looks_like_host_port(address) {
            continue;
        }
        let service_name = tokens[0].trim_end_matches('.').to_string();
        let lower = line.to_ascii_lowercase();
        let service_type = if lower.contains("_adb-tls-pairing") {
            "adb_pairing".to_string()
        } else if lower.contains("_adb-tls-connect") || lower.contains("_adb._tcp") {
            "adb".to_string()
        } else if lower.contains("_googlecast") {
            "googlecast".to_string()
        } else if lower.contains("_airplay") {
            "airplay".to_string()
        } else if lower.contains("_dlna") || lower.contains("_upnp") {
            "dlna".to_string()
        } else if tokens.len() >= 3 && tokens[1].starts_with('_') {
            tokens[1].trim_end_matches('.').to_string()
        } else {
            "unknown".to_string()
        };
        let connectable = service_type == "adb";
        out.push(MdnsService {
            service_name,
            service_type,
            address: address.to_string(),
            connectable,
        });
    }
    out.sort_by(|a, b| a.address.cmp(&b.address));
    out.dedup_by(|a, b| a.address == b.address && a.service_name == b.service_name);
    out
}

fn looks_like_host_port(value: &str) -> bool {
    if let Some(rest) = value.strip_prefix('[') {
        // [ipv6]:port
        return rest.contains("]:")
            && rest
                .rsplit_once("]:")
                .map(|(_, p)| p.parse::<u16>().is_ok())
                .unwrap_or(false);
    }
    match value.rsplit_once(':') {
        Some((host, port)) => {
            !host.is_empty() && !host.contains(':') && port.parse::<u16>().is_ok()
        }
        None => false,
    }
}

/// Parse Android `getprop` output (`[key]: [value]`).
pub fn parse_getprop(output: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((key, value)) = rest.split_once("]: [") {
                let value = value.strip_suffix(']').unwrap_or(value);
                map.insert(key.to_string(), value.to_string());
            }
        }
    }
    map
}

/// Parse `dumpsys battery`.
pub fn parse_battery(output: &str, now: i64) -> Option<mirrora_core::BatteryInfo> {
    let mut level = None;
    let mut status_code = None;
    let mut temperature = None;
    let mut powered = false;
    for line in output.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "level" => level = value.parse::<u8>().ok().map(|v| v.min(100)),
            "status" => status_code = value.parse::<u32>().ok(),
            "temperature" => temperature = value.parse::<f32>().ok().map(|t| t / 10.0),
            "AC powered" | "USB powered" | "Wireless powered" | "Dock powered"
                if value == "true" =>
            {
                powered = true;
            }
            _ => {}
        }
    }
    let status = match status_code {
        Some(2) => "charging",
        Some(3) => "discharging",
        Some(4) => "not charging",
        Some(5) => "full",
        _ => "unknown",
    }
    .to_string();
    let charging = powered || matches!(status_code, Some(2) | Some(5));
    let _ = now; // timestamp reserved for future battery history; no synthetic trend is produced.
    Some(mirrora_core::BatteryInfo {
        level,
        charging,
        status,
        temperature_c: temperature,
    })
}

/// Parse `wm size` output, preferring the override size when present.
pub fn parse_wm_size(output: &str) -> Option<(u32, u32)> {
    let mut physical = None;
    let mut overridden = None;
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Physical size:") {
            physical = parse_dimensions(rest.trim());
        } else if let Some(rest) = line.strip_prefix("Override size:") {
            overridden = parse_dimensions(rest.trim());
        }
    }
    overridden.or(physical)
}

fn parse_dimensions(value: &str) -> Option<(u32, u32)> {
    let (w, h) = value.split_once('x')?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h))
}

/// Parse `wm density`, preferring the override.
pub fn parse_wm_density(output: &str) -> Option<u32> {
    let mut physical = None;
    let mut overridden = None;
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Physical density:") {
            physical = rest.trim().parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix("Override density:") {
            overridden = rest.trim().parse::<u32>().ok();
        }
    }
    overridden.or(physical)
}

/// Parse `df -k` output (Android / toybox or GNU coreutils).
pub fn parse_df_kb(output: &str) -> Option<mirrora_core::StorageInfo> {
    for line in output.lines().rev() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        // Filesystem, 1K-blocks, Used, Available, Use%, Mounted on
        let (Some(blocks), Some(avail)) =
            (cols[1].parse::<u64>().ok(), cols[3].parse::<u64>().ok())
        else {
            continue;
        };
        if blocks == 0 {
            continue;
        }
        return Some(mirrora_core::StorageInfo {
            total_bytes: blocks * 1024,
            available_bytes: avail.min(blocks) * 1024,
        });
    }
    None
}

/// Parse the output of our `stat -c '%F|%s|%Y|%n'` listing loop.
pub fn parse_remote_list(output: &str) -> Vec<RemoteEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let mut parts = line.splitn(4, '|');
        let (Some(kind), Some(size), Some(modified), Some(name)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let name = name.trim_end_matches('\r');
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let kind_lower = kind.to_ascii_lowercase();
        let is_dir = kind_lower.contains("directory");
        let is_symlink = kind_lower.contains("symbolic link");
        let is_file = kind_lower.contains("regular") || kind_lower.contains("file");
        if !is_dir && !is_file && !is_symlink {
            continue;
        }
        entries.push(RemoteEntry {
            name: name.to_string(),
            is_dir,
            is_symlink,
            size: size.parse::<u64>().unwrap_or(0),
            modified_epoch_s: modified.parse::<i64>().ok(),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

/// Parse `pm list packages -f [-3]` output.
pub fn parse_packages(output: &str, is_system: bool) -> Vec<AppInfo> {
    let mut apps = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let (apk_path, package) = match rest.rsplit_once('=') {
            Some((path, pkg)) => (Some(path.to_string()), pkg.to_string()),
            None => (None, rest.to_string()),
        };
        if package.is_empty() {
            continue;
        }
        apps.push(AppInfo {
            package,
            apk_path,
            is_system,
        });
    }
    apps.sort_by(|a, b| a.package.cmp(&b.package));
    apps.dedup_by(|a, b| a.package == b.package);
    apps
}

/// Parse `sha256sum` output, accepting only a strict 64-char hex digest.
pub fn parse_sha256sum(output: &str) -> Option<String> {
    let token = output.split_whitespace().next()?;
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

/// Quote an arbitrary string as one POSIX/Android shell word.
pub fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    if value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_-./:@%+=,".contains(&b))
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Join a remote POSIX path safely, normalising duplicate slashes.
pub fn remote_join(dir: &str, name: &str) -> String {
    let dir = if dir.is_empty() { "/" } else { dir };
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adb_devices_with_states_and_models() {
        let out = "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\nR58M123ABC\tdevice product:beyond1lte model:SM_G973F device:beyond1lte transport_id:3\n192.168.1.22:5555\tdevice product:redfin model:Pixel_5 device:redfin transport_id:4\nemulator-5554\toffline transport_id:1\nABC123\tunauthorized usb:1-1 transport_id:2\n\n";
        let entries = parse_adb_devices(out);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].model.as_deref(), Some("SM G973F"));
        assert_eq!(entries[1].serial, "192.168.1.22:5555");
        assert_eq!(entries[2].state, "offline");
        assert_eq!(entries[3].state, "unauthorized");
        assert_eq!(entries[0].transport_id.as_deref(), Some("3"));
    }

    #[test]
    fn ignores_daemon_and_header_lines_in_track() {
        assert_eq!(
            parse_track_line("R58M123\tdevice"),
            Some(("R58M123".into(), "device".into()))
        );
        assert_eq!(parse_track_line("List of devices attached"), None);
        assert_eq!(parse_track_line(""), None);
    }

    #[test]
    fn parses_mdns_services_of_multiple_types() {
        let out = "List of discovered mdns services\nadb-R58M-abc._adb-tls-connect._tcp.\t_adb-tls-connect._tcp.\t192.168.1.44:37123\nChromecast-123._googlecast._tcp.\t_googlecast._tcp.\t192.168.1.10:8009\n";
        let services = parse_mdns_services(out);
        assert_eq!(services.len(), 2);
        let adb = services.iter().find(|s| s.connectable).unwrap();
        assert_eq!(adb.service_type, "adb");
        assert_eq!(adb.address, "192.168.1.44:37123");
        let cast = services.iter().find(|s| !s.connectable).unwrap();
        assert_eq!(cast.service_type, "googlecast");
    }

    #[test]
    fn parses_getprop_and_classifies() {
        let props = parse_getprop("[ro.product.model]: [Pixel 8]\n[ro.build.version.release]: [15]\n[ro.build.version.sdk]: [35]\n[ro.product.cpu.abi]: [arm64-v8a]\n[ro.build.characteristics]: [nosdcard]\n");
        assert_eq!(
            props.get("ro.product.model").map(String::as_str),
            Some("Pixel 8")
        );
        assert_eq!(
            props.get("ro.build.version.sdk").map(String::as_str),
            Some("35")
        );
    }

    #[test]
    fn parses_battery_info_truthfully() {
        let out = "Current Battery Service state:\n  AC powered: false\n  USB powered: true\n  status: 2\n  level: 84\n  temperature: 312\n";
        let b = parse_battery(out, 0).unwrap();
        assert_eq!(b.level, Some(84));
        assert!(b.charging);
        assert_eq!(b.status, "charging");
        assert!((b.temperature_c.unwrap() - 31.2).abs() < 0.01);
    }

    #[test]
    fn parses_wm_size_and_density_with_override() {
        assert_eq!(
            parse_wm_size("Physical size: 1080x2400\nOverride size: 720x1600\n"),
            Some((720, 1600))
        );
        assert_eq!(
            parse_wm_size("Physical size: 1440x3120\n"),
            Some((1440, 3120))
        );
        assert_eq!(
            parse_wm_density("Physical density: 420\nOverride density: 320\n"),
            Some(320)
        );
        assert_eq!(parse_wm_size("garbage"), None);
    }

    #[test]
    fn parses_df_output() {
        let out = "Filesystem     1K-blocks     Used Available Use% Mounted on\n/dev/block/dm-5 115530584 88532648  25436936  78% /data\n";
        let info = parse_df_kb(out).unwrap();
        assert_eq!(info.total_bytes, 115530584 * 1024);
        assert_eq!(info.available_bytes, 25436936 * 1024);
        // `df` columns are reserved-block aware, so used is derived as total minus available.
        assert_eq!(info.used_bytes(), (115530584 - 25436936) * 1024);
    }

    #[test]
    fn parses_remote_listing() {
        let out = "directory|4096|1710000000|DCIM\nregular file|123456|1710000100|photo 01.jpg\nregular file|10|1710000200|weird|name.txt\nsymbolic link|9|1710000300|link\n";
        let entries = parse_remote_list(out);
        assert_eq!(entries[0].name, "DCIM");
        assert!(entries[0].is_dir);
        let photo = entries.iter().find(|e| e.name == "photo 01.jpg").unwrap();
        assert_eq!(photo.size, 123456);
        let weird = entries.iter().find(|e| e.name == "weird|name.txt").unwrap();
        assert_eq!(weird.size, 10);
        let link = entries.iter().find(|e| e.name == "link").unwrap();
        assert!(link.is_symlink);
        // Directories sort first, then case-insensitive name order.
        assert_eq!(entries[1].name, "link");
    }

    #[test]
    fn parses_packages_and_hashes() {
        let apps = parse_packages("package:/data/app/~~abc/com.example.app-xyz/base.apk=com.example.app\npackage:/system/app/Foo/Foo.apk=com.foo\n", false);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].package, "com.example.app");
        assert_eq!(
            apps[0].apk_path.as_deref(),
            Some("/data/app/~~abc/com.example.app-xyz/base.apk")
        );
        let digest = "a".repeat(64);
        assert_eq!(
            parse_sha256sum(&format!("{digest}  /sdcard/a.txt\n")),
            Some(digest)
        );
        assert_eq!(parse_sha256sum("sha256sum: not found"), None);
        assert_eq!(parse_sha256sum("xyz  file"), None);
    }

    #[test]
    fn shell_quote_handles_apostrophes_and_spaces() {
        assert_eq!(shell_quote("/sdcard/Download"), "/sdcard/Download");
        assert_eq!(
            shell_quote("/sdcard/My Files/a.txt"),
            "'/sdcard/My Files/a.txt'"
        );
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
        assert_eq!(remote_join("/sdcard", "a.txt"), "/sdcard/a.txt");
        assert_eq!(remote_join("/", "a.txt"), "/a.txt");
    }
}
