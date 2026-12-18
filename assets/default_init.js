// Vetra default behavior script (QuickJS / ES2020+)
// Hot-reloaded automatically on save.

// Force discard all inactive tabs: Ctrl+Shift+D
vetra.bind("Ctrl+Shift+D", () => {
    vetra.tabs.discardInactive();
    vetra.log("Discarded inactive tabs");
});

vetra.on("tab_activated", (tabId) => {
    vetra.log(`Activated tab #${tabId}`);
});
