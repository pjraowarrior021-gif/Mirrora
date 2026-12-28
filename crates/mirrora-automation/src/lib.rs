//! Automation workflows: triggers, conditions and actions.
//!
//! The crate is pure: the desktop backend persists workflows, enforces that actions never grant
//! permissions, and checks required permissions before execution.

use mirrora_core::Permission;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_ACTIONS: usize = 20;
pub const MAX_CONDITIONS: usize = 20;
pub const ALLOWED_PAGES: [&str; 14] = [
    "overview",
    "devices",
    "connectivity",
    "mirror",
    "multi",
    "tv",
    "files",
    "clipboard",
    "audio",
    "recording",
    "automation",
    "developer",
    "security",
    "settings",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Manual,
    DeviceConnected,
    TrustedDeviceConnected,
    ClipboardReceived,
    TransferCompleted,
}

impl EventKind {
    pub fn label(self) -> &'static str {
        match self {
            EventKind::Manual => "Manual run",
            EventKind::DeviceConnected => "Device connected",
            EventKind::TrustedDeviceConnected => "Trusted device connected",
            EventKind::ClipboardReceived => "Clipboard item received",
            EventKind::TransferCompleted => "Transfer completed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    Manual,
    #[serde(rename_all = "camelCase")]
    DeviceConnected {
        device_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    TrustedDeviceConnected {
        device_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ClipboardReceived {
        device_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    TransferCompleted {
        device_id: Option<String>,
    },
}

impl Trigger {
    pub fn kind(&self) -> EventKind {
        match self {
            Trigger::Manual => EventKind::Manual,
            Trigger::DeviceConnected { .. } => EventKind::DeviceConnected,
            Trigger::TrustedDeviceConnected { .. } => EventKind::TrustedDeviceConnected,
            Trigger::ClipboardReceived { .. } => EventKind::ClipboardReceived,
            Trigger::TransferCompleted { .. } => EventKind::TransferCompleted,
        }
    }

    pub fn device_id(&self) -> Option<&str> {
        match self {
            Trigger::Manual => None,
            Trigger::DeviceConnected { device_id }
            | Trigger::TrustedDeviceConnected { device_id }
            | Trigger::ClipboardReceived { device_id }
            | Trigger::TransferCompleted { device_id } => {
                device_id.as_deref().filter(|s| !s.is_empty())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    DeviceTrusted,
    DeviceOnline,
    DeviceAndroid,
    #[serde(rename_all = "camelCase")]
    PermissionGranted {
        permission: Permission,
    },
    #[serde(rename_all = "camelCase")]
    DeviceIsKind {
        kind: String,
    },
}

impl Condition {
    pub fn label(&self) -> String {
        match self {
            Condition::DeviceTrusted => "Device is trusted".into(),
            Condition::DeviceOnline => "Device is online".into(),
            Condition::DeviceAndroid => "Device is Android".into(),
            Condition::PermissionGranted { permission } => {
                format!("Permission granted: {}", permission.label())
            }
            Condition::DeviceIsKind { kind } => format!("Device kind is {kind}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    #[serde(rename_all = "camelCase")]
    OpenPage { page: String },
    #[serde(rename_all = "camelCase")]
    ApplyProfile {
        profile_id: String,
        device_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    EnableClipboardSync { device_id: Option<String> },
    #[serde(rename_all = "camelCase")]
    DisableClipboardSync { device_id: Option<String> },
    #[serde(rename_all = "camelCase")]
    StartMirror {
        profile_id: Option<String>,
        device_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    StopMirror { device_id: Option<String> },
    #[serde(rename_all = "camelCase")]
    Notify { title: String, message: String },
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::OpenPage { page } => format!("Open {page}"),
            Action::ApplyProfile { profile_id, .. } => format!("Apply profile {profile_id}"),
            Action::EnableClipboardSync { .. } => "Enable approved clipboard sync".into(),
            Action::DisableClipboardSync { .. } => "Disable clipboard sync".into(),
            Action::StartMirror { .. } => "Start mirror session".into(),
            Action::StopMirror { .. } => "Stop mirror session".into(),
            Action::Notify { title, .. } => format!("Notify: {title}"),
        }
    }

    /// Permission that must ALREADY be granted for this action to run. Automation never grants it.
    pub fn required_permission(&self) -> Option<Permission> {
        match self {
            Action::OpenPage { .. }
            | Action::ApplyProfile { .. }
            | Action::DisableClipboardSync { .. }
            | Action::StopMirror { .. }
            | Action::Notify { .. } => None,
            Action::EnableClipboardSync { .. } => Some(Permission::Clipboard),
            Action::StartMirror { .. } => Some(Permission::ScreenView),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEvent {
    pub kind: EventKind,
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub trigger: Trigger,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorkflowError {
    #[error("{0}")]
    Invalid(String),
}

impl Workflow {
    /// Validate structural constraints. IDs and timestamps are assigned by the backend.
    pub fn validate(&self) -> Result<(), WorkflowError> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err(WorkflowError::Invalid(
                "Workflow name must be 1–80 characters.".into(),
            ));
        }
        if self.description.chars().count() > 400 {
            return Err(WorkflowError::Invalid(
                "Workflow description must be 400 characters or fewer.".into(),
            ));
        }
        if self.conditions.len() > MAX_CONDITIONS {
            return Err(WorkflowError::Invalid(format!(
                "A workflow may have at most {MAX_CONDITIONS} conditions."
            )));
        }
        if self.actions.is_empty() || self.actions.len() > MAX_ACTIONS {
            return Err(WorkflowError::Invalid(format!(
                "A workflow needs between 1 and {MAX_ACTIONS} actions."
            )));
        }
        for c in &self.conditions {
            if let Condition::DeviceIsKind { kind } = c {
                let allowed = [
                    "android_phone",
                    "android_tablet",
                    "android_tv",
                    "windows_pc",
                    "other_mirrora",
                    "unknown",
                ];
                if !allowed.contains(&kind.as_str()) {
                    return Err(WorkflowError::Invalid(format!(
                        "Unknown device kind in condition: {kind}"
                    )));
                }
            }
        }
        for a in &self.actions {
            match a {
                Action::OpenPage { page } => {
                    if !ALLOWED_PAGES.contains(&page.as_str()) {
                        return Err(WorkflowError::Invalid(format!(
                            "Unknown page in Open Page action: {page}"
                        )));
                    }
                }
                Action::ApplyProfile { profile_id, .. } => {
                    if profile_id.trim().is_empty() || profile_id.chars().count() > 100 {
                        return Err(WorkflowError::Invalid(
                            "Apply Profile needs a valid profile.".into(),
                        ));
                    }
                }
                Action::StartMirror {
                    profile_id: Some(p),
                    ..
                } if p.trim().is_empty() || p.chars().count() > 100 => {
                    return Err(WorkflowError::Invalid(
                        "Start Mirror profile id is invalid.".into(),
                    ));
                }
                Action::Notify { title, message } => {
                    if title.trim().is_empty() || title.chars().count() > 80 {
                        return Err(WorkflowError::Invalid(
                            "Notification title must be 1–80 characters.".into(),
                        ));
                    }
                    if message.chars().count() > 300 {
                        return Err(WorkflowError::Invalid(
                            "Notification message must be 300 characters or fewer.".into(),
                        ));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Does this workflow's trigger match an event for the given device?
    pub fn trigger_matches(&self, event: &WorkflowEvent) -> bool {
        if self.trigger.kind() != event.kind || event.kind == EventKind::Manual {
            return false;
        }
        match self.trigger.device_id() {
            None => true,
            Some(wanted) => event.device_id.as_deref() == Some(wanted),
        }
    }
}

/// Facts used to evaluate workflow conditions for one device. Constructed by the backend from
/// real device state and active grants only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConditionContext {
    pub device_trusted: bool,
    pub device_online: bool,
    pub device_android: bool,
    pub device_kind: Option<String>,
    /// Active (non-expired) permission identifiers.
    pub active_permissions: Vec<String>,
}

pub fn evaluate_conditions(conditions: &[Condition], ctx: &ConditionContext) -> Result<(), String> {
    for c in conditions {
        let ok = match c {
            Condition::DeviceTrusted => ctx.device_trusted,
            Condition::DeviceOnline => ctx.device_online,
            Condition::DeviceAndroid => ctx.device_android,
            Condition::PermissionGranted { permission } => ctx
                .active_permissions
                .iter()
                .any(|p| p == permission.as_str()),
            Condition::DeviceIsKind { kind } => ctx.device_kind.as_deref() == Some(kind.as_str()),
        };
        if !ok {
            return Err(format!("Condition not met: {}", c.label()));
        }
    }
    Ok(())
}

/// Built-in starter templates. IDs are blank so the backend assigns them on save.
pub fn templates() -> Vec<Workflow> {
    vec![
        Workflow {
            id: String::new(),
            name: "Workspace ready".into(),
            description: "When an authorized Android device connects, open Mirror Studio, apply a crisp profile and enable clipboard sync only if the clipboard permission is already granted.".into(),
            enabled: true,
            trigger: Trigger::TrustedDeviceConnected { device_id: None },
            conditions: vec![
                Condition::DeviceTrusted,
                Condition::DeviceOnline,
                Condition::DeviceAndroid,
                Condition::PermissionGranted { permission: Permission::ScreenView },
                Condition::PermissionGranted { permission: Permission::Clipboard },
            ],
            actions: vec![
                Action::OpenPage { page: "mirror".into() },
                Action::ApplyProfile { profile_id: "builtin-balanced".into(), device_id: None },
                Action::EnableClipboardSync { device_id: None },
                Action::Notify { title: "Workspace ready".into(), message: "Mirror Studio is ready and approved clipboard sync is active.".into() },
            ],
            created_at: 0,
            updated_at: 0,
        },
        Workflow {
            id: String::new(),
            name: "Low-bandwidth mirror".into(),
            description: "Prepares the low-bandwidth profile for a connected Android device and opens Mirror Studio.".into(),
            enabled: true,
            trigger: Trigger::DeviceConnected { device_id: None },
            conditions: vec![Condition::DeviceTrusted, Condition::DeviceOnline, Condition::DeviceAndroid],
            actions: vec![
                Action::ApplyProfile { profile_id: "builtin-low-bandwidth".into(), device_id: None },
                Action::OpenPage { page: "mirror".into() },
                Action::Notify { title: "Low-bandwidth profile ready".into(), message: "Select Start mirroring in Mirror Studio when you are ready.".into() },
            ],
            created_at: 0,
            updated_at: 0,
        },
        Workflow {
            id: String::new(),
            name: "TV remote on connect".into(),
            description: "Opens TV Studio when an Android TV / Google TV device is connected.".into(),
            enabled: true,
            trigger: Trigger::TrustedDeviceConnected { device_id: None },
            conditions: vec![Condition::DeviceTrusted, Condition::DeviceOnline, Condition::DeviceIsKind { kind: "android_tv".into() }],
            actions: vec![
                Action::OpenPage { page: "tv".into() },
                Action::Notify { title: "TV ready".into(), message: "Use TV Studio for D-pad, media and volume controls.".into() },
            ],
            created_at: 0,
            updated_at: 0,
        },
        Workflow {
            id: String::new(),
            name: "Transfer receipt".into(),
            description: "Notifies when a file transfer finishes so you can check its SHA-256 verification status.".into(),
            enabled: true,
            trigger: Trigger::TransferCompleted { device_id: None },
            conditions: vec![],
            actions: vec![Action::Notify { title: "Transfer completed".into(), message: "Open File Hub to review progress and SHA-256 verification.".into() }],
            created_at: 0,
            updated_at: 0,
        },
        Workflow {
            id: String::new(),
            name: "Clipboard arrival".into(),
            description: "Opens Clipboard when a paired device sends clipboard text.".into(),
            enabled: true,
            trigger: Trigger::ClipboardReceived { device_id: None },
            conditions: vec![],
            actions: vec![
                Action::OpenPage { page: "clipboard".into() },
                Action::Notify { title: "Clipboard received".into(), message: "A paired device sent clipboard text. Nothing is copied to your desktop automatically.".into() },
            ],
            created_at: 0,
            updated_at: 0,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workflow() -> Workflow {
        templates().remove(0)
    }

    #[test]
    fn wire_shape_uses_type_tags_and_camel_case_fields() {
        let w = workflow();
        let json = serde_json::to_value(&w).unwrap();
        assert_eq!(json["trigger"]["type"], "trusted_device_connected");
        assert!(
            json["trigger"].get("deviceId").is_some(),
            "variant fields are camelCase: {json}"
        );
        assert_eq!(json["conditions"][3]["type"], "permission_granted");
        assert_eq!(json["conditions"][3]["permission"], "screen_view");
        assert_eq!(json["actions"][0]["type"], "open_page");
        assert_eq!(json["actions"][0]["page"], "mirror");
        let back: Workflow = serde_json::from_value(json).unwrap();
        assert_eq!(back, w);
    }

    #[test]
    fn templates_are_valid() {
        for t in templates() {
            t.validate()
                .unwrap_or_else(|e| panic!("template {} invalid: {e}", t.name));
        }
    }

    #[test]
    fn validation_rejects_unknown_pages_and_unsafe_ids() {
        let mut w = workflow();
        w.actions = vec![Action::OpenPage {
            page: "../evil".into(),
        }];
        assert!(w.validate().is_err());
        let mut w = workflow();
        w.name = "   ".into();
        assert!(w.validate().is_err());
        let mut w = workflow();
        w.actions.clear();
        assert!(w.validate().is_err());
        let mut w = workflow();
        w.conditions.push(Condition::DeviceIsKind {
            kind: "toaster".into(),
        });
        assert!(w.validate().is_err());
    }

    #[test]
    fn trigger_matching_respects_kind_and_device_filter() {
        let w = workflow();
        assert!(w.trigger_matches(&WorkflowEvent {
            kind: EventKind::TrustedDeviceConnected,
            device_id: Some("adb:1".into())
        }));
        assert!(!w.trigger_matches(&WorkflowEvent {
            kind: EventKind::DeviceConnected,
            device_id: Some("adb:1".into())
        }));
        assert!(!w.trigger_matches(&WorkflowEvent {
            kind: EventKind::Manual,
            device_id: None
        }));
        let mut filtered = w.clone();
        filtered.trigger = Trigger::TrustedDeviceConnected {
            device_id: Some("adb:1".into()),
        };
        assert!(filtered.trigger_matches(&WorkflowEvent {
            kind: EventKind::TrustedDeviceConnected,
            device_id: Some("adb:1".into())
        }));
        assert!(!filtered.trigger_matches(&WorkflowEvent {
            kind: EventKind::TrustedDeviceConnected,
            device_id: Some("adb:2".into())
        }));
        assert!(!filtered.trigger_matches(&WorkflowEvent {
            kind: EventKind::TrustedDeviceConnected,
            device_id: None
        }));
    }

    #[test]
    fn conditions_evaluate_from_real_permissions_only() {
        let ctx = ConditionContext {
            device_trusted: true,
            device_online: true,
            device_android: true,
            device_kind: Some("android_phone".into()),
            active_permissions: vec!["screen_view".into()],
        };
        assert!(evaluate_conditions(
            &[
                Condition::DeviceTrusted,
                Condition::PermissionGranted {
                    permission: Permission::ScreenView
                }
            ],
            &ctx
        )
        .is_ok());
        let err = evaluate_conditions(
            &[Condition::PermissionGranted {
                permission: Permission::Clipboard,
            }],
            &ctx,
        )
        .unwrap_err();
        assert!(err.contains("Clipboard access"));
        let untrusted = ConditionContext {
            device_trusted: false,
            ..ctx.clone()
        };
        assert!(evaluate_conditions(&[Condition::DeviceTrusted], &untrusted).is_err());
    }

    #[test]
    fn actions_declare_required_permissions() {
        assert_eq!(
            Action::EnableClipboardSync { device_id: None }.required_permission(),
            Some(Permission::Clipboard)
        );
        assert_eq!(
            Action::StartMirror {
                profile_id: None,
                device_id: None
            }
            .required_permission(),
            Some(Permission::ScreenView)
        );
        assert_eq!(
            Action::OpenPage {
                page: "overview".into()
            }
            .required_permission(),
            None
        );
        assert_eq!(
            Action::StopMirror { device_id: None }.required_permission(),
            None
        );
        assert_eq!(
            Action::Notify {
                title: "x".into(),
                message: "y".into()
            }
            .required_permission(),
            None
        );
    }
}
