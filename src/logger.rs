use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};

use crate::timefmt;

pub struct Logger {
    file: Mutex<File>,
}

impl Logger {
    pub fn new(log_dir: &Path) -> Result<Self> {
        fs::create_dir_all(log_dir).with_context(|| format!("creating {}", log_dir.display()))?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("promptrecover.log"))
            .with_context(|| format!("opening {}", log_dir.join("promptrecover.log").display()))?;
        Ok(Self {
            file: Mutex::new(file),
        })
    }

    pub fn info(&self, message: impl AsRef<str>) {
        self.write("INFO", message.as_ref());
    }

    pub fn warn(&self, message: impl AsRef<str>) {
        self.write("WARN", message.as_ref());
    }

    pub fn error(&self, message: impl AsRef<str>) {
        self.write("ERROR", message.as_ref());
    }

    fn write(&self, level: &str, message: &str) {
        let stamp = timefmt::format_local_ms(timefmt::now_ms());
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "{stamp} [{level}] {message}");
        }
    }
}
