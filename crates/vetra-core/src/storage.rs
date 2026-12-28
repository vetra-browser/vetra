use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SHUTDOWN_LOCK_FILENAME: &str = ".shutdown.lock";

/// Exclusive OS-level file lock acquired once Vetra commits to exiting (right as browser windows
/// hide) and released immediately after background profile flushes and engine teardown finish.
///
/// While held, a newly launched `vetra` instance calling [`wait_for_profile_shutdown`] waits for
/// this exiting instance to finish releasing the profile instead of colliding on the engine cache
/// lock or reading partially flushed session files. If the exiting process crashes, the OS kernel
/// releases the file lock automatically.
pub struct ProfileShutdownGuard {
    file: Option<File>,
    path: PathBuf,
}

impl ProfileShutdownGuard {
    #[must_use]
    pub fn acquire(profile_dir: &Path) -> Option<Self> {
        let _ = ensure_private_dir(profile_dir);
        let path = profile_dir.join(SHUTDOWN_LOCK_FILENAME);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .ok()?;
        let _ = restrict_file_permissions(&path);
        file.try_lock().ok()?;
        Some(Self {
            file: Some(file),
            path,
        })
    }
}

impl Drop for ProfileShutdownGuard {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
            drop(file);
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Waits up to `timeout` if an exiting Vetra process currently holds [`ProfileShutdownGuard`] on
/// `profile_dir`. Returns `true` when an in-progress shutdown was detected and waited on until it
/// released, or `false` when no shutdown lock was active (or when `timeout` elapsed).
#[must_use]
pub fn wait_for_profile_shutdown(profile_dir: &Path, timeout: Duration) -> bool {
    let path = profile_dir.join(SHUTDOWN_LOCK_FILENAME);
    let Ok(file) = std::fs::OpenOptions::new().read(true).open(&path) else {
        return false;
    };
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = file.unlock();
            return false;
        }
        Err(std::fs::TryLockError::WouldBlock) => {}
        Err(std::fs::TryLockError::Error(_)) => return false,
    }

    let deadline = std::time::Instant::now() + timeout;
    loop {
        let now = std::time::Instant::now();
        if now >= deadline {
            return false;
        }
        let sleep_for = (deadline - now).min(Duration::from_millis(12));
        std::thread::sleep(sleep_for);
        match file.try_lock_shared() {
            Ok(()) => {
                let _ = file.unlock();
                return true;
            }
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(_)) => return true,
        }
    }
}

/// Ensures `dir` exists and restricts its permissions to owner-only (`0700`) on Unix.
///
/// # Errors
///
/// Returns an error if creating `dir` (or any missing parent directory) fails.
pub fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Restricts `path` permissions to owner read/write only (`0600`) on Unix.
///
/// # Errors
///
/// Returns an error on Unix if updating the file permissions on `path` fails.
pub fn restrict_file_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// Atomically writes `bytes` to `path` via a sibling `.tmp` file and rename,
/// falling back to direct write if rename fails on the host filesystem.
pub(crate) fn write_atomic(
    path: &Path,
    bytes: impl AsRef<[u8]>,
    fallback_tmp_name: &str,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = ensure_private_dir(parent);
    }
    let data = bytes.as_ref();
    let tmp_name = match path.file_name().and_then(|n| n.to_str()) {
        Some(name) => format!("{name}.tmp"),
        None => fallback_tmp_name.to_string(),
    };
    let tmp_path = path.with_file_name(tmp_name);
    if std::fs::write(&tmp_path, data).is_ok() {
        let _ = restrict_file_permissions(&tmp_path);
        if std::fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
    std::fs::write(path, data)?;
    let _ = restrict_file_permissions(path);
    Ok(())
}

/// Ensures a seeded/migrated profile file (such as `theme.css` or `init.js`) is up to date.
/// Returns `Ok(true)` when the file was created or migrated.
pub(crate) fn ensure_seeded_profile_file<F>(path: &Path, migrate: F) -> std::io::Result<bool>
where
    F: FnOnce(Option<&str>) -> Option<String>,
{
    let existing = match std::fs::read_to_string(path) {
        Ok(contents) => Some(contents),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if let Some(updated) = migrate(existing.as_deref()) {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            ensure_private_dir(parent)?;
        }
        std::fs::write(path, updated)?;
        let _ = restrict_file_permissions(path);
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn escape_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn unescape_field(escaped: &str) -> String {
    let mut out = String::with_capacity(escaped.len());
    let mut chars = escaped.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') | None => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_escaped_fields() {
        let raw = "Title\twith\ttabs\nand\\slashes\r\nend";
        let escaped = escape_field(raw);
        assert!(!escaped.contains('\t'));
        assert!(!escaped.contains('\n'));
        assert!(!escaped.contains('\r'));
        assert_eq!(unescape_field(&escaped), raw);
    }

    fn unique_temp_profile_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "vetra-shutdown-lock-test-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp profile dir");
        dir
    }

    #[test]
    fn wait_for_profile_shutdown_returns_false_immediately_when_unlocked() {
        let dir = unique_temp_profile_dir("unlocked");
        let start = std::time::Instant::now();
        assert!(!wait_for_profile_shutdown(&dir, Duration::from_millis(500)));
        assert!(start.elapsed() < Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wait_for_profile_shutdown_waits_for_active_guard_release() {
        let dir = unique_temp_profile_dir("waits-release");
        let guard = ProfileShutdownGuard::acquire(&dir).expect("acquire shutdown guard");
        let dir_for_waiter = dir.clone();
        let waiter = std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let waited = wait_for_profile_shutdown(&dir_for_waiter, Duration::from_secs(2));
            (waited, t0.elapsed())
        });
        std::thread::sleep(Duration::from_millis(80));
        drop(guard);
        let (did_wait, elapsed) = waiter.join().expect("waiter join");
        assert!(
            did_wait,
            "expected waiter to detect and wait for active shutdown guard"
        );
        assert!(
            elapsed >= Duration::from_millis(60),
            "expected waiter to block until guard dropped, elapsed={elapsed:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wait_for_profile_shutdown_respects_timeout_when_guard_stays_held() {
        let dir = unique_temp_profile_dir("timeout");
        let guard = ProfileShutdownGuard::acquire(&dir).expect("acquire shutdown guard");
        let t0 = std::time::Instant::now();
        let waited = wait_for_profile_shutdown(&dir, Duration::from_millis(60));
        let elapsed = t0.elapsed();
        assert!(
            !waited,
            "expected false when guard does not release within timeout"
        );
        assert!(
            elapsed >= Duration::from_millis(45) && elapsed < Duration::from_millis(500),
            "expected bounded wait around timeout, elapsed={elapsed:?}"
        );
        drop(guard);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
