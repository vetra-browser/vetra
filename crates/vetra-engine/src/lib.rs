use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use thiserror::Error;
use vetra_core::TabId;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Web engine initialization failed: {0}")]
    Init(String),
    #[error("Web view operation failed: {0}")]
    Operation(String),
    #[error("Unsupported platform handle")]
    UnsupportedHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewportRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    UrlChanged {
        tab_id: TabId,
        url: String,
    },
    TitleChanged {
        tab_id: TabId,
        title: String,
    },
    LoadingStateChanged {
        tab_id: TabId,
        is_loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    FaviconChanged {
        tab_id: TabId,
        png_bytes: Option<Vec<u8>>,
    },
    FullscreenChanged {
        tab_id: TabId,
        fullscreen: bool,
    },
    FullscreenExitRequested {
        tab_id: TabId,
    },
    HotkeyIntercepted {
        shortcut: String,
    },
}

/// Platform- and engine-agnostic contract between Vetra UI/core and any
/// rendering backend (CEF/Blink, Servo, WebView2, etc.).
///
/// Methods take `&self` (interior mutability) so re-entrant Win32/OS callbacks
/// fired during `tick()` or window positioning never conflict with a UI-side
/// `RefCell` borrow.
pub trait WebEngine {
    fn backend_name(&self) -> &'static str;

    /// Attaches the engine to the host window (e.g. Win32 HWND on Windows).
    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError>;

    /// Ensures a live web view exists for `tab_id` and navigates it if newly created.
    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError>;

    /// Shows `tab_id` in the host viewport and hides other live tabs.
    /// Passing `None` hides all web views (e.g. when a native internal tab is active).
    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError>;

    /// Updates the viewport rectangle of the active web view inside the host window.
    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError>;

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError>;
    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError>;
    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError>;
    fn reload(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Destroys the underlying web view / renderer process resources for `tab_id`.
    /// Metadata stays in `vetra-core`, so the tab can be seamlessly recreated later.
    fn discard_tab(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Returns native keyboard focus from the embedded webview back to the host UI window.
    fn focus_host(&self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Requests the web view of `tab_id` to exit HTML5 content fullscreen.
    /// `will_cause_resize` tells the engine whether exiting fullscreen will resize the viewport.
    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        let _ = (tab_id, will_cause_resize);
        Ok(())
    }

    /// Updates the set of browser-level shortcuts (canonical lowercased form, e.g. `"ctrl+b"`)
    /// that the engine must intercept before the web page and report via `HotkeyIntercepted`.
    fn set_intercepted_shortcuts(&self, shortcuts: &[String]) -> Result<(), EngineError> {
        let _ = shortcuts;
        Ok(())
    }

    /// Pumps the engine message loop (no-op for backends running on their own thread).
    /// Must never hold internal locks across OS message dispatch.
    fn tick(&self);

    /// Drains pending events emitted by the engine since the last call.
    fn drain_events(&self) -> Vec<EngineEvent>;

    fn shutdown(&self);
}

#[derive(Default)]
struct StubState {
    viewport: ViewportRect,
    live_tabs: HashMap<TabId, String>,
    active: Option<TabId>,
    events: Vec<EngineEvent>,
}

/// Lightweight in-memory stub engine for unit tests and headless UI development
/// when CEF binaries are not present yet.
#[derive(Default)]
pub struct StubEngine {
    state: RefCell<StubState>,
}

impl WebEngine for StubEngine {
    fn backend_name(&self) -> &'static str {
        "stub"
    }

    fn attach_host(
        &self,
        _handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.state.borrow_mut().viewport = viewport;
        Ok(())
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .live_tabs
            .entry(tab_id)
            .or_insert_with(|| initial_url.to_string());
        Ok(())
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.state.borrow_mut().active = tab_id;
        Ok(())
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        self.state.borrow_mut().viewport = rect;
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.insert(tab_id, url.to_string());
        st.events.push(EngineEvent::UrlChanged {
            tab_id,
            url: url.to_string(),
        });
        st.events.push(EngineEvent::TitleChanged {
            tab_id,
            title: format!("{url} [stub]"),
        });
        Ok(())
    }

    fn go_back(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn go_forward(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn reload(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn discard_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state.borrow_mut().live_tabs.remove(&tab_id);
        Ok(())
    }

    fn tick(&self) {}

    fn drain_events(&self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    fn shutdown(&self) {
        self.state.borrow_mut().live_tabs.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    struct ReentrantMockEngine {
        on_tick: RefCell<Option<Box<dyn Fn()>>>,
        viewport: RefCell<ViewportRect>,
    }

    impl WebEngine for ReentrantMockEngine {
        fn backend_name(&self) -> &'static str {
            "mock-reentrant"
        }
        fn attach_host(&self, _: RawWindowHandle, v: ViewportRect) -> Result<(), EngineError> {
            *self.viewport.borrow_mut() = v;
            Ok(())
        }
        fn ensure_tab_loaded(&self, _: TabId, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn set_active_tab(&self, _: Option<TabId>) -> Result<(), EngineError> {
            Ok(())
        }
        fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
            *self.viewport.borrow_mut() = rect;
            Ok(())
        }
        fn navigate(&self, _: TabId, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_back(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_forward(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn reload(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn discard_tab(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn tick(&self) {
            // Simulate Win32 message dispatch re-entering UI during tick() without holding any borrow.
            let cb = self.on_tick.borrow_mut().take();
            if let Some(f) = cb {
                f();
            }
        }
        fn drain_events(&self) -> Vec<EngineEvent> {
            Vec::new()
        }
        fn shutdown(&self) {}
    }

    #[test]
    fn reentrant_tick_allows_concurrent_engine_reads_and_viewport_updates() {
        let engine: Rc<dyn WebEngine> = Rc::new(ReentrantMockEngine {
            on_tick: RefCell::new(None),
            viewport: RefCell::new(ViewportRect::default()),
        });
        let engine_for_reentry = engine.clone();
        // Downcast-free setup via a second Rc is cleaner; test directly with concrete type too:
        let mock = Rc::new(ReentrantMockEngine {
            on_tick: RefCell::new(None),
            viewport: RefCell::new(ViewportRect::default()),
        });
        let as_trait: Rc<dyn WebEngine> = mock.clone();
        let in_cb = as_trait.clone();
        *mock.on_tick.borrow_mut() = Some(Box::new(move || {
            assert_eq!(in_cb.backend_name(), "mock-reentrant");
            in_cb
                .set_viewport(ViewportRect {
                    x: 0,
                    y: 80,
                    width: 1280,
                    height: 700,
                })
                .unwrap();
            assert!(in_cb.drain_events().is_empty());
        }));

        // Must not panic with `RefCell already mutably borrowed`.
        as_trait.tick();
        assert_eq!(mock.viewport.borrow().height, 700);
        assert_eq!(engine_for_reentry.backend_name(), "mock-reentrant");
    }
}
