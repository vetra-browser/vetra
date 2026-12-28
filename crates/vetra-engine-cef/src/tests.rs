use crate::app::resolve_permanent_scrollbar_disable_features;
use crate::engine::{cef_build_info, format_cef_display_name};
use crate::handlers::display::{normalize_favicon_candidates, record_downloaded_favicon};
use crate::handlers::keyboard::handle_pre_key_event;
use crate::handlers::media::{record_frame_media_playing, record_media_capture_change};
use crate::handlers::navigation::{RawNavigationEntry, split_navigation_history};
use crate::state::{
    EngineOp, SharedState, WindowVisibilityPlan, plan_window_visibility_sync,
    queue_ensure_tab_loaded, queue_stop_load, record_frame_before_browse, record_frame_load_end,
    record_frame_load_error, record_frame_load_start, record_fullscreen_mode_change,
    record_loading_state_change, should_defer_unload_close,
};
use cef::{KeyEvent, KeyEventType};
use std::collections::HashMap;
use std::sync::Mutex;
use vetra_core::TabId;
use vetra_engine::EngineEvent;

fn test_shared_state(shortcuts: &[&str]) -> Mutex<SharedState> {
    let mut state = SharedState::new();
    state.intercepted_shortcuts = shortcuts.iter().map(|s| (*s).to_string()).collect();
    Mutex::new(state)
}

#[test]
fn intercepts_registered_shortcuts_in_pre_key_event_and_passes_web_keys_through() {
    let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
    let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;

    let shared = test_shared_state(&["ctrl+b", "ctrl+shift+b", "ctrl+shift+r", "ctrl+f5", "f9"]);
    let tab = TabId(1);

    // Ctrl+B on RAWKEYDOWN -> intercepted (1) and queued once.
    let ctrl_b = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: i32::from(b'B'),
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_b), 1);

    // Held repeat of Ctrl+B -> still consumed (1), no duplicate event queued.
    let ctrl_b_repeat = KeyEvent {
        modifiers: ctrl_flag | repeat_flag,
        ..ctrl_b.clone()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_b_repeat), 1);

    // KEYUP of Ctrl+B -> not intercepted as a second trigger.
    let ctrl_b_up = KeyEvent {
        type_: KeyEventType::KEYUP,
        ..ctrl_b.clone()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_b_up), 0);

    // Ctrl+Shift+B -> intercepted (1).
    let ctrl_shift_b = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag | shift_flag,
        windows_key_code: i32::from(b'B'),
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_shift_b), 1);

    // Unregistered Ctrl+C -> passed through to web page (0) so copy keeps working.
    let ctrl_c = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: i32::from(b'C'),
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_c), 0);

    // Function key F9 (VK_F9 = 0x78) without modifiers -> intercepted (1).
    let f9 = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: 0,
        windows_key_code: 0x78,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &f9), 1);

    // Hard-reload defaults Ctrl+Shift+R (0x52) and Ctrl+F5 (0x74) -> intercepted (1).
    let ctrl_shift_r = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag | shift_flag,
        windows_key_code: i32::from(b'R'),
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_shift_r), 1);

    let ctrl_f5 = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0x74,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_f5), 1);

    let events = std::mem::take(&mut shared.lock().unwrap().events);
    assert_eq!(
        events,
        vec![
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+b".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+shift+b".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "f9".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+shift+r".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+f5".into(),
            },
        ]
    );
}

#[test]
fn intercepts_zoom_shortcuts_across_main_row_shifted_plus_and_numpad() {
    let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;

    let shared = test_shared_state(&["ctrl++", "ctrl+=", "ctrl+-", "ctrl+0"]);
    let tab = TabId(3);

    // Main row `=/+` (VK_OEM_PLUS = 0xBB) without Shift -> "ctrl+="
    let ctrl_eq = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0xBB,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_eq), 1);

    // Main row `=/+` (0xBB) WITH Shift -> normalized to "ctrl++"
    let ctrl_shift_eq = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag | shift_flag,
        windows_key_code: 0xBB,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_shift_eq), 1);

    // Numpad `+` (VK_ADD = 0x6B) -> "ctrl++"
    let ctrl_numpad_plus = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0x6B,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_numpad_plus), 1);

    // Main row `-` (VK_OEM_MINUS = 0xBD) and Numpad `-` (VK_SUBTRACT = 0x6D) -> "ctrl+-"
    let ctrl_minus = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0xBD,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_minus), 1);
    let ctrl_numpad_minus = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0x6D,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_numpad_minus), 1);

    // Main row `0` (0x30) and Numpad `0` (VK_NUMPAD0 = 0x60) -> "ctrl+0"
    let ctrl_zero = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0x30,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_zero), 1);
    let ctrl_numpad_zero = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: ctrl_flag,
        windows_key_code: 0x60,
        ..KeyEvent::default()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_numpad_zero), 1);

    let events = std::mem::take(&mut shared.lock().unwrap().events);
    assert_eq!(
        events,
        vec![
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+=".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl++".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl++".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+-".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+-".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+0".into(),
            },
            EngineEvent::HotkeyIntercepted {
                shortcut: "ctrl+0".into(),
            },
        ]
    );
}

