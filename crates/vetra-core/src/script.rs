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

            globals
                .set("__vetra_native", native)
                .map_err(|e| ScriptError::Js(e.to_string()))?;

            ctx.eval::<(), _>(
                r#"
                globalThis.__vetra_hotkeys = Object.create(null);
                globalThis.__vetra_events = Object.create(null);

                globalThis.vetra = {
                    bind(shortcut, handler) {
                        const key = String(shortcut).toLowerCase();
                        globalThis.__vetra_hotkeys[key] = handler;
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
                    const fn = globalThis.__vetra_hotkeys[String(shortcut).toLowerCase()];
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
}
