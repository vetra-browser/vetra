use rquickjs::{Context, Function, Object, Runtime};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use thiserror::Error;

pub const DEFAULT_INIT_JS: &str = include_str!("../../../assets/default_init.js");

const LEGACY_DEFAULT_SCRIPTS: &[&str] = &[
    // Initial MVP default_init.js (a6c5560)
    concat!(
        "// Vetra default behavior script (QuickJS / ES2020+)\n",
        "// Hot-reloaded automatically on save.\n\n",
        "let tabBarVisible = true;\n",
        "let autoHideTabs = false;\n\n",
        "// Toggle tab bar manually: Ctrl+B\n",
        "vetra.bind(\"Ctrl+B\", () => {\n",
        "    tabBarVisible = !tabBarVisible;\n",
        "    vetra.ui.setPanelVisible(\"tab-bar\", tabBarVisible);\n",
        "    vetra.log(`Tab bar visible: ${tabBarVisible}`);\n",
        "});\n\n",
        "// Toggle auto-hide mode for tab bar: Ctrl+Shift+B\n",
        "vetra.bind(\"Ctrl+Shift+B\", () => {\n",
        "    autoHideTabs = !autoHideTabs;\n",
        "    if (!autoHideTabs) {\n",
        "        tabBarVisible = true;\n",
        "        vetra.ui.setPanelVisible(\"tab-bar\", true);\n",
        "    }\n",
        "    vetra.log(`Auto-hide tab bar: ${autoHideTabs}`);\n",
        "});\n\n",
        "// Force discard all inactive tabs: Ctrl+Shift+D\n",
        "vetra.bind(\"Ctrl+Shift+D\", () => {\n",
        "    vetra.tabs.discardInactive();\n",
        "    vetra.log(\"Discarded inactive tabs\");\n",
        "});\n\n",
        "// Auto-hide tab bar when pointer leaves/enters top edge\n",
        "vetra.on(\"pointer_top_edge\", (nearTop) => {\n",
        "    if (!autoHideTabs) return;\n",
        "    vetra.ui.setPanelVisible(\"tab-bar\", Boolean(nearTop));\n",
        "});\n\n",
        "vetra.on(\"tab_activated\", (tabId) => {\n",
        "    vetra.log(`Activated tab #${tabId}`);\n",
        "});",
    ),
    // Post-Ctrl+B removal default_init.js (128d254)
    concat!(
        "// Vetra default behavior script (QuickJS / ES2020+)\n",
        "// Hot-reloaded automatically on save.\n\n",
        "// Force discard all inactive tabs: Ctrl+Shift+D\n",
        "vetra.bind(\"Ctrl+Shift+D\", () => {\n",
        "    vetra.tabs.discardInactive();\n",
        "    vetra.log(\"Discarded inactive tabs\");\n",
        "});\n\n",
        "vetra.on(\"tab_activated\", (tabId) => {\n",
        "    vetra.log(`Activated tab #${tabId}`);\n",
        "});",
    ),
    // Post-Ctrl+Shift+D removal default_init.js (87fde95)
    concat!(
        "// Vetra default behavior script (QuickJS / ES2020+)\n",
        "// Hot-reloaded automatically on save.\n\n",
        "vetra.on(\"tab_activated\", (tabId) => {\n",
        "    vetra.log(`Activated tab #${tabId}`);\n",
        "});",
    ),
    // Short commented example templates
    concat!(
        "// Vetra default behavior script (QuickJS / ES2020+)\n",
        "// Hot-reloaded automatically on save.\n",
        "//\n",
        "// Example event listener:\n",
        "// vetra.on(\"tab_activated\", (tabId) => {\n",
        "//     vetra.log(`Activated tab #${tabId}`);\n",
        "// });",
    ),
    concat!(
        "// Vetra default behavior script (QuickJS / ES2020+)\n",
        "// Hot-reloaded automatically on save.\n",
        "//\n",
        "// Example event listener:\n",
        "// vetra.on(\"tab_activated\", (tabId) => {\n",
        "//     vetra.log.debug(`Activated tab #${tabId}`);\n",
        "// });",
    ),
    concat!(
        "// Vetra user behavior script (QuickJS / ES2020+)\n",
        "// Saved changes hot-reload automatically without restarting the browser.\n",
        "//\n",
        "// Available API:\n",
        "//   vetra.bind(\"Ctrl+Shift+S\", () => { ... })          // layout-independent hotkeys\n",
        "//   vetra.on(\"tab_activated\", (tabId) => { ... })      // events: \"tab_activated\", \"pointer_top_edge\"\n",
        "//   vetra.ui.setPanelVisible(\"tab-bar\", false)         // panels: \"tab-bar\", \"url-bar\"\n",
        "//   vetra.tabs.open(url) | closeActive() | navigate(url) | activate(index) | discardInactive()\n",
        "//   vetra.log.debug(...) | info(...) | warn(...) | error(...) | trace(...)  (vetra.log(...) === info)\n",
        "//\n",
        "// Logs are written to profile/vetra.log (default level: info; set VETRA_LOG=debug to see debug logs).\n",
        "//\n",
        "// Example:\n",
        "// vetra.on(\"tab_activated\", (tabId) => {\n",
        "//     vetra.log.debug(`Activated tab #${tabId}`);\n",
        "// });",
    ),
    concat!(
        "// Vetra user behavior script (QuickJS / ES2020+)\n",
        "// Saved changes hot-reload automatically without restarting the browser.\n",
        "//\n",
        "// Available API:\n",
        "//   vetra.bind(\"Ctrl+Shift+S\", () => { ... })          // layout-independent hotkeys\n",
        "//   vetra.on(\"tab_activated\", (tabId) => { ... })      // events: \"tab_activated\", \"pointer_top_edge\"\n",
        "//   vetra.ui.setPanelVisible(\"tab-bar\", false)         // panels: \"tab-bar\", \"url-bar\"\n",
        "//   vetra.tabs.open(url) | closeActive() | navigate(url) | activate(index) | discardInactive()\n",
        "//   vetra.log.debug(...) | info(...) | warn(...) | error(...) | trace(...)  (vetra.log(...) === info)\n",
        "//\n",
        "// Logs are written to vetra.log in the profile directory (default level: info; set VETRA_LOG=debug to see debug logs).\n",
        "//\n",
        "// Example:\n",
        "// vetra.on(\"tab_activated\", (tabId) => {\n",
        "//     vetra.log.debug(`Activated tab #${tabId}`);\n",
        "// });",
    ),
];