#[test]
fn normalizes_favicon_candidates_and_rejects_stale_or_unloaded_favicon_downloads() {
    let candidates = normalize_favicon_candidates(vec![
        "  ".to_string(),
        "https://site.test/favicon.svg".to_string(),
        "https://site.test/favicon.svg ".to_string(),
        "https://site.test/favicon.ico".to_string(),
    ]);
    assert_eq!(
        candidates,
        vec![
            "https://site.test/favicon.svg".to_string(),
            "https://site.test/favicon.ico".to_string(),
        ]
    );

    let shared = test_shared_state(&[]);
    let tab = TabId(7);
    {
        let mut st = shared.lock().unwrap();
        st.pending_creates.insert(tab);
        st.favicon_generations.insert(tab, 2);
    }

    // Stale generation 1 from previous navigation must be ignored.
    assert!(!record_downloaded_favicon(&shared, tab, 1, vec![1, 2, 3]));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // Matching generation 2 while tab is live queues FaviconChanged.
    assert!(record_downloaded_favicon(&shared, tab, 2, vec![8, 9]));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::FaviconChanged {
            tab_id: tab,
            png_bytes: Some(vec![8, 9]),
        }]
    );

    // Once tab is closed/unloaded from CEF state, in-flight callbacks are dropped cleanly.
    {
        let mut st = shared.lock().unwrap();
        st.pending_creates.remove(&tab);
    }
    assert!(!record_downloaded_favicon(&shared, tab, 2, vec![4, 5]));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );
}

#[test]
fn standalone_favicon_fetch_validates_image_magic_retries_fallbacks_and_isolates_anonymous_mode() {
    use crate::handlers::favicon_fetch::{
        StandaloneFaviconAttemptOutcome, complete_standalone_favicon_attempt,
        looks_like_supported_favicon_bytes,
    };
    use vetra_engine::EngineHostId;

    assert!(looks_like_supported_favicon_bytes(
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"
    ));
    assert!(looks_like_supported_favicon_bytes(
        b"\x00\x00\x01\x00\x01\x00\x20\x20"
    ));
    assert!(looks_like_supported_favicon_bytes(
        b"RIFF\x24\x00\x00\x00WEBPVP8 "
    ));
    assert!(looks_like_supported_favicon_bytes(
        b"  <?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"
    ));
    assert!(!looks_like_supported_favicon_bytes(b""));
    assert!(!looks_like_supported_favicon_bytes(
        b"<!DOCTYPE html><html><body>404</body></html>"
    ));

    let shared = test_shared_state(&[]);
    let reg_host = EngineHostId(1);
    let anon_host = EngineHostId(2);
    {
        let mut st = shared.lock().unwrap();
        st.hosts.entry(reg_host).or_default().is_anonymous = false;
        st.hosts.entry(anon_host).or_default().is_anonymous = true;
    }

    // HTML body with HTTP 200 falls back to the next candidate URL instead of polluting cache.
    let retry = complete_standalone_favicon_attempt(
        &shared,
        false,
        "https://www.google.com/",
        true,
        200,
        b"<html>not an icon</html>".to_vec(),
        vec!["https://www.google.com/favicon.ico".to_string()],
    );
    assert_eq!(
        retry,
        StandaloneFaviconAttemptOutcome::RetryNext(vec![
            "https://www.google.com/favicon.ico".to_string()
        ])
    );

    // Valid ICO bytes deliver StandaloneFaviconFetched only to non-anonymous hosts.
    let ico_bytes = b"\x00\x00\x01\x00\x01\x00\x20\x20\x00\x00\x01\x00\x20\x00".to_vec();
    let delivered = complete_standalone_favicon_attempt(
        &shared,
        false,
        "https://www.google.com/",
        true,
        200,
        ico_bytes.clone(),
        Vec::new(),
    );
    assert_eq!(delivered, StandaloneFaviconAttemptOutcome::Delivered);
    {
        let mut st = shared.lock().unwrap();
        assert_eq!(
            std::mem::take(&mut st.hosts.get_mut(&reg_host).unwrap().events),
            vec![EngineEvent::StandaloneFaviconFetched {
                cache_url: "https://www.google.com/".to_string(),
                image_bytes: Some(ico_bytes),
            }]
        );
        assert_eq!(
            st.hosts.get(&anon_host).unwrap().events,
            [] as [vetra_engine::EngineEvent; 0]
        );
    }
}

#[test]
fn search_suggestions_fetch_delivers_only_to_matching_host_and_respects_anonymous_flag() {
    use crate::handlers::search_suggest::complete_search_suggestions_request;
    use vetra_engine::EngineHostId;

    let shared = test_shared_state(&[]);
    let reg_host = EngineHostId(10);
    let anon_host = EngineHostId(11);
    {
        let mut st = shared.lock().unwrap();
        st.hosts.entry(reg_host).or_default().is_anonymous = false;
        st.hosts.entry(anon_host).or_default().is_anonymous = true;
    }

    let payload = br#"["rust",["rust lang","rust book"]]"#.to_vec();
    assert!(complete_search_suggestions_request(
        &shared,
        reg_host,
        42,
        false,
        true,
        200,
        payload.clone(),
    ));
    // Mismatched anonymity is dropped cleanly.
    assert!(!complete_search_suggestions_request(
        &shared,
        anon_host,
        43,
        false,
        true,
        200,
        payload.clone(),
    ));
    // Non-2xx status delivers `body: None` to the target host.
    assert!(complete_search_suggestions_request(
        &shared,
        anon_host,
        44,
        true,
        true,
        503,
        b"unavailable".to_vec(),
    ));

    {
        let mut st = shared.lock().unwrap();
        assert_eq!(
            std::mem::take(&mut st.hosts.get_mut(&reg_host).unwrap().events),
            vec![EngineEvent::SearchSuggestionsFetched {
                request_id: 42,
                body: Some(payload),
            }]
        );
        assert_eq!(
            std::mem::take(&mut st.hosts.get_mut(&anon_host).unwrap().events),
            vec![EngineEvent::SearchSuggestionsFetched {
                request_id: 44,
                body: None,
            }]
        );
    }
}

