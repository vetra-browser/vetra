pub(crate) mod display;
pub(crate) mod js_dialog;
pub(crate) mod keyboard;
pub(crate) mod life_span;
pub(crate) mod load;
pub(crate) mod navigation;
pub(crate) mod request;

use crate::app::PumpWakeSlot;
use crate::state::SharedState;
use cef::rc::Rc;
use cef::{
    Client, DisplayHandler, ImplClient, JsdialogHandler, KeyboardHandler, LifeSpanHandler,
    LoadHandler, RequestHandler, WrapClient, wrap_client,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;

wrap_client! {
    struct VetraClient {
        life_span: LifeSpanHandler,
        display: DisplayHandler,
        load: LoadHandler,
        request: RequestHandler,
        keyboard: KeyboardHandler,
        js_dialog: JsdialogHandler,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.life_span.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.load.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.request.clone())
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(self.keyboard.clone())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(self.js_dialog.clone())
        }
    }
}

pub(crate) fn new_client(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> Client {
    let life_span = life_span::new(tab_id, shared.clone(), pump_wake.clone());
    let display = display::new(tab_id, shared.clone(), pump_wake.clone());
    let load = load::new(tab_id, shared.clone());
    let request = request::new(tab_id, shared.clone());
    let keyboard = keyboard::new(tab_id, shared.clone(), pump_wake.clone());
    let js_dialog = js_dialog::new(tab_id, shared, pump_wake);
    VetraClient::new(life_span, display, load, request, keyboard, js_dialog)
}
