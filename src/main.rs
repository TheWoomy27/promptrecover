mod config;
mod daemon;
mod history;
mod input;
mod keybind;
mod logger;
mod paste;
mod selector;
mod timefmt;
mod window;
mod xkb;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use crate::config::{AppPaths, Config};
use crate::history::HistoryStore;

#[derive(Parser)]
#[command(name = "promptrecover")]
#[command(
    version,
    about = "Recover recently typed prompts and long text snippets"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the background keyboard monitor.
    Daemon,
    /// Print recent prompt history.
    History {
        /// Maximum number of entries to print.
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
        /// Emit JSON instead of a human-readable list.
        #[arg(long)]
        json: bool,
    },
    /// Recover the most recent prompt.
    Last {
        /// Paste into the focused window instead of printing.
        #[arg(long)]
        paste: bool,
        /// Print only the raw prompt text.
        #[arg(long)]
        raw: bool,
    },
    /// Show a fuzzy selector and paste the selected prompt.
    Menu {
        /// Print the selected prompt instead of pasting it.
        #[arg(long)]
        no_paste: bool,
    },
    /// Clear all saved prompt history.
    Clear,
    /// Create the default config if it is missing and print its path.
    Config,
    /// Check runtime dependencies and input-device permissions.
    Doctor,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = AppPaths::discover()?;
    let config = Config::load_or_create(&paths)?;

    match cli.command {
        Command::Daemon => daemon::run(config, paths),
        Command::History { limit, json } => cmd_history(&paths, limit, json),
        Command::Last { paste, raw } => cmd_last(&paths, &config, paste, raw),
        Command::Menu { no_paste } => cmd_menu(&paths, &config, !no_paste),
        Command::Clear => {
            HistoryStore::new(paths.history_file.clone(), config.history_size).clear()?;
            println!("history cleared");
            Ok(())
        }
        Command::Config => {
            println!("{}", paths.config_file.display());
            Ok(())
        }
        Command::Doctor => cmd_doctor(&paths, &config),
    }
}

fn cmd_history(paths: &AppPaths, limit: usize, json: bool) -> Result<()> {
    let store = HistoryStore::new(paths.history_file.clone(), usize::MAX);
    let history = store.load()?;
    let mut entries = history.prompts;
    entries.sort_by_key(|entry| entry.updated_at_ms);
    entries.reverse();
    entries.truncate(limit);

    if json {
        println!("{}", serde_json::to_string_pretty(&entries)?);
        return Ok(());
    }

    for entry in entries {
        let stamp = timefmt::format_local_ms(entry.updated_at_ms);
        let preview = entry.preview(100);
        println!("{stamp}  {preview}");
    }

    Ok(())
}

fn cmd_last(paths: &AppPaths, config: &Config, paste_now: bool, raw: bool) -> Result<()> {
    let store = HistoryStore::new(paths.history_file.clone(), config.history_size);
    let entry = store
        .last()?
        .context("prompt history is empty; is `promptrecover daemon` running?")?;

    if paste_now {
        paste::paste_text(&entry.text, config)?;
    } else if raw {
        print!("{}", entry.text);
    } else {
        println!("{}", entry.text);
    }

    Ok(())
}

fn cmd_menu(paths: &AppPaths, config: &Config, paste_selected: bool) -> Result<()> {
    let store = HistoryStore::new(paths.history_file.clone(), config.history_size);
    let history = store.load()?;
    let entry = selector::choose_prompt(history.prompts, config)?.context("no prompt selected")?;

    if paste_selected {
        paste::paste_text(&entry.text, config)?;
    } else {
        print!("{}", entry.text);
    }

    Ok(())
}

fn cmd_doctor(paths: &AppPaths, config: &Config) -> Result<()> {
    println!("config: {}", paths.config_file.display());
    println!("history: {}", paths.history_file.display());
    println!("logs: {}", paths.log_dir.display());
    println!("pause threshold: {} ms", config.pause_threshold_ms);
    println!("history size: {}", config.history_size);
    println!("daemon hotkeys: {}", config.daemon_hotkeys);

    let devices = input::discover_keyboard_paths()?;
    if devices.is_empty() {
        println!("keyboard devices: none discovered in /proc/bus/input/devices");
    } else {
        println!("input devices with kbd handler:");
        for device in devices {
            if input::is_ignored_device_name(&device.name, &config.ignore_device_names) {
                println!(
                    "  skip  {}  {} (ignored by config)",
                    device.path.display(),
                    device.name
                );
                continue;
            }
            match input::can_open_device(&device.path) {
                Ok(()) => println!("  ok    {}  {}", device.path.display(), device.name),
                Err(err) => println!(
                    "  deny  {}  {} ({err:#})",
                    device.path.display(),
                    device.name
                ),
            }
        }
    }

    for program in [
        "wtype", "wl-copy", "xdotool", "wofi", "fuzzel", "rofi", "vicinae", "hyprctl",
    ] {
        println!(
            "{program}: {}",
            if paste::command_exists(program) {
                "found"
            } else {
                "missing"
            }
        );
    }

    Ok(())
}
