use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};

use crate::config::Config;
use crate::history::PromptEntry;
use crate::paste;
use crate::timefmt;

pub fn choose_prompt(
    mut entries: Vec<PromptEntry>,
    config: &Config,
) -> Result<Option<PromptEntry>> {
    entries.retain(PromptEntry::is_recoverable);
    entries.sort_by_key(|entry| entry.updated_at_ms);
    entries.reverse();

    if entries.is_empty() {
        return Ok(None);
    }

    let lines = entries
        .iter()
        .map(|entry| line_for_entry(entry, config.max_preview_chars))
        .collect::<Vec<_>>();
    let selected = run_selector(&lines, config)?;
    let Some(selected) = selected else {
        return Ok(None);
    };

    Ok(lines
        .iter()
        .position(|line| line == &selected)
        .and_then(|idx| entries.get(idx).cloned()))
}

fn line_for_entry(entry: &PromptEntry, max_preview_chars: usize) -> String {
    format!(
        "{}  [{}]  {}",
        timefmt::format_local_ms(entry.updated_at_ms),
        entry.id,
        entry.preview(max_preview_chars)
    )
}

fn run_selector(lines: &[String], config: &Config) -> Result<Option<String>> {
    let input = lines.join("\n") + "\n";
    let selector = config.selector.trim().to_ascii_lowercase();
    let candidates = if selector == "auto" {
        vec!["wofi", "fuzzel", "rofi", "vicinae"]
    } else {
        vec![selector.as_str()]
    };

    let mut errors = Vec::new();
    for candidate in candidates {
        if !paste::command_exists(candidate) {
            errors.push(format!("{candidate}: missing"));
            continue;
        }

        match run_program(candidate, &input, config) {
            Ok(selection) => return Ok(selection),
            Err(err) => errors.push(format!("{candidate}: {err:#}")),
        }
    }

    Err(anyhow!(
        "no selector backend succeeded ({})",
        errors.join("; ")
    ))
}

fn run_program(program: &str, input: &str, config: &Config) -> Result<Option<String>> {
    let line_count = config.menu_lines.to_string();
    let args = match program {
        "wofi" => vec!["--dmenu", "--prompt", "promptrecover"],
        "fuzzel" => vec![
            "--dmenu",
            "--prompt",
            "promptrecover> ",
            "--lines",
            &line_count,
        ],
        "rofi" => vec!["-dmenu", "-p", "promptrecover", "-lines", &line_count],
        "vicinae" => vec![
            "dmenu",
            "--navigation-title",
            "promptrecover",
            "--placeholder",
            "Search recovered prompts",
            "--no-metadata",
        ],
        other => bail!("unsupported selector `{other}`"),
    };

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawning {program}"))?;

    child
        .stdin
        .as_mut()
        .context("selector stdin is unavailable")?
        .write_all(input.as_bytes())
        .with_context(|| format!("writing options to {program}"))?;

    let output = child
        .wait_with_output()
        .with_context(|| format!("waiting for {program}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.trim().is_empty() {
            bail!("{program} exited with {}; {}", output.status, stderr.trim());
        }
        return Ok(None);
    }

    let selected = String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_string();
    if selected.is_empty() {
        Ok(None)
    } else {
        Ok(Some(selected))
    }
}
