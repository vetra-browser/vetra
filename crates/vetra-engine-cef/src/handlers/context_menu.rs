use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{ActiveCefContextMenu, SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, CefString, CefStringList, ContextMenuHandler, ContextMenuMediaType, ContextMenuParams,
    Frame, ImplContextMenuHandler, ImplContextMenuParams, ImplFrame, ImplMenuModel,
    ImplRunContextMenuCallback, ImplRunQuickMenuCallback, MenuModel, Point,
    QuickMenuEditStateFlags, RunContextMenuCallback, RunQuickMenuCallback, Size,
    WrapContextMenuHandler, wrap_context_menu_handler,
};
use std::collections::HashSet;
use std::ffi::CStr;
use std::sync::{Arc, Mutex, OnceLock};
use tracing::debug;
use vetra_core::{
    PageContextEditFlags, PageContextMediaFlags, PageContextMediaKind, PageContextMenuRequest,
    TabId,
};
use vetra_engine::EngineEvent;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ContextCommandIds {
    pub(crate) copy_image: i32,
    pub(crate) save_image_as: i32,
    pub(crate) save_link_as: i32,
    pub(crate) save_av_as: i32,
    pub(crate) copy_video_frame: i32,
    pub(crate) save_video_frame_as: i32,
    pub(crate) picture_in_picture: i32,
    pub(crate) media_loop: i32,
    pub(crate) media_controls: i32,
    pub(crate) copy_link_to_text: i32,
    pub(crate) reload_frame: i32,
}

fn lookup_cmd_id(name: &CStr) -> i32 {
    unsafe { cef::sys::cef_id_for_command_id_name(name.as_ptr()) }
}

pub(crate) fn command_ids() -> &'static ContextCommandIds {
    static IDS: OnceLock<ContextCommandIds> = OnceLock::new();
    IDS.get_or_init(|| ContextCommandIds {
        copy_image: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_COPYIMAGE),
        save_image_as: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_SAVEIMAGEAS),
        save_link_as: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_SAVELINKAS),
        save_av_as: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_SAVEAVAS),
        copy_video_frame: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_COPYVIDEOFRAME),
        save_video_frame_as: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_SAVEVIDEOFRAMEAS),
        picture_in_picture: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_PICTUREINPICTURE),
        media_loop: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_LOOP),
        media_controls: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_CONTROLS),
        copy_link_to_text: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_COPYLINKTOTEXT),
        reload_frame: lookup_cmd_id(cef::resources::IDC_CONTENT_CONTEXT_RELOADFRAME),
    })
}

fn is_model_cmd_enabled(model: Option<&MenuModel>, cmd_id: i32) -> bool {
    cmd_id > 0 && model.is_some_and(|m| m.index_of(cmd_id) >= 0 && m.is_enabled(cmd_id) != 0)
}

fn collect_enabled_commands(model: Option<&MenuModel>) -> HashSet<i32> {
    let ids = command_ids();
    let mut enabled = HashSet::new();
    for candidate in [
        ids.copy_image,
        ids.save_image_as,
        ids.save_link_as,
        ids.save_av_as,
        ids.copy_video_frame,
        ids.save_video_frame_as,
        ids.picture_in_picture,
        ids.media_loop,
        ids.media_controls,
        ids.copy_link_to_text,
        ids.reload_frame,
    ] {
        if is_model_cmd_enabled(model, candidate) {
            enabled.insert(candidate);
        }
    }
    enabled
}

/// Resolves whether the context menu targets an embedded subframe (`<iframe>` / `<frame>`)
/// and its frame URL.
///
/// Never inspect `CM_TYPEFLAG_FRAME` from `ContextMenuParams::type_flags()`: Chromium populates
/// `ContextMenuParams::frame_url` on the top-level main frame too, causing CEF's
/// `CefContextMenuParamsImpl::GetTypeFlags()` to set `CM_TYPEFLAG_FRAME` on every normal page.
fn resolve_subframe_state(
    frame_is_main: Option<bool>,
    params_frame_url: &str,
    cef_frame_url: &str,
) -> (bool, String) {
    let is_subframe = frame_is_main == Some(false);
    if !is_subframe {
        return (false, String::new());
    }
    let trimmed_params = params_frame_url.trim();
    let url = if !trimmed_params.is_empty() {
        trimmed_params.to_string()
    } else {
        cef_frame_url.trim().to_string()
    };
    (true, url)
}

