use crate::history::civil_from_days;
use crate::i18n::Language;
use crate::url::{InternalPage, strip_view_source_prefix};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Transport Layer Security protocol version reported by the web engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TlsVersion {
    #[default]
    Unknown,
    Ssl2,
    Ssl3,
    Tls1_0,
    Tls1_1,
    Tls1_2,
    Tls1_3,
    Quic,
}

impl TlsVersion {
    #[must_use]
    pub const fn display_label(self) -> Option<&'static str> {
        match self {
            Self::Unknown => None,
            Self::Ssl2 => Some("SSL 2.0"),
            Self::Ssl3 => Some("SSL 3.0"),
            Self::Tls1_0 => Some("TLS 1.0"),
            Self::Tls1_1 => Some("TLS 1.1"),
            Self::Tls1_2 => Some("TLS 1.2"),
            Self::Tls1_3 => Some("TLS 1.3"),
            Self::Quic => Some("QUIC"),
        }
    }
}

/// Primary certificate validation error classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CertErrorKind {
    #[default]
    None,
    CommonNameInvalid,
    DateInvalid,
    AuthorityInvalid,
    Revoked,
    WeakKeyOrSignature,
    Invalid,
}

impl CertErrorKind {
    #[must_use]
    pub const fn is_error(self) -> bool {
        !matches!(self, Self::None)
    }

    #[must_use]
    pub const fn label(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::None => s.site_info_cert_valid,
            Self::CommonNameInvalid => s.site_info_cert_err_common_name,
            Self::DateInvalid => s.site_info_cert_err_date,
            Self::AuthorityInvalid => s.site_info_cert_err_authority,
            Self::Revoked => s.site_info_cert_err_revoked,
            Self::WeakKeyOrSignature => s.site_info_cert_err_weak,
            Self::Invalid => s.site_info_cert_err_invalid,
        }
    }
}

/// High-level security classification for a tab's current document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SiteSecurityState {
    /// Valid HTTPS connection with no certificate or mixed-content issues.
    Secure,
    /// HTTPS page that loaded insecure HTTP subresources.
    MixedContent,
    /// HTTPS connection with a certificate validation error.
    CertificateError,
    /// Unencrypted `http://` connection.
    InsecureHttp,
    /// Built-in `vetra://` page.
    InternalPage,
    /// Local `file://` document on disk.
    LocalFile,
    /// Empty tab, `about:blank`, or other non-network page.
    #[default]
    Neutral,
}

impl SiteSecurityState {
    /// Returns `true` when the address bar should display the "Not secure" warning pill.
    #[must_use]
    pub const fn shows_not_secure_label(self) -> bool {
        matches!(
            self,
            Self::InsecureHttp | Self::CertificateError | Self::MixedContent
        )
    }

    /// Returns `true` when the state represents an active web origin (`http://` or `https://`).
    #[must_use]
    pub const fn is_web_origin(self) -> bool {
        matches!(
            self,
            Self::Secure | Self::MixedContent | Self::CertificateError | Self::InsecureHttp
        )
    }
}

/// X.509 certificate metadata extracted from an HTTPS navigation entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CertificateInfo {
    pub subject_common_name: String,
    pub subject_organization: String,
    pub issuer_common_name: String,
    pub issuer_organization: String,
    pub valid_from_unix_secs: Option<i64>,
    pub valid_to_unix_secs: Option<i64>,
    pub serial_number_hex: String,
    pub sha256_fingerprint_hex: String,
    pub tls_version: TlsVersion,
    pub cert_error: CertErrorKind,
}

/// Combined connection security state and optional TLS certificate metadata for a tab.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TabSecurityInfo {
    pub state: SiteSecurityState,
    pub certificate: Option<CertificateInfo>,
}

impl TabSecurityInfo {
    #[must_use]
    pub fn from_url_fallback(url: &str) -> Self {
        Self {
            state: classify_url_security_fallback(url),
            certificate: None,
        }
    }
}

