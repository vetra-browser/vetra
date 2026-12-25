use cef::args::Args;
use cef::rc::Rc;
use cef::{
    App, BrowserProcessHandler, CefString, CommandLine, ImplApp, ImplBrowserProcessHandler,
    ImplCommandLine, RenderProcessHandler, WrapApp, WrapBrowserProcessHandler, api_hash,
    execute_process, wrap_app, wrap_browser_process_handler,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use vetra_engine::{EngineHostId, PumpWakeSignal};

pub(crate) type PumpWakeSlot = Arc<Mutex<HashMap<EngineHostId, Arc<PumpWakeSignal>>>>;

pub(crate) fn notify_pump_wake_ui(slot: &PumpWakeSlot) {
    let signals: Vec<Arc<PumpWakeSignal>> = slot
        .lock()
        .expect("pump wake slot lock")
        .values()
        .cloned()
        .collect();
    for sig in signals {
        sig.wake_ui_now();
    }
}

pub(crate) fn notify_pump_wake_host(slot: &PumpWakeSlot, host_id: EngineHostId) {
    let signal = slot
        .lock()
        .expect("pump wake slot lock")
        .get(&host_id)
        .cloned();
    if let Some(sig) = signal {
        sig.wake_ui_now();
    } else {
        notify_pump_wake_ui(slot);
    }
}

pub(crate) fn notify_pump_schedule_cef(slot: &PumpWakeSlot, delay_ms: i64) {
    let signals: Vec<Arc<PumpWakeSignal>> = slot
        .lock()
        .expect("pump wake slot lock")
        .values()
        .cloned()
        .collect();
    for sig in signals {
        sig.schedule_engine_work(delay_ms);
    }
}

wrap_browser_process_handler! {
    struct VetraBrowserProcessHandler {
        pump_wake: PumpWakeSlot,
    }

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            notify_pump_schedule_cef(&self.pump_wake, delay_ms);
        }

        fn on_already_running_app_relaunch(
            &self,
            _command_line: Option<&mut CommandLine>,
            _current_directory: Option<&CefString>,
        ) -> std::os::raw::c_int {
            tracing::info!(
                "Absorbed second Vetra launch against the active profile (suppressed default Chromium window)"
            );
            1
        }
    }
}

pub(crate) fn new_browser_process_handler(pump_wake: PumpWakeSlot) -> BrowserProcessHandler {
    VetraBrowserProcessHandler::new(pump_wake)
}

fn feature_list_contains(list: &str, feature_name: &str) -> bool {
    list.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .any(|token| {
            let base = token
                .split_once([':', '<'])
                .map_or(token, |(head, _)| head)
                .trim();
            base == feature_name
        })
}

pub(crate) fn resolve_permanent_scrollbar_disable_features(
    existing_enable: &str,
    existing_disable: &str,
) -> Option<String> {
    const FEATURE: &str = "OverlayScrollbar";
    if feature_list_contains(existing_enable, FEATURE)
        || feature_list_contains(existing_disable, FEATURE)
    {
        return None;
    }
    let mut parts: Vec<&str> = existing_disable
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    parts.push(FEATURE);
    Some(parts.join(","))
}

fn read_cef_switch_value(cmd: &CommandLine, name: &str) -> String {
    let key = CefString::from(name);
    if cmd.has_switch(Some(&key)) == 0 {
        return String::new();
    }
    let raw = cmd.switch_value(Some(&key));
    CefString::from(&raw).to_string()
}

wrap_app! {
    struct VetraApp {
        browser_process_handler: Option<BrowserProcessHandler>,
        render_process_handler: RenderProcessHandler,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            if let Some(cmd) = command_line {
                cmd.append_switch(Some(&CefString::from("disable-extensions")));
                cmd.append_switch(Some(&CefString::from(
                    "disable-component-extensions-with-background-pages",
                )));
                cmd.append_switch(Some(&CefString::from("disable-default-apps")));

                // Keep Chromium's permanent non-overlay Fluent scrollbar across all desktop
                // platforms (`mode/classic`, matching Vivaldi / desktop Chrome and disabling
                // macOS's default-on `OverlayScrollbar`) without clobbering existing flags.
                let existing_enable = read_cef_switch_value(cmd, "enable-features");
                let existing_disable = read_cef_switch_value(cmd, "disable-features");
                if let Some(merged) = resolve_permanent_scrollbar_disable_features(
                    &existing_enable,
                    &existing_disable,
                ) {
                    cmd.append_switch_with_value(
                        Some(&CefString::from("disable-features")),
                        Some(&CefString::from(merged.as_str())),
                    );
                }
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            self.browser_process_handler.clone()
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(self.render_process_handler.clone())
        }
    }
}

pub(crate) fn new_app(browser_process_handler: Option<BrowserProcessHandler>) -> App {
    VetraApp::new(
        browser_process_handler,
        crate::handlers::media::new_render_process_handler(),
    )
}

/// Must be called at the very start of `main()` before creating any UI.
/// If this process was launched by CEF as a renderer/GPU/utility subprocess,
/// returns `Some(exit_code)` and the caller must exit immediately.
pub fn try_execute_subprocess() -> Option<i32> {
    try_execute_subprocess_with_sandbox(std::ptr::null_mut())
}

/// Same as [`try_execute_subprocess`], forwarding a Windows CEF bootstrap `sandbox_info`
/// pointer so renderer/GPU/utility subprocesses run inside Chromium's OS-level sandbox.
pub fn try_execute_subprocess_with_sandbox(sandbox_info: *mut u8) -> Option<i32> {
    let _ = api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = VetraApp::new(None, crate::handlers::media::new_render_process_handler());
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info);
    if code >= 0 { Some(code) } else { None }
}
