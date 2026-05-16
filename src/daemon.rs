use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::config::{AppPaths, Config};
use crate::history::{HistoryStore, PromptEntry};
use crate::input::{DeviceSet, InputEvent, EV_KEY, KEY_BACKSPACE};
use crate::keybind::{Hotkey, PressedKeys};
use crate::logger::Logger;
use crate::paste;
use crate::selector;
use crate::timefmt;
use crate::window::{WindowFilter, WindowInfo};
use crate::xkb::KeyDecoder;

static RUNNING: AtomicBool = AtomicBool::new(true);

pub fn run(config: Config, paths: AppPaths) -> Result<()> {
    install_signal_handlers();

    let logger = Logger::new(&paths.log_dir)?;
    logger.info("promptrecover daemon starting");

    let store = HistoryStore::new(paths.history_file.clone(), config.history_size);
    let mut decoder = KeyDecoder::new(&config)?;
    let mut devices = DeviceSet::new(&config, &logger);
    let mut pressed = PressedKeys::default();
    let mut window_filter = WindowFilter::new();
    let mut typing = TypingState::default();
    let default_hotkey = Hotkey::parse(&config.default_keybind)
        .with_context(|| format!("parsing default_keybind `{}`", config.default_keybind))?;
    let menu_hotkey = Hotkey::parse(&config.menu_keybind)
        .with_context(|| format!("parsing menu_keybind `{}`", config.menu_keybind))?;

    if devices.is_empty() {
        logger.warn("no readable keyboard devices; check /dev/input permissions");
    }

    let mut last_rescan = Instant::now();
    while RUNNING.load(Ordering::SeqCst) {
        if last_rescan.elapsed() >= Duration::from_millis(config.rescan_interval_ms) {
            devices.rescan(&config, &logger);
            last_rescan = Instant::now();
        }

        let events = devices.poll_events(Duration::from_millis(250), &logger)?;
        for event in events {
            if let Err(err) = process_event(
                event,
                &config,
                &store,
                &logger,
                &mut decoder,
                &mut pressed,
                &mut window_filter,
                &mut typing,
                default_hotkey,
                menu_hotkey,
            ) {
                logger.error(format!("event processing failed: {err:#}"));
            }
        }

        typing.flush_if_due(&store, &config, false)?;
    }

    typing.flush_if_due(&store, &config, true)?;
    logger.info("promptrecover daemon stopped");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn process_event(
    event: InputEvent,
    config: &Config,
    store: &HistoryStore,
    logger: &Logger,
    decoder: &mut KeyDecoder,
    pressed: &mut PressedKeys,
    window_filter: &mut WindowFilter,
    typing: &mut TypingState,
    default_hotkey: Hotkey,
    menu_hotkey: Hotkey,
) -> Result<()> {
    if event.event_type != EV_KEY {
        return Ok(());
    }

    pressed.update(event.code, event.value);
    let decoded = decoder.process(event.code, event.value);

    if event.value != 1 && event.value != 2 {
        return Ok(());
    }

    if config.daemon_hotkeys && event.value == 1 {
        if default_hotkey.matches_press(event.code, pressed) {
            if let Some(entry) = store.last()? {
                paste::paste_text(&entry.text, config)?;
            }
            return Ok(());
        }

        if menu_hotkey.matches_press(event.code, pressed) {
            let history = store.load()?;
            if let Some(entry) = selector::choose_prompt(history.prompts, config)? {
                paste::paste_text(&entry.text, config)?;
            }
            return Ok(());
        }
    }

    let timestamp_ms = event_timestamp_or_now(event.timestamp_ms);

    if event.code == KEY_BACKSPACE {
        typing.backspace(timestamp_ms, pressed.has_ctrl(), store, config)?;
        return Ok(());
    }

    let Some(text) = decoded else {
        return Ok(());
    };
    if text.is_empty() {
        return Ok(());
    }

    if (!config.capture_with_ctrl && pressed.has_ctrl())
        || (!config.capture_with_alt && pressed.has_alt())
        || (!config.capture_with_super && pressed.has_super())
    {
        return Ok(());
    }

    if !window_filter.should_capture(config, logger) {
        typing.end_current(store, config)?;
        return Ok(());
    }

    typing.push_text(text, timestamp_ms, window_filter.current(), store, config)
}

fn event_timestamp_or_now(event_ms: u128) -> u128 {
    if event_ms < 946_684_800_000 {
        timefmt::now_ms()
    } else {
        event_ms
    }
}

#[derive(Default)]
struct TypingState {
    current: Option<PromptEntry>,
    last_key_ms: Option<u128>,
    dirty: bool,
    last_flush_ms: u128,
}

impl TypingState {
    fn push_text(
        &mut self,
        text: String,
        event_ms: u128,
        window: Option<WindowInfo>,
        store: &HistoryStore,
        config: &Config,
    ) -> Result<()> {
        if self.should_start_new(event_ms, config) {
            self.flush_if_due(store, config, true)?;
            self.current = None;
        }

        if self.current.is_none() {
            self.current = Some(new_entry(event_ms, window));
        }

        if let Some(entry) = &mut self.current {
            entry.text.push_str(&text);
            entry.updated_at_ms = event_ms;
            self.last_key_ms = Some(event_ms);
            self.dirty = true;
        }

        self.flush_if_due(store, config, false)
    }

    fn backspace(
        &mut self,
        event_ms: u128,
        ctrl_held: bool,
        store: &HistoryStore,
        config: &Config,
    ) -> Result<()> {
        if self.should_start_new(event_ms, config) {
            self.flush_if_due(store, config, true)?;
            self.current = None;
        }

        if let Some(entry) = &mut self.current {
            if config.backspace_behavior.eq_ignore_ascii_case("apply") {
                if ctrl_held {
                    remove_previous_word(&mut entry.text);
                } else {
                    entry.text.pop();
                }
            }
            entry.updated_at_ms = event_ms;
            self.dirty = true;
        }
        self.last_key_ms = Some(event_ms);
        self.flush_if_due(store, config, false)
    }

    fn end_current(&mut self, store: &HistoryStore, config: &Config) -> Result<()> {
        self.flush_if_due(store, config, true)?;
        self.current = None;
        self.last_key_ms = None;
        Ok(())
    }

    fn flush_if_due(&mut self, store: &HistoryStore, config: &Config, force: bool) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }

        let now = timefmt::now_ms();
        if !force && now.saturating_sub(self.last_flush_ms) < config.flush_interval_ms as u128 {
            return Ok(());
        }

        let Some(entry) = &self.current else {
            self.dirty = false;
            return Ok(());
        };

        if entry.text.chars().count() >= config.min_prompt_chars {
            store.upsert(entry.clone())?;
            self.last_flush_ms = now;
        } else {
            store.remove(entry.id)?;
        }
        self.dirty = false;
        Ok(())
    }

    fn should_start_new(&self, event_ms: u128, config: &Config) -> bool {
        self.last_key_ms
            .map(|last| {
                event_ms < last || event_ms.saturating_sub(last) > config.pause_threshold_ms as u128
            })
            .unwrap_or(true)
    }
}

fn remove_previous_word(text: &mut String) {
    while text.ends_with(char::is_whitespace) {
        text.pop();
    }
    while text
        .chars()
        .last()
        .map(|ch| !ch.is_whitespace())
        .unwrap_or(false)
    {
        text.pop();
    }
}

fn new_entry(event_ms: u128, window: Option<WindowInfo>) -> PromptEntry {
    PromptEntry {
        id: (timefmt::now_ms() & u64::MAX as u128) as u64,
        text: String::new(),
        started_at_ms: event_ms,
        updated_at_ms: event_ms,
        window_class: window.as_ref().and_then(|info| info.class.clone()),
        window_title: window.and_then(|info| info.title),
    }
}

fn install_signal_handlers() {
    unsafe extern "C" fn handle_signal(_: libc::c_int) {
        RUNNING.store(false, Ordering::SeqCst);
    }

    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_signal as *const () as libc::sighandler_t,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::remove_previous_word;

    #[test]
    fn ctrl_backspace_removes_previous_word() {
        let mut text = "hello rough world   ".to_string();
        remove_previous_word(&mut text);
        assert_eq!(text, "hello rough ");
        remove_previous_word(&mut text);
        assert_eq!(text, "hello ");
    }
}
