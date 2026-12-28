use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{
    PendingPermissionCallback, PendingPermissionPrompt, SharedState, is_current_tab_browser,
};
use cef::rc::Rc;
use cef::{
    Browser, CefString, ContentSettingTypes, ContentSettingValues, Frame, ImplMediaAccessCallback,
    ImplPermissionHandler, ImplPermissionPromptCallback, MediaAccessCallback,
    MediaAccessPermissionTypes, PermissionHandler, PermissionPromptCallback,
    PermissionRequestResult, PermissionRequestTypes, WrapPermissionHandler,
    wrap_permission_handler,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::{PermissionDecision, SitePermission, TabId, normalize_permission_origin};
use vetra_engine::{EngineEvent, PermissionPromptRequest, PermissionPromptResponse};

pub(crate) fn decode_permission_request_mask(mask: u32) -> Vec<SitePermission> {
    let mut out = Vec::new();
    let mut push_if = |flag: PermissionRequestTypes, perm: SitePermission| {
        let bit = flag.get_raw().cast_unsigned();
        if bit != 0 && (mask & bit) != 0 && !out.contains(&perm) {
            out.push(perm);
        }
    };
    push_if(
        PermissionRequestTypes::GEOLOCATION,
        SitePermission::Geolocation,
    );
    push_if(
        PermissionRequestTypes::CAMERA_STREAM,
        SitePermission::Camera,
    );
    push_if(
        PermissionRequestTypes::CAMERA_PAN_TILT_ZOOM,
        SitePermission::Camera,
    );
    push_if(
        PermissionRequestTypes::MIC_STREAM,
        SitePermission::Microphone,
    );
    push_if(
        PermissionRequestTypes::NOTIFICATIONS,
        SitePermission::Notifications,
    );
    push_if(PermissionRequestTypes::CLIPBOARD, SitePermission::Clipboard);
    push_if(PermissionRequestTypes::MIDI_SYSEX, SitePermission::Midi);
    push_if(PermissionRequestTypes::SENSORS, SitePermission::Sensors);
    push_if(
        PermissionRequestTypes::IDLE_DETECTION,
        SitePermission::IdleDetection,
    );
    push_if(
        PermissionRequestTypes::WINDOW_MANAGEMENT,
        SitePermission::WindowManagement,
    );
    push_if(
        PermissionRequestTypes::LOCAL_FONTS,
        SitePermission::LocalFonts,
    );
    push_if(
        PermissionRequestTypes::MULTIPLE_DOWNLOADS,
        SitePermission::AutomaticDownloads,
    );
    push_if(
        PermissionRequestTypes::PROTECTED_MEDIA_IDENTIFIER,
        SitePermission::ProtectedMedia,
    );
    push_if(
        PermissionRequestTypes::LOCAL_NETWORK,
        SitePermission::LocalNetwork,
    );
    push_if(
        PermissionRequestTypes::LOOPBACK_NETWORK,
        SitePermission::LoopbackNetwork,
    );
    push_if(
        PermissionRequestTypes::LOCAL_NETWORK_ACCESS_DEPRECATED,
        SitePermission::LocalNetwork,
    );
    push_if(
        PermissionRequestTypes::CAPTURED_SURFACE_CONTROL,
        SitePermission::CapturedSurfaceControl,
    );
    push_if(
        PermissionRequestTypes::IDENTITY_PROVIDER,
        SitePermission::ThirdPartySignIn,
    );
    push_if(
        PermissionRequestTypes::AR_SESSION,
        SitePermission::ArSession,
    );
    push_if(
        PermissionRequestTypes::VR_SESSION,
        SitePermission::VrSession,
    );
    push_if(
        PermissionRequestTypes::POINTER_LOCK,
        SitePermission::PointerLock,
    );
    push_if(
        PermissionRequestTypes::KEYBOARD_LOCK,
        SitePermission::KeyboardLock,
    );
    push_if(
        PermissionRequestTypes::STORAGE_ACCESS,
        SitePermission::StorageAccess,
    );
    push_if(
        PermissionRequestTypes::TOP_LEVEL_STORAGE_ACCESS,
        SitePermission::StorageAccess,
    );
    push_if(
        PermissionRequestTypes::FILE_SYSTEM_ACCESS,
        SitePermission::FileSystemAccess,
    );
    out
}

pub(crate) fn decode_media_access_mask(mask: u32) -> Vec<SitePermission> {
    let mut out = Vec::new();
    let has = |flag: MediaAccessPermissionTypes| -> bool {
        let bit = flag.get_raw().cast_unsigned();
        bit != 0 && (mask & bit) != 0
    };
    if has(MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE) {
        out.push(SitePermission::Camera);
    }
    if has(MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE) {
        out.push(SitePermission::Microphone);
    }
    if has(MediaAccessPermissionTypes::DESKTOP_VIDEO_CAPTURE)
        || has(MediaAccessPermissionTypes::DESKTOP_AUDIO_CAPTURE)
    {
        out.push(SitePermission::ScreenCapture);
    }
    out
}

pub(crate) fn site_permission_to_content_setting_type(
    permission: SitePermission,
) -> Option<ContentSettingTypes> {
    match permission {
        SitePermission::Geolocation => Some(ContentSettingTypes::GEOLOCATION),
        SitePermission::Camera => Some(ContentSettingTypes::MEDIASTREAM_CAMERA),
        SitePermission::Microphone => Some(ContentSettingTypes::MEDIASTREAM_MIC),
        SitePermission::Notifications => Some(ContentSettingTypes::NOTIFICATIONS),
        SitePermission::Clipboard => Some(ContentSettingTypes::CLIPBOARD_READ_WRITE),
        SitePermission::ScreenCapture => None,
        SitePermission::Bluetooth => Some(ContentSettingTypes::BLUETOOTH_GUARD),
        SitePermission::Usb => Some(ContentSettingTypes::USB_GUARD),
        SitePermission::Serial => Some(ContentSettingTypes::SERIAL_GUARD),
        SitePermission::Hid => Some(ContentSettingTypes::HID_GUARD),
        SitePermission::Midi => Some(ContentSettingTypes::MIDI_SYSEX),
        SitePermission::FileSystemAccess => Some(ContentSettingTypes::FILE_SYSTEM_WRITE_GUARD),
        SitePermission::Sound => Some(ContentSettingTypes::SOUND),
        SitePermission::Autoplay => Some(ContentSettingTypes::AUTOPLAY),
        SitePermission::Popups => Some(ContentSettingTypes::POPUPS),
        SitePermission::AutomaticDownloads => Some(ContentSettingTypes::AUTOMATIC_DOWNLOADS),
        SitePermission::AutoPictureInPicture => Some(ContentSettingTypes::AUTO_PICTURE_IN_PICTURE),
        SitePermission::AutomaticFullscreen => Some(ContentSettingTypes::AUTOMATIC_FULLSCREEN),
        SitePermission::WindowManagement => Some(ContentSettingTypes::WINDOW_MANAGEMENT),
        SitePermission::ProtectedMedia => Some(ContentSettingTypes::PROTECTED_MEDIA_IDENTIFIER),
        SitePermission::Cookies => Some(ContentSettingTypes::COOKIES),
        SitePermission::StorageAccess => Some(ContentSettingTypes::STORAGE_ACCESS),
        SitePermission::InsecureContent => Some(ContentSettingTypes::MIXEDSCRIPT),
        SitePermission::LocalNetwork => Some(ContentSettingTypes::LOCAL_NETWORK),
        SitePermission::LoopbackNetwork => Some(ContentSettingTypes::LOOPBACK_NETWORK),
        SitePermission::BackgroundSync => Some(ContentSettingTypes::BACKGROUND_SYNC),
        SitePermission::PaymentHandler => Some(ContentSettingTypes::PAYMENT_HANDLER),
        SitePermission::ThirdPartySignIn => Some(ContentSettingTypes::FEDERATED_IDENTITY_API),
        SitePermission::AutoVerify => Some(ContentSettingTypes::ANTI_ABUSE),
        SitePermission::Images => Some(ContentSettingTypes::IMAGES),
        SitePermission::JavaScript => Some(ContentSettingTypes::JAVASCRIPT),
        SitePermission::JavaScriptOptimizer => Some(ContentSettingTypes::JAVASCRIPT_OPTIMIZER),
        SitePermission::LocalFonts => Some(ContentSettingTypes::LOCAL_FONTS),
        SitePermission::Sensors => Some(ContentSettingTypes::SENSORS),
        SitePermission::IdleDetection => Some(ContentSettingTypes::IDLE_DETECTION),
        SitePermission::PointerLock => Some(ContentSettingTypes::POINTER_LOCK),
        SitePermission::KeyboardLock => Some(ContentSettingTypes::KEYBOARD_LOCK),
        SitePermission::CapturedSurfaceControl => {
            Some(ContentSettingTypes::CAPTURED_SURFACE_CONTROL)
        }
        SitePermission::VrSession => Some(ContentSettingTypes::VR),
        SitePermission::ArSession => Some(ContentSettingTypes::AR),
    }
}

pub(crate) fn decision_to_content_setting_value(
    decision: Option<PermissionDecision>,
) -> ContentSettingValues {
    match decision {
        None => ContentSettingValues::DEFAULT,
        Some(PermissionDecision::Ask) => ContentSettingValues::ASK,
        Some(PermissionDecision::Allow) => ContentSettingValues::ALLOW,
        Some(PermissionDecision::Block) => ContentSettingValues::BLOCK,
    }
}

pub(crate) fn resolve_pending_permission_callback(
    pending: PendingPermissionPrompt,
    response: PermissionPromptResponse,
) {
    match pending.callback {
        PendingPermissionCallback::Prompt { callback, .. } => {
            let result = match response {
                PermissionPromptResponse::Allow => PermissionRequestResult::ACCEPT,
                PermissionPromptResponse::Deny => PermissionRequestResult::DENY,
                PermissionPromptResponse::Dismiss => PermissionRequestResult::DISMISS,
            };
            callback.cont(result);
        }
        PendingPermissionCallback::Media {
            requested_mask,
            callback,
        } => match response {
            PermissionPromptResponse::Allow => callback.cont(requested_mask),
            PermissionPromptResponse::Deny | PermissionPromptResponse::Dismiss => callback.cancel(),
        },
    }
}

pub(crate) fn dismiss_pending_permission_callback(pending: PendingPermissionPrompt) {
    match pending.callback {
        PendingPermissionCallback::Prompt { callback, .. } => {
            callback.cont(PermissionRequestResult::IGNORE);
        }
        PendingPermissionCallback::Media { callback, .. } => {
            callback.cancel();
        }
    }
}

wrap_permission_handler! {
    struct VetraPermissionHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            let permissions = decode_media_access_mask(requested_permissions);
            if permissions.is_empty() {
                return 0;
            }
            let raw_origin = requesting_origin
                .map_or_default(std::string::ToString::to_string);
            let origin = normalize_permission_origin(&raw_origin).unwrap_or(raw_origin);
            let cb = callback.clone();
            let accepted = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || state.pending_closes.contains(&self.tab_id)
                    || !is_current_tab_browser(&state, self.tab_id, browser)
                {
                    false
                } else {
                    let request_id = state.alloc_permission_request_id();
                    debug!(
                        tab_id = ?self.tab_id,
                        request_id,
                        origin = %origin,
                        ?permissions,
                        "CEF requested media access permission"
                    );
                    state.pending_permission_prompts.push(PendingPermissionPrompt {
                        tab_id: self.tab_id,
                        request_id,
                        callback: PendingPermissionCallback::Media {
                            requested_mask: requested_permissions,
                            callback: cb.clone(),
                        },
                    });
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::PermissionPromptRequested {
                            tab_id: self.tab_id,
                            request: PermissionPromptRequest {
                                request_id,
                                origin,
                                permissions,
                                is_media_access: true,
                            },
                        },
                    );
                    true
                }
            };
            if accepted {
                notify_pump_wake_ui(&self.pump_wake);
                1
            } else {
                cb.cancel();
                1
            }
        }

        fn on_show_permission_prompt(
            &self,
            browser: Option<&mut Browser>,
            prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            let permissions = decode_permission_request_mask(requested_permissions);
            if permissions.is_empty() {
                debug!(
                    tab_id = ?self.tab_id,
                    prompt_id,
                    requested_permissions,
                    "Ignoring unsupported CEF permission prompt bitmask"
                );
                return 0;
            }
            let raw_origin = requesting_origin
                .map_or_default(std::string::ToString::to_string);
            let origin = normalize_permission_origin(&raw_origin).unwrap_or(raw_origin);
            let cb = callback.clone();
            let accepted = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || state.pending_closes.contains(&self.tab_id)
                    || !is_current_tab_browser(&state, self.tab_id, browser)
                {
                    false
                } else {
                    let request_id = state.alloc_permission_request_id();
                    debug!(
                        tab_id = ?self.tab_id,
                        request_id,
                        cef_prompt_id = prompt_id,
                        origin = %origin,
                        ?permissions,
                        "CEF requested site permission prompt"
                    );
                    state.pending_permission_prompts.push(PendingPermissionPrompt {
                        tab_id: self.tab_id,
                        request_id,
                        callback: PendingPermissionCallback::Prompt {
                            cef_prompt_id: prompt_id,
                            callback: cb.clone(),
                        },
                    });
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::PermissionPromptRequested {
                            tab_id: self.tab_id,
                            request: PermissionPromptRequest {
                                request_id,
                                origin,
                                permissions,
                                is_media_access: false,
                            },
                        },
                    );
                    true
                }
            };
            if accepted {
                notify_pump_wake_ui(&self.pump_wake);
                1
            } else {
                cb.cont(PermissionRequestResult::IGNORE);
                1
            }
        }

        fn on_dismiss_permission_prompt(
            &self,
            browser: Option<&mut Browser>,
            prompt_id: u64,
            result: PermissionRequestResult,
        ) {
            let removed = {
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                let idx = state.pending_permission_prompts.iter().position(|entry| {
                    entry.tab_id == self.tab_id
                        && matches!(
                            entry.callback,
                            PendingPermissionCallback::Prompt { cef_prompt_id, .. }
                                if cef_prompt_id == prompt_id
                        )
                });
                if let Some(i) = idx {
                    let entry = state.pending_permission_prompts.remove(i);
                    let request_id = entry.request_id;
                    debug!(
                        tab_id = ?self.tab_id,
                        request_id,
                        cef_prompt_id = prompt_id,
                        result = result.get_raw(),
                        "CEF dismissed site permission prompt"
                    );
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::PermissionPromptDismissed {
                            tab_id: self.tab_id,
                            request_id,
                        },
                    );
                    Some(entry)
                } else {
                    None
                }
            };
            if let Some(entry) = removed {
                drop(entry);
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> PermissionHandler {
    VetraPermissionHandler::new(tab_id, shared, pump_wake)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_permission_request_mask_maps_geolocation_and_combo() {
        let geo = PermissionRequestTypes::GEOLOCATION
            .get_raw()
            .cast_unsigned();
        assert_eq!(
            decode_permission_request_mask(geo),
            vec![SitePermission::Geolocation]
        );
        let cam_mic = (PermissionRequestTypes::CAMERA_STREAM
            .get_raw()
            .cast_unsigned())
            | (PermissionRequestTypes::MIC_STREAM.get_raw().cast_unsigned());
        assert_eq!(
            decode_permission_request_mask(cam_mic),
            vec![SitePermission::Camera, SitePermission::Microphone]
        );
    }

    #[test]
    fn decode_media_access_mask_maps_camera_mic_and_screen() {
        let mask = (MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE
            .get_raw()
            .cast_unsigned())
            | (MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE
                .get_raw()
                .cast_unsigned())
            | (MediaAccessPermissionTypes::DESKTOP_VIDEO_CAPTURE
                .get_raw()
                .cast_unsigned());
        assert_eq!(
            decode_media_access_mask(mask),
            vec![
                SitePermission::Camera,
                SitePermission::Microphone,
                SitePermission::ScreenCapture,
            ]
        );
    }

    #[test]
    fn all_non_screen_capture_permissions_map_to_cef_content_settings() {
        for &perm in SitePermission::ALL {
            if perm == SitePermission::ScreenCapture {
                assert!(site_permission_to_content_setting_type(perm).is_none());
            } else {
                assert!(
                    site_permission_to_content_setting_type(perm).is_some(),
                    "missing ContentSettingTypes mapping for {perm:?}"
                );
            }
        }
    }
}