/// Classifies a URL's baseline security state before or without live engine TLS metadata.
#[must_use]
pub fn classify_url_security_fallback(url: &str) -> SiteSecurityState {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        return SiteSecurityState::Neutral;
    }
    if InternalPage::parse(trimmed).is_some() {
        return SiteSecurityState::InternalPage;
    }
    let effective = strip_view_source_prefix(trimmed).unwrap_or(trimmed);
    let Some((scheme, _)) = effective.split_once(':') else {
        return SiteSecurityState::Neutral;
    };
    if scheme.eq_ignore_ascii_case("https") {
        SiteSecurityState::Secure
    } else if scheme.eq_ignore_ascii_case("http") {
        SiteSecurityState::InsecureHttp
    } else if scheme.eq_ignore_ascii_case("file") {
        SiteSecurityState::LocalFile
    } else {
        SiteSecurityState::Neutral
    }
}

/// Formats raw bytes as uppercase colon-separated hex (e.g. `"0A:1B:FF"`).
#[must_use]
pub fn format_hex_colon(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(bytes.len() * 3 - 1);
    for (idx, b) in bytes.iter().enumerate() {
        if idx > 0 {
            out.push(':');
        }
        let _ = write!(out, "{b:02X}");
    }
    out
}

/// Converts a Windows/Chromium `Basetime` (microseconds since 1601-01-01 00:00:00 UTC)
/// into Unix epoch seconds, returning `None` for zero/invalid timestamps.
#[must_use]
pub const fn cef_basetime_us_to_unix_secs(val_us: i64) -> Option<i64> {
    const WINDOWS_TO_UNIX_EPOCH_SECS: i64 = 11_644_473_600;
    if val_us <= 0 {
        return None;
    }
    let secs_since_1601 = val_us / 1_000_000;
    let unix_secs = secs_since_1601 - WINDOWS_TO_UNIX_EPOCH_SECS;
    if unix_secs < 0 { None } else { Some(unix_secs) }
}

/// Formats a Unix timestamp (seconds, UTC) as a localized calendar date for certificate display.
#[must_use]
pub fn format_cert_date(unix_secs: i64, language: Language) -> String {
    let days = unix_secs.div_euclid(86_400);
    let date = civil_from_days(days);
    match language {
        Language::Russian => format!("{:02}.{:02}.{:04}", date.day, date.month, date.year),
        Language::English => {
            let month = match date.month {
                1 => "Jan",
                2 => "Feb",
                3 => "Mar",
                4 => "Apr",
                5 => "May",
                6 => "Jun",
                7 => "Jul",
                8 => "Aug",
                9 => "Sep",
                10 => "Oct",
                11 => "Nov",
                12 => "Dec",
                _ => "?",
            };
            format!("{month} {}, {:04}", date.day, date.year)
        }
    }
}

