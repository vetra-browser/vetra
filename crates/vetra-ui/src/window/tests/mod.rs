use raw_window_handle::RawWindowHandle;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;
use vetra_engine::{EngineBuildInfo, EngineError, EngineEvent, ViewportRect, WebEngine};

mod popups_and_placement;
mod scrims_and_runtime;
mod startup_and_core;
mod tab_bar_and_switching;
mod tabs_menus_and_settings;
mod toolbar_and_drag;

/// Shared mock `WebEngine` for unit tests in `window::tests::*`, recording
/// tab loads, active-tab switches, and unloads without spawning CEF.
#[derive(Default)]
pub(super) struct RecordingEngine {
    pub(super) ensure_calls: Cell<usize>,
    pub(super) set_active_calls: Cell<usize>,
    pub(super) unload_calls: Cell<usize>,
    pub(super) loaded: RefCell<Vec<TabId>>,
    pub(super) active: Cell<Option<TabId>>,
}

impl WebEngine for RecordingEngine {
    fn backend_name(&self) -> &'static str {
        "recording-test"
    }

    fn build_info(&self) -> EngineBuildInfo {
        EngineBuildInfo {
            display_name: "Test".to_string(),
            source_label: None,
            source_url: None,
        }
    }

    fn attach_host(
        &self,
        _handle: RawWindowHandle,
        _viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        Ok(())
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, _url: &str) -> Result<(), EngineError> {
        self.ensure_calls.set(self.ensure_calls.get() + 1);
        self.loaded.borrow_mut().push(tab_id);
        Ok(())
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.set_active_calls.set(self.set_active_calls.get() + 1);
        self.active.set(tab_id);
        Ok(())
    }

    fn set_viewport(&self, _rect: ViewportRect) -> Result<(), EngineError> {
        Ok(())
    }

    fn navigate(&self, _tab_id: TabId, _url: &str) -> Result<(), EngineError> {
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

    fn unload_tab(&self, _tab_id: TabId) -> Result<(), EngineError> {
        self.unload_calls.set(self.unload_calls.get() + 1);
        Ok(())
    }

    fn tick(&self) {}

    fn drain_events(&self) -> Vec<EngineEvent> {
        Vec::new()
    }

    fn shutdown(&self) {}
}

struct FieldVisitor {
    field_name: &'static str,
    value: String,
}

impl tracing::field::Visit for FieldVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == self.field_name {
            self.value = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == self.field_name {
            self.value = value.to_string();
        }
    }
}

/// Shared `tracing::Subscriber` that captures `(Level, field_value)` pairs for
/// `vetra*` targets, parameterized by the recorded field name (`"message"` or
/// `"script_log"`).
pub(super) struct FieldCaptureSubscriber {
    pub(super) field_name: &'static str,
    pub(super) events: Arc<Mutex<Vec<(tracing::Level, String)>>>,
}

impl tracing::Subscriber for FieldCaptureSubscriber {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("vetra")
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if !self.enabled(event.metadata()) {
            return;
        }
        let mut visitor = FieldVisitor {
            field_name: self.field_name,
            value: String::new(),
        };
        event.record(&mut visitor);
        self.events
            .lock()
            .expect("events lock")
            .push((*event.metadata().level(), visitor.value));
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}
