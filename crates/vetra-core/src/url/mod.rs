mod display;
mod internal_page;
mod normalize;
mod search_engine;
#[cfg(test)]
mod tests;

pub use display::{
    UrlDisplaySegment, UrlDisplaySettings, UrlDisplayTone, UrlPart, UrlPartDisplayMode,
    format_url_for_display, split_url_for_display_highlight,
};
pub use internal_page::{InternalPage, SettingsSection, strip_view_source_prefix};
pub(crate) use normalize::normalize_navigation_target;
pub use normalize::{
    file_path_to_url, is_recordable_history_url, normalize_favicon_url_key, normalize_url,
    normalize_url_with_search_engine, sanitize_address_bar_paste, url_origin_key,
};
pub use search_engine::{SearchEngine, encode_search_query};
