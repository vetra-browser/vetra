use super::CefRuntime;
use crate::app::notify_pump_wake_ui;
use crate::state::SharedState;
use cef::{Browser, ImplBrowser, ImplBrowserHost};
use std::sync::Mutex;
use tracing::debug;
use vetra_core::TabId;
use vetra_engine::EngineEvent;

impl CefRuntime {
    pub(super) fn apply_tab_zoom_now(&self, tab_id: TabId, explicit_percent: Option<u16>) {
        let browser = {
            let state = self.shared.lock().expect("cef state lock");
            if state.shutting_down || state.pending_closes.contains(&tab_id) {
                return;
            }
            state.browsers.get(&tab_id).cloned()
        };
        if let Some(browser) = browser {
            sync_browser_zoom_for_url(&self.shared, tab_id, &browser, None, explicit_percent, true);
        }
    }

    pub(super) fn reconcile_all_tab_zooms_now(&self, anonymous: bool) {
        let tab_ids: Vec<TabId> = {
            let state = self.shared.lock().expect("cef state lock");
            state
                .browsers
                .keys()
                .copied()
                .filter(|&tid| state.is_tab_anonymous(tid) == anonymous)
                .collect()
        };
        for tab_id in tab_ids {
            self.apply_tab_zoom_now(tab_id, None);
        }
    }

    pub(super) fn reconcile_ctrl_wheel_zoom_changes(&self) {
        let active_tabs: Vec<(TabId, Browser, bool)> = {
            let state = self.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return;
            }
            state
                .hosts
                .values()
                .filter_map(|h| {
                    let tid = h.active_tab?;
                    let b = state.browsers.get(&tid)?.clone();
                    Some((tid, b, h.is_anonymous))
                })
                .collect()
        };
        for (tab_id, browser, is_anon) in active_tabs {
            let Some(host) = browser.host() else {
                continue;
            };
            let (vis_url, vis_disp) =
                crate::handlers::navigation::inspect_visible_navigation_urls(Some(&browser));
            let live_url =
                crate::handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
            let Some(origin) = vetra_core::resolve_zoom_origin(&live_url) else {
                continue;
            };
            let live_pct = vetra_core::cef_level_to_zoom_percent(host.zoom_level());
            let mut emitted = false;
            {
                let mut state = self.shared.lock().expect("cef state lock");
                let expected = if is_anon {
                    state
                        .anonymous_site_permissions
                        .effective_zoom_percent(Some(&origin))
                } else {
                    state.site_permissions.effective_zoom_percent(Some(&origin))
                };
                if live_pct != expected {
                    if is_anon {
                        state
                            .anonymous_site_permissions
                            .apply_interactive_site_zoom(&origin, live_pct);
                    } else {
                        state
                            .site_permissions
                            .apply_interactive_site_zoom(&origin, live_pct);
                    }
                    state.push_event_for_tab(
                        tab_id,
                        EngineEvent::ZoomChanged {
                            tab_id,
                            zoom_percent: live_pct,
                        },
                    );
                    emitted = true;
                }
            }
            if emitted {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

pub(crate) fn origins_share_chromium_host_zoom_bucket(origin_a: &str, origin_b: &str) -> bool {
    fn scheme_and_host(origin: &str) -> Option<(&str, &str)> {
        let (scheme, rest) = origin.split_once("://")?;
        let host = if rest.starts_with('[') {
            let close = rest.find(']')?;
            &rest[..=close]
        } else {
            rest.split(':').next().unwrap_or(rest)
        };
        (!scheme.is_empty() && !host.is_empty()).then_some((scheme, host))
    }
    match (scheme_and_host(origin_a), scheme_and_host(origin_b)) {
        (Some((sa, ha)), Some((sb, hb))) => {
            sa.eq_ignore_ascii_case(sb) && ha.eq_ignore_ascii_case(hb)
        }
        _ => false,
    }
}

pub(crate) fn sync_browser_zoom_for_url(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    browser: &Browser,
    url_hint: Option<&str>,
    explicit_percent: Option<u16>,
    force_apply: bool,
) {
    let hinted_origin = url_hint.and_then(vetra_core::resolve_zoom_origin);
    let live_origin = hinted_origin.or_else(|| {
        let (vis_url, vis_disp) =
            crate::handlers::navigation::inspect_visible_navigation_urls(Some(browser));
        let live_url =
            crate::handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
        vetra_core::resolve_zoom_origin(&live_url)
    });
    if live_origin.is_none() && explicit_percent.is_none() {
        return;
    }
    let target_pct = {
        let state = shared.lock().expect("cef state lock");
        if state.shutting_down || state.pending_closes.contains(&tab_id) {
            return;
        }
        match explicit_percent {
            Some(pct) => vetra_core::clamp_page_zoom_percent(pct),
            None => {
                let is_anon = state.is_tab_anonymous(tab_id);
                let store = if is_anon {
                    &state.anonymous_site_permissions
                } else {
                    &state.site_permissions
                };
                store.effective_zoom_percent(live_origin.as_deref())
            }
        }
    };
    let Some(host) = browser.host() else {
        return;
    };
    let target_level = vetra_core::zoom_percent_to_cef_level(target_pct);
    let current_level = host.zoom_level();
    if force_apply || (current_level - target_level).abs() > 1e-4 {
        debug!(
            ?tab_id,
            origin = ?live_origin,
            target_pct,
            target_level,
            force_apply,
            "Applying CEF browser page zoom"
        );
        host.set_zoom_level(target_level);
    }
}
