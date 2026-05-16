use std::env;
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};

use crate::config::Config;

pub fn paste_text(text: &str, config: &Config) -> Result<()> {
    let backend = config.paste_backend.trim().to_ascii_lowercase();
    let result = match backend.as_str() {
        "auto" => paste_auto(text, config),
        "wtype" => paste_wtype(text, config),
        "clipboard" => paste_clipboard_wayland(text),
        "xdotool" => paste_xdotool(text, config),
        other => bail!("unknown paste_backend `{other}`"),
    };

    result?;
    notify("promptrecover", "Prompt pasted", config);
    Ok(())
}

pub fn command_exists(program: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| {
        let candidate = dir.join(program);
        candidate.is_file() && is_executable(&candidate)
    })
}

fn paste_auto(text: &str, config: &Config) -> Result<()> {
    let mut errors = Vec::new();

    if env::var_os("WAYLAND_DISPLAY").is_some() && command_exists("wtype") {
        match paste_wtype(text, config) {
            Ok(()) => return Ok(()),
            Err(err) => errors.push(format!("wtype: {err:#}")),
        }
    }

    if env::var_os("WAYLAND_DISPLAY").is_some()
        && command_exists("wl-copy")
        && command_exists("wtype")
    {
        match paste_clipboard_wayland(text) {
            Ok(()) => return Ok(()),
            Err(err) => errors.push(format!("wl-copy+wtype: {err:#}")),
        }
    }

    if env::var_os("DISPLAY").is_some() && command_exists("xdotool") {
        match paste_xdotool(text, config) {
            Ok(()) => return Ok(()),
            Err(err) => errors.push(format!("xdotool: {err:#}")),
        }
    }

    Err(anyhow!(
        "no paste backend succeeded; install wtype for Wayland or xdotool for X11/XWayland ({})",
        errors.join("; ")
    ))
}

fn paste_wtype(text: &str, config: &Config) -> Result<()> {
    let delay = config.wtype_delay_ms.to_string();
    if !config.paste_enter_as_shift_enter {
        return run_with_stdin("wtype", &["-d", &delay, "-"], text);
    }

    for segment in split_newlines(text) {
        match segment {
            PasteSegment::Text(chunk) if !chunk.is_empty() => {
                run_with_stdin("wtype", &["-d", &delay, "-"], chunk)?;
            }
            PasteSegment::Newline => {
                run_no_stdin("wtype", &["-M", "shift", "Return", "-m", "shift"])?;
            }
            PasteSegment::Text(_) => {}
        }
    }
    Ok(())
}

fn paste_clipboard_wayland(text: &str) -> Result<()> {
    run_with_stdin("wl-copy", &[], text)?;
    run_no_stdin("wtype", &["-M", "ctrl", "v", "-m", "ctrl"])
}

fn paste_xdotool(text: &str, config: &Config) -> Result<()> {
    if !config.paste_enter_as_shift_enter || !text.contains('\n') {
        return run_with_stdin(
            "xdotool",
            &["type", "--clearmodifiers", "--file", "-"],
            text,
        );
    }

    for segment in split_newlines(text) {
        match segment {
            PasteSegment::Text(chunk) if !chunk.is_empty() => {
                run_with_stdin(
                    "xdotool",
                    &["type", "--clearmodifiers", "--file", "-"],
                    chunk,
                )?;
            }
            PasteSegment::Newline => {
                run_no_stdin("xdotool", &["key", "--clearmodifiers", "Shift+Return"])?;
            }
            PasteSegment::Text(_) => {}
        }
    }
    Ok(())
}

enum PasteSegment<'a> {
    Text(&'a str),
    Newline,
}

fn split_newlines(text: &str) -> impl Iterator<Item = PasteSegment<'_>> {
    text.split_inclusive('\n').flat_map(|part| {
        if let Some(chunk) = part.strip_suffix('\n') {
            vec![PasteSegment::Text(chunk), PasteSegment::Newline]
        } else {
            vec![PasteSegment::Text(part)]
        }
    })
}

fn run_with_stdin(program: &str, args: &[&str], input: &str) -> Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawning {program}"))?;

    child
        .stdin
        .as_mut()
        .context("child stdin is unavailable")?
        .write_all(input.as_bytes())
        .with_context(|| format!("writing to {program}"))?;

    let output = child
        .wait_with_output()
        .with_context(|| format!("waiting for {program}"))?;
    if output.status.success() {
        Ok(())
    } else {
        bail!(
            "{program} exited with {}; {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
    }
}

fn run_no_stdin(program: &str, args: &[&str]) -> Result<()> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {program}"))?;
    if output.status.success() {
        Ok(())
    } else {
        bail!(
            "{program} exited with {}; {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
    }
}

fn notify(summary: &str, body: &str, config: &Config) {
    if !config.enable_notifications || !command_exists("notify-send") {
        return;
    }

    let _ = Command::new("notify-send")
        .args(["--app-name=promptrecover", summary, body])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn is_executable(path: &PathBuf) -> bool {
    use std::os::unix::fs::PermissionsExt;

    std::fs::metadata(path)
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[allow(dead_code)]
fn _path_debug(path: Option<OsString>) -> String {
    path.unwrap_or_default().to_string_lossy().into_owned()
}
