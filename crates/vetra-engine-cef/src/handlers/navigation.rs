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
        let title = if entry.title.trim().is_empty() {
            entry.url.clone()
        } else {
            entry.title
        };
        let item = NavigationHistoryEntry {
            delta,
            url: entry.url,
            title,
        };
        if entry.index == current_idx {
            current = Some(item);
        } else if entry.index < current_idx {
            back.push((entry.index, item));
        } else {
            forward.push((entry.index, item));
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
                let resolved_url = if !url.trim().is_empty() {
                    url
                } else {
                    display_url
                };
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