#[test]
fn queues_initial_loading_state_on_new_tab_and_drops_stale_loading_callbacks_after_unload() {
    let shared = test_shared_state(&[]);
    let tab = TabId(11);

    // First creation immediately signals `is_loading: true` so the tab spinner starts on frame 1.
    assert!(queue_ensure_tab_loaded(&shared, tab, "https://example.com"));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
        }]
    );

    // Repeated ensure_tab_loaded while already pending/live must not re-emit spurious `is_loading: true`.
    assert!(!queue_ensure_tab_loaded(
        &shared,
        tab,
        "https://example.com"
    ));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // Live load completion is recorded normally.
    assert!(record_loading_state_change(
        &shared, tab, false, true, false
    ));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: false,
            can_go_back: true,
            can_go_forward: false,
        }]
    );

    // After unload removes tab from pending_creates/browsers, late CEF callbacks must be dropped.
    {
        let mut st = shared.lock().unwrap();
        st.pending_creates.remove(&tab);
    }
    assert!(!record_loading_state_change(
        &shared, tab, true, false, false
    ));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );
}

#[test]
fn stop_load_clears_loading_state_and_queues_op_only_for_live_or_pending_tabs() {
    let shared = test_shared_state(&[]);
    let tab = TabId(42);

    // Unknown / unloaded tab is ignored.
    assert!(!queue_stop_load(&shared, tab));
    assert!(shared.lock().unwrap().pending_ops.is_empty());
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // Pending tab loading -> Stop clears `is_loading`, emits transition, and queues StopLoad.
    assert!(queue_ensure_tab_loaded(&shared, tab, "https://example.com"));
    shared.lock().unwrap().events.clear();
    shared.lock().unwrap().pending_ops.clear();

    assert!(queue_stop_load(&shared, tab));
    {
        let mut st = shared.lock().unwrap();
        assert_eq!(
            std::mem::take(&mut st.events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: false,
                can_go_back: false,
                can_go_forward: false,
            }]
        );
        assert!(matches!(
            st.pending_ops.as_slice(),
            [EngineOp::StopLoad { tab_id }] if *tab_id == tab
        ));
    }

    // Subsequent aborted-load callback after Stop does not emit a duplicate idle event.
    assert!(!record_frame_load_error(&shared, tab, true, None));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );
}

#[test]
fn ignores_subframe_loading_bursts_while_tracking_main_frame_and_history_flags() {
    let shared = test_shared_state(&[]);
    let tab = TabId(12);

    // 1. Initial main-frame load starts immediately on tab creation.
    assert!(queue_ensure_tab_loaded(
        &shared,
        tab,
        "https://www.twitch.tv"
    ));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
        }]
    );

    // Browser-wide OnLoadingStateChange(true), main-frame OnBeforeBrowse, and OnLoadStart
    // keep `is_loading: true` without emitting duplicate events.
    assert!(!record_loading_state_change(
        &shared, tab, true, false, false
    ));
    assert!(!record_frame_before_browse(
        &shared,
        tab,
        true,
        Some((false, false))
    ));
    assert!(!record_frame_load_start(
        &shared,
        tab,
        true,
        Some((false, false))
    ));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // Main frame finishes (`OnLoadEnd`) while a slow initial subframe is still open ->
    // tab spinner stops immediately without waiting for subframes.
    assert!(record_frame_load_end(
        &shared,
        tab,
        true,
        Some((false, false))
    ));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
        }]
    );

    // 2. Post-hydration SPA mounts a dynamic `<iframe>` (like Twitch auth/telemetry iframes):
    // CEF fires `OnLoadingStateChange(true)`, subframe `OnBeforeBrowse` (`is_main = false`),
    // subframe `OnLoadStart`, subframe `OnLoadEnd`, and `OnLoadingStateChange(false)`.
    // None of these may re-enable `is_loading: true`!
    assert!(!record_loading_state_change(
        &shared, tab, true, false, false
    ));
    assert!(!record_frame_before_browse(
        &shared,
        tab,
        false,
        Some((false, false))
    ));
    assert!(!record_frame_load_start(
        &shared,
        tab,
        false,
        Some((false, false))
    ));
    assert!(!record_frame_load_end(
        &shared,
        tab,
        false,
        Some((false, false))
    ));
    assert!(!record_loading_state_change(
        &shared, tab, false, false, false
    ));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // If an iframe or SPA `history.pushState` updates `can_go_back = true` while a subframe
    // is loading, history capability still updates with `is_loading: false`.
    assert!(record_loading_state_change(&shared, tab, true, true, false));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: false,
            can_go_back: true,
            can_go_forward: false,
        }]
    );
    assert!(!record_loading_state_change(
        &shared, tab, false, true, false
    ));

    // 3. User clicks a real top-level link (`OnBeforeBrowse` with `is_main = true`) ->
    // spinner turns on immediately before commit.
    assert!(record_frame_before_browse(
        &shared,
        tab,
        true,
        Some((true, false))
    ));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: true,
            can_go_back: true,
            can_go_forward: false,
        }]
    );

    // Overlapping navigation: if previous document fires `OnLoadEnd` before the new pending
    // main-frame navigation commits, spinner must stay `true` without a 1-frame drop.
    assert!(!record_frame_load_end(
        &shared,
        tab,
        true,
        Some((true, false))
    ));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // Pre-commit abort/failure (`OnLoadError` on main frame) clears pending state cleanly.
    assert!(record_frame_load_error(
        &shared,
        tab,
        true,
        Some((true, false))
    ));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::LoadingStateChanged {
            tab_id: tab,
            is_loading: false,
            can_go_back: true,
            can_go_forward: false,
        }]
    );
}

