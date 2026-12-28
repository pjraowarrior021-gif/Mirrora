use crate::error::{coded, AppResult};
use serde::{Deserialize, Serialize};

pub const DEFAULT_DASHBOARD_LAYOUT: [&str; 7] = [
    "quick-actions",
    "ecosystem",
    "devices",
    "active-work",
    "transfers",
    "automation",
    "activity",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// "dark" or "light"
    pub theme: String,
    /// Keep MIRRORA running in the tray when the window is closed.
    pub minimize_to_tray: bool,
    /// Reconnect previously authorized devices on launch when they hold the persistent-session permission.
    pub auto_reconnect: bool,
    /// Reduce animation and refresh frequency (including device telemetry polling).
    pub low_resource_mode: bool,
    /// Global opt-in for MIRRORA Link clipboard exchange. Off by default.
    pub clipboard_sync_enabled: bool,
    /// When enabled, clipboard text received from an approved paired peer is written to the
    /// desktop clipboard automatically. Off by default; received items are otherwise held in history.
    pub clipboard_auto_apply: bool,
    /// Ask on this computer before a paired peer's incoming session is accepted.
    pub require_connection_approval: bool,
    /// Reflects the live listener state. Never persisted as "on"; the listener always starts off.
    pub link_listen_enabled: bool,
    /// Ordered ids of dashboard widgets that are visible.
    pub dashboard_layout: Vec<String>,
    /// Ids of dashboard widgets that are hidden (kept so they can be restored).
    pub dashboard_hidden: Vec<String>,
    pub sidebar_width: u32,
    pub default_mirror_profile_id: String,
    pub reduce_motion: bool,
    pub files_default_remote_path: String,
    pub downloads_dir: Option<String>,
    /// Name advertised to paired devices over MIRRORA Link.
    pub device_name: String,
    pub confirm_destructive: bool,
    pub automation_enabled: bool,
    /// How long audit entries are kept before automatic housekeeping prunes them (days).
    pub audit_retention_days: u32,
}

fn default_device_name() -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Desktop".into());
    format!("{} · MIRRORA", host.trim())
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            minimize_to_tray: false,
            auto_reconnect: false,
            low_resource_mode: false,
            clipboard_sync_enabled: false,
            clipboard_auto_apply: false,
            require_connection_approval: true,
            link_listen_enabled: false,
            dashboard_layout: DEFAULT_DASHBOARD_LAYOUT
                .iter()
                .map(|s| s.to_string())
                .collect(),
            dashboard_hidden: Vec::new(),
            sidebar_width: 248,
            default_mirror_profile_id: "builtin-balanced".into(),
            reduce_motion: false,
            files_default_remote_path: "/sdcard".into(),
            downloads_dir: None,
            device_name: default_device_name(),
            confirm_destructive: true,
            automation_enabled: true,
            audit_retention_days: 30,
        }
    }
}

