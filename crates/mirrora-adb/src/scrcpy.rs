//! Typed, validated scrcpy option builder. MIRRORA does not vendor or rewrite scrcpy's video
//! pipeline; it generates a strict argv and supervises the official executable.

use crate::{AdbError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScrcpyOptions {
    /// Limit the device-side resolution (longest edge), e.g. 1024 or 1600.
    pub max_size: Option<u32>,
    pub max_fps: Option<u32>,
    pub video_bit_rate: Option<u32>,
    pub video_codec: Option<String>,
    pub audio: bool,
    pub audio_bit_rate: Option<u32>,
    pub audio_codec: Option<String>,
    pub audio_source: Option<String>,
    /// Keyboard and mouse control forwarded to the device.
    pub control: bool,
    /// scrcpy's built-in clipboard autosync (gated by MIRRORA's Clipboard permission).
    pub clipboard_autosync: bool,
    pub stay_awake: bool,
    pub turn_screen_off: bool,
    pub always_on_top: bool,
    pub borderless: bool,
    pub window_title: Option<String>,
    pub window_width: Option<u32>,
    pub window_height: Option<u32>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    /// `width:height:x:y` in the device's natural orientation.
    pub crop: Option<String>,
    /// Experimental: create a new virtual display on the device (scrcpy `--new-display`).
    /// Support depends on the Android version and device; always labeled experimental in the UI.
    pub new_display: Option<String>,
    pub start_app: Option<String>,
    /// Recording is configured by the Recording Studio, never as an arbitrary path from the UI.
    pub record_path: Option<String>,
    pub record_format: Option<String>,
    pub time_limit_s: Option<u32>,
    pub no_window: bool,
}

impl Default for ScrcpyOptions {
    fn default() -> Self {
        Self {
            max_size: None,
            max_fps: Some(60),
            video_bit_rate: Some(8_000_000),
            video_codec: None,
            audio: true,
            audio_bit_rate: Some(128_000),
            audio_codec: Some("opus".into()),
            audio_source: None,
            control: true,
            clipboard_autosync: true,
            stay_awake: true,
            turn_screen_off: false,
            always_on_top: false,
            borderless: false,
            window_title: None,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            crop: None,
            new_display: None,
            start_app: None,
            record_path: None,
            record_format: None,
            time_limit_s: None,
            no_window: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrcpyProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub built_in: bool,
    pub options: ScrcpyOptions,
    pub created_at: i64,
    pub updated_at: i64,
}

pub fn built_in_profiles(now: i64) -> Vec<ScrcpyProfile> {
    let make = |id: &str, name: &str, description: &str, options: ScrcpyOptions| ScrcpyProfile {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        built_in: true,
        options,
        created_at: now,
        updated_at: now,
    };
    vec![
        make("builtin-balanced", "Balanced", "Sharp enough for everyday work without stressing integrated graphics.", ScrcpyOptions { max_size: Some(1600), max_fps: Some(60), video_bit_rate: Some(8_000_000), ..Default::default() }),
        make("builtin-low-bandwidth", "Low bandwidth", "Best for congested Wi-Fi and low-power laptops.", ScrcpyOptions { max_size: Some(1024), max_fps: Some(30), video_bit_rate: Some(2_000_000), audio_bit_rate: Some(96_000), ..Default::default() }),
        make("builtin-crisp", "Crisp", "High bitrate for USB connections and detailed UI work.", ScrcpyOptions { max_size: Some(1920), max_fps: Some(60), video_bit_rate: Some(12_000_000), audio_bit_rate: Some(192_000), ..Default::default() }),
        make("builtin-audio-focused", "Audio & control", "Lighter video while keeping audio and input responsive. Audio forwarding requires Android 11+.", ScrcpyOptions { max_size: Some(1280), max_fps: Some(30), video_bit_rate: Some(4_000_000), audio: true, audio_bit_rate: Some(160_000), audio_codec: Some("opus".into()), ..Default::default() }),
        make("builtin-recording", "Recording", "Clean 1080p capture profile for the Recording Studio.", ScrcpyOptions { max_size: Some(1920), max_fps: Some(60), video_bit_rate: Some(12_000_000), audio_bit_rate: Some(192_000), stay_awake: true, ..Default::default() }),
    ]
}

fn validate_opt<T: std::fmt::Display>(
    name: &str,
    value: Option<T>,
    min: i64,
    max: i64,
    as_int: impl Fn(&T) -> i64,
) -> Result<()> {
    if let Some(v) = value {
        let n = as_int(&v);
        if n < min || n > max {
            return Err(AdbError::InvalidArgument(format!(
                "{name} must be between {min} and {max} (got {v})."
            )));
        }
    }
    Ok(())
}

fn validate_crop(crop: &str) -> Result<()> {
    let nums: std::result::Result<Vec<u32>, _> =
        crop.split(':').map(|p| p.parse::<u32>()).collect();
    let nums = nums.map_err(|_| {
        AdbError::InvalidArgument(
            "Crop must look like width:height:x:y, for example 720:1280:0:120.".into(),
        )
    })?;
    if nums.len() != 4 {
        return Err(AdbError::InvalidArgument(
            "Crop must contain four numbers: width:height:x:y.".into(),
        ));
    }
    let (w, h, _x, _y) = (nums[0], nums[1], nums[2], nums[3]);
    if w == 0 || h == 0 || w > 16_384 || h > 16_384 || w % 2 != 0 || h % 2 != 0 {
        return Err(AdbError::InvalidArgument(
            "Crop width and height must be positive, even numbers.".into(),
        ));
    }
    Ok(())
}

fn validate_new_display(value: &str) -> Result<()> {
    if value.is_empty() {
        return Ok(());
    }
    let (dims, dpi) = match value.split_once('/') {
        Some((d, dpi)) => (d, Some(dpi)),
        None => (value, None),
    };
    if let Some((w, h)) = dims.split_once('x') {
        let w: u32 = w.parse().map_err(|_| {
            AdbError::InvalidArgument(
                "New display size must look like 1280x720 or 1280x720/240.".into(),
            )
        })?;
        let h: u32 = h.parse().map_err(|_| {
            AdbError::InvalidArgument(
                "New display size must look like 1280x720 or 1280x720/240.".into(),
            )
        })?;
        if w < 200 || h < 200 || w > 8192 || h > 8192 {
            return Err(AdbError::InvalidArgument(
                "New display dimensions are out of range.".into(),
            ));
        }
    } else if dims.parse::<u32>().is_err() {
        return Err(AdbError::InvalidArgument(
            "New display must look like 1280x720, 1280x720/240, or a DPI number.".into(),
        ));
    }
    if let Some(dpi) = dpi {
        let dpi: u32 = dpi
            .parse()
            .map_err(|_| AdbError::InvalidArgument("New display DPI must be numeric.".into()))?;
        if !(72..=640).contains(&dpi) {
            return Err(AdbError::InvalidArgument(
                "New display DPI must be between 72 and 640.".into(),
            ));
        }
    }
    Ok(())
}

fn validate_package_or_none(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 200
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
    {
        return Err(AdbError::InvalidArgument(
            "Start app must be a package or component name.".into(),
        ));
    }
    Ok(())
}

const AUDIO_CODECS: [&str; 4] = ["opus", "aac", "flac", "raw"];
const AUDIO_SOURCES: [&str; 11] = [
    "output",
    "playback",
    "mic",
    "mic-unprocessed",
    "mic-camcorder",
    "mic-voice-recognition",
    "mic-voice-communication",
    "voice-call",
    "voice-call-uplink",
    "voice-call-downlink",
    "voice-performance",
];
const VIDEO_CODECS: [&str; 3] = ["h264", "h265", "av1"];

/// Validate options and produce the scrcpy arguments (without the executable or `-s`).
pub fn build_scrcpy_args(opts: &ScrcpyOptions) -> Result<Vec<String>> {
    validate_opt("Max size", opts.max_size, 320, 8192, |v| *v as i64)?;
    validate_opt("Max FPS", opts.max_fps, 1, 240, |v| *v as i64)?;
    validate_opt(
        "Video bitrate",
        opts.video_bit_rate,
        100_000,
        200_000_000,
        |v| *v as i64,
    )?;
    validate_opt(
        "Audio bitrate",
        opts.audio_bit_rate,
        16_000,
        2_000_000,
        |v| *v as i64,
    )?;
    validate_opt("Window width", opts.window_width, 160, 8192, |v| *v as i64)?;
    validate_opt("Window height", opts.window_height, 160, 8192, |v| {
        *v as i64
    })?;
    validate_opt("Window position X", opts.window_x, -32_768, 32_768, |v| {
        *v as i64
    })?;
    validate_opt("Window position Y", opts.window_y, -32_768, 32_768, |v| {
        *v as i64
    })?;
    validate_opt("Time limit", opts.time_limit_s, 1, 86_400, |v| *v as i64)?;

    let mut args: Vec<String> = Vec::new();
    if let Some(size) = opts.max_size {
        args.push(format!("--max-size={size}"));
    }
    if let Some(fps) = opts.max_fps {
        args.push(format!("--max-fps={fps}"));
    }
    if let Some(rate) = opts.video_bit_rate {
        args.push(format!("--video-bit-rate={rate}"));
    }
    if let Some(codec) = &opts.video_codec {
        if !VIDEO_CODECS.contains(&codec.as_str()) {
            return Err(AdbError::InvalidArgument(
                "Video codec must be h264, h265, or av1.".into(),
            ));
        }
        args.push(format!("--video-codec={codec}"));
    }
    if opts.audio {
        if let Some(codec) = &opts.audio_codec {
            if !AUDIO_CODECS.contains(&codec.as_str()) {
                return Err(AdbError::InvalidArgument(
                    "Audio codec must be opus, aac, flac, or raw.".into(),
                ));
            }
            args.push(format!("--audio-codec={codec}"));
        }
        if let Some(rate) = opts.audio_bit_rate {
            args.push(format!("--audio-bit-rate={rate}"));
        }
        if let Some(source) = &opts.audio_source {
            if !AUDIO_SOURCES.contains(&source.as_str()) {
                return Err(AdbError::InvalidArgument(
                    "Unsupported audio source.".into(),
                ));
            }
            args.push(format!("--audio-source={source}"));
        }
    } else {
        args.push("--no-audio".into());
    }
    if !opts.control {
        args.push("--no-control".into());
    }
    if !opts.clipboard_autosync {
        args.push("--no-clipboard-autosync".into());
    }
    if opts.stay_awake {
        args.push("--stay-awake".into());
    }
    if opts.turn_screen_off {
        args.push("--turn-screen-off".into());
    }
    if opts.always_on_top {
        args.push("--always-on-top".into());
    }
    if opts.borderless {
        args.push("--window-borderless".into());
    }
    if opts.no_window {
        args.push("--no-window".into());
    }
    if let Some(title) = &opts.window_title {
        let clean: String = title.chars().filter(|c| !c.is_control()).take(80).collect();
        if !clean.trim().is_empty() {
            args.push(format!("--window-title={clean}"));
        }
    }
    if let Some(w) = opts.window_width {
        args.push(format!("--window-width={w}"));
    }
    if let Some(h) = opts.window_height {
        args.push(format!("--window-height={h}"));
    }
    if let Some(x) = opts.window_x {
        args.push(format!("--window-x={x}"));
    }
    if let Some(y) = opts.window_y {
        args.push(format!("--window-y={y}"));
    }
    if let Some(crop) = &opts.crop {
        validate_crop(crop)?;
        args.push(format!("--crop={crop}"));
    }
    if let Some(display) = &opts.new_display {
        validate_new_display(display)?;
        if display.is_empty() {
            args.push("--new-display".into());
        } else {
            args.push(format!("--new-display={display}"));
        }
    }
    if let Some(app) = &opts.start_app {
        validate_package_or_none(app)?;
        args.push(format!("--start-app={app}"));
    }
    if let Some(record) = &opts.record_path {
        if record.trim().is_empty() || record.chars().any(|c| c.is_control()) {
            return Err(AdbError::InvalidArgument(
                "Recording path is invalid.".into(),
            ));
        }
        if opts.no_window && opts.time_limit_s.is_none() {
            // A headless recording without a limit would be an invisible, unbounded background process.
            return Err(AdbError::InvalidArgument(
                "Headless recording requires a time limit so it cannot run invisibly forever."
                    .into(),
            ));
        }
        args.push(format!("--record={record}"));
        if let Some(format) = &opts.record_format {
            if !matches!(format.as_str(), "mp4" | "mkv") {
                return Err(AdbError::InvalidArgument(
                    "Recording format must be mp4 or mkv.".into(),
                ));
            }
            args.push(format!("--record-format={format}"));
        }
    }
    if let Some(limit) = opts.time_limit_s {
        args.push(format!("--time-limit={limit}"));
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_args_include_audio_and_control() {
        let args = build_scrcpy_args(&ScrcpyOptions::default()).unwrap();
        assert!(args.contains(&"--max-fps=60".to_string()));
        assert!(args.contains(&"--video-bit-rate=8000000".to_string()));
        assert!(!args.contains(&"--no-audio".to_string()));
        assert!(!args.contains(&"--no-control".to_string()));
        assert!(args.contains(&"--stay-awake".to_string()));
    }

    #[test]
    fn permission_driven_flags() {
        let opts = ScrcpyOptions {
            audio: false,
            control: false,
            clipboard_autosync: false,
            max_size: Some(1024),
            max_fps: Some(30),
            video_bit_rate: Some(2_000_000),
            ..Default::default()
        };
        let args = build_scrcpy_args(&opts).unwrap();
        for expected in [
            "--no-audio",
            "--no-control",
            "--no-clipboard-autosync",
            "--max-size=1024",
            "--max-fps=30",
            "--video-bit-rate=2000000",
        ] {
            assert!(args.contains(&expected.to_string()), "missing {expected}");
        }
        assert!(
            !args.iter().any(|a| a.starts_with("--audio-codec")),
            "audio options must not be emitted when audio is off"
        );
    }

    #[test]
    fn rejects_invalid_and_injecting_values() {
        let bad_fps = ScrcpyOptions {
            max_fps: Some(500),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&bad_fps).is_err());
        let bad_crop = ScrcpyOptions {
            crop: Some("12:34".into()),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&bad_crop).is_err());
        let odd_crop = ScrcpyOptions {
            crop: Some("101:200:0:0".into()),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&odd_crop).is_err());
        let bad_size = ScrcpyOptions {
            max_size: Some(99),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&bad_size).is_err());
        let bad_codec = ScrcpyOptions {
            audio_codec: Some("mp3; rm".into()),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&bad_codec).is_err());
        let bad_app = ScrcpyOptions {
            start_app: Some("com.x; reboot".into()),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&bad_app).is_err());
        let bad_display = ScrcpyOptions {
            new_display: Some("1280x720/240; rm".into()),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&bad_display).is_err());
    }

    #[test]
    fn headless_recording_requires_a_time_limit() {
        let opts = ScrcpyOptions {
            no_window: true,
            record_path: Some("C:/x/out.mp4".into()),
            record_format: Some("mp4".into()),
            ..Default::default()
        };
        assert!(build_scrcpy_args(&opts).is_err());
        let limited = ScrcpyOptions {
            time_limit_s: Some(60),
            ..opts
        };
        let args = build_scrcpy_args(&limited).unwrap();
        assert!(args.contains(&"--no-window".to_string()));
        assert!(args.contains(&"--record=C:/x/out.mp4".to_string()));
        assert!(args.contains(&"--record-format=mp4".to_string()));
        assert!(args.contains(&"--time-limit=60".to_string()));
    }

    #[test]
    fn built_in_profiles_are_valid_and_stable() {
        let profiles = built_in_profiles(1);
        assert!(profiles.len() >= 4);
        for p in &profiles {
            assert!(p.built_in);
            assert!(build_scrcpy_args(&p.options).is_ok(), "{} invalid", p.name);
        }
    }
}