#[test]
fn tracks_html5_fullscreen_state_and_intercepts_escape_only_while_fullscreen() {
    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
    let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;
    let shared = test_shared_state(&["f11"]);
    let tab = TabId(5);
    shared.lock().unwrap().pending_creates.insert(tab);

    let esc_down = KeyEvent {
        type_: KeyEventType::RAWKEYDOWN,
        modifiers: 0,
        windows_key_code: 0x1B,
        ..KeyEvent::default()
    };

    // Outside fullscreen, Escape passes straight through to the web page (0).
    assert_eq!(handle_pre_key_event(&shared, tab, &esc_down), 0);
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );

    // Entering HTML5 fullscreen emits FullscreenChanged(true) once.
    assert!(record_fullscreen_mode_change(&shared, tab, true));
    assert!(!record_fullscreen_mode_change(&shared, tab, true));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::FullscreenChanged {
            tab_id: tab,
            fullscreen: true,
        }]
    );

    // While fullscreen, unmodified Escape is intercepted (1) in Alloy mode and deduplicated.
    assert_eq!(handle_pre_key_event(&shared, tab, &esc_down), 1);
    let esc_repeat = KeyEvent {
        modifiers: repeat_flag,
        ..esc_down.clone()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &esc_repeat), 1);
    let esc_up = KeyEvent {
        type_: KeyEventType::KEYUP,
        ..esc_down.clone()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &esc_up), 0);
    let shift_esc = KeyEvent {
        modifiers: shift_flag,
        ..esc_down.clone()
    };
    assert_eq!(handle_pre_key_event(&shared, tab, &shift_esc), 0);

    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::FullscreenExitRequested { tab_id: tab }]
    );

    // Exiting HTML5 fullscreen emits FullscreenChanged(false), and Escape passes through again.
    assert!(record_fullscreen_mode_change(&shared, tab, false));
    assert_eq!(
        std::mem::take(&mut shared.lock().unwrap().events),
        vec![EngineEvent::FullscreenChanged {
            tab_id: tab,
            fullscreen: false,
        }]
    );
    assert_eq!(handle_pre_key_event(&shared, tab, &esc_down), 0);

    // Closed/unloaded tabs ignore late fullscreen callbacks.
    shared.lock().unwrap().pending_creates.remove(&tab);
    assert!(!record_fullscreen_mode_change(&shared, tab, true));
    assert_eq!(
        shared.lock().unwrap().events,
        [] as [vetra_engine::EngineEvent; 0]
    );
}

#[test]
fn cef_build_info_exposes_pinned_cef_and_chromium_versions_and_audited_source_repo() {
    assert_eq!(
        format_cef_display_name("158.0.7+g8900448+chromium-158.0.8127.108"),
        "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)"
    );
    assert_eq!(format_cef_display_name("158.0.7"), "CEF 158.0.7");

    let info = cef_build_info();
    assert!(
        info.display_name.starts_with("CEF ") && info.display_name.contains("(Chromium "),
        "expected formatted CEF + Chromium version, got {:?}",
        info.display_name
    );
    assert_eq!(
        info.source_label.as_deref(),
        Some("github.com/vetra-browser/cef-builds")
    );
    assert_eq!(
        info.source_url.as_deref(),
        Some("https://github.com/vetra-browser/cef-builds")
    );
}

#[test]
fn permanent_scrollbar_disables_overlay_feature_without_overwriting_existing_flags_or_explicit_enables()
 {
    assert_eq!(
        resolve_permanent_scrollbar_disable_features("", ""),
        Some("OverlayScrollbar".to_string())
    );
    assert_eq!(
        resolve_permanent_scrollbar_disable_features("", "BackForwardCache, Foo"),
        Some("BackForwardCache,Foo,OverlayScrollbar".to_string())
    );
    assert_eq!(
        resolve_permanent_scrollbar_disable_features("", "OverlayScrollbar"),
        None
    );
    assert_eq!(
        resolve_permanent_scrollbar_disable_features("Foo,OverlayScrollbar:mode/overlay,Bar", ""),
        None
    );
    assert_eq!(
        resolve_permanent_scrollbar_disable_features("Foo", "Bar,OverlayScrollbar"),
        None
    );
}

