//! Fixed allow-list remote control handler for MIRRORA Link.
//!
//! Security rules:
//! - Strictly allow-listed keys/actions only (`mirrora_net::ALLOWED_REMOTE_KEYS`).
//! - Never invokes a shell, never accesses the Developer Console, and never touches the Vault.
//! - Caller must already verify `TrustState::Trusted`, `Permission::RemoteInput`, and unlocked Privacy Lock.

use mirrora_net::{ALLOWED_REMOTE_KEYS, MAX_REMOTE_TEXT_BYTES};

/// Validates a remote key action against the fixed allow list.
pub fn validate_key_action(action: &str) -> Result<&'static str, String> {
    let trimmed = action.trim();
    ALLOWED_REMOTE_KEYS
        .iter()
        .copied()
        .find(|k| *k == trimmed)
        .ok_or_else(|| format!("Rejected non-allow-listed remote key action: {trimmed}"))
}

/// Validates a remote pointer event.
pub fn validate_pointer(dx: i32, dy: i32, button: &str, action: &str) -> Result<(), String> {
    if dx.abs() > 2000 || dy.abs() > 2000 {
        return Err("Pointer delta exceeds bounds.".into());
    }
    if !matches!(action, "move" | "down" | "up" | "click" | "scroll") {
        return Err(format!("Unsupported pointer action: {action}"));
    }
    if !matches!(button, "" | "left" | "right" | "middle") {
        return Err(format!("Unsupported pointer button: {button}"));
    }
    Ok(())
}

/// Validates remote typed text (bounded length, no null bytes).
pub fn validate_remote_text(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Err("Remote text is empty.".into());
    }
    if text.len() > MAX_REMOTE_TEXT_BYTES {
        return Err("Remote text exceeds maximum length.".into());
    }
    if text.contains('\0') {
        return Err("Remote text cannot contain null characters.".into());
    }
    Ok(())
}

/// Executes an allow-listed remote key action on the host OS.
pub fn execute_key_action(action: &str) -> Result<(), String> {
    let key = validate_key_action(action)?;
    #[cfg(target_os = "windows")]
    {
        windows_send_vk(key)
    }
    #[cfg(target_os = "linux")]
    {
        linux_send_key(key)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = key;
        Err("Remote key injection is not implemented on this OS.".into())
    }
}

#[cfg(target_os = "windows")]
fn windows_send_vk(action: &str) -> Result<(), String> {
    // Virtual-key codes per Microsoft Win32 specification.
    let vk: u16 = match action {
        "play_pause" => 0xB3,  // VK_MEDIA_PLAY_PAUSE
        "next" => 0xB0,        // VK_MEDIA_NEXT_TRACK
        "prev" => 0xB1,        // VK_MEDIA_PREV_TRACK
        "vol_up" => 0xAF,      // VK_VOLUME_UP
        "vol_down" => 0xAE,    // VK_VOLUME_DOWN
        "mute" => 0xAD,        // VK_VOLUME_MUTE
        "slide_next" => 0x22,  // VK_NEXT (Page Down)
        "slide_prev" => 0x21,  // VK_PRIOR (Page Up)
        "slide_start" => 0x74, // VK_F5
        "slide_end" => 0x1B,   // VK_ESCAPE
        "enter" => 0x0D,       // VK_RETURN
        "escape" => 0x1B,      // VK_ESCAPE
        "backspace" => 0x08,   // VK_BACK
        "tab" => 0x09,         // VK_TAB
        "space" => 0x20,       // VK_SPACE
        "up" => 0x26,          // VK_UP
        "down" => 0x28,        // VK_DOWN
        "left" => 0x25,        // VK_LEFT
        "right" => 0x27,       // VK_RIGHT
        _ => return Err("Unsupported key.".into()),
    };

    #[repr(C)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }
    #[repr(C)]
    union InputUnion {
        mi: MouseInput,
        ki: std::mem::ManuallyDrop<KeybdInput>,
    }
    #[repr(C)]
    struct WinInput {
        input_type: u32,
        u: InputUnion,
    }
    extern "system" {
        fn SendInput(c_inputs: u32, p_inputs: *const WinInput, cb_size: i32) -> u32;
    }

    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    let inputs = [
        WinInput {
            input_type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: std::mem::ManuallyDrop::new(KeybdInput {
                    w_vk: vk,
                    w_scan: 0,
                    dw_flags: 0,
                    time: 0,
                    dw_extra_info: 0,
                }),
            },
        },
        WinInput {
            input_type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: std::mem::ManuallyDrop::new(KeybdInput {
                    w_vk: vk,
                    w_scan: 0,
                    dw_flags: KEYEVENTF_KEYUP,
                    time: 0,
                    dw_extra_info: 0,
                }),
            },
        },
    ];
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<WinInput>() as i32,
        )
    };
    if sent != 2 {
        return Err("Windows SendInput did not deliver both key events.".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn linux_send_key(action: &str) -> Result<(), String> {
    if std::env::var("WAYLAND_DISPLAY").is_ok() {
        return Err(
            "Wayland blocks synthetic keyboard input without xdg-desktop-portal RemoteDesktop."
                .into(),
        );
    }
    let sym = match action {
        "play_pause" => "XF86AudioPlay",
        "next" => "XF86AudioNext",
        "prev" => "XF86AudioPrev",
        "vol_up" => "XF86AudioRaiseVolume",
        "vol_down" => "XF86AudioLowerVolume",
        "mute" => "XF86AudioMute",
        "slide_next" => "Page_Down",
        "slide_prev" => "Page_Up",
        "slide_start" => "F5",
        "slide_end" => "Escape",
        "enter" => "Return",
        "escape" => "Escape",
        "backspace" => "BackSpace",
        "tab" => "Tab",
        "space" => "space",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        _ => return Err("Unsupported key.".into()),
    };
    let status = std::process::Command::new("xdotool")
        .args(["key", sym])
        .status()
        .map_err(|e| format!("xdotool is unavailable on this Linux system: {e}"))?;
    if !status.success() {
        return Err("xdotool failed to inject key event.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_list_accepts_known_and_rejects_arbitrary() {
        assert_eq!(validate_key_action("play_pause").unwrap(), "play_pause");
        assert_eq!(validate_key_action("slide_next").unwrap(), "slide_next");
        assert!(validate_key_action("calc.exe").is_err());
        assert!(validate_key_action("sh -c id").is_err());
        assert!(validate_key_action("ctrl+alt+delete").is_err());
    }

    #[test]
    fn validates_pointer_and_text_bounds() {
        assert!(validate_pointer(10, -5, "left", "click").is_ok());
        assert!(validate_pointer(5000, 0, "left", "move").is_err());
        assert!(validate_pointer(0, 0, "left", "eval").is_err());
        assert!(validate_remote_text("hello").is_ok());
        assert!(validate_remote_text("").is_err());
        assert!(validate_remote_text("a\0b").is_err());
        assert!(validate_remote_text(&"x".repeat(MAX_REMOTE_TEXT_BYTES + 1)).is_err());
    }
}
