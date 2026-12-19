//! Follows NVIDIA's `CaptureCore.log`, which is renamed to `CaptureCore.old`
//! every few minutes when it grows to about 1.3 MB.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const LOG_NAME: &str = "CaptureCore.log";
const ROTATED_NAME: &str = "CaptureCore.old";

/// Reads complete lines appended to the capture log since the last call.
///
/// Files are opened with Rust's default Windows share mode (read, write and delete),
/// so NVIDIA can keep writing and renaming the log while we hold it open.
#[derive(Debug)]
pub struct LogFollower {
    dir: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl LogFollower {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// `%ProgramData%\NVIDIA Corporation\ShadowPlay`, where the NVIDIA App writes the log.
    pub fn default_dir() -> PathBuf {
        let program_data =
            std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
        Path::new(&program_data).join(r"NVIDIA Corporation\ShadowPlay")
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads everything still on disk (rotated log first), and follows from its end.
    pub fn read_history(&mut self) -> io::Result<Vec<String>> {
        self.offset = 0;
        self.partial.clear();
        let mut lines = match read_from(&self.dir.join(ROTATED_NAME), 0) {
            Ok(bytes) => self.complete_lines(&bytes, true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        lines.extend(self.poll()?);
        Ok(lines)
    }

    /// Returns the complete lines written since the previous call.
    pub fn poll(&mut self) -> io::Result<Vec<String>> {
        let log_path = self.dir.join(LOG_NAME);
        let mut lines = Vec::new();
        if std::fs::metadata(&log_path)?.len() < self.offset {
            // Rotated: whatever we had not read yet is now at the end of the .old file.
            let unread = read_from(&self.dir.join(ROTATED_NAME), self.offset).unwrap_or_default();
            lines = self.complete_lines(&unread, true);
            self.offset = 0;
        }
        let fresh = read_from(&log_path, self.offset)?;
        self.offset += fresh.len() as u64;
        lines.extend(self.complete_lines(&fresh, false));
        Ok(lines)
    }

    /// Splits `bytes` into lines, carrying an unfinished last line over to the next call
    /// unless `file_ended` says no more bytes will follow it.
    fn complete_lines(&mut self, bytes: &[u8], file_ended: bool) -> Vec<String> {
        self.partial.extend_from_slice(bytes);
        let keep_from = if file_ended {
            self.partial.len()
        } else {
            self.partial
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1)
        };
        let rest = self.partial.split_off(keep_from);
        let done = std::mem::replace(&mut self.partial, rest);
        String::from_utf8_lossy(&done)
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

fn read_from(path: &Path, offset: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    if file.metadata()?.len() <= offset {
        return Ok(Vec::new());
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("replay-guard-test-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn append(&self, file: &str, text: &str) {
            let mut f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.0.join(file))
                .unwrap();
            f.write_all(text.as_bytes()).unwrap();
        }

        fn rotate(&self) {
            let _ = fs::remove_file(self.0.join(ROTATED_NAME));
            fs::rename(self.0.join(LOG_NAME), self.0.join(ROTATED_NAME)).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn history_reads_rotated_log_then_current_log() {
        let dir = TempDir::new("history");
        dir.append(ROTATED_NAME, "old 1\nold 2\n");
        dir.append(LOG_NAME, "new 1\n");
        let mut follower = LogFollower::new(&dir.0);
        assert_eq!(
            follower.read_history().unwrap(),
            ["old 1", "old 2", "new 1"]
        );
        assert!(follower.poll().unwrap().is_empty());
    }

    #[test]
    fn history_works_without_a_rotated_log() {
        let dir = TempDir::new("no-old");
        dir.append(LOG_NAME, "only\n");
        assert_eq!(LogFollower::new(&dir.0).read_history().unwrap(), ["only"]);
    }

    #[test]
    fn poll_returns_only_appended_lines() {
        let dir = TempDir::new("append");
        dir.append(LOG_NAME, "a\n");
        let mut follower = LogFollower::new(&dir.0);
        follower.read_history().unwrap();
        dir.append(LOG_NAME, "b\nc\n");
        assert_eq!(follower.poll().unwrap(), ["b", "c"]);
        assert!(follower.poll().unwrap().is_empty());
    }

    #[test]
    fn an_unfinished_line_waits_for_its_end() {
        let dir = TempDir::new("partial");
        dir.append(LOG_NAME, "");
        let mut follower = LogFollower::new(&dir.0);
        follower.read_history().unwrap();
        dir.append(LOG_NAME, "DVR Act");
        assert!(follower.poll().unwrap().is_empty());
        dir.append(LOG_NAME, "ive = true\r\n");
        assert_eq!(follower.poll().unwrap(), ["DVR Active = true"]);
    }

    #[test]
    fn rotation_keeps_unread_lines_from_the_old_file() {
        let dir = TempDir::new("rotate");
        dir.append(LOG_NAME, "seen 1\nseen 2\n");
        let mut follower = LogFollower::new(&dir.0);
        follower.read_history().unwrap();
        dir.append(LOG_NAME, "unread before rotation\n");
        dir.rotate();
        dir.append(LOG_NAME, "after\n");
        assert_eq!(
            follower.poll().unwrap(),
            ["unread before rotation", "after"]
        );
        dir.append(LOG_NAME, "next\n");
        assert_eq!(follower.poll().unwrap(), ["next"]);
    }

    #[test]
    fn missing_log_is_an_error_not_a_panic() {
        let dir = TempDir::new("missing");
        assert!(LogFollower::new(&dir.0).poll().is_err());
    }
}