wrap_context_menu_handler! {
    struct VetraContextMenuHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl ContextMenuHandler {
        fn run_context_menu(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            let cb = callback.clone();
            let Some(params) = params else {
                cb.cancel();
                return 1;
            };

            let mut browser = browser;
            let valid_browser = {
                let state = self.shared.lock().expect("cef state lock");
                !state.shutting_down
                    && is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
            };
            if !valid_browser {
                cb.cancel();
                return 1;
            }

            let ids = command_ids();
            let model_ref = model.as_deref();
            let enabled_commands = collect_enabled_commands(model_ref);

            let frame_id = frame
                .as_ref()
                .map(|f| CefString::from(&f.identifier()).to_string())
                .unwrap_or_default();
            let frame_is_main = frame.as_ref().map(|f| f.is_main() != 0);
            let cef_frame_url = frame
                .as_ref()
                .filter(|f| f.is_main() == 0)
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();

            let media_kind = match params.media_type() {
                ContextMenuMediaType::IMAGE => PageContextMediaKind::Image,
                ContextMenuMediaType::VIDEO => PageContextMediaKind::Video,
                ContextMenuMediaType::AUDIO => PageContextMediaKind::Audio,
                _ => PageContextMediaKind::None,
            };

            let raw_mf =
                cef::sys::cef_context_menu_media_state_flags_t::from(params.media_state_flags()).0;
            let has_mf = |flag: cef::sys::cef_context_menu_media_state_flags_t| -> bool {
                (raw_mf & flag.0) != 0
            };
            let media_flags = PageContextMediaFlags {
                in_error: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_IN_ERROR,
                ),
                paused: has_mf(cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_PAUSED),
                muted: has_mf(cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_MUTED),
                looping: has_mf(cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_LOOP),
                can_save: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_CAN_SAVE,
                ) || enabled_commands.contains(&ids.save_av_as),
                has_audio: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_HAS_AUDIO,
                ),
                can_toggle_controls: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_CAN_TOGGLE_CONTROLS,
                ) || matches!(
                    media_kind,
                    PageContextMediaKind::Video | PageContextMediaKind::Audio
                ),
                controls_visible: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_CONTROLS,
                ),
                can_picture_in_picture: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_CAN_PICTURE_IN_PICTURE,
                ) || enabled_commands.contains(&ids.picture_in_picture),
                in_picture_in_picture: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_PICTURE_IN_PICTURE,
                ),
                can_loop: has_mf(
                    cef::sys::cef_context_menu_media_state_flags_t::CM_MEDIAFLAG_CAN_LOOP,
                ) || matches!(
                    media_kind,
                    PageContextMediaKind::Video | PageContextMediaKind::Audio
                ),
                can_copy_video_frame: enabled_commands.contains(&ids.copy_video_frame),
                can_save_video_frame: enabled_commands.contains(&ids.save_video_frame_as),
            };

            let raw_ef =
                cef::sys::cef_context_menu_edit_state_flags_t::from(params.edit_state_flags()).0;
            let has_ef = |flag: cef::sys::cef_context_menu_edit_state_flags_t| -> bool {
                (raw_ef & flag.0) != 0
            };
            let edit_flags = PageContextEditFlags {
                can_undo: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_UNDO,
                ),
                can_redo: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_REDO,
                ),
                can_cut: has_ef(cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_CUT),
                can_copy: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_COPY,
                ),
                can_paste: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_PASTE,
                ),
                can_paste_plain: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_PASTE,
                ),
                can_delete: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_DELETE,
                ),
                can_select_all: has_ef(
                    cef::sys::cef_context_menu_edit_state_flags_t::CM_EDITFLAG_CAN_SELECT_ALL,
                ),
            };

            let mut suggestions_list = CefStringList::new();
            let _ = params.dictionary_suggestions(Some(&mut suggestions_list));
            let dictionary_suggestions: Vec<String> = suggestions_list
                .into_iter()
                .filter(|s| !s.trim().is_empty())
                .collect();

            let link_url = CefString::from(&params.link_url()).to_string();
            let title_fallback = CefString::from(&params.title_text()).to_string();
            let source_url = CefString::from(&params.source_url()).to_string();
            let raw_page_url = CefString::from(&params.page_url()).to_string();
            let (_, vis_disp) =
                crate::handlers::navigation::inspect_visible_navigation_urls(browser.as_deref());
            let page_url = crate::handlers::navigation::resolve_navigation_entry_url(
                &raw_page_url,
                &vis_disp,
            );
            let raw_frame_url = CefString::from(&params.frame_url()).to_string();
            let (is_subframe, frame_url) =
                resolve_subframe_state(frame_is_main, &raw_frame_url, &cef_frame_url);
            let selection_text = CefString::from(&params.selection_text()).to_string();
            let misspelled_word = CefString::from(&params.misspelled_word()).to_string();
            let has_image_contents = params.has_image_contents() != 0;
            let is_editable = params.is_editable() != 0;
            let x_dip = params.xcoord();
            let y_dip = params.ycoord();

            let stale_prev = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down {
                    None
                } else {
                    let captured_link_text = state
                        .last_context_link_text
                        .remove(&self.tab_id)
                        .unwrap_or_default();
                    let link_text = if !link_url.trim().is_empty() {
                        if !captured_link_text.trim().is_empty() {
                            captured_link_text
                        } else {
                            title_fallback
                        }
                    } else {
                        String::new()
                    };
                    let menu_id = state.alloc_context_menu_id();
                    let request = PageContextMenuRequest {
                        menu_id,
                        x_dip,
                        y_dip,
                        page_url,
                        frame_url,
                        is_subframe,
                        link_url,
                        link_text,
                        source_url,
                        has_image_contents,
                        media_kind,
                        media_flags,
                        selection_text,
                        can_copy_link_to_text: enabled_commands.contains(&ids.copy_link_to_text),
                        is_editable,
                        edit_flags,
                        misspelled_word,
                        dictionary_suggestions,
                    };
                    debug!(
                        tab_id = ?self.tab_id,
                        menu_id,
                        x_dip,
                        y_dip,
                        is_editable,
                        is_subframe,
                        ?media_kind,
                        has_link = !request.link_url.is_empty(),
                        has_selection = !request.selection_text.is_empty(),
                        "CEF intercepted page context menu"
                    );
                    let prev = state.active_context_menus.insert(
                        self.tab_id,
                        ActiveCefContextMenu {
                            menu_id,
                            frame_id,
                            callback: cb.clone(),
                            enabled_commands,
                        },
                    );
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::ContextMenuRequested {
                            tab_id: self.tab_id,
                            request,
                        },
                    );
                    prev
                }
            };

            if let Some(prev) = stale_prev {
                prev.callback.cancel();
            }
            if self.shared.lock().expect("cef state lock").shutting_down {
                cb.cancel();
                return 1;
            }
            notify_pump_wake_ui(&self.pump_wake);
            1
        }

        fn run_quick_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _location: Option<&Point>,
            _size: Option<&Size>,
            _edit_state_flags: QuickMenuEditStateFlags,
            callback: Option<&mut RunQuickMenuCallback>,
        ) -> ::std::os::raw::c_int {
            if let Some(cb) = callback {
                cb.cancel();
            }
            1
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> ContextMenuHandler {
    VetraContextMenuHandler::new(tab_id, shared, pump_wake)
}

#[cfg(test)]
mod tests {
    use super::resolve_subframe_state;

    #[test]
    fn resolve_subframe_state_ignores_populated_main_frame_url() {
        assert_eq!(
            resolve_subframe_state(
                Some(true),
                "https://example.com/page",
                "https://example.com/page"
            ),
            (false, String::new())
        );
        assert_eq!(
            resolve_subframe_state(None, "https://example.com/page", ""),
            (false, String::new())
        );
    }

    #[test]
    fn resolve_subframe_state_detects_child_frame_and_falls_back_to_cef_frame_url() {
        assert_eq!(
            resolve_subframe_state(
                Some(false),
                "https://embed.example.com/player",
                "about:blank"
            ),
            (true, "https://embed.example.com/player".to_string())
        );
        assert_eq!(
            resolve_subframe_state(Some(false), "  ", "https://embed.example.com/fallback"),
            (true, "https://embed.example.com/fallback".to_string())
        );
    }
}
