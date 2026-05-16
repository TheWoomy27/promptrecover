use std::process::Command;

use serde_json::Value;

use crate::config::Config;
use crate::logger::Logger;
use crate::paste;
use crate::timefmt;

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub class: Option<String>,
    pub title: Option<String>,
}

pub struct WindowFilter {
    last_probe_ms: u128,
    current: Option<WindowInfo>,
    should_capture: bool,
    hyprctl_missing: bool,
}

impl WindowFilter {
    pub fn new() -> Self {
        Self {
            last_probe_ms: 0,
            current: None,
            should_capture: true,
            hyprctl_missing: false,
        }
    }

    pub fn should_capture(&mut self, config: &Config, logger: &Logger) -> bool {
        let now = timefmt::now_ms();
        if now.saturating_sub(self.last_probe_ms) < config.window_probe_ms as u128 {
            return self.should_capture;
        }
        self.last_probe_ms = now;

        if self.hyprctl_missing || !paste::command_exists("hyprctl") {
            self.hyprctl_missing = true;
            self.current = None;
            self.should_capture = true;
            return true;
        }

        match active_hyprland_window() {
            Ok(info) => {
                self.should_capture = evaluate(&info, config);
                self.current = Some(info);
            }
            Err(err) => {
                logger.warn(format!("hyprctl activewindow failed: {err}"));
                self.current = None;
                self.should_capture = true;
            }
        }

        self.should_capture
    }

    pub fn current(&self) -> Option<WindowInfo> {
        self.current.clone()
    }
}

fn active_hyprland_window() -> Result<WindowInfo, String> {
    let output = Command::new("hyprctl")
        .args(["-j", "activewindow"])
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    let value = serde_json::from_slice::<Value>(&output.stdout).map_err(|err| err.to_string())?;
    let class = value
        .get("class")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    Ok(WindowInfo { class, title })
}

fn evaluate(info: &WindowInfo, config: &Config) -> bool {
    let class = info.class.as_deref().unwrap_or_default();
    let title = info.title.as_deref().unwrap_or_default();

    if config.ignore_password_fields
        && config
            .ignore_window_titles
            .iter()
            .any(|needle| contains_case_insensitive(title, needle))
    {
        return false;
    }

    if config
        .ignore_window_classes
        .iter()
        .any(|needle| contains_case_insensitive(class, needle))
    {
        return false;
    }

    if !config.capture_window_classes.is_empty()
        && !config
            .capture_window_classes
            .iter()
            .any(|needle| contains_case_insensitive(class, needle))
    {
        return false;
    }

    true
}

fn contains_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}
