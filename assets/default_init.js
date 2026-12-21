// Vetra user behavior script (QuickJS / ES2020+)
// Saved changes hot-reload automatically without restarting the browser.
//
// Available API:
//   vetra.bind("Ctrl+Shift+S", () => { ... })          // layout-independent hotkeys
//   vetra.on("tab_activated", (tabId) => { ... })      // events: "tab_activated", "pointer_top_edge"
//   vetra.ui.setPanelVisible("tab-bar", false)         // panels: "tab-bar", "url-bar"
//   vetra.tabs.open(url) | closeActive() | navigate(url) | activate(index) | discardInactive()
//   vetra.log.debug(...) | info(...) | warn(...) | error(...) | trace(...)  (vetra.log(...) === info)
//
// Logs are written to vetra.log in the profile directory (default level: info; set VETRA_LOG=debug to see debug logs).
//
// Example:
// vetra.on("tab_activated", (tabId) => {
//     vetra.log.debug(`Activated tab #${tabId}`);
// });
