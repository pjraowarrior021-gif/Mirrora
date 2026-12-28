//! Automation backend: workflow persistence, safe execution and event triggers.
//!
//! Automation never grants a permission. Every action that touches a device re-checks the
//! already-granted, unexpired permission at execution time, and all conditions are evaluated
//! against real device state.

use crate::devices;
use crate::error::{coded, AppResult};
use crate::mirror;
use crate::state::AppState;
pub use mirrora_automation::EventKind;
use mirrora_automation::{
    evaluate_conditions, templates, Action, ConditionContext, Workflow, WorkflowEvent,
};
use mirrora_core::{new_id, now_ms, TrustState};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStep {
    pub action: String,
    /// completed | failed | skipped
    pub status: String,
    pub detail: String,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRun {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub trigger: String,
    /// running | completed | failed | skipped | cancelled
    pub status: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub device_id: Option<String>,
    pub steps: Vec<WorkflowStep>,
    pub error: Option<String>,
}

fn emit_run(app: &AppHandle, run: &WorkflowRun) {
    let _ = app.emit("workflow-run", run);
}

fn prune_runs(db: &crate::db::Db) {
    if let Ok(mut runs) = db.list_json::<WorkflowRun>("workflow_runs", "ts DESC") {
        runs.sort_by_key(|a| std::cmp::Reverse(a.started_at));
        for old in runs.into_iter().skip(200) {
            let _ = db.delete_row("workflow_runs", &old.id);
        }
    }
}

fn save_run(db: &crate::db::Db, run: &WorkflowRun) -> AppResult<()> {
    db.put_json("workflow_runs", &run.id, run, "ts")?;
    prune_runs(db);
    Ok(())
}

pub fn seed_templates(db: &crate::db::Db) -> AppResult<()> {
    if db.kv_get("workflows_seeded")?.is_some() {
        return Ok(());
    }
    let now = now_ms();
    for mut wf in templates() {
        wf.id = format!("wf-{}", new_id());
        // Starter templates are opt-in until the user reviews and enables them.
        wf.enabled = false;
        wf.created_at = now;
        wf.updated_at = now;
        db.put_json("workflows", &wf.id, &wf, "updated_at")?;
    }
    db.kv_set("workflows_seeded", "1")?;
    Ok(())
}

pub fn list_workflows(db: &crate::db::Db) -> AppResult<Vec<Workflow>> {
    let mut list: Vec<Workflow> = db.list_json("workflows", "updated_at DESC")?;
    list.sort_by_key(|a| a.name.to_lowercase());
    Ok(list)
}

pub fn get_workflow(db: &crate::db::Db, id: &str) -> AppResult<Workflow> {
    db.get_json("workflows", id)?
        .ok_or_else(|| coded("not_found", "That workflow no longer exists."))
}

fn validate_references(state: &AppState, wf: &Workflow) -> AppResult<()> {
    let profiles = mirror::all_profiles(state)?;
    let known = |id: &str| profiles.iter().any(|p| p.id == id);
    for action in &wf.actions {
        match action {
            Action::ApplyProfile { profile_id, .. } => {
                if !known(profile_id) {
                    return Err(coded(
                        "invalid_arguments",
                        format!("Unknown mirror profile: {profile_id}"),
                    ));
                }
            }
            Action::StartMirror {
                profile_id: Some(pid),
                ..
            } if !known(pid) => {
                return Err(coded(
                    "invalid_arguments",
                    format!("Unknown mirror profile: {pid}"),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn save_workflow(app: &AppHandle, state: &AppState, input: Workflow) -> AppResult<Workflow> {
    let mut wf = input;
    wf.name = wf.name.trim().to_string();
    wf.description = wf.description.trim().to_string();
    wf.validate()
        .map_err(|e| coded("invalid_arguments", e.to_string()))?;
    validate_references(state, &wf)?;
    let now = now_ms();
    if wf.id.trim().is_empty() {
        wf.id = format!("wf-{}", new_id());
        wf.created_at = now;
    } else {
        let prev = state
            .db
            .get_json::<Workflow>("workflows", &wf.id)?
            .ok_or_else(|| coded("not_found", "That workflow no longer exists."))?;
        wf.created_at = prev.created_at;
    }
    wf.updated_at = now;
    state.db.put_json("workflows", &wf.id, &wf, "updated_at")?;
    state.audit(
        app,
        "automation",
        "info",
        "You",
        "Workflow saved",
        &format!(
            "Workflow “{}” was saved ({}).",
            wf.name,
            if wf.enabled { "enabled" } else { "disabled" }
        ),
    );
    let _ = app.emit("workflows-changed", ());
    Ok(wf)
}

pub fn delete_workflow(app: &AppHandle, state: &AppState, id: &str) -> AppResult<()> {
    let wf = get_workflow(&state.db, id)?;
    state.db.delete_row("workflows", id)?;
    state.audit(
        app,
        "automation",
        "info",
        "You",
        "Workflow deleted",
        &format!("Workflow “{}” was deleted.", wf.name),
    );
    let _ = app.emit("workflows-changed", ());
    Ok(())
}

pub fn toggle_workflow(
    app: &AppHandle,
    state: &AppState,
    id: &str,
    enabled: bool,
) -> AppResult<Workflow> {
    let mut wf = get_workflow(&state.db, id)?;
    wf.enabled = enabled;
    wf.updated_at = now_ms();
    state.db.put_json("workflows", &wf.id, &wf, "updated_at")?;
    state.audit(
        app,
        "automation",
        "info",
        "You",
        if enabled {
            "Workflow enabled"
        } else {
            "Workflow disabled"
        },
        &format!(
            "“{}” is now {}.",
            wf.name,
            if enabled { "enabled" } else { "disabled" }
        ),
    );
    let _ = app.emit("workflows-changed", ());
    Ok(wf)
}

pub fn list_runs(db: &crate::db::Db, limit: Option<u32>) -> AppResult<Vec<WorkflowRun>> {
    let mut list: Vec<WorkflowRun> = db.list_json("workflow_runs", "ts DESC")?;
    list.sort_by_key(|a| std::cmp::Reverse(a.started_at));
    list.truncate(limit.unwrap_or(60).clamp(1, 200) as usize);
    Ok(list)
}

pub fn export_workflow(db: &crate::db::Db, id: &str) -> AppResult<String> {
    let wf = get_workflow(db, id)?;
    serde_json::to_string_pretty(&wf).map_err(Into::into)
}

pub fn import_workflow(app: &AppHandle, state: &AppState, json: &str) -> AppResult<Workflow> {
    if json.len() > 256 * 1024 {
        return Err(coded("too_large", "Workflow file is too large."));
    }
    let mut wf: Workflow = serde_json::from_str(json).map_err(|e| {
        coded(
            "invalid_arguments",
            format!("Not a valid MIRRORA workflow file: {e}"),
        )
    })?;
    wf.id.clear();
    wf.created_at = 0;
    wf.updated_at = 0;
    // Imported workflows always start disabled so nothing runs without an explicit opt-in.
    wf.enabled = false;
    save_workflow(app, state, wf)
}

fn context_for(state: &AppState, device_id: Option<&str>) -> ConditionContext {
    let now = now_ms();
    match device_id.and_then(|id| devices::get(state, id).ok()) {
        Some(dev) => ConditionContext {
            device_trusted: dev.trust == TrustState::Trusted,
            device_online: dev.online,
            device_android: dev.kind.is_android(),
            device_kind: Some(
                serde_json::to_value(dev.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(|s| s.to_string()))
                    .unwrap_or_default(),
            ),
            active_permissions: dev
                .permissions
                .iter()
                .filter(|g| g.is_active(now))
                .map(|g| g.permission.as_str().to_string())
                .collect(),
        },
        None => ConditionContext::default(),
    }
}

fn first_action_device(wf: &Workflow) -> Option<&str> {
    for a in &wf.actions {
        let id = match a {
            Action::ApplyProfile { device_id, .. }
            | Action::EnableClipboardSync { device_id }
            | Action::DisableClipboardSync { device_id }
            | Action::StartMirror { device_id, .. }
            | Action::StopMirror { device_id } => device_id.as_deref().filter(|s| !s.is_empty()),
            _ => None,
        };
        if id.is_some() {
            return id;
        }
    }
    None
}

fn action_device<'a>(
    wf: &'a Workflow,
    action: &'a Action,
    run_device: Option<&'a str>,
) -> Option<&'a str> {
    let specific = match action {
        Action::ApplyProfile { device_id, .. }
        | Action::EnableClipboardSync { device_id }
        | Action::DisableClipboardSync { device_id }
        | Action::StartMirror { device_id, .. }
        | Action::StopMirror { device_id } => device_id.as_deref().filter(|s| !s.is_empty()),
        _ => None,
    };
    specific.or(run_device).or_else(|| wf.trigger.device_id())
}

pub async fn run_workflow(
    app: AppHandle,
    state: Arc<AppState>,
    workflow_id: String,
    device_id: Option<String>,
    trigger_label: Option<String>,
) -> AppResult<WorkflowRun> {
    let wf = get_workflow(&state.db, &workflow_id)?;
    run_workflow_inner(app, state, wf, device_id, trigger_label).await
}

async fn run_workflow_inner(
    app: AppHandle,
    state: Arc<AppState>,
    wf: Workflow,
    device_id: Option<String>,
    trigger_label: Option<String>,
) -> AppResult<WorkflowRun> {
    if state.privacy.lock().locked {
        return Err(coded(
            "privacy_locked",
            "Automation is paused while Emergency Privacy Lock is active.",
        ));
    }
    let now = now_ms();
    let run_device = device_id
        .filter(|s| !s.is_empty())
        .or_else(|| wf.trigger.device_id().map(|s| s.to_string()))
        .or_else(|| first_action_device(&wf).map(|s| s.to_string()));
    let mut run = WorkflowRun {
        id: new_id(),
        workflow_id: wf.id.clone(),
        workflow_name: wf.name.clone(),
        trigger: trigger_label.unwrap_or_else(|| wf.trigger.kind().label().to_string()),
        status: "running".into(),
        started_at: now,
        finished_at: None,
        device_id: run_device.clone(),
        steps: Vec::new(),
        error: None,
    };
    save_run(&state.db, &run)?;
    emit_run(&app, &run);

    // 1. Conditions are checked against real, current state.
    let ctx = context_for(&state, run_device.as_deref());
    if let Err(reason) = evaluate_conditions(&wf.conditions, &ctx) {
        run.status = "skipped".into();
        run.error = Some(reason.clone());
        run.finished_at = Some(now_ms());
        save_run(&state.db, &run)?;
        emit_run(&app, &run);
        state.audit(
            &app,
            "automation",
            "info",
            "Automation",
            "Workflow skipped",
            &format!("“{}”: {reason}", wf.name),
        );
        return Ok(run);
    }

    // 2. Execute actions sequentially. Failures are reported per step, never hidden.
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    state
        .workflow_cancels
        .lock()
        .insert(run.id.clone(), cancel.clone());
    let mut failed = 0usize;
    for (i, action) in wf.actions.iter().enumerate() {
        let label = action.label();
        let target_id = action_device(&wf, action, run_device.as_deref()).map(|s| s.to_string());
        let step = if state.privacy.lock().locked {
            WorkflowStep {
                action: label,
                status: "failed".into(),
                detail: "Emergency Privacy Lock is active.".into(),
                at: now_ms(),
            }
        } else if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            WorkflowStep {
                action: label,
                status: "failed".into(),
                detail: "Run was cancelled.".into(),
                at: now_ms(),
            }
        } else {
            execute_action(&app, &state, action, target_id.as_deref()).await
        };
        if step.status == "failed" {
            failed += 1;
        }
        run.steps.push(step);
        save_run(&state.db, &run)?;
        emit_run(&app, &run);
        if i + 1 < wf.actions.len() {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
    }
    state.workflow_cancels.lock().remove(&run.id);

    run.finished_at = Some(now_ms());
    if failed == 0 {
        run.status = "completed".into();
    } else {
        run.status = if failed == wf.actions.len() {
            "failed".into()
        } else {
            "completed".into()
        };
        let errors: Vec<String> = run
            .steps
            .iter()
            .filter(|s| s.status == "failed")
            .map(|s| format!("{}: {}", s.action, s.detail))
            .collect();
        run.error = Some(format!(
            "{failed} of {} action(s) failed. {}",
            wf.actions.len(),
            errors.join(" · ")
        ));
    }
    let detail = match &run.error {
        Some(e) => format!(
            "“{}” finished with {failed} failed action(s): {}",
            wf.name,
            e.chars().take(240).collect::<String>()
        ),
        None => format!("“{}” ran {} action(s).", wf.name, run.steps.len()),
    };
    save_run(&state.db, &run)?;
    emit_run(&app, &run);
    state.audit(
        &app,
        "automation",
        if failed == 0 { "info" } else { "warning" },
        if run.trigger == "Manual run" {
            "You"
        } else {
            "Automation"
        },
        "Workflow run",
        &detail,
    );
    Ok(run)
}

async fn execute_action(
    app: &AppHandle,
    state: &Arc<AppState>,
    action: &Action,
    target_id: Option<&str>,
) -> WorkflowStep {
    let label = action.label();
    let now = now_ms();
    let fail = |detail: String| WorkflowStep {
        action: label.clone(),
        status: "failed".into(),
        detail,
        at: now_ms(),
    };
    let done = |detail: String| WorkflowStep {
        action: label.clone(),
        status: "completed".into(),
        detail,
        at: now_ms(),
    };

    // Device requirement for actions that act on a device.
    let needs_device = matches!(
        action,
        Action::ApplyProfile { .. }
            | Action::EnableClipboardSync { .. }
            | Action::StartMirror { .. }
    );
    let device = match target_id {
        Some(id) => match devices::get(state, id) {
            Ok(d) => Some(d),
            Err(_) if needs_device => {
                return fail("No matching device is known to MIRRORA.".into())
            }
            Err(_) => None,
        },
        None if needs_device => {
            return fail("This action needs a device, but none was resolved.".into())
        }
        None => None,
    };

    // Permission gate: required permission must ALREADY be granted. Automation never grants it.
    if let Some(perm) = action.required_permission() {
        let dev = match &device {
            Some(d) => d,
            None => {
                return fail(format!(
                    "{} permission is required, but no device was resolved.",
                    perm.label()
                ))
            }
        };
        if !dev.has_permission(perm, now) {
            return fail(format!(
                "{} permission is not granted for {}. Automation never grants permissions.",
                perm.label(),
                dev.display_name()
            ));
        }
    }

    match action {
        Action::OpenPage { page } => {
            let _ = app.emit("automation-action", serde_json::json!({"page": page}));
            done(format!("Opened {page}."))
        }
        Action::ApplyProfile { profile_id, .. } => {
            let mut dev = match device {
                Some(d) => d,
                None => return fail("No device resolved.".into()),
            };
            match mirror::find_profile(state, profile_id) {
                Ok(Some(p)) => {
                    dev.default_profile_id = Some(p.id.clone());
                    match devices::save_and_emit(app, state, &dev) {
                        Ok(_) => done(format!(
                            "Default mirror profile for {} set to “{}”.",
                            dev.display_name(),
                            p.name
                        )),
                        Err(e) => fail(e.message),
                    }
                }
                Ok(None) => fail(format!("Mirror profile {profile_id} does not exist.")),
                Err(e) => fail(e.message),
            }
        }
        Action::EnableClipboardSync { .. } => {
            let mut dev = match device {
                Some(d) => d,
                None => return fail("No device resolved.".into()),
            };
            if !state.settings.read().clipboard_sync_enabled {
                return fail(
                    "Global clipboard exchange is disabled in Settings. Enable it there first."
                        .into(),
                );
            }
            if !dev.clipboard_sync {
                dev.clipboard_sync = true;
                if let Err(e) = devices::save_and_emit(app, state, &dev) {
                    return fail(e.message);
                }
            }
            done(format!(
                "Clipboard sync flag enabled for {}.",
                dev.display_name()
            ))
        }
        Action::DisableClipboardSync { .. } => match device {
            Some(mut dev) => {
                dev.clipboard_sync = false;
                match devices::save_and_emit(app, state, &dev) {
                    Ok(_) => done(format!(
                        "Clipboard sync disabled for {}.",
                        dev.display_name()
                    )),
                    Err(e) => fail(e.message),
                }
            }
            None => {
                let all = devices::load_all(&state.db).unwrap_or_default();
                let mut count = 0;
                for mut dev in all {
                    if dev.clipboard_sync {
                        dev.clipboard_sync = false;
                        if devices::save_and_emit(app, state, &dev).is_ok() {
                            count += 1;
                        }
                    }
                }
                done(format!("Clipboard sync disabled for {count} device(s)."))
            }
        },
        Action::StartMirror { profile_id, .. } => {
            let dev = match device {
                Some(d) => d,
                None => return fail("No device resolved.".into()),
            };
            if !dev.kind.is_android() {
                return fail(
                    "Mirroring is only available for ADB-authorized Android devices.".into(),
                );
            }
            let req = mirror::StartMirrorRequest {
                device_id: dev.id.clone(),
                profile_id: profile_id.clone(),
                options: None,
                origin: Some("automation".into()),
                record: None,
            };
            match mirror::start_mirror(app.clone(), state.clone(), req).await {
                Ok(info) => done(format!(
                    "Mirror window started for {} ({}).",
                    info.device_name, info.profile_name
                )),
                Err(e) => fail(e.message),
            }
        }
        Action::StopMirror { .. } => {
            let ids: Vec<String> = state
                .mirrors
                .lock()
                .values()
                .filter(|m| target_id.map(|t| m.info.device_id == t).unwrap_or(true))
                .map(|m| m.info.id.clone())
                .collect();
            for id in &ids {
                let _ = mirror::stop_mirror(app, state, id, "automation");
            }
            done(format!("Stopped {} mirror session(s).", ids.len()))
        }
        Action::Notify { title, message } => {
            let _ = app.emit(
                "automation-toast",
                serde_json::json!({"title": title, "message": message}),
            );
            done("Notification shown.".into())
        }
    }
}

/// Called from device/clipboard/transfer events. Spawns matching workflows in the background.
pub fn trigger_event(
    app: &AppHandle,
    state: &Arc<AppState>,
    kind: EventKind,
    device_id: Option<String>,
) {
    {
        let s = state.settings.read();
        if !s.automation_enabled || state.privacy.lock().locked {
            return;
        }
    }
    let workflows = match list_workflows(&state.db) {
        Ok(w) => w,
        Err(_) => return,
    };
    let event = WorkflowEvent { kind, device_id };
    for wf in workflows
        .into_iter()
        .filter(|w| w.enabled && w.trigger_matches(&event))
    {
        let app = app.clone();
        let state = state.clone();
        let label = kind.label().to_string();
        let device = event.device_id.clone();
        tauri::async_runtime::spawn(async move {
            let _ = run_workflow_inner(app, state, wf, device, Some(label)).await;
        });
    }
}