#[test]
fn overlaps_live_tab_switch_with_z_ordered_grace_and_hides_immediately_for_internal_or_new_tabs() {
    let t0 = std::time::Instant::now();
    let grace = std::time::Duration::from_millis(120);
    let mut pending = HashMap::new();
    let tab_a = TabId(1);
    let tab_b = TabId(2);
    let tab_c = TabId(3);

    // 1. Initial single live visible tab: shown at HWND_TOP, nothing underneath or hidden.
    let p = plan_window_visibility_sync(Some(tab_a), &[(tab_a, true)], &mut pending, t0, grace);
    assert_eq!(
        p,
        WindowVisibilityPlan {
            show_top: Some(tab_a),
            keep_underneath: Vec::new(),
            hide_now: Vec::new(),
            next_wakeup_after: None,
        }
    );

    // 2. Switch from visible Tab A to hidden live Tab B: Tab B rises to HWND_TOP immediately,
    //    while Tab A stays visible underneath for `grace` so Viz can commit Tab B's DComp frame.
    let p = plan_window_visibility_sync(
        Some(tab_b),
        &[(tab_a, true), (tab_b, false)],
        &mut pending,
        t0,
        grace,
    );
    assert_eq!(
        p,
        WindowVisibilityPlan {
            show_top: Some(tab_b),
            keep_underneath: vec![tab_a],
            hide_now: Vec::new(),
            next_wakeup_after: Some(grace),
        }
    );

    // 3. Mid-grace resize/sync at +40ms (both HWNDs now visible): Tab A stays underneath with 80ms left.
    let t40 = t0 + std::time::Duration::from_millis(40);
    let p = plan_window_visibility_sync(
        Some(tab_b),
        &[(tab_a, true), (tab_b, true)],
        &mut pending,
        t40,
        grace,
    );
    assert_eq!(
        p,
        WindowVisibilityPlan {
            show_top: Some(tab_b),
            keep_underneath: vec![tab_a],
            hide_now: Vec::new(),
            next_wakeup_after: Some(std::time::Duration::from_millis(80)),
        }
    );

    // 4. Rapid chain switch to hidden Tab C at +50ms: Tab C moves to HWND_TOP and refreshes
    //    the overlap deadline for both Tab A and Tab B so neither blinks out early.
    let t50 = t0 + std::time::Duration::from_millis(50);
    let p = plan_window_visibility_sync(
        Some(tab_c),
        &[(tab_a, true), (tab_b, true), (tab_c, false)],
        &mut pending,
        t50,
        grace,
    );
    assert_eq!(p.show_top, Some(tab_c));
    assert_eq!(p.keep_underneath, vec![tab_a, tab_b]);
    assert_eq!(p.hide_now, [] as [vetra_core::TabId; 0]);
    assert_eq!(p.next_wakeup_after, Some(grace));

    // 5. Once grace expires at +170ms, both background tabs hide cleanly.
    let t170 = t50 + grace;
    let p = plan_window_visibility_sync(
        Some(tab_c),
        &[(tab_a, true), (tab_b, true), (tab_c, true)],
        &mut pending,
        t170,
        grace,
    );
    assert_eq!(
        p,
        WindowVisibilityPlan {
            show_top: Some(tab_c),
            keep_underneath: Vec::new(),
            hide_now: vec![tab_a, tab_b],
            next_wakeup_after: None,
        }
    );
    assert!(pending.is_empty());

    // 6. Switching to an internal `vetra://` page (`active_tab = None`) or a brand-new tab
    //    not yet in `live_tabs` hides all visible CEF HWNDs immediately (0ms).
    let _ = plan_window_visibility_sync(
        Some(tab_a),
        &[(tab_a, false), (tab_c, true)],
        &mut pending,
        t170,
        grace,
    );
    assert!(!pending.is_empty());
    let p_internal = plan_window_visibility_sync(
        None,
        &[(tab_a, true), (tab_c, true)],
        &mut pending,
        t170 + std::time::Duration::from_millis(10),
        grace,
    );
    assert_eq!(
        p_internal,
        WindowVisibilityPlan {
            show_top: None,
            keep_underneath: Vec::new(),
            hide_now: vec![tab_a, tab_c],
            next_wakeup_after: None,
        }
    );
    assert!(pending.is_empty());

    let p_new_tab =
        plan_window_visibility_sync(Some(TabId(99)), &[(tab_a, true)], &mut pending, t170, grace);
    assert_eq!(
        p_new_tab,
        WindowVisibilityPlan {
            show_top: None,
            keep_underneath: Vec::new(),
            hide_now: vec![tab_a],
            next_wakeup_after: None,
        }
    );
}

#[test]
fn defers_unload_close_only_when_replacing_visible_tab_with_live_browser() {
    let closing = TabId(1);
    let other_live = TabId(2);

    // Visible closing tab replaced by another live browser: defer close so the closing HWND
    // backs the viewport during the 120ms overlap handoff.
    assert!(should_defer_unload_close(
        false,
        closing,
        true,
        Some(other_live),
        true,
    ));

    // Shutting down, hidden tab, closing to internal (`None`), closing to self, or switching
    // to an unloaded/brand-new tab without a browser: close immediately.
    assert!(!should_defer_unload_close(
        true,
        closing,
        true,
        Some(other_live),
        true,
    ));
    assert!(!should_defer_unload_close(
        false,
        closing,
        false,
        Some(other_live),
        true,
    ));
    assert!(!should_defer_unload_close(
        false, closing, true, None, false
    ));
    assert!(!should_defer_unload_close(
        false,
        closing,
        true,
        Some(closing),
        true,
    ));
    assert!(!should_defer_unload_close(
        false,
        closing,
        true,
        Some(other_live),
        false,
    ));
}

#[test]
fn splits_navigation_history_nearest_first_with_signed_deltas() {
    let raw = vec![
        RawNavigationEntry {
            index: 0,
            is_current: false,
            url: "https://a.example".to_string(),
            title: "Page A".to_string(),
        },
        RawNavigationEntry {
            index: 1,
            is_current: false,
            url: "https://b.example".to_string(),
            title: "   ".to_string(),
        },
        RawNavigationEntry {
            index: 2,
            is_current: true,
            url: "https://c.example".to_string(),
            title: "Page C".to_string(),
        },
        RawNavigationEntry {
            index: 3,
            is_current: false,
            url: "https://d.example".to_string(),
            title: "Page D".to_string(),
        },
        RawNavigationEntry {
            index: 4,
            is_current: false,
            url: "https://e.example".to_string(),
            title: "Page E".to_string(),
        },
    ];
    let (back, current, forward) = split_navigation_history(raw);
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].delta, -1);
    assert_eq!(back[0].title, "https://b.example");
    assert_eq!(back[1].delta, -2);
    assert_eq!(back[1].title, "Page A");
    assert_eq!(current.unwrap().delta, 0);

    assert_eq!(forward.len(), 2);
    assert_eq!(forward[0].delta, 1);
    assert_eq!(forward[0].title, "Page D");
    assert_eq!(forward[1].delta, 2);
    assert_eq!(forward[1].title, "Page E");

    let (empty_back, empty_cur, empty_fwd) = split_navigation_history(vec![RawNavigationEntry {
        index: 0,
        is_current: false,
        url: "https://only.example".to_string(),
        title: "Only".to_string(),
    }]);
    assert_eq!(empty_back, [] as [vetra_engine::NavigationHistoryEntry; 0]);
    assert!(empty_cur.is_none());
    assert_eq!(empty_fwd, [] as [vetra_engine::NavigationHistoryEntry; 0]);
}

