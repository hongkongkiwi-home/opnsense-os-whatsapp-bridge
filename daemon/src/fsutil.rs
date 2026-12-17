//! Small filesystem helpers for the daemon's private state files.
//!
//! Everything the daemon persists under the data directory (API token, MCP
//! credentials, message log, read-state sidecar) is sensitive, so files are
//! created with mode 0600 from the start — never written world-readable and
//! chmod'ed afterwards, which would leave a window where another local user
//! can read them.

use std::io::{self, Write};
use std::path::Path;

#[cfg(unix)]
fn private_options() -> std::fs::OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut opts = std::fs::OpenOptions::new();
    opts.mode(0o600);
    opts
}

#[cfg(not(unix))]
fn private_options() -> std::fs::OpenOptions {
    std::fs::OpenOptions::new()
}

/// Best-effort: make an existing file owner-only (used for files created by
/// older daemon versions with a laxer umask).
pub fn harden(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Best-effort: make a directory owner-only. The data directory holds the
/// WhatsApp session database, which sqlite creates with the process umask.
pub fn harden_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Writes `contents` to `path` atomically (temp file + rename) with mode 0600.
pub fn write_private_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(format!(".tmp{}", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp_name);
    let result = (|| {
        let mut f = private_options()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Appends one already newline-terminated record to `path` with a single
/// `write` call (so concurrent appenders cannot interleave inside a line).
pub fn append_private(path: &Path, record: &[u8]) -> io::Result<()> {
    let mut f = private_options().create(true).append(true).open(path)?;
    f.write_all(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wab-fsutil-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn atomic_write_replaces_and_stays_private() {
        let dir = tmpdir("atomic");
        let path = dir.join("secret.json");
        write_private_atomic(&path, b"one").unwrap();
        write_private_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        #[cfg(unix)]
        assert_eq!(mode(&path), 0o600);
        // No temp files left behind.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn append_keeps_records_whole() {
        let dir = tmpdir("append");
        let path = dir.join("log.jsonl");
        for i in 0..50 {
            append_private(&path, format!("{{\"n\":{i}}}\n").as_bytes()).unwrap();
        }
        let raw = std::fs::read_to_string(&path).unwrap();
        assert_eq!(raw.lines().count(), 50);
        #[cfg(unix)]
        assert_eq!(mode(&path), 0o600);
    }
}
