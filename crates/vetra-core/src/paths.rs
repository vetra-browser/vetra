use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileHostOs {
    Windows,
    MacOs,
    LinuxOrOther,
}

impl ProfileHostOs {
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::LinuxOrOther
        }
    }
}

fn non_empty_os_path(raw: Option<&OsStr>) -> Option<PathBuf> {
    let os_str = raw?;
    if os_str.is_empty() {
        return None;
    }
    if let Some(utf8) = os_str.to_str() {
        let trimmed = utf8.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(PathBuf::from(trimmed));
    }
    Some(PathBuf::from(os_str))
}

pub fn resolve_profile_dir_from_env(
    os: ProfileHostOs,
    vetra_profile_dir: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
    xdg_data_home: Option<&OsStr>,
    home_or_userprofile: Option<&OsStr>,
    fallback_cwd: &Path,
) -> PathBuf {
    if let Some(custom) = non_empty_os_path(vetra_profile_dir) {
        return custom;
    }

    match os {
        ProfileHostOs::Windows => {
            if let Some(local) = non_empty_os_path(local_app_data) {
                return local.join("Vetra").join("profile");
            }
            if let Some(user_dir) = non_empty_os_path(home_or_userprofile) {
                return user_dir
                    .join("AppData")
                    .join("Local")
                    .join("Vetra")
                    .join("profile");
            }
        }
        ProfileHostOs::MacOs => {
            if let Some(home) = non_empty_os_path(home_or_userprofile) {
                return home
                    .join("Library")
                    .join("Application Support")
                    .join("Vetra")
                    .join("profile");
            }
        }
        ProfileHostOs::LinuxOrOther => {
            if let Some(xdg) = non_empty_os_path(xdg_data_home) {
                return xdg.join("vetra").join("profile");
            }
            if let Some(home) = non_empty_os_path(home_or_userprofile) {
                return home
                    .join(".local")
                    .join("share")
                    .join("vetra")
                    .join("profile");
            }
        }
    }

    fallback_cwd.join("profile")
}

pub fn default_profile_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    resolve_profile_dir_from_env(
        ProfileHostOs::current(),
        std::env::var_os("VETRA_PROFILE_DIR").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        home.as_deref(),
        &cwd,
    )
}