#[test]
fn ensure_tab_loaded_with_empty_url_does_not_emit_loading_state() {
    let shared = Mutex::new(SharedState::new());
    let tab_id = TabId(42);
    assert!(queue_ensure_tab_loaded(&shared, tab_id, ""));
    let mut state = shared.lock().unwrap();
    let tracker = state.tab_loads.get(&tab_id).expect("tracker inserted");
    assert!(!tracker.pending_main_commit);
    let drained = std::mem::take(&mut state.events);
    assert!(
        drained.is_empty(),
        "empty initial URL must not emit stuck loading=true event, got {drained:?}"
    );
}

#[test]
fn media_playback_aggregates_frames_and_capture_and_resets_on_main_frame_navigation() {
    let shared = Mutex::new(SharedState::new());
    let tab_id = TabId(7);
    assert!(queue_ensure_tab_loaded(
        &shared,
        tab_id,
        "https://video.example"
    ));
    shared
        .lock()
        .unwrap()
        .hosts
        .get_mut(&vetra_engine::EngineHostId(0));

    let drain_media = |shared: &Mutex<SharedState>| -> Vec<(bool, bool)> {
        let mut st = shared.lock().unwrap();
        let mut out = Vec::new();
        for ev in st.events.drain(..) {
            if let EngineEvent::MediaPlaybackChanged {
                tab_id: id,
                is_playing,
                is_audible,
            } = ev
            {
                assert_eq!(id, tab_id);
                out.push((is_playing, is_audible));
            }
        }
        out
    };

    // Silent video frame starts playing (`playing=true, audible=false`) -> emits `(true, false)`.
    assert!(crate::handlers::media::record_frame_media_state(
        &shared,
        tab_id,
        "frame-main",
        true,
        false
    ));
    assert_eq!(drain_media(&shared), vec![(true, false)]);

    // Subframe starts playing audible audio -> emits `(true, true)`.
    assert!(crate::handlers::media::record_frame_media_state(
        &shared,
        tab_id,
        "frame-sub",
        true,
        true
    ));
    assert_eq!(drain_media(&shared), vec![(true, true)]);

    // Main silent frame pauses while audible subframe still plays -> stays `(true, true)`.
    assert!(!crate::handlers::media::record_frame_media_state(
        &shared,
        tab_id,
        "frame-main",
        false,
        false
    ));
    assert_eq!(drain_media(&shared), [] as [(bool, bool); 0]);

    // Mic/camera capture becomes active before audible subframe stops -> transitions `(true, true)` -> `(true, false)`.
    assert!(!record_media_capture_change(&shared, tab_id, true));
    assert!(crate::handlers::media::record_frame_media_state(
        &shared,
        tab_id,
        "frame-sub",
        false,
        false
    ));
    assert_eq!(drain_media(&shared), vec![(true, false)]);

    // Capture ends -> emits `(false, false)`!
    assert!(record_media_capture_change(&shared, tab_id, false));
    assert_eq!(drain_media(&shared), vec![(false, false)]);

    // Audible frame starts playing again, then main-frame navigation starts -> clears both!
    assert!(record_frame_media_playing(
        &shared,
        tab_id,
        "frame-main",
        true
    ));
    assert_eq!(drain_media(&shared), vec![(true, true)]);
    let _ = record_frame_load_start(&shared, tab_id, true, Some((false, false)));
    assert_eq!(drain_media(&shared), vec![(false, false)]);
}

