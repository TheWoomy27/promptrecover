use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptEntry {
    pub id: u64,
    pub text: String,
    pub started_at_ms: u128,
    pub updated_at_ms: u128,
    pub window_class: Option<String>,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryFile {
    pub version: u32,
    pub prompts: Vec<PromptEntry>,
}

impl Default for HistoryFile {
    fn default() -> Self {
        Self {
            version: 1,
            prompts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    path: PathBuf,
    max_entries: usize,
}

enum LockKind {
    Shared,
    Exclusive,
}

struct FileLock {
    file: File,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

impl PromptEntry {
    pub fn preview(&self, max_chars: usize) -> String {
        let squashed = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut preview = String::new();
        for ch in squashed.chars().take(max_chars) {
            preview.push(ch);
        }
        if squashed.chars().count() > max_chars {
            preview.push_str("...");
        }
        preview
    }

    pub fn is_recoverable(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

impl HistoryStore {
    pub fn new(path: PathBuf, max_entries: usize) -> Self {
        Self { path, max_entries }
    }

    pub fn load(&self) -> Result<HistoryFile> {
        let _lock = self.lock(LockKind::Shared)?;
        self.load_unlocked()
    }

    pub fn last(&self) -> Result<Option<PromptEntry>> {
        let history = self.load()?;
        Ok(history
            .prompts
            .into_iter()
            .filter(PromptEntry::is_recoverable)
            .max_by_key(|entry| entry.updated_at_ms))
    }

    pub fn upsert(&self, entry: PromptEntry) -> Result<()> {
        if !entry.is_recoverable() {
            return Ok(());
        }

        let _lock = self.lock(LockKind::Exclusive)?;
        let mut history = self.load_unlocked()?;

        if let Some(existing) = history
            .prompts
            .iter_mut()
            .find(|existing| existing.id == entry.id)
        {
            *existing = entry;
        } else {
            history.prompts.push(entry);
        }

        history.prompts.sort_by_key(|entry| entry.updated_at_ms);
        if history.prompts.len() > self.max_entries {
            let drain_count = history.prompts.len() - self.max_entries;
            history.prompts.drain(0..drain_count);
        }

        self.save_unlocked(&history)
    }

    pub fn clear(&self) -> Result<()> {
        let _lock = self.lock(LockKind::Exclusive)?;
        self.save_unlocked(&HistoryFile::default())
    }

    pub fn remove(&self, id: u64) -> Result<()> {
        let _lock = self.lock(LockKind::Exclusive)?;
        let mut history = self.load_unlocked()?;
        let original_len = history.prompts.len();
        history.prompts.retain(|entry| entry.id != id);
        if history.prompts.len() != original_len {
            self.save_unlocked(&history)?;
        }
        Ok(())
    }

    fn load_unlocked(&self) -> Result<HistoryFile> {
        match fs::read_to_string(&self.path) {
            Ok(text) => {
                if text.trim().is_empty() {
                    Ok(HistoryFile::default())
                } else {
                    serde_json::from_str(&text)
                        .with_context(|| format!("parsing {}", self.path.display()))
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(HistoryFile::default()),
            Err(err) => Err(err).with_context(|| format!("reading {}", self.path.display())),
        }
    }

    fn save_unlocked(&self, history: &HistoryFile) -> Result<()> {
        let parent = self
            .path
            .parent()
            .context("history path has no parent directory")?;
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;

        let tmp = self.path.with_extension("json.tmp");
        let mut file = File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        file.write_all(serde_json::to_string_pretty(history)?.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &self.path)
            .with_context(|| format!("renaming {} to {}", tmp.display(), self.path.display()))?;
        Ok(())
    }

    fn lock(&self, kind: LockKind) -> Result<FileLock> {
        let lock_path = lock_path(&self.path);
        if let Some(parent) = lock_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .with_context(|| format!("opening {}", lock_path.display()))?;
        let operation = match kind {
            LockKind::Shared => libc::LOCK_SH,
            LockKind::Exclusive => libc::LOCK_EX,
        };

        let rc = unsafe { libc::flock(file.as_raw_fd(), operation) };
        if rc != 0 {
            return Err(std::io::Error::last_os_error())
                .with_context(|| format!("locking {}", lock_path.display()));
        }

        Ok(FileLock { file })
    }
}

fn lock_path(path: &Path) -> PathBuf {
    path.with_extension("lock")
}

#[cfg(test)]
mod tests {
    use super::{HistoryStore, PromptEntry};

    #[test]
    fn keeps_newest_entries() {
        let dir = tempfile::tempdir().unwrap();
        let store = HistoryStore::new(dir.path().join("history.json"), 2);

        for id in 1..=3 {
            store
                .upsert(PromptEntry {
                    id,
                    text: format!("entry {id}"),
                    started_at_ms: id as u128,
                    updated_at_ms: id as u128,
                    window_class: None,
                    window_title: None,
                })
                .unwrap();
        }

        let history = store.load().unwrap();
        assert_eq!(history.prompts.len(), 2);
        assert_eq!(history.prompts[0].id, 2);
        assert_eq!(history.prompts[1].id, 3);
    }
}
