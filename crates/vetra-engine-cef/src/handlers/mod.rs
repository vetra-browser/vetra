pub(crate) mod display;
pub(crate) mod js_dialog;
pub(crate) mod keyboard;
pub(crate) mod life_span;
pub(crate) mod load;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod request;

use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, CefString, Client, DisplayHandler, Frame, ImplClient, ImplFrame, ImplListValue,
    ImplProcessMessage, JsdialogHandler, KeyboardHandler, LifeSpanHandler, LoadHandler, ProcessId,
    ProcessMessage, RequestHandler, WrapClient, wrap_client,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;

#[derive(Clone)]
struct ClientHandlers {
    life_span: LifeSpanHandler,
    display: DisplayHandler,
    load: LoadHandler,
    request: RequestHandler,
    keyboard: KeyboardHandler,
    js_dialog: JsdialogHandler,
}

wrap_client! {
    struct VetraClient {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
        handlers: ClientHandlers,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.handlers.life_span.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.handlers.display.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.handlers.load.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.handlers.request.clone())
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(self.handlers.keyboard.clone())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(self.handlers.js_dialog.clone())
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let Some(message) = message else {
                return 0;
            };
            let msg_name = CefString::from(&message.name()).to_string();
            if msg_name != media::IPC_MEDIA_PLAYING {
                return 0;
            }
            {
                let state = self.shared.lock().expect("cef state lock");
                if state.shutting_down || !is_current_tab_browser(&state, self.tab_id, browser) {
                    return 1;
                }
            }
            let frame_id = frame
                .map(|f| CefString::from(&f.identifier()).to_string())
                .unwrap_or_default();
            let (is_playing, is_audible) = message
                .argument_list()
                .map(|args| {
                    let playing = args.bool(0) != 0;
                    let audible = playing && args.bool(1) != 0;
                    (playing, audible)
                })
                .unwrap_or((false, false));
            if media::record_frame_media_state(
                &self.shared,
                self.tab_id,
                &frame_id,
                is_playing,
                is_audible,
            ) {
                notify_pump_wake_ui(&self.pump_wake);
            }
            1
        }
    }
}

pub(crate) fn new_client(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> Client {
    let handlers = ClientHandlers {
        life_span: life_span::new(tab_id, shared.clone(), pump_wake.clone()),
        display: display::new(tab_id, shared.clone(), pump_wake.clone()),
        load: load::new(tab_id, shared.clone()),
        request: request::new(tab_id, shared.clone(), pump_wake.clone()),
        keyboard: keyboard::new(tab_id, shared.clone(), pump_wake.clone()),
        js_dialog: js_dialog::new(tab_id, shared.clone(), pump_wake.clone()),
    };
    VetraClient::new(tab_id, shared, pump_wake, handlers)
}