#[test]
fn handles_open_url_from_tab_dispositions_and_blocks_ungestured_or_unsafe_schemes() {
    use crate::handlers::request::handle_open_url_from_tab;
    use cef::WindowOpenDisposition;
    use vetra_engine::{EngineHostId, OpenTabDisposition};

    let shared = Mutex::new(SharedState::new());
    let tab_id = TabId(3);
    assert!(queue_ensure_tab_loaded(
        &shared,
        tab_id,
        "https://news.example"
    ));

    // Middle-click / Ctrl+Click -> cancels current-tab navigation (1) and emits BackgroundTab.
    assert_eq!(
        handle_open_url_from_tab(
            &shared,
            tab_id,
            "https://news.example/item-1",
            WindowOpenDisposition::NEW_BACKGROUND_TAB,
            true,
        ),
        1
    );
    // Shift+Middle-click / Ctrl+Shift+Click -> cancels (1) and emits ForegroundTab.
    assert_eq!(
        handle_open_url_from_tab(
            &shared,
            tab_id,
            "https://news.example/item-2",
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
            true,
        ),
        1
    );
    // Shift+Click -> cancels (1) and emits NewWindow.
    assert_eq!(
        handle_open_url_from_tab(
            &shared,
            tab_id,
            "https://news.example/item-3",
            WindowOpenDisposition::NEW_WINDOW,
            true,
        ),
        1
    );
    // Renderer-initiated current-tab navigation -> returns 0 so normal navigation proceeds.
    assert_eq!(
        handle_open_url_from_tab(
            &shared,
            tab_id,
            "https://news.example/same-tab",
            WindowOpenDisposition::CURRENT_TAB,
            true,
        ),
        0
    );

    // Missing user gesture -> blocked (1), zero events emitted.
    for disp in [
        WindowOpenDisposition::NEW_BACKGROUND_TAB,
        WindowOpenDisposition::NEW_FOREGROUND_TAB,
        WindowOpenDisposition::NEW_WINDOW,
    ] {
        assert_eq!(
            handle_open_url_from_tab(&shared, tab_id, "https://spam.example", disp, false),
            1
        );
    }

    // Unsafe / internal / empty schemes -> blocked (1), zero events emitted.
    for bad_url in [
        "",
        "   ",
        "javascript:alert(1)",
        "vetra://settings",
        "file:///C:/Windows/win.ini",
        "chrome://version",
        "devtools://devtools/bundled/inspector.html",
    ] {
        assert_eq!(
            handle_open_url_from_tab(
                &shared,
                tab_id,
                bad_url,
                WindowOpenDisposition::NEW_BACKGROUND_TAB,
                true,
            ),
            1,
            "expected unsafe scheme {bad_url:?} to be cancelled"
        );
    }

    let host_events: Vec<EngineEvent> = shared
        .lock()
        .unwrap()
        .hosts
        .get_mut(&EngineHostId(0))
        .map(|h| {
            h.events
                .drain(..)
                .filter(|ev| matches!(ev, EngineEvent::OpenUrlFromTab { .. }))
                .collect()
        })
        .unwrap_or_default();
    let global_open_events: Vec<EngineEvent> = shared
        .lock()
        .unwrap()
        .events
        .drain(..)
        .filter(|ev| matches!(ev, EngineEvent::OpenUrlFromTab { .. }))
        .collect();
    let mut emitted = host_events;
    emitted.extend(global_open_events);

    assert_eq!(
        emitted,
        vec![
            EngineEvent::OpenUrlFromTab {
                source_tab_id: tab_id,
                url: "https://news.example/item-1".to_string(),
                disposition: OpenTabDisposition::BackgroundTab,
                gesture: Some(vetra_core::LinkClickGesture::MiddleClick),
            },
            EngineEvent::OpenUrlFromTab {
                source_tab_id: tab_id,
                url: "https://news.example/item-2".to_string(),
                disposition: OpenTabDisposition::ForegroundTab,
                gesture: Some(vetra_core::LinkClickGesture::CtrlShiftClick),
            },
            EngineEvent::OpenUrlFromTab {
                source_tab_id: tab_id,
                url: "https://news.example/item-3".to_string(),
                disposition: OpenTabDisposition::NewWindow,
                gesture: Some(vetra_core::LinkClickGesture::ShiftClick),
            },
        ]
    );
}

#[test]
fn classifies_link_gestures_across_open_url_and_popup_handlers_including_shift_click_on_target_blank()
 {
    use crate::handlers::life_span::classify_popup_request_with_gesture;
    use crate::handlers::request::classify_open_url_trigger;
    use crate::win32::RecordedMouseGesture;
    use cef::{PopupFeatures, WindowOpenDisposition};
    use vetra_core::LinkClickGesture;
    use vetra_engine::OpenTabDisposition;

    let plain_left = RecordedMouseGesture {
        is_middle: false,
        ctrl: false,
        shift: false,
    };
    let middle = RecordedMouseGesture {
        is_middle: true,
        ctrl: false,
        shift: false,
    };
    let shift_middle = RecordedMouseGesture {
        is_middle: true,
        ctrl: false,
        shift: true,
    };
    let ctrl_left = RecordedMouseGesture {
        is_middle: false,
        ctrl: true,
        shift: false,
    };
    let shift_left = RecordedMouseGesture {
        is_middle: false,
        ctrl: false,
        shift: true,
    };
    let ctrl_shift_left = RecordedMouseGesture {
        is_middle: false,
        ctrl: true,
        shift: true,
    };

    // Regular <a href> via on_open_urlfrom_tab distinguishes all 5 gestures.
    assert_eq!(
        classify_open_url_trigger(WindowOpenDisposition::NEW_BACKGROUND_TAB, Some(middle)),
        Some((
            OpenTabDisposition::BackgroundTab,
            LinkClickGesture::MiddleClick
        ))
    );
    assert_eq!(
        classify_open_url_trigger(WindowOpenDisposition::NEW_BACKGROUND_TAB, Some(ctrl_left)),
        Some((
            OpenTabDisposition::BackgroundTab,
            LinkClickGesture::CtrlClick
        ))
    );
    assert_eq!(
        classify_open_url_trigger(
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
            Some(shift_middle),
        ),
        Some((
            OpenTabDisposition::ForegroundTab,
            LinkClickGesture::ShiftMiddleClick
        ))
    );
    assert_eq!(
        classify_open_url_trigger(
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
            Some(ctrl_shift_left),
        ),
        Some((
            OpenTabDisposition::ForegroundTab,
            LinkClickGesture::CtrlShiftClick
        ))
    );
    assert_eq!(
        classify_open_url_trigger(WindowOpenDisposition::NEW_WINDOW, Some(shift_left)),
        Some((OpenTabDisposition::NewWindow, LinkClickGesture::ShiftClick))
    );

    // <a target="_blank"> via on_before_popup:
    // 1) Unmodified left-click (or keyboard Enter without mouse gesture) keeps gesture = None
    //    so remapping Ctrl+Shift+Click or Shift+Middle-click never hijacks plain target="_blank".
    assert_eq!(
        classify_popup_request_with_gesture(
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
            None,
            Some(plain_left),
        ),
        (true, None, None)
    );
    assert_eq!(
        classify_popup_request_with_gesture(WindowOpenDisposition::NEW_FOREGROUND_TAB, None, None,),
        (true, None, None)
    );

    // 2) Shift + Left-click on <a target="_blank"> emits NEW_WINDOW -> ShiftClick gesture!
    assert_eq!(
        classify_popup_request_with_gesture(
            WindowOpenDisposition::NEW_WINDOW,
            None,
            Some(shift_left),
        ),
        (true, Some(LinkClickGesture::ShiftClick), None)
    );
    assert_eq!(
        classify_popup_request_with_gesture(WindowOpenDisposition::NEW_WINDOW, None, None),
        (true, Some(LinkClickGesture::ShiftClick), None)
    );

    // 3) Middle-click, Ctrl+Click, Shift+Middle-click, Ctrl+Shift+Click on <a target="_blank">
    //    carry their exact LinkClickGesture so custom settings apply identically to <a href>.
    assert_eq!(
        classify_popup_request_with_gesture(
            WindowOpenDisposition::NEW_BACKGROUND_TAB,
            None,
            Some(middle),
        ),
        (false, Some(LinkClickGesture::MiddleClick), None)
    );
    assert_eq!(
        classify_popup_request_with_gesture(
            WindowOpenDisposition::NEW_BACKGROUND_TAB,
            None,
            Some(ctrl_left),
        ),
        (false, Some(LinkClickGesture::CtrlClick), None)
    );
    assert_eq!(
        classify_popup_request_with_gesture(
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
            None,
            Some(shift_middle),
        ),
        (true, Some(LinkClickGesture::ShiftMiddleClick), None)
    );
    assert_eq!(
        classify_popup_request_with_gesture(
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
            None,
            Some(ctrl_shift_left),
        ),
        (true, Some(LinkClickGesture::CtrlShiftClick), None)
    );

    // 4) Explicit sized JS popups (e.g. OAuth window.open with width/height) keep gesture = None
    //    and open as compact popup windows even if Shift was held.
    let sized = PopupFeatures {
        width: 480,
        width_set: 1,
        height: 640,
        height_set: 1,
        ..PopupFeatures::default()
    };
    let (act, gesture, popup_spec) = classify_popup_request_with_gesture(
        WindowOpenDisposition::NEW_WINDOW,
        Some(&sized),
        Some(shift_left),
    );
    assert!(act);
    assert_eq!(gesture, None);
    assert!(popup_spec.is_some());
}

