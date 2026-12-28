use cef::rc::Rc;
use cef::{
    CefString, ImplNavigationEntry, ImplNavigationEntryVisitor, NavigationEntry,
    NavigationEntryVisitor, WrapNavigationEntryVisitor, wrap_navigation_entry_visitor,
};
use std::sync::{Arc, Mutex};
use vetra_engine::NavigationHistoryEntry;

#[derive(Debug, Clone)]
pub(crate) struct RawNavigationEntry {
    pub(crate) index: i32,
    pub(crate) is_current: bool,
    pub(crate) url: String,
    pub(crate) title: String,
}

pub(crate) fn resolve_navigation_entry_url(raw_url: &str, display_url: &str) -> String {
    let raw = raw_url.trim();
    let disp = display_url.trim();
    if vetra_core::strip_view_source_prefix(disp).is_some() {
        if vetra_core::strip_view_source_prefix(raw).is_some() {
            raw.to_string()
        } else if !raw.is_empty() {
            format!("view-source:{raw}")
        } else {
            disp.to_string()
        }
    } else if !raw.is_empty() {
        raw.to_string()
    } else {
        disp.to_string()
    }
}

pub(crate) fn resolve_navigation_entry_title(resolved_url: &str, raw_title: &str) -> String {
    let title = raw_title.trim();
    if vetra_core::strip_view_source_prefix(resolved_url).is_some() {
        if vetra_core::strip_view_source_prefix(title).is_some() {
            title.to_string()
        } else {
            resolved_url.to_string()
        }
    } else if title.is_empty() {
        resolved_url.to_string()
    } else {
        title.to_string()
    }
}

pub(crate) fn inspect_visible_navigation_urls(browser: Option<&cef::Browser>) -> (String, String) {
    use cef::ImplBrowserHost;
    let Some(entry) = browser
        .and_then(cef::ImplBrowser::host)
        .and_then(|h| h.visible_navigation_entry())
    else {
        return (String::new(), String::new());
    };
    if entry.is_valid() == 0 {
        return (String::new(), String::new());
    }
    (
        CefString::from(&entry.url()).to_string(),
        CefString::from(&entry.display_url()).to_string(),
    )
}

pub(crate) fn split_navigation_history(
    raw: Vec<RawNavigationEntry>,
) -> (
    Vec<NavigationHistoryEntry>,
    Option<NavigationHistoryEntry>,
    Vec<NavigationHistoryEntry>,
) {
    let Some(current_idx) = raw.iter().find(|e| e.is_current).map(|e| e.index) else {
        return (Vec::new(), None, Vec::new());
    };
    let mut back: Vec<(i32, NavigationHistoryEntry)> = Vec::new();
    let mut current: Option<NavigationHistoryEntry> = None;
    let mut forward: Vec<(i32, NavigationHistoryEntry)> = Vec::new();
    for entry in raw {
        let delta = entry.index.saturating_sub(current_idx) as isize;
        let title = resolve_navigation_entry_title(&entry.url, &entry.title);
        let item = NavigationHistoryEntry {
            delta,
            url: entry.url,
            title,
        };
        match entry.index.cmp(&current_idx) {
            std::cmp::Ordering::Equal => current = Some(item),
            std::cmp::Ordering::Less => back.push((entry.index, item)),
            std::cmp::Ordering::Greater => forward.push((entry.index, item)),
        }
    }
    back.sort_by_key(|a| std::cmp::Reverse(a.0));
    forward.sort_by_key(|a| a.0);
    (
        back.into_iter().map(|(_, e)| e).collect(),
        current,
        forward.into_iter().map(|(_, e)| e).collect(),
    )
}

wrap_navigation_entry_visitor! {
    struct VetraNavigationEntryVisitor {
        entries: Arc<Mutex<Vec<RawNavigationEntry>>>,
    }

    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            index: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(entry) = entry
                && entry.is_valid() != 0
            {
                let url = CefString::from(&entry.url()).to_string();
                let display_url = CefString::from(&entry.display_url()).to_string();
                let title = CefString::from(&entry.title()).to_string();
                let resolved_url = resolve_navigation_entry_url(&url, &display_url);
                if let Ok(mut list) = self.entries.lock() {
                    list.push(RawNavigationEntry {
                        index,
                        is_current: current != 0,
                        url: resolved_url,
                        title,
                    });
                }
            }
            1
        }
    }
}

pub(crate) fn new_visitor(entries: Arc<Mutex<Vec<RawNavigationEntry>>>) -> NavigationEntryVisitor {
    VetraNavigationEntryVisitor::new(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_view_source_prefix_in_navigation_entry_url_and_title() {
        assert_eq!(
            resolve_navigation_entry_url(
                "https://example.com/docs",
                "view-source:https://example.com/docs"
            ),
            "view-source:https://example.com/docs"
        );
        assert_eq!(
            resolve_navigation_entry_url("https://example.com/docs", "https://example.com/docs"),
            "https://example.com/docs"
        );

        let (_, cur, _) = split_navigation_history(vec![RawNavigationEntry {
            index: 0,
            is_current: true,
            url: "view-source:https://example.com/docs".to_string(),
            title: "example.com/docs".to_string(),
        }]);
        let cur = cur.expect("current entry");
        assert_eq!(cur.url, "view-source:https://example.com/docs");
        assert_eq!(cur.title, "view-source:https://example.com/docs");
    }
}
