use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, DragData, DragHandler, DragOperationsMask, ImplDragData, ImplDragHandler,
    WrapDragHandler, wrap_drag_handler,
};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use vetra_core::TabId;
use vetra_engine::EngineEvent;

wrap_drag_handler! {
    struct VetraDragHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl DragHandler {
        fn on_drag_enter(
            &self,
            browser: Option<&mut Browser>,
            drag_data: Option<&mut DragData>,
            _mask: DragOperationsMask,
        ) -> ::std::os::raw::c_int {
            let is_file = drag_data.is_some_and(|d| d.is_file() != 0);
            if !is_file {
                return 0;
            }
            let emitted = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down || !is_current_tab_browser(&state, self.tab_id, browser) {
                    false
                } else {
                    state.recent_file_drag_enter.insert(self.tab_id, Instant::now());
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::ExternalFileDragEntered {
                            tab_id: self.tab_id,
                        },
                    );
                    true
                }
            };
            if emitted {
                notify_pump_wake_ui(&self.pump_wake);
            }
            // Return 0 so web pages with their own drop zones (file uploads, editors) still
            // receive drag/drop events normally; unhandled file drops are intercepted later in
            // `RequestHandler::on_before_browse`.
            0
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> DragHandler {
    VetraDragHandler::new(tab_id, shared, pump_wake)
}