#[test]
fn defers_background_tab_media_until_first_activated_or_policy_disabled() {
    use vetra_engine::EngineHostId;

    let shared = test_shared_state(&[]);
    let host = EngineHostId(0);
    let fg = TabId(1);
    let bg_restored = TabId(2);
    let bg_middle = TabId(3);
    let bg_disabled = TabId(4);

    // 1. Startup batch: `ensure_tab_loaded` runs for both `fg` and `bg_restored`, followed
    //    immediately by `activate_tab_on_host(Some(fg))` before `CefEngine::tick()` creates browsers.
    assert!(queue_ensure_tab_loaded(&shared, fg, "https://fg.example"));
    assert!(queue_ensure_tab_loaded(
        &shared,
        bg_restored,
        "https://video.example/restored"
    ));
    {
        let mut st = shared.lock().unwrap();
        assert!(st.media_deferred_tabs.contains(&fg));
        assert!(st.media_deferred_tabs.contains(&bg_restored));
        assert!(st.activate_tab_on_host(host, Some(fg)));
        assert!(
            !st.media_deferred_tabs.contains(&fg),
            "foreground tab must be cleared before browser creation"
        );
        assert!(
            st.media_deferred_tabs.contains(&bg_restored),
            "restored background tab must remain media-deferred"
        );
        st.pending_ops.clear();
    }

    // 2. Opening a new background tab while `fg` stays active marks `bg_middle` deferred.
    assert!(queue_ensure_tab_loaded(
        &shared,
        bg_middle,
        "https://video.example/middle"
    ));
    assert!(
        shared
            .lock()
            .unwrap()
            .media_deferred_tabs
            .contains(&bg_middle)
    );

    // 3. Switching to `bg_restored` for the first time releases it once; switching back to `fg`
    //    must NOT re-defer `bg_restored` so already-opened tabs keep playing in the background.
    {
        let mut st = shared.lock().unwrap();
        st.pending_ops.clear();
        assert!(st.activate_tab_on_host(host, Some(bg_restored)));
        assert!(!st.media_deferred_tabs.contains(&bg_restored));
        assert!(
            st.pending_ops
                .iter()
                .any(|op| matches!(op, EngineOp::ReleaseDeferredMedia { tab_id } if *tab_id == bg_restored)),
            "expected ReleaseDeferredMedia queued for bg_restored"
        );

        st.pending_ops.clear();
        assert!(!st.activate_tab_on_host(host, Some(fg)));
        assert!(!st.media_deferred_tabs.contains(&bg_restored));
    }

    // 4. Turning `defer_background_tab_media = false` immediately drains and releases any
    //    still-waiting background tabs (`bg_middle`), and new background tabs open undeferred.
    {
        let mut st = shared.lock().unwrap();
        st.pending_ops.clear();
        assert_eq!(st.set_defer_background_tab_media_policy(false), 1);
        assert!(st.media_deferred_tabs.is_empty());
        assert!(st.pending_ops.iter().any(
            |op| matches!(op, EngineOp::ReleaseDeferredMedia { tab_id } if *tab_id == bg_middle)
        ));
    }
    assert!(queue_ensure_tab_loaded(
        &shared,
        bg_disabled,
        "https://video.example/disabled"
    ));
    assert!(
        !shared
            .lock()
            .unwrap()
            .media_deferred_tabs
            .contains(&bg_disabled)
    );
}
