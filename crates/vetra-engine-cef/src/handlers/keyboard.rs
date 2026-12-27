use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::SharedState;
use cef::rc::Rc;
use cef::{
    Browser, ImplKeyboardHandler, KeyEvent, KeyEventType, KeyboardHandler, WrapKeyboardHandler,
    wrap_keyboard_handler,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::TabId;
use vetra_engine::EngineEvent;

fn vk_to_key_name(vk: i32) -> Option<&'static str> {
    match vk {
        0x41 => Some("a"),
        0x42 => Some("b"),
        0x43 => Some("c"),
        0x44 => Some("d"),
        0x45 => Some("e"),
        0x46 => Some("f"),
        0x47 => Some("g"),
        0x48 => Some("h"),
        0x49 => Some("i"),
        0x4A => Some("j"),
        0x4B => Some("k"),
        0x4C => Some("l"),
        0x4D => Some("m"),
        0x4E => Some("n"),
        0x4F => Some("o"),
        0x50 => Some("p"),
        0x51 => Some("q"),
        0x52 => Some("r"),
        0x53 => Some("s"),
        0x54 => Some("t"),
        0x55 => Some("u"),
        0x56 => Some("v"),
        0x57 => Some("w"),
        0x58 => Some("x"),
        0x59 => Some("y"),
        0x5A => Some("z"),
        0x30 => Some("0"),
        0x31 => Some("1"),
        0x32 => Some("2"),
        0x33 => Some("3"),
        0x34 => Some("4"),
        0x35 => Some("5"),
        0x36 => Some("6"),
        0x37 => Some("7"),
        0x38 => Some("8"),
        0x39 => Some("9"),
        0x60 => Some("0"),
        0x61 => Some("1"),
        0x62 => Some("2"),
        0x63 => Some("3"),
        0x64 => Some("4"),
        0x65 => Some("5"),
        0x66 => Some("6"),
        0x67 => Some("7"),
        0x68 => Some("8"),
        0x69 => Some("9"),
        0x6A => Some("*"),
        0x6B => Some("+"),
        0x6D => Some("-"),
        0x6E => Some("."),
        0x6F => Some("/"),
        0x70 => Some("f1"),
        0x71 => Some("f2"),
        0x72 => Some("f3"),
        0x73 => Some("f4"),
        0x74 => Some("f5"),
        0x75 => Some("f6"),
        0x76 => Some("f7"),
        0x77 => Some("f8"),
        0x78 => Some("f9"),
        0x79 => Some("f10"),
        0x7A => Some("f11"),
        0x7B => Some("f12"),
        0x7C => Some("f13"),
        0x7D => Some("f14"),
        0x7E => Some("f15"),
        0x7F => Some("f16"),
        0x80 => Some("f17"),
        0x81 => Some("f18"),
        0x82 => Some("f19"),
        0x83 => Some("f20"),
        0x84 => Some("f21"),
        0x85 => Some("f22"),
        0x86 => Some("f23"),
        0x87 => Some("f24"),
        0x08 => Some("backspace"),
        0x09 => Some("tab"),
        0x0D => Some("enter"),
        0x1B => Some("escape"),
        0x20 => Some("space"),
        0x21 => Some("pageup"),
        0x22 => Some("pagedown"),
        0x23 => Some("end"),
        0x24 => Some("home"),
        0x25 => Some("left"),
        0x26 => Some("up"),
        0x27 => Some("right"),
        0x28 => Some("down"),
        0x2D => Some("insert"),
        0x2E => Some("delete"),
        0xBA => Some(";"),
        0xBB => Some("="),
        0xBC => Some(","),
        0xBD => Some("-"),
        0xBE => Some("."),
        0xBF => Some("/"),
        0xC0 => Some("`"),
        0xDB => Some("["),
        0xDC => Some("\\"),
        0xDD => Some("]"),
        0xDE => Some("'"),
        _ => None,
    }
}

fn shortcut_from_cef_key_event(event: &KeyEvent) -> Option<(String, bool)> {
    if !matches!(
        event.type_,
        KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN
    ) {
        return None;
    }

    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
    let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
    let alt_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALT_DOWN.0 as u32;
    let cmd_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_COMMAND_DOWN.0 as u32;
    let altgr_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALTGR_DOWN.0 as u32;
    let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;

    if (event.modifiers & altgr_flag) != 0 {
        return None;
    }

    let ctrl = (event.modifiers & (ctrl_flag | cmd_flag)) != 0;
    let shift = (event.modifiers & shift_flag) != 0;
    let alt = (event.modifiers & alt_flag) != 0;
    let is_repeat = (event.modifiers & repeat_flag) != 0;

    let key_name = vk_to_key_name(event.windows_key_code)?;
    let shortcut = vetra_core::format_shortcut(ctrl, shift, alt, key_name)?;
    Some((shortcut, is_repeat))
}

fn unmodified_escape_keydown_repeat(event: &KeyEvent) -> Option<bool> {
    if !matches!(
        event.type_,
        KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN
    ) {
        return None;
    }
    if event.windows_key_code != 0x1B {
        return None;
    }
    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
    let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
    let alt_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALT_DOWN.0 as u32;
    let cmd_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_COMMAND_DOWN.0 as u32;
    let altgr_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALTGR_DOWN.0 as u32;
    let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;

    if (event.modifiers & (shift_flag | ctrl_flag | alt_flag | cmd_flag | altgr_flag)) != 0 {
        return None;
    }
    Some((event.modifiers & repeat_flag) != 0)
}

fn handle_pre_key_event_inner(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    event: &KeyEvent,
) -> (::std::os::raw::c_int, bool) {
    if let Some(is_repeat) = unmodified_escape_keydown_repeat(event) {
        let mut state = shared.lock().expect("cef state lock");
        if state.fullscreen_tabs.contains(&tab_id) {
            if !is_repeat {
                state.push_event_for_tab(tab_id, EngineEvent::FullscreenExitRequested { tab_id });
            }
            return (1, !is_repeat);
        }
    }
    let Some((shortcut, is_repeat)) = shortcut_from_cef_key_event(event) else {
        return (0, false);
    };
    let mut state = shared.lock().expect("cef state lock");
    if !state.intercepted_shortcuts.contains(&shortcut) {
        return (0, false);
    }
    if !is_repeat {
        debug!(?tab_id, %shortcut, "Intercepted browser shortcut in CEF");
        state.push_event_for_tab(tab_id, EngineEvent::HotkeyIntercepted { shortcut });
    }
    (1, !is_repeat)
}

#[cfg(test)]
pub(crate) fn handle_pre_key_event(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    event: &KeyEvent,
) -> ::std::os::raw::c_int {
    handle_pre_key_event_inner(shared, tab_id, event).0
}

wrap_keyboard_handler! {
    struct VetraKeyboardHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut cef::sys::MSG>,
            _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let Some(event) = event else {
                return 0;
            };
            let (handled, pushed_event) =
                handle_pre_key_event_inner(&self.shared, self.tab_id, event);
            if pushed_event {
                notify_pump_wake_ui(&self.pump_wake);
            }
            handled
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> KeyboardHandler {
    VetraKeyboardHandler::new(tab_id, shared, pump_wake)
}
