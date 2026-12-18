// Vetra default behavior script (QuickJS / ES2020+)
// Hot-reloaded automatically on save.

let tabBarVisible = true;
let autoHideTabs = false;

// Toggle tab bar manually: Ctrl+B
vetra.bind("Ctrl+B", () => {
    tabBarVisible = !tabBarVisible;
    vetra.ui.setPanelVisible("tab-bar", tabBarVisible);
    vetra.log(`Tab bar visible: ${tabBarVisible}`);
});

// Toggle auto-hide mode for tab bar: Ctrl+Shift+B
vetra.bind("Ctrl+Shift+B", () => {
    autoHideTabs = !autoHideTabs;
    if (!autoHideTabs) {
        tabBarVisible = true;
        vetra.ui.setPanelVisible("tab-bar", true);
    }
    vetra.log(`Auto-hide tab bar: ${autoHideTabs}`);
});

// Force discard all inactive tabs: Ctrl+Shift+D
vetra.bind("Ctrl+Shift+D", () => {
    vetra.tabs.discardInactive();
    vetra.log("Discarded inactive tabs");
});

// Auto-hide tab bar when pointer leaves/enters top edge
vetra.on("pointer_top_edge", (nearTop) => {
    if (!autoHideTabs) return;
    vetra.ui.setPanelVisible("tab-bar", Boolean(nearTop));
});

vetra.on("tab_activated", (tabId) => {
    vetra.log(`Activated tab #${tabId}`);
});
