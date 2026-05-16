use std::env;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use toml_edit::{DocumentMut, Item, Value};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub history_file: PathBuf,
    pub log_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub pause_threshold_ms: u64,
    pub history_size: usize,
    pub default_keybind: String,
    pub menu_keybind: String,
    pub enable_notifications: bool,
    pub ignore_password_fields: bool,
    pub daemon_hotkeys: bool,
    pub min_prompt_chars: usize,
    pub flush_interval_ms: u64,
    pub rescan_interval_ms: u64,
    pub window_probe_ms: u64,
    pub capture_with_ctrl: bool,
    pub capture_with_alt: bool,
    pub capture_with_super: bool,
    pub backspace_behavior: String,
    pub keyboard_layout: Option<String>,
    pub keyboard_model: Option<String>,
    pub keyboard_variant: Option<String>,
    pub keyboard_options: Option<String>,
    pub capture_window_classes: Vec<String>,
    pub ignore_window_classes: Vec<String>,
    pub ignore_window_titles: Vec<String>,
    pub ignore_device_names: Vec<String>,
    pub paste_backend: String,
    pub paste_enter_as_shift_enter: bool,
    pub wtype_delay_ms: u64,
    pub selector: String,
    pub menu_lines: usize,
    pub max_preview_chars: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pause_threshold_ms: 5000,
            history_size: 80,
            default_keybind: "Super+Alt+V".to_string(),
            menu_keybind: "Super+Shift+P".to_string(),
            enable_notifications: true,
            ignore_password_fields: true,
            daemon_hotkeys: false,
            min_prompt_chars: 2,
            flush_interval_ms: 500,
            rescan_interval_ms: 3000,
            window_probe_ms: 750,
            capture_with_ctrl: false,
            capture_with_alt: false,
            capture_with_super: false,
            backspace_behavior: "apply".to_string(),
            keyboard_layout: None,
            keyboard_model: None,
            keyboard_variant: None,
            keyboard_options: None,
            capture_window_classes: Vec::new(),
            ignore_window_classes: vec![
                "1password".to_string(),
                "bitwarden".to_string(),
                "keepass".to_string(),
                "keepassxc".to_string(),
                "org.keepassxc.keepassxc".to_string(),
                "seahorse".to_string(),
                "pinentry".to_string(),
                "ssh-askpass".to_string(),
                "polkit".to_string(),
            ],
            ignore_window_titles: vec![
                "password".to_string(),
                "passphrase".to_string(),
                "pinentry".to_string(),
                "unlock".to_string(),
                "secret".to_string(),
                "one-time code".to_string(),
            ],
            ignore_device_names: vec![
                "virtual".to_string(),
                "virtual-keyboard".to_string(),
                "wtype".to_string(),
                "ydotool".to_string(),
                "dotool".to_string(),
                "uinput".to_string(),
                "promptrecover".to_string(),
            ],
            paste_backend: "auto".to_string(),
            paste_enter_as_shift_enter: true,
            wtype_delay_ms: 1,
            selector: "auto".to_string(),
            menu_lines: 15,
            max_preview_chars: 140,
        }
    }
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME is not set")?;

        let config_base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let data_base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));

        let config_dir = config_base.join("promptrecover");
        let data_dir = data_base.join("promptrecover");
        let log_dir = data_dir.join("logs");

        Ok(Self {
            config_file: config_dir.join("config.toml"),
            history_file: data_dir.join("history.json"),
            config_dir,
            data_dir,
            log_dir,
        })
    }
}

impl Config {
    pub fn load_or_create(paths: &AppPaths) -> Result<Self> {
        fs::create_dir_all(&paths.config_dir)
            .with_context(|| format!("creating {}", paths.config_dir.display()))?;
        fs::create_dir_all(&paths.data_dir)
            .with_context(|| format!("creating {}", paths.data_dir.display()))?;
        fs::create_dir_all(&paths.log_dir)
            .with_context(|| format!("creating {}", paths.log_dir.display()))?;

        if !paths.config_file.exists() {
            fs::write(&paths.config_file, default_config_toml())
                .with_context(|| format!("writing {}", paths.config_file.display()))?;
        }

        let text = fs::read_to_string(&paths.config_file)
            .with_context(|| format!("reading {}", paths.config_file.display()))?;
        Self::from_toml(&text).with_context(|| format!("parsing {}", paths.config_file.display()))
    }

