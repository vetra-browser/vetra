use std::path::Path;

/// Ensures `dir` exists and restricts its permissions to owner-only (`0700`) on Unix.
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
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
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
}