fn normalize_script_for_comparison(src: &str) -> String {
    src.replace("\r\n", "\n").trim().to_string()
}

pub fn migrate_or_seed_user_script_js(existing: Option<&str>) -> Option<String> {
    let Some(raw) = existing else {
        return Some(DEFAULT_INIT_JS.to_string());
    };
    let normalized = normalize_script_for_comparison(raw);
    if normalized == normalize_script_for_comparison(DEFAULT_INIT_JS) {
        return None;
    }
    if LEGACY_DEFAULT_SCRIPTS
        .iter()
        .any(|legacy| normalize_script_for_comparison(legacy) == normalized)
    {
        return Some(DEFAULT_INIT_JS.to_string());
    }
    None
}

pub fn ensure_user_script_file(path: &Path) -> std::io::Result<bool> {
    let existing = match std::fs::read_to_string(path) {
        Ok(contents) => Some(contents),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if let Some(updated) = migrate_or_seed_user_script_js(existing.as_deref()) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, updated)?;
        return Ok(true);
    }
    Ok(false)
}

#[derive(Debug, Error)]
pub enum ScriptError {
    #[error("QuickJS runtime error: {0}")]
    Js(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptLogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

pub const DEFAULT_LOG_FILTER: &str = "vetra=info,warn";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLogFilter {
    pub directive: String,
    pub invalid_vetra_log: Option<String>,
}

pub fn resolve_log_filter(vetra_log: Option<&str>, rust_log: Option<&str>) -> ResolvedLogFilter {
    let fallback_directive = || {
        rust_log
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_LOG_FILTER)
            .to_string()
    };

    let Some(raw) = vetra_log.map(str::trim).filter(|s| !s.is_empty()) else {
        return ResolvedLogFilter {
            directive: fallback_directive(),
            invalid_vetra_log: None,
        };
    };

    let directive = match raw.to_ascii_lowercase().as_str() {
        "trace" => "vetra=trace,warn",
        "debug" => "vetra=debug,warn",
        "info" => "vetra=info,warn",
        "warn" | "warning" => "warn",
        "error" => "error",
        "off" | "none" => "off",
        _ => {
            return ResolvedLogFilter {
                directive: fallback_directive(),
                invalid_vetra_log: Some(raw.to_string()),
            };
        }
    };

    ResolvedLogFilter {
        directive: directive.to_string(),
        invalid_vetra_log: None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserCommand {
    SetPanelVisible {
        panel: String,
        visible: bool,
    },
    UnloadInactiveTabs,
    OpenTab {
        url: String,
    },
    CloseActiveTab,
    Navigate {
        url: String,
    },
    ActivateTab {
        index: usize,
    },
    Log {
        level: ScriptLogLevel,
        message: String,
    },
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

fn parse_shortcut_parts(raw: &str) -> Option<(bool, bool, bool, String)> {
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
    Some((ctrl, shift, alt, canonical_key))
}

/// Parses a human-written or engine-emitted shortcut string (supporting `+` or `-` separators,
/// arbitrary modifier order, and Cyrillic layout keys) into canonical `"ctrl+shift+alt+<key>"`.
pub fn normalize_shortcut(raw: &str) -> Option<String> {
    let (ctrl, shift, alt, canonical_key) = parse_shortcut_parts(raw)?;
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

/// Parses a shortcut intended as a browser-level hotkey, rejecting unmodified typing keys
/// (such as bare `"t"` or `"Shift+T"`) while allowing `Ctrl`/`Alt` chords and `F1`–`F24`.
pub fn parse_browser_shortcut(raw: &str) -> Option<String> {
    let (ctrl, shift, alt, canonical_key) = parse_shortcut_parts(raw)?;
    if !ctrl && !alt && !is_function_key(&canonical_key) {
        return None;
    }
    Some(compose_canonical_shortcut(ctrl, shift, alt, &canonical_key))
}

/// Formats a shortcut string into human-readable display casing (e.g. `"Ctrl+Shift+Tab"`,
/// `"Alt+Left"`, `"Ctrl+,"`, `"F11"`).
pub fn format_shortcut_display(raw: &str) -> Option<String> {
    let (ctrl, shift, alt, canonical_key) = parse_shortcut_parts(raw)?;
    let mut parts: Vec<String> = Vec::with_capacity(4);
    if ctrl {
        parts.push("Ctrl".to_string());
    }
    if shift {
        parts.push("Shift".to_string());
    }
    if alt {
        parts.push("Alt".to_string());
    }
    let key_label = match canonical_key.as_str() {
        "escape" => "Esc".to_string(),
        "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Delete".to_string(),
        "insert" => "Insert".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "back" => "Back".to_string(),
        "forward" => "Forward".to_string(),
        "menu" => "Menu".to_string(),
        k if is_function_key(k) => k.to_ascii_uppercase(),
        k if k.len() == 1 => k.to_ascii_uppercase(),
        k => k.to_string(),
    };
    parts.push(key_label);
    Some(parts.join("+"))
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

            let q_unload = queue.clone();
            let unload_inactive = Function::new(ctx.clone(), move || {
                q_unload
                    .borrow_mut()
                    .push(BrowserCommand::UnloadInactiveTabs);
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
            let log_fn = Function::new(ctx.clone(), move |level: String, message: String| {
                let parsed_level = match level.as_str() {
                    "trace" => ScriptLogLevel::Trace,
                    "debug" => ScriptLogLevel::Debug,
                    "warn" => ScriptLogLevel::Warn,
                    "error" => ScriptLogLevel::Error,
                    _ => ScriptLogLevel::Info,
                };
                q_log.borrow_mut().push(BrowserCommand::Log {
                    level: parsed_level,
                    message,
                });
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
                .set("unloadInactive", unload_inactive)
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
                (() => {
                    globalThis.__vetra_hotkeys = Object.create(null);
                    globalThis.__vetra_events = Object.create(null);

                    const formatLogArgs = (args) => args.map(String).join(" ");
                    const vetraLog = (...args) => {
                        __vetra_native.log("info", formatLogArgs(args));
                    };
                    vetraLog.trace = (...args) => {
                        __vetra_native.log("trace", formatLogArgs(args));
                    };
                    vetraLog.debug = (...args) => {
                        __vetra_native.log("debug", formatLogArgs(args));
                    };
                    vetraLog.info = (...args) => {
                        __vetra_native.log("info", formatLogArgs(args));
                    };
                    vetraLog.warn = (...args) => {
                        __vetra_native.log("warn", formatLogArgs(args));
                    };
                    vetraLog.error = (...args) => {
                        __vetra_native.log("error", formatLogArgs(args));
                    };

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
                            unloadInactive() {
                                __vetra_native.unloadInactive();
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
                        log: vetraLog
                    };
                })();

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
                level: ScriptLogLevel::Info,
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
                level: ScriptLogLevel::Info,
                message: "toggled-autohide".into()
            }]
        );
    }

    #[test]
    fn supports_vetra_log_levels_and_shorthand_without_global_console() {
        let mut engine = ScriptEngine::new().expect("QuickJS init");
        let cmds = engine
            .load_script(
                r#"
                if (typeof globalThis.console !== "undefined") {
                    throw new Error("global console must not be exposed");
                }
                vetra.log("default-info");
                vetra.log.trace("trace-msg");
                vetra.log.debug("debug-msg", 42);
                vetra.log.info("info-msg");
                vetra.log.warn("warn-msg");
                vetra.log.error("error-msg");
                "#,
            )
            .expect("script with log levels should execute");

        assert_eq!(
            cmds,
            vec![
                BrowserCommand::Log {
                    level: ScriptLogLevel::Info,
                    message: "default-info".into(),
                },
                BrowserCommand::Log {
                    level: ScriptLogLevel::Trace,
                    message: "trace-msg".into(),
                },
                BrowserCommand::Log {
                    level: ScriptLogLevel::Debug,
                    message: "debug-msg 42".into(),
                },
                BrowserCommand::Log {
                    level: ScriptLogLevel::Info,
                    message: "info-msg".into(),
                },
                BrowserCommand::Log {
                    level: ScriptLogLevel::Warn,
                    message: "warn-msg".into(),
                },
                BrowserCommand::Log {
                    level: ScriptLogLevel::Error,
                    message: "error-msg".into(),
                },
            ]
        );
    }

    #[test]
    fn resolves_vetra_log_env_levels_with_rust_log_fallback() {
        assert_eq!(
            resolve_log_filter(Some("debug"), Some("trace")),
            ResolvedLogFilter {
                directive: "vetra=debug,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("  TRACE "), None),
            ResolvedLogFilter {
                directive: "vetra=trace,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("Info"), None),
            ResolvedLogFilter {
                directive: "vetra=info,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("warn"), None),
            ResolvedLogFilter {
                directive: "warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("error"), None),
            ResolvedLogFilter {
                directive: "error".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("off"), None),
            ResolvedLogFilter {
                directive: "off".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(None, Some("vetra_ui=trace,warn")),
            ResolvedLogFilter {
                directive: "vetra_ui=trace,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("   "), None),
            ResolvedLogFilter {
                directive: "vetra=info,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("bogus"), None),
            ResolvedLogFilter {
                directive: "vetra=info,warn".into(),
                invalid_vetra_log: Some("bogus".into()),
            }
        );
    }

    #[test]
    fn migrates_untouched_legacy_seeded_init_js_without_overwriting_user_scripts() {
        assert_eq!(
            migrate_or_seed_user_script_js(None).as_deref(),
            Some(DEFAULT_INIT_JS)
        );
        assert_eq!(migrate_or_seed_user_script_js(Some(DEFAULT_INIT_JS)), None);

        let legacy_dec18_crlf = concat!(
            "// Vetra default behavior script (QuickJS / ES2020+)\r\n",
            "// Hot-reloaded automatically on save.\r\n\r\n",
            "let tabBarVisible = true;\r\n",
            "let autoHideTabs = false;\r\n\r\n",
            "// Toggle tab bar manually: Ctrl+B\r\n",
            "vetra.bind(\"Ctrl+B\", () => {\r\n",
            "    tabBarVisible = !tabBarVisible;\r\n",
            "    vetra.ui.setPanelVisible(\"tab-bar\", tabBarVisible);\r\n",
            "    vetra.log(`Tab bar visible: ${tabBarVisible}`);\r\n",
            "});\r\n\r\n",
            "// Toggle auto-hide mode for tab bar: Ctrl+Shift+B\r\n",
            "vetra.bind(\"Ctrl+Shift+B\", () => {\r\n",
            "    autoHideTabs = !autoHideTabs;\r\n",
            "    if (!autoHideTabs) {\r\n",
            "        tabBarVisible = true;\r\n",
            "        vetra.ui.setPanelVisible(\"tab-bar\", true);\r\n",
            "    }\r\n",
            "    vetra.log(`Auto-hide tab bar: ${autoHideTabs}`);\r\n",
            "});\r\n\r\n",
            "// Force discard all inactive tabs: Ctrl+Shift+D\r\n",
            "vetra.bind(\"Ctrl+Shift+D\", () => {\r\n",
            "    vetra.tabs.discardInactive();\r\n",
            "    vetra.log(\"Discarded inactive tabs\");\r\n",
            "});\r\n\r\n",
            "// Auto-hide tab bar when pointer leaves/enters top edge\r\n",
            "vetra.on(\"pointer_top_edge\", (nearTop) => {\r\n",
            "    if (!autoHideTabs) return;\r\n",
            "    vetra.ui.setPanelVisible(\"tab-bar\", Boolean(nearTop));\r\n",
            "});\r\n\r\n",
            "vetra.on(\"tab_activated\", (tabId) => {\r\n",
            "    vetra.log(`Activated tab #${tabId}`);\r\n",
            "});\r\n",
        );
        assert_eq!(
            migrate_or_seed_user_script_js(Some(legacy_dec18_crlf)).as_deref(),
            Some(DEFAULT_INIT_JS)
        );

        let legacy_dec19 = concat!(
            "// Vetra default behavior script (QuickJS / ES2020+)\n",
            "// Hot-reloaded automatically on save.\n\n",
            "// Force discard all inactive tabs: Ctrl+Shift+D\n",
            "vetra.bind(\"Ctrl+Shift+D\", () => {\n",
            "    vetra.tabs.discardInactive();\n",
            "    vetra.log(\"Discarded inactive tabs\");\n",
            "});\n\n",
            "vetra.on(\"tab_activated\", (tabId) => {\n",
            "    vetra.log(`Activated tab #${tabId}`);\n",
            "});\n",
        );
        assert_eq!(
            migrate_or_seed_user_script_js(Some(legacy_dec19)).as_deref(),
            Some(DEFAULT_INIT_JS)
        );

        let legacy_dec21 = concat!(
            "// Vetra default behavior script (QuickJS / ES2020+)\n",
            "// Hot-reloaded automatically on save.\n\n",
            "vetra.on(\"tab_activated\", (tabId) => {\n",
            "    vetra.log(`Activated tab #${tabId}`);\n",
            "});\n",
        );
        assert_eq!(
            migrate_or_seed_user_script_js(Some(legacy_dec21)).as_deref(),
            Some(DEFAULT_INIT_JS)
        );

        let user_customized = format!(
            "{legacy_dec21}\nvetra.bind(\"Ctrl+Shift+X\", () => vetra.tabs.open(\"https://example.com\"));\n"
        );
        assert_eq!(
            migrate_or_seed_user_script_js(Some(&user_customized)),
            None,
            "customized user init.js must never be overwritten"
        );
        assert_eq!(
            migrate_or_seed_user_script_js(Some("")),
            None,
            "intentionally emptied user init.js must never be overwritten"
        );
    }

    #[test]
    fn unload_inactive_runs_without_discard_inactive_alias_and_migrates_previous_default() {
        let mut engine = ScriptEngine::new().expect("create script engine");
        let cmds = engine
            .load_script("vetra.tabs.unloadInactive();")
            .expect("vetra.tabs.unloadInactive() must exist");
        assert_eq!(cmds, vec![BrowserCommand::UnloadInactiveTabs]);
        assert!(
            engine.load_script("vetra.tabs.discardInactive();").is_err(),
            "legacy discardInactive() alias must not remain exposed"
        );
        assert!(
            DEFAULT_INIT_JS.contains("unloadInactive()"),
            "default_init.js must document unloadInactive()"
        );
        assert!(
            !DEFAULT_INIT_JS.contains("discard"),
            "default_init.js must not mention discard"
        );
        let prev_default = DEFAULT_INIT_JS.replace("unloadInactive()", "discardInactive()");
        assert_eq!(
            migrate_or_seed_user_script_js(Some(&prev_default)).as_deref(),
            Some(DEFAULT_INIT_JS),
            "previous untouched default_init.js with discardInactive() must auto-migrate"
        );
    }

    #[test]
    fn browser_shortcut_parser_and_display_formatter_handle_punctuation_cyrillic_and_reject_typing_keys()
     {
        use super::{format_shortcut_display, parse_browser_shortcut};

        assert_eq!(parse_browser_shortcut("t"), None);
        assert_eq!(parse_browser_shortcut("Shift+T"), None);
        assert_eq!(parse_browser_shortcut("Space"), None);

        assert_eq!(parse_browser_shortcut("Ctrl+Ц"), Some("ctrl+w".to_string()));
        assert_eq!(parse_browser_shortcut("Ctrl+,"), Some("ctrl+,".to_string()));
        assert_eq!(parse_browser_shortcut("F5"), Some("f5".to_string()));
        assert_eq!(
            parse_browser_shortcut("Shift+F5"),
            Some("shift+f5".to_string())
        );
        assert_eq!(
            parse_browser_shortcut("ctrl+shift+tab"),
            Some("ctrl+shift+tab".to_string())
        );

        assert_eq!(
            format_shortcut_display("ctrl+shift+tab").as_deref(),
            Some("Ctrl+Shift+Tab")
        );
        assert_eq!(
            format_shortcut_display("alt+left").as_deref(),
            Some("Alt+Left")
        );
        assert_eq!(format_shortcut_display("ctrl+,").as_deref(), Some("Ctrl+,"));
        assert_eq!(format_shortcut_display("f11").as_deref(), Some("F11"));
        assert_eq!(
            format_shortcut_display("ctrl+pagedown").as_deref(),
            Some("Ctrl+PageDown")
        );
    }
}
