use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub const LAUNCH_AGENT_LABEL: &str = "com.jacobpwills.brim";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StatusFormat {
    #[default]
    UsedOnly,
    UsedOfTotal,
    Percent,
    UsedAndPercent,
    Free,
}

impl StatusFormat {
    pub const ALL: [Self; 5] = [
        Self::UsedOnly,
        Self::UsedOfTotal,
        Self::Percent,
        Self::UsedAndPercent,
        Self::Free,
    ];

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::UsedOnly => "Used  (18.5GB)",
            Self::UsedOfTotal => "Used / Total  (18.5 / 24 GB)",
            Self::Percent => "Percentage  (77%)",
            Self::UsedAndPercent => "Used & Percent  (18.5GB · 77%)",
            Self::Free => "Available  (5.5GB free)",
        }
    }

    pub const fn index(self) -> isize {
        match self {
            Self::UsedOnly => 0,
            Self::UsedOfTotal => 1,
            Self::Percent => 2,
            Self::UsedAndPercent => 3,
            Self::Free => 4,
        }
    }

    pub const fn from_index(idx: isize) -> Self {
        match idx {
            1 => Self::UsedOfTotal,
            2 => Self::Percent,
            3 => Self::UsedAndPercent,
            4 => Self::Free,
            _ => Self::UsedOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RefreshInterval {
    Fast,
    #[default]
    Normal,
    Slow,
}

impl RefreshInterval {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Normal, Self::Slow];

    pub const fn seconds(self) -> f64 {
        match self {
            Self::Fast => 1.0,
            Self::Normal => 2.0,
            Self::Slow => 5.0,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Fast => "1s",
            Self::Normal => "2s",
            Self::Slow => "5s",
        }
    }

    pub const fn index(self) -> isize {
        match self {
            Self::Fast => 0,
            Self::Normal => 1,
            Self::Slow => 2,
        }
    }

    pub const fn from_index(idx: isize) -> Self {
        match idx {
            0 => Self::Fast,
            2 => Self::Slow,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub format: StatusFormat,
    #[serde(default)]
    pub refresh: RefreshInterval,
    #[serde(default = "default_true")]
    pub show_dot: bool,
    #[serde(default = "default_true")]
    pub show_cpu_temp: bool,
    #[serde(default)]
    pub temp_fahrenheit: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            format: StatusFormat::UsedOnly,
            refresh: RefreshInterval::Normal,
            show_dot: true,
            show_cpu_temp: true,
            temp_fahrenheit: false,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("brim")
                .join("config.json"),
        )
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&contents).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

pub fn launch_agent_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")),
    )
}

pub fn is_launch_at_login_enabled() -> bool {
    launch_agent_path().is_some_and(|p| p.exists())
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    let path = launch_agent_path().ok_or_else(|| "HOME directory unavailable".to_string())?;
    // SAFETY: `getuid()` takes no pointers and always returns the effective real UID.
    let uid = unsafe { libc::getuid() };
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LAUNCH_AGENT_LABEL}");

    if !enabled {
        let _ = Command::new("launchctl")
            .args(["bootout", &service])
            .output();
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| format!("failed to remove LaunchAgent plist: {e}"))?;
        }
        return Ok(());
    }

    let app_bundle_bin = PathBuf::from("/Applications/Brim.app/Contents/MacOS/brim");
    let exe_path = if app_bundle_bin.is_file() {
        app_bundle_bin
    } else {
        std::env::current_exe().map_err(|e| format!("cannot locate executable: {e}"))?
    };

    let exe_str = exe_path.to_string_lossy();
    let escaped_exe = xml_escape(&exe_str);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create LaunchAgents dir: {e}"))?;
    }

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped_exe}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
    );

    fs::write(&path, plist).map_err(|e| format!("failed to write LaunchAgent plist: {e}"))?;

    // Register with launchd just like Headroom; Brim's single-instance flock prevents duplicates.
    let _ = Command::new("launchctl")
        .args(["bootout", &service])
        .output();
    let _ = Command::new("launchctl")
        .args(["bootstrap", &domain, &path.to_string_lossy()])
        .output();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_defaults() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).expect("serialize");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, cfg);
        assert!(parsed.show_dot);
        assert_eq!(parsed.format, StatusFormat::UsedOnly);
        assert_eq!(parsed.refresh, RefreshInterval::Normal);
    }

    #[test]
    fn format_and_refresh_index_bijection() {
        for fmt in StatusFormat::ALL {
            assert_eq!(StatusFormat::from_index(fmt.index()), fmt);
        }
        for interval in RefreshInterval::ALL {
            assert_eq!(RefreshInterval::from_index(interval.index()), interval);
        }
    }

    #[test]
    fn xml_escape_handles_special_chars() {
        assert_eq!(
            xml_escape("/Applications/a&b/<Brim>.app"),
            "/Applications/a&amp;b/&lt;Brim&gt;.app"
        );
    }
}
