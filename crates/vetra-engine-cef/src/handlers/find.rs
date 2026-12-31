use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, is_current_tab_browser, is_live_or_pending_tab};
use cef::rc::Rc;
use cef::{
    Browser, CefString, FindHandler, ImplBrowser, ImplBrowserHost, ImplFindHandler, ImplFrame,
    Rect, WrapFindHandler, wrap_find_handler,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::TabId;
use vetra_engine::EngineEvent;

pub(crate) fn normalize_find_result_counts(
    count: i32,
    active_match_ordinal: i32,
) -> (usize, usize) {
    let total = usize::try_from(count).unwrap_or(0);
    let active = if total == 0 {
        0
    } else {
        usize::try_from(active_match_ordinal)
            .unwrap_or(0)
            .min(total)
    };
    (total, active)
}

pub(crate) fn normalize_find_selection_rect(rect: Option<&Rect>) -> Option<(i32, i32, i32, i32)> {
    rect.filter(|r| r.width > 0 && r.height > 0)
        .map(|r| (r.x, r.y, r.width, r.height))
}

/// Chromium's `FindRequestManager::Find` delays new queries shorter than 4 UTF-16 code units
/// (`kMinKeystrokesWithoutDelay = 4`) by `kDelayMs = 400`. When starting a new session for such
/// a short query, issuing a second identical `Find` immediately flushes that pending delayed task
/// without advancing past match #1.
pub(crate) const SHORT_FIND_DELAY_THRESHOLD_UTF16: usize = 4;

pub(crate) fn should_flush_short_find_delay(
    prev_query: Option<&(String, bool)>,
    query: &str,
    match_case: bool,
    find_next: bool,
) -> bool {
    if find_next || query.is_empty() {
        return false;
    }
    if query.encode_utf16().count() >= SHORT_FIND_DELAY_THRESHOLD_UTF16 {
        return false;
    }
    prev_query.is_none_or(|(prev_text, prev_case)| prev_text != query || *prev_case != match_case)
}

/// Chromium emits an interim `(count > 0, active_match_ordinal = 0, final_update = false)`
/// notification fractions of a millisecond before activating match #1. Suppressing it avoids a
/// transient `0/1` flash in the counter badge.
pub(crate) const fn should_emit_find_result(total: usize, active: usize, is_final: bool) -> bool {
    !(total > 0 && active == 0 && !is_final)
}

/// Minimum interval between consecutive find step requests (`F3`/`Enter`) for hybrid smooth
/// scrolling; rapid key-repeat faster than this snaps instantly so holding `F3`/`Enter` never
/// stalls on restarted ease-in curves.
pub(crate) const FIND_SMOOTH_SCROLL_MIN_STEP_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(90);

pub(crate) fn should_use_smooth_find_scroll(
    animations_enabled: bool,
    find_next: bool,
    prev_step_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> bool {
    if !animations_enabled || !find_next {
        return false;
    }
    prev_step_at.is_none_or(|prev| {
        now.saturating_duration_since(prev) >= FIND_SMOOTH_SCROLL_MIN_STEP_INTERVAL
    })
}

pub(crate) fn should_scroll_find_match(
    last_scrolled: Option<(i32, usize)>,
    identifier: i32,
    active_match_ordinal: usize,
    has_rect: bool,
) -> bool {
    active_match_ordinal > 0
        && has_rect
        && last_scrolled != Some((identifier, active_match_ordinal))
}

pub(crate) fn build_scroll_active_find_match_script(
    rect: (i32, i32, i32, i32),
    zoom_factor: f64,
    allow_smooth: bool,
) -> String {
    let rx = f64::from(rect.0) / zoom_factor;
    let ry = f64::from(rect.1) / zoom_factor;
    let rw = f64::from(rect.2) / zoom_factor;
    let rh = f64::from(rect.3) / zoom_factor;
    let smooth_flag = if allow_smooth { "true" } else { "false" };
    format!(
        "(function(rx,ry,rw,rh,allowSmooth){{\
            var vh=window.innerHeight,vw=window.innerWidth;\
            if(!(vh>0&&vw>0))return;\
            var my=Math.min(48,vh*0.12),mx=Math.min(32,vw*0.1);\
            var dy=(ry<my||ry+rh>vh-my)?((ry+rh*0.5)-(vh*0.5)):0;\
            var dx=(rx<mx||rx+rw>vw-mx)?((rx+rw*0.5)-(vw*0.5)):0;\
            if(dx!==0||dy!==0){{\
                var smooth=allowSmooth&&Math.abs(dy)<=vh*1.5&&Math.abs(dx)<=vw*1.5;\
                window.scrollBy({{left:dx,top:dy,behavior:smooth?'smooth':'instant'}});\
            }}\
        }})({rx:.2},{ry:.2},{rw:.2},{rh:.2},{smooth_flag});"
    )
}

/// Workaround for `chromiumembedded/cef#4372` in Chromium/CEF M158 where `CefBrowserHostBase::Find`
/// accidentally binds `scroll_to_match = false` in `FindTabHelper::StartFinding`. Uses the exact
/// viewport-relative `selection_rect` (in DIPs) reported by Blink's `TextFinder` and converts it to
/// CSS pixels using the browser's current zoom factor. Becomes an automatic no-op whenever the
/// active match is already inside the visible viewport (including after CEF fixes `#4372`).
fn scroll_active_find_match_into_view(
    browser: &Browser,
    rect: (i32, i32, i32, i32),
    allow_smooth: bool,
) {
    let Some(main) = browser.main_frame() else {
        return;
    };
    if main.is_valid() == 0 {
        return;
    }
    let zoom_factor = browser
        .host()
        .map_or(1.0_f64, |host| 1.2_f64.powf(host.zoom_level()))
        .clamp(0.25, 5.0);
    let script = build_scroll_active_find_match_script(rect, zoom_factor, allow_smooth);
    let code = CefString::from(script.as_str());
    main.execute_java_script(Some(&code), None, 0);
}

wrap_find_handler! {
    struct VetraFindHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl FindHandler {
        fn on_find_result(
            &self,
            browser: Option<&mut Browser>,
            identifier: ::std::os::raw::c_int,
            count: ::std::os::raw::c_int,
            selection_rect: Option<&Rect>,
            active_match_ordinal: ::std::os::raw::c_int,
            final_update: ::std::os::raw::c_int,
        ) {
            let (total, active) = normalize_find_result_counts(count, active_match_ordinal);
            let rect = normalize_find_selection_rect(selection_rect);
            let is_final = final_update != 0;
            if !should_emit_find_result(total, active, is_final) {
                return;
            }
            let mut browser = browser;
            let (pushed, scroll_target) = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || !is_live_or_pending_tab(&state, self.tab_id)
                    || !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                {
                    (false, None)
                } else {
                    debug!(
                        tab_id = ?self.tab_id,
                        identifier,
                        raw_count = count,
                        raw_active = active_match_ordinal,
                        count = total,
                        active_match_ordinal = active,
                        selection_rect = ?rect,
                        final_update = is_final,
                        "CEF find result updated"
                    );
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::FindResult {
                            tab_id: self.tab_id,
                            count: total,
                            active_match_ordinal: active,
                            selection_rect: rect,
                            final_update: is_final,
                        },
                    );
                    let scroll_target = if should_scroll_find_match(
                        state.last_scrolled_find_match.get(&self.tab_id).copied(),
                        identifier,
                        active,
                        rect.is_some(),
                    ) && let Some(match_rect) = rect
                    {
                        state
                            .last_scrolled_find_match
                            .insert(self.tab_id, (identifier, active));
                        let allow_smooth = state
                            .find_scroll_smooth
                            .get(&self.tab_id)
                            .copied()
                            .unwrap_or(false);
                        Some((match_rect, allow_smooth))
                    } else {
                        None
                    };
                    (true, scroll_target)
                }
            };
            if pushed {
                if let Some((match_rect, allow_smooth)) = scroll_target
                    && let Some(b) = browser.as_deref()
                {
                    scroll_active_find_match_into_view(b, match_rect, allow_smooth);
                }
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> FindHandler {
    VetraFindHandler::new(tab_id, shared, pump_wake)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_result_counts_clamp_negative_and_zero_totals() {
        assert_eq!(normalize_find_result_counts(-1, 3), (0, 0));
        assert_eq!(normalize_find_result_counts(0, 1), (0, 0));
        assert_eq!(normalize_find_result_counts(5, -2), (5, 0));
        assert_eq!(normalize_find_result_counts(5, 9), (5, 5));
        assert_eq!(normalize_find_result_counts(5, 2), (5, 2));
    }

    #[test]
    fn find_selection_rect_ignores_empty_rects() {
        let empty = Rect {
            x: 10,
            y: 20,
            width: 0,
            height: 16,
        };
        let valid = Rect {
            x: 120,
            y: 44,
            width: 64,
            height: 18,
        };
        assert_eq!(normalize_find_selection_rect(None), None);
        assert_eq!(normalize_find_selection_rect(Some(&empty)), None);
        assert_eq!(
            normalize_find_selection_rect(Some(&valid)),
            Some((120, 44, 64, 18))
        );
    }

    #[test]
    fn short_find_delay_flush_only_runs_for_new_sessions_under_four_utf16_units() {
        assert!(should_flush_short_find_delay(None, "a", false, false));
        assert!(should_flush_short_find_delay(None, "alp", false, false));
        assert!(should_flush_short_find_delay(None, "ёлк", false, false));
        assert!(!should_flush_short_find_delay(None, "alph", false, false));
        assert!(!should_flush_short_find_delay(None, "ёлка", false, false));
        assert!(!should_flush_short_find_delay(None, "", false, false));

        let prev = ("al".to_string(), false);
        assert!(!should_flush_short_find_delay(
            Some(&prev),
            "al",
            false,
            false
        ));
        assert!(!should_flush_short_find_delay(
            Some(&prev),
            "al",
            false,
            true
        ));
        assert!(should_flush_short_find_delay(
            Some(&prev),
            "al",
            true,
            false
        ));
        assert!(should_flush_short_find_delay(
            Some(&prev),
            "alp",
            false,
            false
        ));
    }

    #[test]
    fn interim_zero_active_match_notification_is_suppressed() {
        assert!(!should_emit_find_result(1, 0, false));
        assert!(should_emit_find_result(1, 1, false));
        assert!(should_emit_find_result(0, 0, true));
        assert!(should_emit_find_result(1, 0, true));
        assert!(should_emit_find_result(42, 3, true));
    }

    #[test]
    fn drop_queued_find_results_only_removes_matching_tab_results() {
        let mut state = SharedState::new();
        let tab1 = TabId(1);
        let tab2 = TabId(2);
        state.push_event_for_tab(
            tab1,
            EngineEvent::FindResult {
                tab_id: tab1,
                count: 10,
                active_match_ordinal: 1,
                selection_rect: None,
                final_update: false,
            },
        );
        state.push_event_for_tab(
            tab1,
            EngineEvent::TitleChanged {
                tab_id: tab1,
                title: "Page".to_string(),
            },
        );
        state.push_event_for_tab(
            tab2,
            EngineEvent::FindResult {
                tab_id: tab2,
                count: 5,
                active_match_ordinal: 1,
                selection_rect: None,
                final_update: true,
            },
        );

        state.drop_queued_find_results_for_tab(tab1);
        assert_eq!(state.events.len(), 2);
        assert!(matches!(
            &state.events[0],
            EngineEvent::TitleChanged { tab_id, .. } if *tab_id == tab1
        ));
        assert!(matches!(
            &state.events[1],
            EngineEvent::FindResult { tab_id, .. } if *tab_id == tab2
        ));
    }

    #[test]
    fn smooth_find_scroll_only_enables_for_deliberate_steps_with_animations_on() {
        let now = std::time::Instant::now();
        let recent = now.checked_sub(std::time::Duration::from_millis(40));
        let spaced = now.checked_sub(std::time::Duration::from_millis(120));

        assert!(!should_use_smooth_find_scroll(false, true, None, now));
        assert!(!should_use_smooth_find_scroll(true, false, None, now));
        assert!(should_use_smooth_find_scroll(true, true, None, now));
        assert!(!should_use_smooth_find_scroll(true, true, recent, now));
        assert!(should_use_smooth_find_scroll(true, true, spaced, now));
    }

    #[test]
    fn scroll_find_match_deduplicates_by_identifier_and_active_ordinal() {
        assert!(should_scroll_find_match(None, 5, 2, true));
        assert!(!should_scroll_find_match(Some((5, 2)), 5, 2, true));
        assert!(should_scroll_find_match(Some((5, 2)), 6, 2, true));
        assert!(should_scroll_find_match(Some((5, 2)), 5, 3, true));
        assert!(!should_scroll_find_match(None, 5, 0, true));
        assert!(!should_scroll_find_match(None, 5, 2, false));
    }

    #[test]
    fn scroll_active_find_match_script_encodes_hybrid_smooth_threshold_and_zoom() {
        let smooth_js = build_scroll_active_find_match_script((120, 960, 48, 24), 1.5, true);
        assert!(smooth_js.contains("true);"));
        assert!(smooth_js.contains("Math.abs(dy)<=vh*1.5"));
        assert!(smooth_js.contains("80.00,640.00,32.00,16.00"));

        let instant_js = build_scroll_active_find_match_script((120, 960, 48, 24), 1.0, false);
        assert!(instant_js.contains("false);"));
    }
}
