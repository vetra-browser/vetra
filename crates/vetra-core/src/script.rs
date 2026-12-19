use rquickjs::{Context, Function, Object, Runtime};
use std::cell::RefCell;
use std::rc::Rc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ScriptError {
    #[error("QuickJS runtime error: {0}")]
    Js(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserCommand {
    SetPanelVisible { panel: String, visible: bool },
    DiscardInactiveTabs,
    OpenTab { url: String },
    CloseActiveTab,
    Navigate { url: String },
    ActivateTab { index: usize },
    Log { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserEvent {
    PointerTopEdge(bool),
    TabActivated(u64),
}

fn russian_char_to_qwerty(ch: char) -> Option<&'static str> {
    match ch {
        'й' | 'Й' => Some("q"),
        'ц' | 'Ц' => Some("w"),
        'у' | 'У' => Some("e"),
        'к' | 'К' => Some("r"),
        'е' | 'Е' => Some("t"),
        'н' | 'Н' => Some("y"),
        'г' | 'Г' => Some("u"),
        'ш' | 'Ш' => Some("i"),
        'щ' | 'Щ' => Some("o"),
        'з' | 'З' => Some("p"),
        'х' | 'Х' => Some("["),
        'ъ' | 'Ъ' => Some("]"),
        'ф' | 'Ф' => Some("a"),
        'ы' | 'Ы' => Some("s"),
        'в' | 'В' => Some("d"),
        'а' | 'А' => Some("f"),
        'п' | 'П' => Some("g"),
        'р' | 'Р' => Some("h"),
        'о' | 'О' => Some("j"),
        'л' | 'Л' => Some("k"),
        'д' | 'Д' => Some("l"),
        'ж' | 'Ж' => Some(";"),
        'э' | 'Э' => Some("'"),
        'я' | 'Я' => Some("z"),
        'ч' | 'Ч' => Some("x"),
        'с' | 'С' => Some("c"),
        'м' | 'М' => Some("v"),
        'и' | 'И' => Some("b"),
        'т' | 'Т' => Some("n"),
        'ь' | 'Ь' => Some("m"),
        'б' | 'Б' => Some(","),
        'ю' | 'Ю' => Some("."),
        'ё' | 'Ё' => Some("`"),
        _ => None,
    }
}

fn is_function_key(key: &str) -> bool {
    let Some(num) = key.strip_prefix('f') else {
        return false;
    };
    matches!(num.parse::<u8>(), Ok(1..=24))
}

/// Maps a key token (from GPUI `Keystroke::key`, Win32/CEF key names, or user `init.js`)
/// to a canonical lowercased US-QWERTY key identifier.
pub fn map_key_to_us_qwerty(raw_key: &str) -> Option<String> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut chars = trimmed.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if let Some(mapped) = russian_char_to_qwerty(ch) {
            return Some(mapped.to_string());
        }
        if ch.is_ascii_graphic() {
            return Some(ch.to_ascii_lowercase().to_string());
        }
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "esc" => Some("escape".to_string()),
        "return" => Some("enter".to_string()),
        "del" => Some("delete".to_string()),
        "ins" => Some("insert".to_string()),
        "pgup" => Some("pageup".to_string()),
        "pgdn" | "pgdown" => Some("pagedown".to_string()),
        "space" | "backspace" | "tab" | "enter" | "escape" | "up" | "down" | "left" | "right"
        | "home" | "end" | "pageup" | "pagedown" | "insert" | "delete" | "back" | "forward"
        | "menu" => Some(lower),
        _ if is_function_key(&lower) => Some(lower),
        _ => None,
    }
}

fn compose_canonical_shortcut(ctrl: bool, shift: bool, alt: bool, key: &str) -> String {
    let mut parts = Vec::with_capacity(4);
    if ctrl {
        parts.push("ctrl");
    }
    if shift {
        parts.push("shift");
    }
    if alt {
        parts.push("alt");
    }
    parts.push(key);
    parts.join("+")
}

/// Formats a keyboard event into a canonical lowercased shortcut (e.g. `"ctrl+shift+b"`, `"f9"`).
/// Returns `None` for unmodified non-function keys so ordinary typing is never treated as a hotkey.
pub fn format_shortcut(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<String> {
    let canonical_key = map_key_to_us_qwerty(key)?;
    if !ctrl && !alt && !is_function_key(&canonical_key) {
        return None;
    }
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

/// Parses a human-written or engine-emitted shortcut string (supporting `+` or `-` separators,
/// arbitrary modifier order, and Cyrillic layout keys) into canonical `"ctrl+shift+alt+<key>"`.
pub fn normalize_shortcut(raw: &str) -> Option<String> {
    let mut rest = raw.trim();
    if rest.is_empty() {
        return None;
    }

    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;

    const MODIFIER_PREFIXES: &[(&str, u8)] = &[
        ("control", 1),
        ("ctrl", 1),
        ("command", 1),
        ("cmd", 1),
        ("meta", 1),
        ("super", 1),
        ("win", 1),
        ("shift", 2),
        ("alt", 3),
        ("option", 3),
        ("opt", 3),
    ];

    'outer: loop {
        let trimmed = rest.trim_start();
        for &(name, kind) in MODIFIER_PREFIXES {
            if trimmed
                .get(..name.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(name))
            {
                let after_mod = trimmed[name.len()..].trim_start();
                if let Some(after_sep) = after_mod
                    .strip_prefix('+')
                    .or_else(|| after_mod.strip_prefix('-'))
                {
                    let next = after_sep.trim_start();
                    if !next.is_empty() {
                        match kind {
                            1 => ctrl = true,
                            2 => shift = true,
                            3 => alt = true,
                            _ => {}
                        }
                        rest = next;
                        continue 'outer;
                    }
                }
            }
        }
        rest = trimmed;
        break;
    }

    let canonical_key = map_key_to_us_qwerty(rest)?;
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

pub struct ScriptEngine {
    _runtime: Runtime,
    context: Context,
    queue: Rc<RefCell<Vec<BrowserCommand>>>,
}

impl ScriptEngine {
    pub fn new() -> Result<Self, ScriptError> {
        let runtime = Runtime::new().map_err(|e| ScriptError::Js(e.to_string()))?;
        let context = Context::full(&runtime).map_err(|e| ScriptError::Js(e.to_string()))?;
        let queue = Rc::new(RefCell::new(Vec::new()));

        let engine = Self {
            _runtime: runtime,
            context,
            queue,
        };
        engine.install_api()?;
        Ok(engine)
    }

    fn install_api(&self) -> Result<(), ScriptError> {
        let queue = self.queue.clone();
        self.context.with(|ctx| -> Result<(), ScriptError> {
            let globals = ctx.globals();

            let q_panel = queue.clone();
            let set_panel = Function::new(ctx.clone(), move |panel: String, visible: bool| {
                q_panel
                    .borrow_mut()
                    .push(BrowserCommand::SetPanelVisible { panel, visible });
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let q_discard = queue.clone();
            let discard_inactive = Function::new(ctx.clone(), move || {
                q_discard
                    .borrow_mut()
                    .push(BrowserCommand::DiscardInactiveTabs);
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let q_open = queue.clone();
            let open_tab = Function::new(ctx.clone(), move |url: String| {
                q_open.borrow_mut().push(BrowserCommand::OpenTab { url });
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let q_close = queue.clone();
            let close_active = Function::new(ctx.clone(), move || {
                q_close.borrow_mut().push(BrowserCommand::CloseActiveTab);
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let q_nav = queue.clone();
            let navigate_fn = Function::new(ctx.clone(), move |url: String| {
                q_nav.borrow_mut().push(BrowserCommand::Navigate { url });
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let q_activate = queue.clone();
            let activate_fn = Function::new(ctx.clone(), move |index: u32| {
                q_activate.borrow_mut().push(BrowserCommand::ActivateTab {
                    index: index as usize,
                });
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let q_log = queue.clone();
            let log_fn = Function::new(ctx.clone(), move |message: String| {
                q_log.borrow_mut().push(BrowserCommand::Log { message });
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let normalize_fn = Function::new(ctx.clone(), |shortcut: String| {
                normalize_shortcut(&shortcut).unwrap_or_default()
            })
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            let native = Object::new(ctx.clone()).map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("setPanelVisible", set_panel)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("discardInactive", discard_inactive)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("openTab", open_tab)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("closeActiveTab", close_active)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("navigate", navigate_fn)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("activateTab", activate_fn)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("log", log_fn)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            native
                .set("normalizeShortcut", normalize_fn)
                .map_err(|e| ScriptError::Js(e.to_string()))?;

            globals
                .set("__vetra_native", native)
                .map_err(|e| ScriptError::Js(e.to_string()))?;

            ctx.eval::<(), _>(
                r#"
                globalThis.__vetra_hotkeys = Object.create(null);
                globalThis.__vetra_events = Object.create(null);

                globalThis.vetra = {
                    bind(shortcut, handler) {
                        const key = __vetra_native.normalizeShortcut(String(shortcut));
                        if (key) {
                            globalThis.__vetra_hotkeys[key] = handler;
                        }
                    },
                    on(eventName, handler) {
                        const key = String(eventName);
                        if (!globalThis.__vetra_events[key]) {
                            globalThis.__vetra_events[key] = [];
                        }
                        globalThis.__vetra_events[key].push(handler);
                    },
                    ui: {
                        setPanelVisible(panel, visible) {
                            __vetra_native.setPanelVisible(String(panel), Boolean(visible));
                        }
                    },
                    tabs: {
                        discardInactive() {
                            __vetra_native.discardInactive();
                        },
                        open(url) {
                            __vetra_native.openTab(String(url));
                        },
                        closeActive() {
                            __vetra_native.closeActiveTab();
                        },
                        navigate(url) {
                            __vetra_native.navigate(String(url));
                        },
                        activate(index) {
                            __vetra_native.activateTab(Number(index) | 0);
                        }
                    },
                    log(msg) {
                        __vetra_native.log(String(msg));
                    }
                };

                globalThis.__vetra_dispatch_hotkey = function(shortcut) {
                    const key = __vetra_native.normalizeShortcut(String(shortcut));
                    const fn = key ? globalThis.__vetra_hotkeys[key] : undefined;
                    if (typeof fn === "function") {
                        fn();
                        return true;
                    }
                    return false;
                };

                globalThis.__vetra_dispatch_event = function(eventName, payload) {
                    const list = globalThis.__vetra_events[String(eventName)];
                    if (!Array.isArray(list)) return;
                    for (const fn of list) {
                        fn(payload);
                    }
                };
                "#,
            )
            .map_err(|e| ScriptError::Js(e.to_string()))?;

            Ok(())
        })
    }

    pub fn load_script(&mut self, source: &str) -> Result<Vec<BrowserCommand>, ScriptError> {
        self.context.with(|ctx| -> Result<(), ScriptError> {
            ctx.eval::<(), _>(
                "globalThis.__vetra_hotkeys = Object.create(null); globalThis.__vetra_events = Object.create(null);",
            )
            .map_err(|e| ScriptError::Js(e.to_string()))?;
            ctx.eval::<(), _>(source)
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            Ok(())
        })?;
        Ok(self.drain_commands())
    }

    pub fn trigger_hotkey(
        &mut self,
        shortcut: &str,
    ) -> Result<(bool, Vec<BrowserCommand>), ScriptError> {
        let handled = self.context.with(|ctx| -> Result<bool, ScriptError> {
            let func: Function = ctx
                .globals()
                .get("__vetra_dispatch_hotkey")
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            func.call((shortcut.to_string(),))
                .map_err(|e| ScriptError::Js(e.to_string()))
        })?;
        Ok((handled, self.drain_commands()))
    }

    pub fn emit_event(&mut self, event: BrowserEvent) -> Result<Vec<BrowserCommand>, ScriptError> {
        self.context.with(|ctx| -> Result<(), ScriptError> {
            let func: Function = ctx
                .globals()
                .get("__vetra_dispatch_event")
                .map_err(|e| ScriptError::Js(e.to_string()))?;
            match event {
                BrowserEvent::PointerTopEdge(near) => {
                    func.call::<_, ()>(("pointer_top_edge", near))
                        .map_err(|e| ScriptError::Js(e.to_string()))?;
                }
                BrowserEvent::TabActivated(tab_id) => {
                    func.call::<_, ()>(("tab_activated", tab_id as f64))
                        .map_err(|e| ScriptError::Js(e.to_string()))?;
                }
            }
            Ok(())
        })?;
        Ok(self.drain_commands())
    }

    pub fn bound_hotkeys(&self) -> Result<Vec<String>, ScriptError> {
        self.context
            .with(|ctx| -> Result<Vec<String>, ScriptError> {
                ctx.eval::<Vec<String>, _>("Object.keys(globalThis.__vetra_hotkeys)")
                    .map_err(|e| ScriptError::Js(e.to_string()))
            })
    }

    fn drain_commands(&self) -> Vec<BrowserCommand> {
        self.queue.borrow_mut().drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_hotkey_and_auto_hide_script() {
        let mut engine = ScriptEngine::new().expect("QuickJS init");
        engine
            .load_script(
                r#"
                let visible = true;
                vetra.bind("Ctrl+B", () => {
                    visible = !visible;
                    vetra.ui.setPanelVisible("tab-bar", visible);
                });
                vetra.on("pointer_top_edge", (near) => {
                    vetra.ui.setPanelVisible("tab-bar", Boolean(near));
                });
                "#,
            )
            .expect("script load");

        let (handled, cmds) = engine.trigger_hotkey("ctrl+b").expect("hotkey");
        assert!(handled);
        assert_eq!(
            cmds,
            vec![BrowserCommand::SetPanelVisible {
                panel: "tab-bar".into(),
                visible: false
            }]
        );

        let cmds = engine
            .emit_event(BrowserEvent::PointerTopEdge(true))
            .expect("event");
        assert_eq!(
            cmds,
            vec![BrowserCommand::SetPanelVisible {
                panel: "tab-bar".into(),
                visible: true
            }]
        );
    }

    #[test]
    fn normalizes_shortcuts_across_separators_modifier_order_and_russian_layout() {
        assert_eq!(normalize_shortcut("Ctrl+B").as_deref(), Some("ctrl+b"));
        assert_eq!(normalize_shortcut("Ctrl-B").as_deref(), Some("ctrl+b"));
        assert_eq!(
            normalize_shortcut("Ctrl-Shift-B").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(
            normalize_shortcut("Shift+Ctrl+b").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(normalize_shortcut("Ctrl+И").as_deref(), Some("ctrl+b"));
        assert_eq!(
            normalize_shortcut("Ctrl+Shift+И").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(
            normalize_shortcut("Ctrl+Shift+В").as_deref(),
            Some("ctrl+shift+d")
        );
        assert_eq!(normalize_shortcut("Ctrl+-").as_deref(), Some("ctrl+-"));
        assert_eq!(
            format_shortcut(true, false, false, "И").as_deref(),
            Some("ctrl+b")
        );
        assert_eq!(
            format_shortcut(true, true, false, "и").as_deref(),
            Some("ctrl+shift+b")
        );
        assert_eq!(format_shortcut(false, false, false, "b"), None);
        assert_eq!(
            format_shortcut(false, false, false, "f9").as_deref(),
            Some("f9")
        );
    }

    #[test]
    fn binds_and_lists_hotkeys_with_hyphen_and_russian_trigger() {
        let mut engine = ScriptEngine::new().expect("QuickJS init");
        engine
            .load_script(
                r#"
                vetra.bind("Ctrl-B", () => vetra.log("toggled-b"));
                vetra.bind("Ctrl+Shift+B", () => vetra.log("toggled-autohide"));
                "#,
            )
            .expect("script load");

        let mut bound = engine.bound_hotkeys().expect("bound_hotkeys");
        bound.sort();
        assert_eq!(
            bound,
            vec!["ctrl+b".to_string(), "ctrl+shift+b".to_string()]
        );

        let (handled_ru, cmds_ru) = engine.trigger_hotkey("Ctrl+И").expect("ru hotkey");
        assert!(handled_ru);
        assert_eq!(
            cmds_ru,
            vec![BrowserCommand::Log {
                message: "toggled-b".into()
            }]
        );

        let (handled_hyphen, cmds_hyphen) = engine
            .trigger_hotkey("Ctrl-Shift-B")
            .expect("hyphen hotkey");
        assert!(handled_hyphen);
        assert_eq!(
            cmds_hyphen,
            vec![BrowserCommand::Log {
                message: "toggled-autohide".into()
            }]
        );
    }
}