impl AppSettings {
    /// Sanitize values supplied by the UI. `link_running` is authoritative for the listener flag.
    pub fn normalize(&mut self, valid_profile_ids: &[String], link_running: bool) -> AppResult<()> {
        if self.theme != "dark" && self.theme != "light" {
            self.theme = "dark".into();
        }
        self.link_listen_enabled = link_running;
        self.sidebar_width = self.sidebar_width.clamp(212, 360);
        self.audit_retention_days = self.audit_retention_days.clamp(1, 365);
        if !valid_profile_ids
            .iter()
            .any(|id| id == &self.default_mirror_profile_id)
        {
            self.default_mirror_profile_id = "builtin-balanced".into();
        }
        // Dashboard widgets: only known ids, no duplicates.
        let known = DEFAULT_DASHBOARD_LAYOUT;
        let mut seen = Vec::new();
        let mut layout = Vec::new();
        for id in self.dashboard_layout.drain(..) {
            if known.contains(&id.as_str()) && !seen.contains(&id) {
                seen.push(id.clone());
                layout.push(id);
            }
        }
        // Any widget the UI did not mention is treated as hidden so nothing disappears silently.
        for id in known {
            if !seen.iter().any(|s| s == id) && !self.dashboard_hidden.iter().any(|s| s == id) {
                self.dashboard_hidden.push(id.to_string());
            }
        }
        self.dashboard_layout = layout;
        self.dashboard_hidden
            .retain(|id| known.contains(&id.as_str()) && !seen.contains(id));
        self.dashboard_hidden.sort();
        self.dashboard_hidden.dedup();

        let name = self.device_name.trim().to_string();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(|c| c.is_control()) {
            return Err(coded(
                "invalid_arguments",
                "Computer name must be 1–64 characters without control characters.",
            ));
        }
        self.device_name = name;

        if self.clipboard_auto_apply && !self.clipboard_sync_enabled {
            return Err(coded(
                "invalid_arguments",
                "Clipboard auto-apply requires clipboard exchange to be enabled.",
            ));
        }
        let path = self.files_default_remote_path.trim().to_string();
        if !path.starts_with('/') || path.len() > 512 || path.contains('\n') || path.contains('\0')
        {
            return Err(coded(
                "invalid_arguments",
                "Default device folder must be an absolute path starting with /.",
            ));
        }
        self.files_default_remote_path = path;
        if let Some(dir) = &self.downloads_dir {
            let trimmed = dir.trim().to_string();
            if trimmed.is_empty() {
                self.downloads_dir = None;
            } else if !std::path::Path::new(&trimmed).is_absolute() {
                return Err(coded(
                    "invalid_arguments",
                    "Download folder must be an absolute path.",
                ));
            } else {
                self.downloads_dir = Some(trimmed);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profiles() -> Vec<String> {
        vec!["builtin-balanced".into(), "builtin-crisp".into()]
    }

    #[test]
    fn defaults_are_secure() {
        let s = AppSettings::default();
        assert!(!s.clipboard_sync_enabled);
        assert!(!s.clipboard_auto_apply);
        assert!(s.require_connection_approval);
        assert!(!s.link_listen_enabled);
        assert!(!s.auto_reconnect);
        assert!(!s.minimize_to_tray);
        assert_eq!(s.theme, "dark");
    }

    #[test]
    fn normalize_clamps_and_hides_unknown_widgets() {
        let mut s = AppSettings::default();
        s.theme = "neon".into();
        s.sidebar_width = 9999;
        s.link_listen_enabled = true;
        s.dashboard_layout = vec!["devices".into(), "evil-widget".into(), "devices".into()];
        s.normalize(&profiles(), false).unwrap();
        assert_eq!(s.theme, "dark");
        assert_eq!(s.sidebar_width, 360);
        assert!(
            !s.link_listen_enabled,
            "listener flag is forced to the real state"
        );
        assert_eq!(s.dashboard_layout, vec!["devices".to_string()]);
        assert!(s.dashboard_hidden.contains(&"quick-actions".to_string()));
        assert!(!s.dashboard_hidden.contains(&"evil-widget".to_string()));
    }

    #[test]
    fn normalize_rejects_bad_values() {
        let mut s = AppSettings::default();
        s.device_name = "   ".into();
        assert!(s.normalize(&profiles(), false).is_err());

        let mut s = AppSettings::default();
        s.clipboard_auto_apply = true;
        assert!(s.normalize(&profiles(), false).is_err());

        let mut s = AppSettings::default();
        s.files_default_remote_path = "relative".into();
        assert!(s.normalize(&profiles(), false).is_err());

        let mut s = AppSettings::default();
        s.downloads_dir = Some("relative/dir".into());
        assert!(s.normalize(&profiles(), false).is_err());

        let mut s = AppSettings::default();
        s.default_mirror_profile_id = "deleted".into();
        s.normalize(&profiles(), false).unwrap();
        assert_eq!(s.default_mirror_profile_id, "builtin-balanced");
    }
}