/// Formats the localized cookie count label for the Site Info popup.
#[must_use]
pub fn format_cookie_count(count: usize, language: Language) -> String {
    match language {
        Language::English => match count {
            0 => "No cookies in use".to_string(),
            1 => "1 cookie in use".to_string(),
            n => format!("{n} cookies in use"),
        },
        Language::Russian => {
            if count == 0 {
                return "Нет файлов cookie".to_string();
            }
            let mod10 = count % 10;
            let mod100 = count % 100;
            let noun = if mod10 == 1 && mod100 != 11 {
                "файл cookie"
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                "файла cookie"
            } else {
                "файлов cookie"
            };
            format!("{count} {noun}")
        }
    }
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Computes the FIPS 180-4 SHA-256 digest of `data` without extra runtime dependencies.
#[must_use]
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut schedule = [0u32; 64];
        for (idx, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            schedule[idx] = u32::from_be_bytes(*word);
        }
        for idx in 16..64 {
            let s0 = schedule[idx - 15].rotate_right(7)
                ^ schedule[idx - 15].rotate_right(18)
                ^ (schedule[idx - 15] >> 3);
            let s1 = schedule[idx - 2].rotate_right(17)
                ^ schedule[idx - 2].rotate_right(19)
                ^ (schedule[idx - 2] >> 10);
            schedule[idx] = schedule[idx - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[idx - 7])
                .wrapping_add(s1);
        }
        let [
            mut r0,
            mut r1,
            mut r2,
            mut r3,
            mut r4,
            mut r5,
            mut r6,
            mut r7,
        ] = state;
        for idx in 0..64 {
            let s1 = r4.rotate_right(6) ^ r4.rotate_right(11) ^ r4.rotate_right(25);
            let ch = (r4 & r5) ^ ((!r4) & r6);
            let temp1 = r7
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[idx])
                .wrapping_add(schedule[idx]);
            let s0 = r0.rotate_right(2) ^ r0.rotate_right(13) ^ r0.rotate_right(22);
            let maj = (r0 & r1) ^ (r0 & r2) ^ (r1 & r2);
            let temp2 = s0.wrapping_add(maj);

            r7 = r6;
            r6 = r5;
            r5 = r4;
            r4 = r3.wrapping_add(temp1);
            r3 = r2;
            r2 = r1;
            r1 = r0;
            r0 = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(r0);
        state[1] = state[1].wrapping_add(r1);
        state[2] = state[2].wrapping_add(r2);
        state[3] = state[3].wrapping_add(r3);
        state[4] = state[4].wrapping_add(r4);
        state[5] = state[5].wrapping_add(r5);
        state[6] = state[6].wrapping_add(r6);
        state[7] = state[7].wrapping_add(r7);
    }

    let mut out = [0u8; 32];
    for (idx, word) in state.iter().enumerate() {
        out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_url_security_fallbacks() {
        assert_eq!(
            classify_url_security_fallback("https://example.com/path"),
            SiteSecurityState::Secure
        );
        assert_eq!(
            classify_url_security_fallback("http://example.com/"),
            SiteSecurityState::InsecureHttp
        );
        assert_eq!(
            classify_url_security_fallback("view-source:https://example.com/"),
            SiteSecurityState::Secure
        );
        assert_eq!(
            classify_url_security_fallback("view-source:http://example.com/"),
            SiteSecurityState::InsecureHttp
        );
        assert_eq!(
            classify_url_security_fallback("vetra://settings/sites"),
            SiteSecurityState::InternalPage
        );
        assert_eq!(
            classify_url_security_fallback("file:///C:/Users/test/doc.html"),
            SiteSecurityState::LocalFile
        );
        assert_eq!(
            classify_url_security_fallback(""),
            SiteSecurityState::Neutral
        );
        assert_eq!(
            classify_url_security_fallback("about:blank"),
            SiteSecurityState::Neutral
        );
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        let empty = format_hex_colon(&sha256_digest(b""));
        assert!(empty.starts_with("E3:B0:C4:42:98:FC:1C:14"));
        let abc = format_hex_colon(&sha256_digest(b"abc"));
        assert_eq!(
            abc,
            "BA:78:16:BF:8F:01:CF:EA:41:41:40:DE:5D:AE:22:23:B0:03:61:A3:96:17:7A:9C:B4:10:FF:61:F2:00:15:AD"
        );
    }

    #[test]
    fn converts_cef_basetime_and_formats_dates() {
        // 2026-01-15 00:00:00 UTC = 1768435200 Unix seconds
        let unix = 1_768_435_200_i64;
        let basetime_us = (unix + 11_644_473_600) * 1_000_000;
        assert_eq!(cef_basetime_us_to_unix_secs(basetime_us), Some(unix));
        assert_eq!(cef_basetime_us_to_unix_secs(0), None);
        assert_eq!(format_cert_date(unix, Language::Russian), "15.01.2026");
        assert_eq!(format_cert_date(unix, Language::English), "Jan 15, 2026");
    }

    #[test]
    fn formats_cookie_counts_in_russian_and_english() {
        assert_eq!(
            format_cookie_count(0, Language::English),
            "No cookies in use"
        );
        assert_eq!(format_cookie_count(1, Language::English), "1 cookie in use");
        assert_eq!(
            format_cookie_count(5, Language::English),
            "5 cookies in use"
        );

        assert_eq!(
            format_cookie_count(0, Language::Russian),
            "Нет файлов cookie"
        );
        assert_eq!(format_cookie_count(1, Language::Russian), "1 файл cookie");
        assert_eq!(format_cookie_count(2, Language::Russian), "2 файла cookie");
        assert_eq!(format_cookie_count(5, Language::Russian), "5 файлов cookie");
        assert_eq!(
            format_cookie_count(11, Language::Russian),
            "11 файлов cookie"
        );
        assert_eq!(format_cookie_count(21, Language::Russian), "21 файл cookie");
    }
}
