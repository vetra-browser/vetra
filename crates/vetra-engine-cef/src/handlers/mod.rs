pub(crate) mod context_menu;
pub(crate) mod display;
pub(crate) mod download;
pub(crate) mod favicon_fetch;
pub(crate) mod focus;
pub(crate) mod js_dialog;
pub(crate) mod keyboard;
pub(crate) mod life_span;
pub(crate) mod load;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod permission;
pub(crate) mod request;
pub(crate) mod search_suggest;
pub(crate) mod url_fetch;

use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, CefString, Client, ContextMenuHandler, DisplayHandler, DownloadHandler, FocusHandler,
    Frame, ImplClient, ImplFrame, ImplListValue, ImplProcessMessage, JsdialogHandler,
    KeyboardHandler, LifeSpanHandler, LoadHandler, PermissionHandler, ProcessId, ProcessMessage,
    RequestHandler, WrapClient, wrap_client,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;

#[derive(Clone)]
struct ClientHandlers {
    life_span: LifeSpanHandler,
    display: DisplayHandler,
    focus: FocusHandler,
    load: LoadHandler,
    request: RequestHandler,
    keyboard: KeyboardHandler,
    js_dialog: JsdialogHandler,
    context_menu: ContextMenuHandler,
    download: DownloadHandler,
    permission: PermissionHandler,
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

        fn focus_handler(&self) -> Option<FocusHandler> {
            Some(self.handlers.focus.clone())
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

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.handlers.context_menu.clone())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(self.handlers.download.clone())
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(self.handlers.permission.clone())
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
            let mut browser = browser;
            if msg_name == media::IPC_CONTEXT_TARGET {
                let link_text = message
                    .argument_list()
                    .map(|args| CefString::from(&args.string(0)).to_string())
                    .unwrap_or_default();
                let mut state = self.shared.lock().expect("cef state lock");
                if !state.shutting_down
                    && is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                {
                    if link_text.trim().is_empty() {
                        state.last_context_link_text.remove(&self.tab_id);
                    } else {
                        state.last_context_link_text.insert(self.tab_id, link_text);
                    }
                }
                return 1;
            }
            if msg_name == media::IPC_CONTEXT_IMAGE_DATA {
                let data_url = message
                    .argument_list()
                    .map(|args| CefString::from(&args.string(0)).to_string())
                    .unwrap_or_default();
                if data_url.starts_with("data:image/png;base64,") {
                    let valid = {
                        let state = self.shared.lock().expect("cef state lock");
                        !state.shutting_down
                            && is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                    };
                    if valid {
                        crate::page_ops::start_copy_image_download(
                            browser.as_deref(),
                            self.tab_id,
                            &data_url,
                            "",
                            false,
                            Arc::downgrade(&self.shared),
                            self.pump_wake.clone(),
                        );
                    }
                }
                return 1;
            }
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
        focus: focus::new(tab_id, shared.clone(), pump_wake.clone()),
        load: load::new(tab_id, shared.clone()),
        request: request::new(tab_id, shared.clone(), pump_wake.clone()),
        keyboard: keyboard::new(tab_id, shared.clone(), pump_wake.clone()),
        js_dialog: js_dialog::new(tab_id, shared.clone(), pump_wake.clone()),
        context_menu: context_menu::new(tab_id, shared.clone(), pump_wake.clone()),
        download: download::new(tab_id, shared.clone()),
        permission: permission::new(tab_id, shared.clone(), pump_wake.clone()),
    };
    VetraClient::new(tab_id, shared, pump_wake, handlers)
}
