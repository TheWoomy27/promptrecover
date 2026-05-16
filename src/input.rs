use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};

use crate::config::Config;
use crate::logger::Logger;

pub const EV_KEY: u16 = 0x01;
pub const KEY_BACKSPACE: u16 = 14;
pub const KEY_TAB: u16 = 15;
pub const KEY_ENTER: u16 = 28;
pub const KEY_SPACE: u16 = 57;
pub const KEY_KPENTER: u16 = 96;

#[derive(Debug, Clone)]
pub struct KeyboardPath {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct InputEvent {
    pub timestamp_ms: u128,
    pub event_type: u16,
    pub code: u16,
    pub value: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RawInputEvent {
    time: libc::timeval,
    type_: u16,
    code: u16,
    value: i32,
}

struct InputDevice {
    path: PathBuf,
    name: String,
    file: File,
}

pub struct DeviceSet {
    devices: Vec<InputDevice>,
}

impl DeviceSet {
    pub fn new(config: &Config, logger: &Logger) -> Self {
        let mut set = Self {
            devices: Vec::new(),
        };
        set.rescan(config, logger);
        set
    }

    pub fn rescan(&mut self, config: &Config, logger: &Logger) {
        let open_paths = self
            .devices
            .iter()
            .map(|device| device.path.clone())
            .collect::<HashSet<_>>();

        let paths = match discover_keyboard_paths() {
            Ok(paths) => paths,
            Err(err) => {
                logger.error(format!("failed to discover input devices: {err:#}"));
                return;
            }
        };

        for keyboard in paths {
            if is_ignored_device_name(&keyboard.name, &config.ignore_device_names) {
                continue;
            }
            if open_paths.contains(&keyboard.path) {
                continue;
            }
            match InputDevice::open(&keyboard) {
                Ok(device) => {
                    logger.info(format!(
                        "monitoring {} ({})",
                        device.path.display(),
                        device.name
                    ));
                    self.devices.push(device);
                }
                Err(err) => logger.warn(format!(
                    "cannot open {} ({}): {err:#}",
                    keyboard.path.display(),
                    keyboard.name
                )),
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    pub fn poll_events(&mut self, timeout: Duration, logger: &Logger) -> Result<Vec<InputEvent>> {
        if self.devices.is_empty() {
            std::thread::sleep(timeout);
            return Ok(Vec::new());
        }

        let mut pollfds = self
            .devices
            .iter()
            .map(|device| libc::pollfd {
                fd: device.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            })
            .collect::<Vec<_>>();

        let rc = unsafe {
            libc::poll(
                pollfds.as_mut_ptr(),
                pollfds.len() as libc::nfds_t,
                timeout.as_millis().min(i32::MAX as u128) as i32,
            )
        };

        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == ErrorKind::Interrupted {
                return Ok(Vec::new());
            }
            return Err(err).context("polling input devices");
        }

        let mut events = Vec::new();
        let mut remove = HashSet::new();

        for (idx, pollfd) in pollfds.iter().enumerate() {
            if pollfd.revents & libc::POLLIN != 0 {
                match self.devices[idx].read_events() {
                    Ok(mut device_events) => events.append(&mut device_events),
                    Err(err) => {
                        logger.warn(format!(
                            "removing {} after read failure: {err:#}",
                            self.devices[idx].path.display()
                        ));
                        remove.insert(idx);
                    }
                }
            }

            if pollfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
                logger.warn(format!(
                    "removing {} after poll event {:x}",
                    self.devices[idx].path.display(),
                    pollfd.revents
                ));
                remove.insert(idx);
            }
        }

        if !remove.is_empty() {
            let mut idx = 0usize;
            self.devices.retain(|_| {
                let keep = !remove.contains(&idx);
                idx += 1;
                keep
            });
        }

        events.sort_by_key(|event| event.timestamp_ms);
        Ok(events)
    }
}

impl InputDevice {
    fn open(keyboard: &KeyboardPath) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(&keyboard.path)
            .with_context(|| format!("opening {}", keyboard.path.display()))?;
        Ok(Self {
            path: keyboard.path.clone(),
            name: keyboard.name.clone(),
            file,
        })
    }

    fn read_events(&mut self) -> Result<Vec<InputEvent>> {
        let event_size = std::mem::size_of::<RawInputEvent>();
        let mut buf = vec![0u8; event_size * 64];
        let mut events = Vec::new();

        loop {
            match self.file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let count = n / event_size;
                    for idx in 0..count {
                        let offset = idx * event_size;
                        let raw = unsafe {
                            std::ptr::read_unaligned(buf[offset..].as_ptr() as *const RawInputEvent)
                        };
                        events.push(InputEvent {
                            timestamp_ms: event_time_ms(raw.time),
                            event_type: raw.type_,
                            code: raw.code,
                            value: raw.value,
                        });
                    }
                    if n < buf.len() {
                        break;
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(err) => return Err(err).context("reading evdev events"),
            }
        }

        Ok(events)
    }
}

fn event_time_ms(time: libc::timeval) -> u128 {
    let secs = time.tv_sec.max(0) as u128;
    let usecs = time.tv_usec.max(0) as u128;
    secs * 1000 + usecs / 1000
}

pub fn discover_keyboard_paths() -> Result<Vec<KeyboardPath>> {
    let mut text = String::new();
    File::open("/proc/bus/input/devices")
        .context("opening /proc/bus/input/devices")?
        .read_to_string(&mut text)
        .context("reading /proc/bus/input/devices")?;

    let mut devices = Vec::new();
    for block in text.split("\n\n") {
        let name = parse_name(block).unwrap_or_else(|| "unknown keyboard".to_string());
        let Some(handlers) = parse_handlers(block) else {
            continue;
        };
        if !handlers.iter().any(|handler| handler == "kbd") {
            continue;
        }

        for handler in handlers {
            if let Some(event) = handler.strip_prefix("event") {
                if event.chars().all(|ch| ch.is_ascii_digit()) {
                    devices.push(KeyboardPath {
                        path: PathBuf::from("/dev/input").join(format!("event{event}")),
                        name: name.clone(),
                    });
                }
            }
        }
    }

    devices.sort_by(|left, right| left.path.cmp(&right.path));
    devices.dedup_by(|left, right| left.path == right.path);
    Ok(devices)
}

pub fn can_open_device(path: &Path) -> Result<()> {
    fs::File::open(path)
        .map(drop)
        .with_context(|| format!("opening {}", path.display()))
}

pub fn is_ignored_device_name(name: &str, patterns: &[String]) -> bool {
    let lower_name = name.to_ascii_lowercase();
    patterns
        .iter()
        .any(|pattern| lower_name.contains(&pattern.to_ascii_lowercase()))
}

fn parse_name(block: &str) -> Option<String> {
    block.lines().find_map(|line| {
        let raw = line.strip_prefix("N: Name=")?;
        Some(raw.trim().trim_matches('"').to_string())
    })
}

fn parse_handlers(block: &str) -> Option<Vec<String>> {
    block.lines().find_map(|line| {
        let raw = line.strip_prefix("H: Handlers=")?;
        Some(raw.split_whitespace().map(str::to_string).collect())
    })
}
