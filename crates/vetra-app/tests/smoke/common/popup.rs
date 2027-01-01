use std::time::{Duration, Instant};

use super::session::SmokeWorkDir;
use super::win32::{client_dims, post_left_click, pump_window_paint};

#[derive(Debug, Clone)]
pub struct PopupMenuItemSnapshot {
    pub id: String,
    pub label: String,
    pub subtitle: String,
    pub disabled: bool,
    pub center_x_px: i32,
    pub center_y_px: i32,
    pub width_px: i32,
    pub height_px: i32,
}

#[derive(Debug, Clone)]
pub struct PopupMenuSnapshot {
    pub client_w_px: i32,
    pub client_h_px: i32,
    pub scale_factor: f32,
    pub one_line_items: usize,
    pub two_line_items: usize,
    pub dividers: usize,
    pub items: Vec<PopupMenuItemSnapshot>,
}

impl PopupMenuSnapshot {
    pub fn find_item(&self, id_or_label: &str) -> Option<&PopupMenuItemSnapshot> {
        self.items
            .iter()
            .find(|item| item.id == id_or_label || item.label == id_or_label)
    }
}

fn parse_popup_menu_snapshot(raw: &str) -> Option<PopupMenuSnapshot> {
    let mut client_width = None;
    let mut client_height = None;
    let mut scale_factor = None;
    let mut one_line_items = 0usize;
    let mut two_line_items = 0usize;
    let mut dividers = 0usize;
    let mut items = Vec::new();

    for line in raw.lines() {
        let mut parts = line.split('\t');
        match parts.next()? {
            "size" => {
                client_width = parts.next()?.parse().ok();
                client_height = parts.next()?.parse().ok();
                scale_factor = parts.next()?.parse().ok();
                one_line_items = parts.next()?.parse().ok()?;
                two_line_items = parts.next()?.parse().ok()?;
                dividers = parts.next()?.parse().ok()?;
            }
            "item" => {
                let id = parts.next()?.to_string();
                let label = parts.next()?.to_string();
                let subtitle = parts.next()?.to_string();
                let disabled = parts.next()? != "0";
                let center_horiz_px = parts.next()?.parse().ok()?;
                let center_vert_px = parts.next()?.parse().ok()?;
                let width_px = parts.next()?.parse().ok()?;
                let height_px = parts.next()?.parse().ok()?;
                items.push(PopupMenuItemSnapshot {
                    id,
                    label,
                    subtitle,
                    disabled,
                    center_x_px: center_horiz_px,
                    center_y_px: center_vert_px,
                    width_px,
                    height_px,
                });
            }
            _ => {}
        }
    }

    if items.is_empty() {
        return None;
    }
    Some(PopupMenuSnapshot {
        client_w_px: client_width?,
        client_h_px: client_height?,
        scale_factor: scale_factor?,
        one_line_items,
        two_line_items,
        dividers,
        items,
    })
}

/// Forces a fresh `WM_PAINT` on an open `PopupShell` `HWND` and reads its live rendered
/// `MenuItem` layout snapshot (eliminating hardcoded Y coordinates and item counts in smoke tests).
pub fn read_popup_menu_snapshot(
    work_dir: &SmokeWorkDir,
    menu_hwnd: windows_sys::Win32::Foundation::HWND,
) -> PopupMenuSnapshot {
    let hwnd_usize = menu_hwnd as usize;
    let snapshot_path = work_dir
        .popups_dir()
        .join(format!("popup_{hwnd_usize}.tsv"));

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        pump_window_paint(menu_hwnd);
        let (cw, ch) = client_dims(menu_hwnd);
        if let Ok(raw) = std::fs::read_to_string(&snapshot_path)
            && let Some(snapshot) = parse_popup_menu_snapshot(&raw)
            && ((cw <= 0 || ch <= 0) || (snapshot.client_w_px == cw && snapshot.client_h_px == ch))
        {
            return snapshot;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "timed out waiting for PopupShell snapshot at {} for menu HWND {menu_hwnd:?}",
        snapshot_path.display()
    );
}

/// Looks up a `MenuItem` in `menu_hwnd` by semantic `ElementId` or visible label, verifies it is
/// enabled, and posts a left-click to its exact rendered hitbox center.
pub fn click_popup_menu_item(
    work_dir: &SmokeWorkDir,
    menu_hwnd: windows_sys::Win32::Foundation::HWND,
    id_or_label: &str,
) -> PopupMenuItemSnapshot {
    let snapshot = read_popup_menu_snapshot(work_dir, menu_hwnd);
    let item = snapshot
        .find_item(id_or_label)
        .unwrap_or_else(|| {
            panic!(
                "popup menu item {id_or_label:?} not found in {menu_hwnd:?}; rendered items: {:?}",
                snapshot.items
            )
        })
        .clone();
    assert!(
        !item.disabled,
        "popup menu item {id_or_label:?} is disabled in {menu_hwnd:?}: {item:?}"
    );
    post_left_click(menu_hwnd, item.center_x_px, item.center_y_px);
    item
}
