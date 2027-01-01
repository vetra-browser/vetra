use super::DEFAULT_THEME_CSS;

const LEGACY_DEFAULT_THEME_V1: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 6px 12px;
    border-radius: 8px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}

#status-bar {
    display: flex;
    flex-direction: row;
    padding: 3px 10px;
    background: #14161c;
    color: #828ca3;
    border-top: 1px solid #252a38;
}
";

const LEGACY_DEFAULT_THEME_V2: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 6px 12px;
    border-radius: 8px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V3: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 6px 12px;
    border-radius: 8px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V4: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 3px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V5: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 3px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V6: &str = r"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 3px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V7: &str = r"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 8px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V8: &str = r"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 0px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 4px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V9: &str = r"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 0px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V10: &str = r"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#chrome-bottom {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #161922 0%, #1b1e28 100%);
    border-top: 1px solid #2b3040;
}

.panel {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 6px 8px;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 0px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}

/* Anonymous window theme */
#root.anonymous {
    background: #171320;
    color: #ede8f7;
}

#chrome.anonymous {
    background: linear-gradient(180deg, #251a38 0%, #1c152b 100%);
    border-bottom: 1px solid #3d2c59;
}

#chrome-bottom.anonymous {
    background: linear-gradient(180deg, #1c152b 0%, #251a38 100%);
    border-top: 1px solid #3d2c59;
}

.tab.anonymous {
    background: #2a203e;
    color: #c8bedb;
    border: 1px solid #3c2e57;
}

.tab.anonymous:hover {
    background: #36294f;
    color: #f3ecff;
}

.tab.unloaded.anonymous {
    background: #20182f;
    color: #7c6f96;
    border: 1px solid #2f2445;
}

.nav-btn.anonymous {
    background: #2a203e;
    color: #d7ceea;
    border: 1px solid #3e3059;
}

.nav-btn.anonymous:hover {
    background: #3a2c56;
    color: #ffffff;
}

.active.anonymous {
    background: linear-gradient(135deg, #5b3a8c 0%, #42286b 100%);
    color: #ffffff;
    border: 1px solid #885ec9;
}

#address-input.anonymous {
    background: #151020;
    color: #f4efff;
    border: 1px solid #433261;
}

#address-input.anonymous:hover {
    border: 1px solid #6e52a0;
}
";

const LEGACY_DEFAULT_THEME_V11: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#chrome-bottom {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #161922 0%, #1b1e28 100%);
    border-top: 1px solid #2b3040;
}

#chrome-left {
    display: flex;
    flex-direction: row;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-right: 1px solid #2b3040;
}

#chrome-right {
    display: flex;
    flex-direction: row;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-left: 1px solid #2b3040;
}

.panel {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 6px 8px;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 0px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}

/* Anonymous window theme */
#root.anonymous {
    background: #171320;
    color: #ede8f7;
}

#chrome.anonymous {
    background: linear-gradient(180deg, #251a38 0%, #1c152b 100%);
    border-bottom: 1px solid #3d2c59;
}

#chrome-bottom.anonymous {
    background: linear-gradient(180deg, #1c152b 0%, #251a38 100%);
    border-top: 1px solid #3d2c59;
}

#chrome-left.anonymous {
    background: linear-gradient(180deg, #251a38 0%, #1c152b 100%);
    border-right: 1px solid #3d2c59;
}

#chrome-right.anonymous {
    background: linear-gradient(180deg, #251a38 0%, #1c152b 100%);
    border-left: 1px solid #3d2c59;
}

.tab.anonymous {
    background: #2a203e;
    color: #c8bedb;
    border: 1px solid #3c2e57;
}

.tab.anonymous:hover {
    background: #36294f;
    color: #f3ecff;
}

.tab.unloaded.anonymous {
    background: #20182f;
    color: #7c6f96;
    border: 1px solid #2f2445;
}

.nav-btn.anonymous {
    background: #2a203e;
    color: #d7ceea;
    border: 1px solid #3e3059;
}

.nav-btn.anonymous:hover {
    background: #3a2c56;
    color: #ffffff;
}

.active.anonymous {
    background: linear-gradient(135deg, #5b3a8c 0%, #42286b 100%);
    color: #ffffff;
    border: 1px solid #885ec9;
}

#address-input.anonymous {
    background: #151020;
    color: #f4efff;
    border: 1px solid #433261;
}

#address-input.anonymous:hover {
    border: 1px solid #6e52a0;
}
";

pub(super) const LEGACY_DEFAULT_THEMES: &[&str] = &[
    LEGACY_DEFAULT_THEME_V1,
    LEGACY_DEFAULT_THEME_V2,
    LEGACY_DEFAULT_THEME_V3,
    LEGACY_DEFAULT_THEME_V4,
    LEGACY_DEFAULT_THEME_V5,
    LEGACY_DEFAULT_THEME_V6,
    LEGACY_DEFAULT_THEME_V7,
    LEGACY_DEFAULT_THEME_V8,
    LEGACY_DEFAULT_THEME_V9,
    LEGACY_DEFAULT_THEME_V10,
    LEGACY_DEFAULT_THEME_V11,
    DEFAULT_THEME_CSS,
];
