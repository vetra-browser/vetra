use crate::url::strip_view_source_prefix;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageSaveFormat {
    Mhtml,
    HtmlOnly,
    Pdf,
}

impl PageSaveFormat {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mhtml => "mhtml",
            Self::HtmlOnly => "html",
            Self::Pdf => "pdf",
        }
    }

    /// Maps 1-based OS file-dialog filter indices (`1 = MHTML`, `2 = HTML`, `3 = PDF`).
    #[must_use]
    pub const fn from_filter_index(index: u32) -> Self {
        match index {
            2 => Self::HtmlOnly,
            3 => Self::Pdf,
            _ => Self::Mhtml,
        }
    }

    #[must_use]
    pub fn matches_extension(self, ext: &str) -> bool {
        match self {
            Self::Mhtml => ext.eq_ignore_ascii_case("mhtml") || ext.eq_ignore_ascii_case("mht"),
            Self::HtmlOnly => ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"),
            Self::Pdf => ext.eq_ignore_ascii_case("pdf"),
        }
    }

    #[must_use]
    pub fn ensure_path_extension(self, path: &Path) -> PathBuf {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| self.matches_extension(ext))
        {
            return path.to_path_buf();
        }
        let mut raw = path.as_os_str().to_os_string();
        raw.push(".");
        raw.push(self.extension());
        PathBuf::from(raw)
    }
}

fn is_windows_reserved_device_stem(stem: &str) -> bool {
    let base = stem
        .split('.')
        .next()
        .unwrap_or(stem)
        .trim()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn clean_filename_token(raw: &str) -> String {
    let leaf = raw
        .rsplit(['/', '\\'])
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or(raw);
    let mapped: String = leaf
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    mapped
        .trim_matches(char::is_whitespace)
        .trim_end_matches(['.', ' '])
        .trim_start_matches(' ')
        .to_string()
}

fn clean_page_title_stem(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    mapped
        .trim_matches(char::is_whitespace)
        .trim_end_matches(['.', ' '])
        .trim_start_matches(' ')
        .to_string()
}

#[must_use]
pub fn sanitize_download_filename(
    raw: &str,
    fallback_stem: &str,
    forced_ext: Option<&str>,
) -> String {
    sanitize_filename_inner(raw, fallback_stem, forced_ext, false)
}

fn sanitize_filename_inner(
    raw: &str,
    fallback_stem: &str,
    forced_ext: Option<&str>,
    preserve_slashes_as_underscores: bool,
) -> String {
    let mut cleaned = if preserve_slashes_as_underscores {
        clean_page_title_stem(raw)
    } else {
        clean_filename_token(raw)
    };
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        let fb = clean_page_title_stem(fallback_stem);
        cleaned = if fb.is_empty() || fb == "." || fb == ".." {
            "download".to_string()
        } else {
            fb
        };
    }

    let (mut stem, ext) = if let Some(fext) = forced_ext {
        let clean_ext = fext.trim_start_matches('.');
        let suffix = format!(".{clean_ext}");
        let stripped = if let Some(prefix_len) = cleaned.len().checked_sub(suffix.len())
            && prefix_len > 0
            && cleaned.is_char_boundary(prefix_len)
            && cleaned[prefix_len..].eq_ignore_ascii_case(&suffix)
        {
            cleaned[..prefix_len].to_string()
        } else {
            cleaned
        };
        (
            stripped,
            (!clean_ext.is_empty()).then(|| clean_ext.to_string()),
        )
    } else if let Some((left, right)) = cleaned.rsplit_once('.')
        && !left.trim_matches('.').is_empty()
        && !right.is_empty()
        && right.len() <= 16
        && right
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        (left.to_string(), Some(right.to_string()))
    } else {
        (cleaned, None)
    };

    stem = stem.chars().take(120).collect::<String>();
    stem = stem.trim_end_matches(['.', ' ']).to_string();
    if stem.is_empty() {
        stem = "download".to_string();
    }
    if is_windows_reserved_device_stem(&stem) {
        stem.insert(0, '_');
    }

    match ext {
        Some(e) if !e.is_empty() => format!("{stem}.{e}"),
        _ => stem,
    }
}

fn extract_url_host_stem(url: &str) -> String {
    let trimmed = url.trim();
    let inner = strip_view_source_prefix(trimmed).map_or(trimmed, str::trim);
    let Some((_, rest)) = inner.split_once("://") else {
        return "page".to_string();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = match host_port.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host_port,
    };
    let clean = clean_page_title_stem(host);
    if clean.is_empty() {
        "page".to_string()
    } else {
        clean
    }
}

#[must_use]
pub fn suggest_page_save_filename(title: &str, url: &str, format: PageSaveFormat) -> String {
    let fallback = extract_url_host_stem(url);
    let source = if title.trim().is_empty() {
        fallback.as_str()
    } else {
        title.trim()
    };
    sanitize_filename_inner(source, &fallback, Some(format.extension()), true)
}