    pub fn from_toml(text: &str) -> Result<Self> {
        let doc = text.parse::<DocumentMut>()?;
        let mut config = Self::default();

        set_u64(&doc, "pause_threshold_ms", &mut config.pause_threshold_ms);
        set_usize(&doc, "history_size", &mut config.history_size);
        set_string(&doc, "default_keybind", &mut config.default_keybind);
        set_string(&doc, "menu_keybind", &mut config.menu_keybind);
        set_bool(
            &doc,
            "enable_notifications",
            &mut config.enable_notifications,
        );
        set_bool(
            &doc,
            "ignore_password_fields",
            &mut config.ignore_password_fields,
        );
        set_bool(&doc, "daemon_hotkeys", &mut config.daemon_hotkeys);
        set_usize(&doc, "min_prompt_chars", &mut config.min_prompt_chars);
        set_u64(&doc, "flush_interval_ms", &mut config.flush_interval_ms);
        set_u64(&doc, "rescan_interval_ms", &mut config.rescan_interval_ms);
        set_u64(&doc, "window_probe_ms", &mut config.window_probe_ms);
        set_bool(&doc, "capture_with_ctrl", &mut config.capture_with_ctrl);
        set_bool(&doc, "capture_with_alt", &mut config.capture_with_alt);
        set_bool(&doc, "capture_with_super", &mut config.capture_with_super);
        set_string(&doc, "backspace_behavior", &mut config.backspace_behavior);
        set_opt_string(&doc, "keyboard_layout", &mut config.keyboard_layout);
        set_opt_string(&doc, "keyboard_model", &mut config.keyboard_model);
        set_opt_string(&doc, "keyboard_variant", &mut config.keyboard_variant);
        set_opt_string(&doc, "keyboard_options", &mut config.keyboard_options);
        set_string_vec(
            &doc,
            "capture_window_classes",
            &mut config.capture_window_classes,
        );
        set_string_vec(
            &doc,
            "ignore_window_classes",
            &mut config.ignore_window_classes,
        );
        set_string_vec(
            &doc,
            "ignore_window_titles",
            &mut config.ignore_window_titles,
        );
        set_string_vec(&doc, "ignore_device_names", &mut config.ignore_device_names);
        set_string(&doc, "paste_backend", &mut config.paste_backend);
        set_bool(
            &doc,
            "paste_enter_as_shift_enter",
            &mut config.paste_enter_as_shift_enter,
        );
        set_u64(&doc, "wtype_delay_ms", &mut config.wtype_delay_ms);
        set_string(&doc, "selector", &mut config.selector);
        set_usize(&doc, "menu_lines", &mut config.menu_lines);
        set_usize(&doc, "max_preview_chars", &mut config.max_preview_chars);

        config.history_size = config.history_size.clamp(1, 1000);
        config.pause_threshold_ms = config.pause_threshold_ms.max(250);
        config.flush_interval_ms = config.flush_interval_ms.clamp(100, 10_000);
        config.rescan_interval_ms = config.rescan_interval_ms.clamp(1000, 60_000);
        config.window_probe_ms = config.window_probe_ms.clamp(100, 30_000);
        config.min_prompt_chars = config.min_prompt_chars.clamp(1, 128);
        config.menu_lines = config.menu_lines.clamp(3, 50);
        config.max_preview_chars = config.max_preview_chars.clamp(20, 500);

        Ok(config)
    }
}

fn set_bool(doc: &DocumentMut, key: &str, dest: &mut bool) {
    if let Some(value) = scalar(doc.get(key)).and_then(Value::as_bool) {
        *dest = value;
    }
}

fn set_u64(doc: &DocumentMut, key: &str, dest: &mut u64) {
    if let Some(value) = scalar(doc.get(key)).and_then(Value::as_integer) {
        if value >= 0 {
            *dest = value as u64;
        }
    }
}

fn set_usize(doc: &DocumentMut, key: &str, dest: &mut usize) {
    if let Some(value) = scalar(doc.get(key)).and_then(Value::as_integer) {
        if value >= 0 {
            *dest = value as usize;
        }
    }
}

fn set_string(doc: &DocumentMut, key: &str, dest: &mut String) {
    if let Some(value) = scalar(doc.get(key)).and_then(Value::as_str) {
        *dest = value.to_string();
    }
}

fn set_opt_string(doc: &DocumentMut, key: &str, dest: &mut Option<String>) {
    if let Some(value) = scalar(doc.get(key)).and_then(Value::as_str) {
        let trimmed = value.trim();
        *dest = (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
}

fn set_string_vec(doc: &DocumentMut, key: &str, dest: &mut Vec<String>) {
    let Some(item) = doc.get(key) else {
        return;
    };
    let Some(array) = item.as_array() else {
        return;
    };

    *dest = array
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect();
}

fn scalar(item: Option<&Item>) -> Option<&Value> {
    item.and_then(Item::as_value)
}

pub fn default_config_toml() -> &'static str {
    r#"# promptrecover captures global keyboard input. Treat this file as security-sensitive.

pause_threshold_ms = 5000
history_size = 80
default_keybind = "Super+Alt+V"
menu_keybind = "Super+Shift+P"
enable_notifications = true
ignore_password_fields = true

# Recommended on Hyprland: keep this false and bind the CLI commands in Hyprland.
# If true, the daemon itself watches default_keybind and menu_keybind from raw evdev.
daemon_hotkeys = false

min_prompt_chars = 2
flush_interval_ms = 500
rescan_interval_ms = 3000
window_probe_ms = 750

# Avoid recording shortcut chords. Set capture_with_alt = true if your layout needs AltGr
# and xkbcommon reports it as Alt.
capture_with_ctrl = false
capture_with_alt = false
capture_with_super = false

# "apply" makes Backspace correct the recovered prompt. "preserve" keeps original
# typed text before deletion.
backspace_behavior = "apply"

# Leave empty to let libxkbcommon use XKB_DEFAULT_* or its system defaults.
keyboard_layout = ""
keyboard_model = ""
keyboard_variant = ""
keyboard_options = ""

# Empty capture_window_classes means capture in all non-ignored windows.
capture_window_classes = []
ignore_window_classes = [
  "1password",
  "bitwarden",
  "keepass",
  "keepassxc",
  "org.keepassxc.keepassxc",
  "seahorse",
  "pinentry",
  "ssh-askpass",
  "polkit",
]
ignore_window_titles = [
  "password",
  "passphrase",
  "pinentry",
  "unlock",
  "secret",
  "one-time code",
]
ignore_device_names = [
  "virtual",
  "virtual-keyboard",
  "wtype",
  "ydotool",
  "dotool",
  "uinput",
  "promptrecover",
]

# paste_backend: "auto", "wtype", "clipboard", or "xdotool"
paste_backend = "auto"
paste_enter_as_shift_enter = true
wtype_delay_ms = 1

# selector: "auto", "wofi", "fuzzel", "rofi", or "vicinae"
selector = "auto"
menu_lines = 15
max_preview_chars = 140
"#
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn parses_basic_values() {
        let config = Config::from_toml(
            r#"
pause_threshold_ms = 1200
history_size = 7
default_keybind = "Super+V"
enable_notifications = false
capture_window_classes = ["kitty", "firefox"]
"#,
        )
        .unwrap();

        assert_eq!(config.pause_threshold_ms, 1200);
        assert_eq!(config.history_size, 7);
        assert_eq!(config.default_keybind, "Super+V");
        assert!(!config.enable_notifications);
        assert_eq!(config.capture_window_classes, ["kitty", "firefox"]);
    }
}
