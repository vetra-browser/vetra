use crate::storage::{escape_field, unescape_field, write_atomic};
use crate::url::InternalPage;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

const BOOKMARKS_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BookmarkId(pub u64);

impl BookmarkId {
    pub const ROOT: Self = Self(0);

    #[must_use]
    pub const fn is_root(self) -> bool {
        self.0 == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookmarkKind {
    Bookmark { url: String },
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkNode {
    pub id: BookmarkId,
    pub parent_id: BookmarkId,
    pub title: String,
    pub kind: BookmarkKind,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl BookmarkNode {
    #[must_use]
    pub const fn is_folder(&self) -> bool {
        matches!(self.kind, BookmarkKind::Folder)
    }

    #[must_use]
    pub fn url(&self) -> Option<&str> {
        match &self.kind {
            BookmarkKind::Bookmark { url } => Some(url.as_str()),
            BookmarkKind::Folder => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkError {
    EmptyUrl,
    EmptyFolderTitle,
    NotFound,
    InvalidParent,
    CycleDetected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkFolderOption {
    pub id: BookmarkId,
    pub title: String,
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkSearchHit {
    pub node: BookmarkNode,
    pub folder_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkSuggestion {
    pub url: String,
    pub title: String,
    pub display_url: String,
    pub updated_at_ms: i64,
}

/// Returns `true` when `url` is a page that can be bookmarked from the address-bar star button.
#[must_use]
pub fn is_bookmarkable_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    InternalPage::parse(trimmed).is_none()
}

/// Normalizes a user-entered bookmark URL, prepending `https://` when no scheme is present.
#[must_use]
pub fn normalize_bookmark_url_input(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("://") {
        return Some(trimmed.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
        || lower.starts_with("view-source:")
        || lower.starts_with("file:")
    {
        return Some(trimmed.to_string());
    }
    Some(format!("https://{trimmed}"))
}

/// Canonical URL key for matching whether the current tab URL is already bookmarked.
///
/// Lowercases scheme and authority and normalizes a bare root trailing slash
/// (`https://Example.COM/` == `https://example.com`) while keeping distinct paths,
/// queries, and fragments separate.
#[must_use]
pub fn normalize_bookmark_url_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(scheme_sep) = trimmed.find("://") else {
        return trimmed.to_string();
    };
    let scheme = trimmed[..scheme_sep].to_ascii_lowercase();
    let rest = &trimmed[scheme_sep + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..authority_end].to_ascii_lowercase();
    let tail = &rest[authority_end..];
    let normalized_tail = if tail == "/" { "" } else { tail };
    format!("{scheme}://{authority}{normalized_tail}")
}

fn fold_search_text(input: &str) -> String {
    input
        .chars()
        .flat_map(char::to_lowercase)
        .map(|ch| if ch == 'ё' { 'е' } else { ch })
        .collect()
}

fn normalize_search_terms(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(fold_search_text)
        .filter(|part| !part.is_empty())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkStore {
    next_id: u64,
    last_used_folder_id: BookmarkId,
    nodes: Vec<BookmarkNode>,
}

impl Default for BookmarkStore {
    fn default() -> Self {
        Self::new()
    }
}

impl BookmarkStore {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            last_used_folder_id: BookmarkId::ROOT,
            nodes: Vec::new(),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use]
    pub fn nodes(&self) -> &[BookmarkNode] {
        &self.nodes
    }

    #[must_use]
    pub fn get(&self, id: BookmarkId) -> Option<&BookmarkNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    #[must_use]
    pub fn is_folder(&self, id: BookmarkId) -> bool {
        id.is_root() || self.get(id).is_some_and(BookmarkNode::is_folder)
    }

    #[must_use]
    pub fn last_used_folder_id(&self) -> BookmarkId {
        if self.is_folder(self.last_used_folder_id) {
            self.last_used_folder_id
        } else {
            BookmarkId::ROOT
        }
    }

    fn resolve_valid_folder(&self, parent_id: BookmarkId) -> BookmarkId {
        if self.is_folder(parent_id) {
            parent_id
        } else {
            BookmarkId::ROOT
        }
    }

    /// Returns `true` if `candidate_ancestor` equals `node_id` or is an ancestor of `node_id`.
    #[must_use]
    pub fn is_ancestor_or_self(&self, candidate_ancestor: BookmarkId, node_id: BookmarkId) -> bool {
        if candidate_ancestor == node_id {
            return true;
        }
        if candidate_ancestor.is_root() {
            return true;
        }
        let mut cursor = node_id;
        let mut visited = HashSet::new();
        while !cursor.is_root() && visited.insert(cursor) {
            let Some(node) = self.get(cursor) else {
                break;
            };
            if node.parent_id == candidate_ancestor {
                return true;
            }
            cursor = node.parent_id;
        }
        false
    }

    #[must_use]
    pub fn children_of(&self, parent_id: BookmarkId) -> Vec<&BookmarkNode> {
        self.nodes
            .iter()
            .filter(|n| n.parent_id == parent_id)
            .collect()
    }

    #[must_use]
    pub fn direct_bookmark_urls(&self, folder_id: BookmarkId) -> Vec<String> {
        self.nodes
            .iter()
            .filter(|n| n.parent_id == folder_id)
            .filter_map(|n| n.url().map(str::to_string))
            .collect()
    }

    #[must_use]
    pub fn subfolders_of(&self, parent_id: BookmarkId) -> Vec<&BookmarkNode> {
        self.nodes
            .iter()
            .filter(|n| n.parent_id == parent_id && n.is_folder())
            .collect()
    }

    #[must_use]
    pub fn count_direct_children(&self, parent_id: BookmarkId) -> usize {
        self.nodes
            .iter()
            .filter(|n| n.parent_id == parent_id)
            .count()
    }

    /// Returns `(bookmarks_count, subfolders_count)` recursively inside `folder_id`.
    #[must_use]
    pub fn count_descendants(&self, folder_id: BookmarkId) -> (usize, usize) {
        let mut bookmarks = 0usize;
        let mut folders = 0usize;
        let mut stack = vec![folder_id];
        let mut visited = HashSet::new();
        while let Some(cur) = stack.pop() {
            if !visited.insert(cur) {
                continue;
            }
            for node in &self.nodes {
                if node.parent_id == cur {
                    if node.is_folder() {
                        folders += 1;
                        stack.push(node.id);
                    } else {
                        bookmarks += 1;
                    }
                }
            }
        }
        (bookmarks, folders)
    }

    #[must_use]
    pub fn find_by_url(&self, url: &str) -> Option<&BookmarkNode> {
        let key = normalize_bookmark_url_key(url);
        if key.is_empty() {
            return None;
        }
        self.nodes.iter().find(|n| {
            n.url()
                .is_some_and(|u| normalize_bookmark_url_key(u) == key)
        })
    }

    #[must_use]
    pub fn is_url_bookmarked(&self, url: &str) -> bool {
        self.find_by_url(url).is_some()
    }

    /// Adds a new bookmark inside `parent_id` (falling back to root if `parent_id` is invalid).
    ///
    /// # Errors
    ///
    /// Returns [`BookmarkError::EmptyUrl`] if `raw_url` is blank after trimming.
    pub fn add_bookmark(
        &mut self,
        parent_id: BookmarkId,
        raw_title: &str,
        raw_url: &str,
        now_ms: i64,
    ) -> Result<BookmarkId, BookmarkError> {
        let Some(url) = normalize_bookmark_url_input(raw_url) else {
            return Err(BookmarkError::EmptyUrl);
        };
        let parent = self.resolve_valid_folder(parent_id);
        let trimmed_title = raw_title.trim();
        let title = if trimmed_title.is_empty() {
            url.clone()
        } else {
            trimmed_title.to_string()
        };
        let id = BookmarkId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.nodes.push(BookmarkNode {
            id,
            parent_id: parent,
            title,
            kind: BookmarkKind::Bookmark { url },
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        });
        self.last_used_folder_id = parent;
        Ok(id)
    }

    /// Adds a new folder inside `parent_id` (falling back to root if `parent_id` is invalid).
    ///
    /// # Errors
    ///
    /// Returns [`BookmarkError::EmptyFolderTitle`] if `raw_title` is blank after trimming.
    pub fn add_folder(
        &mut self,
        parent_id: BookmarkId,
        raw_title: &str,
        now_ms: i64,
    ) -> Result<BookmarkId, BookmarkError> {
        let title = raw_title.trim();
        if title.is_empty() {
            return Err(BookmarkError::EmptyFolderTitle);
        }
        let parent = self.resolve_valid_folder(parent_id);
        let id = BookmarkId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.nodes.push(BookmarkNode {
            id,
            parent_id: parent,
            title: title.to_string(),
            kind: BookmarkKind::Folder,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        });
        Ok(id)
    }

    /// Updates an existing bookmark's title, URL, and parent folder.
    ///
    /// # Errors
    ///
    /// Returns an error if the bookmark does not exist, URL is empty, or `parent_id` is not a folder.
    pub fn update_bookmark(
        &mut self,
        id: BookmarkId,
        raw_title: &str,
        raw_url: &str,
        parent_id: BookmarkId,
        now_ms: i64,
    ) -> Result<bool, BookmarkError> {
        let Some(url) = normalize_bookmark_url_input(raw_url) else {
            return Err(BookmarkError::EmptyUrl);
        };
        if !self.is_folder(parent_id) {
            return Err(BookmarkError::InvalidParent);
        }
        let Some(pos) = self.nodes.iter().position(|n| n.id == id && !n.is_folder()) else {
            return Err(BookmarkError::NotFound);
        };
        let trimmed_title = raw_title.trim();
        let title = if trimmed_title.is_empty() {
            url.clone()
        } else {
            trimmed_title.to_string()
        };
        let existing = &self.nodes[pos];
        let unchanged = existing.title == title
            && existing.url() == Some(url.as_str())
            && existing.parent_id == parent_id;
        if unchanged {
            self.last_used_folder_id = parent_id;
            return Ok(false);
        }
        let parent_changed = existing.parent_id != parent_id;
        if parent_changed {
            let mut node = self.nodes.remove(pos);
            node.title = title;
            node.kind = BookmarkKind::Bookmark { url };
            node.parent_id = parent_id;
            node.updated_at_ms = now_ms;
            self.nodes.push(node);
        } else {
            let node = &mut self.nodes[pos];
            node.title = title;
            node.kind = BookmarkKind::Bookmark { url };
            node.updated_at_ms = now_ms;
        }
        self.last_used_folder_id = parent_id;
        Ok(true)
    }

    /// Updates an existing folder's title and parent folder (with cycle prevention).
    ///
    /// # Errors
    ///
    /// Returns an error if the folder does not exist, title is empty, `parent_id` is not a folder,
    /// or moving into `parent_id` would create a cycle.
    pub fn update_folder(
        &mut self,
        id: BookmarkId,
        raw_title: &str,
        parent_id: BookmarkId,
        now_ms: i64,
    ) -> Result<bool, BookmarkError> {
        let title = raw_title.trim();
        if title.is_empty() {
            return Err(BookmarkError::EmptyFolderTitle);
        }
        if !self.is_folder(parent_id) {
            return Err(BookmarkError::InvalidParent);
        }
        let Some(pos) = self.nodes.iter().position(|n| n.id == id && n.is_folder()) else {
            return Err(BookmarkError::NotFound);
        };
        if self.is_ancestor_or_self(id, parent_id) {
            return Err(BookmarkError::CycleDetected);
        }
        let existing = &self.nodes[pos];
        if existing.title == title && existing.parent_id == parent_id {
            return Ok(false);
        }
        let parent_changed = existing.parent_id != parent_id;
        if parent_changed {
            let mut node = self.nodes.remove(pos);
            node.title = title.to_string();
            node.parent_id = parent_id;
            node.updated_at_ms = now_ms;
            self.nodes.push(node);
        } else {
            let node = &mut self.nodes[pos];
            node.title = title.to_string();
            node.updated_at_ms = now_ms;
        }
        Ok(true)
    }

    /// Deletes a bookmark or a folder together with all of its descendants.
    /// Returns the total number of removed nodes.
    pub fn delete_node(&mut self, id: BookmarkId) -> usize {
        if id.is_root() || self.get(id).is_none() {
            return 0;
        }
        let mut to_remove = HashSet::new();
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if !to_remove.insert(cur) {
                continue;
            }
            for node in &self.nodes {
                if node.parent_id == cur {
                    stack.push(node.id);
                }
            }
        }
        let before = self.nodes.len();
        self.nodes.retain(|n| !to_remove.contains(&n.id));
        if to_remove.contains(&self.last_used_folder_id) {
            self.last_used_folder_id = BookmarkId::ROOT;
        }
        before.saturating_sub(self.nodes.len())
    }

    /// Moves `id` into `target_folder_id` (appended at the end of that folder).
    /// Returns `false` if the move is a no-op or invalid (e.g., cycle).
    pub fn move_node_into_folder(&mut self, id: BookmarkId, target_folder_id: BookmarkId) -> bool {
        if id.is_root() || !self.is_folder(target_folder_id) {
            return false;
        }
        let Some(pos) = self.nodes.iter().position(|n| n.id == id) else {
            return false;
        };
        if self.nodes[pos].is_folder() && self.is_ancestor_or_self(id, target_folder_id) {
            return false;
        }
        if self.nodes[pos].parent_id == target_folder_id {
            return false;
        }
        let mut node = self.nodes.remove(pos);
        node.parent_id = target_folder_id;
        self.nodes.push(node);
        true
    }

    /// Returns `true` if moving `id` immediately before (`after == false`) or after (`after == true`)
    /// `sibling_id` would actually change its parent folder or its position among siblings.
    #[must_use]
    pub fn would_move_relative_to_sibling_change(
        &self,
        id: BookmarkId,
        sibling_id: BookmarkId,
        after: bool,
    ) -> bool {
        if id.is_root() || sibling_id.is_root() || id == sibling_id {
            return false;
        }
        let Some(src) = self.get(id) else {
            return false;
        };
        let Some(sibling) = self.get(sibling_id) else {
            return false;
        };
        let target_parent = sibling.parent_id;
        if src.is_folder() && self.is_ancestor_or_self(id, target_parent) {
            return false;
        }
        if src.parent_id != target_parent {
            return true;
        }
        let siblings = self.children_of(target_parent);
        let Some(src_idx) = siblings.iter().position(|n| n.id == id) else {
            return false;
        };
        let Some(sib_idx) = siblings.iter().position(|n| n.id == sibling_id) else {
            return false;
        };
        if after {
            sib_idx + 1 != src_idx
        } else {
            src_idx + 1 != sib_idx
        }
    }

    /// Moves `id` to be positioned immediately before (`after == false`) or after (`after == true`)
    /// `sibling_id`, adopting `sibling_id`'s parent folder.
    pub fn move_node_relative_to_sibling(
        &mut self,
        id: BookmarkId,
        sibling_id: BookmarkId,
        after: bool,
    ) -> bool {
        if id.is_root() || sibling_id.is_root() || id == sibling_id {
            return false;
        }
        let Some(src_pos) = self.nodes.iter().position(|n| n.id == id) else {
            return false;
        };
        let Some(sibling) = self.get(sibling_id) else {
            return false;
        };
        let target_parent = sibling.parent_id;
        if self.nodes[src_pos].is_folder() && self.is_ancestor_or_self(id, target_parent) {
            return false;
        }

        let old_siblings: Vec<BookmarkId> = self
            .nodes
            .iter()
            .filter(|n| n.parent_id == target_parent)
            .map(|n| n.id)
            .collect();
        let was_same_parent = self.nodes[src_pos].parent_id == target_parent;

        let mut node = self.nodes.remove(src_pos);
        node.parent_id = target_parent;

        let Some(sib_pos) = self.nodes.iter().position(|n| n.id == sibling_id) else {
            self.nodes.insert(src_pos.min(self.nodes.len()), node);
            return false;
        };
        let insert_pos = if after { sib_pos + 1 } else { sib_pos };
        self.nodes.insert(insert_pos, node);

        if was_same_parent {
            let new_siblings: Vec<BookmarkId> = self
                .nodes
                .iter()
                .filter(|n| n.parent_id == target_parent)
                .map(|n| n.id)
                .collect();
            new_siblings != old_siblings
        } else {
            true
        }
    }

    /// Returns a depth-first indented list of folders for dropdown pickers, optionally excluding
    /// `exclude_subtree` (a folder and all of its descendants) to prevent cycles when editing a folder.
    #[must_use]
    pub fn folder_tree_options(
        &self,
        exclude_subtree: Option<BookmarkId>,
        root_label: &str,
    ) -> Vec<BookmarkFolderOption> {
        let mut out = vec![BookmarkFolderOption {
            id: BookmarkId::ROOT,
            title: root_label.to_string(),
            depth: 0,
        }];
        self.collect_folder_options_recursive(BookmarkId::ROOT, 1, exclude_subtree, &mut out);
        out
    }

    fn collect_folder_options_recursive(
        &self,
        parent_id: BookmarkId,
        depth: usize,
        exclude_subtree: Option<BookmarkId>,
        out: &mut Vec<BookmarkFolderOption>,
    ) {
        for node in &self.nodes {
            if node.parent_id == parent_id && node.is_folder() {
                if exclude_subtree == Some(node.id) {
                    continue;
                }
                out.push(BookmarkFolderOption {
                    id: node.id,
                    title: node.title.clone(),
                    depth,
                });
                self.collect_folder_options_recursive(node.id, depth + 1, exclude_subtree, out);
            }
        }
    }

    /// Returns the breadcrumb trail from root down to `folder_id`.
    #[must_use]
    pub fn folder_breadcrumbs(
        &self,
        folder_id: BookmarkId,
        root_label: &str,
    ) -> Vec<(BookmarkId, String)> {
        let mut chain = Vec::new();
        let mut cursor = if self.is_folder(folder_id) {
            folder_id
        } else {
            BookmarkId::ROOT
        };
        let mut visited = HashSet::new();
        while !cursor.is_root() && visited.insert(cursor) {
            let Some(node) = self.get(cursor) else {
                break;
            };
            chain.push((node.id, node.title.clone()));
            cursor = node.parent_id;
        }
        chain.push((BookmarkId::ROOT, root_label.to_string()));
        chain.reverse();
        chain
    }

    /// Searches all bookmarks and folders by title and URL (case-insensitive, `ё` folded to `е`).
    #[must_use]
    pub fn search(&self, raw_query: &str, root_label: &str) -> Vec<BookmarkSearchHit> {
        let terms = normalize_search_terms(raw_query);
        if terms.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for node in &self.nodes {
            let title_folded = fold_search_text(&node.title);
            let url_folded = node.url().map_or_default(fold_search_text);
            let matched = terms
                .iter()
                .all(|term| title_folded.contains(term) || url_folded.contains(term));
            if matched {
                let crumbs = self.folder_breadcrumbs(node.parent_id, root_label);
                let folder_path = crumbs
                    .into_iter()
                    .map(|(_, label)| label)
                    .collect::<Vec<_>>()
                    .join(" / ");
                hits.push(BookmarkSearchHit {
                    node: node.clone(),
                    folder_path,
                });
            }
        }
        hits
    }

    /// Returns deduplicated, relevance-ranked bookmark suggestions for the address bar dropdown.
    /// Only includes bookmark entries (never folders). Returns an empty vector when `raw_query`
    /// has no non-whitespace characters.
    #[must_use]
    pub fn suggest_for_address_bar(
        &self,
        raw_query: &str,
        max_results: usize,
    ) -> Vec<BookmarkSuggestion> {
        type SuggestionRankKey = (u8, u8, i64, usize);

        if max_results == 0 {
            return Vec::new();
        }
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let terms = normalize_search_terms(trimmed);
        if terms.is_empty() {
            return Vec::new();
        }
        let query_lower = trimmed.to_lowercase();
        let single_term = terms.len() == 1 && !trimmed.contains(char::is_whitespace);

        let mut aggregated: HashMap<String, (&BookmarkNode, &str)> = HashMap::new();
        for node in &self.nodes {
            let Some(url) = node.url() else {
                continue;
            };
            let title_folded = fold_search_text(&node.title);
            let url_folded = fold_search_text(url);
            let matched = terms
                .iter()
                .all(|term| title_folded.contains(term) || url_folded.contains(term));
            if !matched {
                continue;
            }
            let key = crate::history::canonical_dedup_key(url);
            aggregated
                .entry(key)
                .and_modify(|existing| {
                    if node.updated_at_ms > existing.0.updated_at_ms {
                        *existing = (node, url);
                    }
                })
                .or_insert((node, url));
        }

        let mut ranked: Vec<(SuggestionRankKey, BookmarkSuggestion)> = aggregated
            .into_values()
            .map(|(node, url)| {
                let (tier, root_bonus, url_len) = crate::history::match_rank_url_title(
                    url,
                    &node.title,
                    &query_lower,
                    single_term,
                );
                let suggestion = BookmarkSuggestion {
                    url: url.to_string(),
                    title: node.title.clone(),
                    display_url: crate::history::format_suggestion_display_url(url),
                    updated_at_ms: node.updated_at_ms,
                };
                (
                    (tier, root_bonus, node.updated_at_ms, usize::MAX - url_len),
                    suggestion,
                )
            })
            .collect();

        ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
        ranked
            .into_iter()
            .take(max_results)
            .map(|(_, suggestion)| suggestion)
            .collect()
    }

    #[must_use]
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "version={BOOKMARKS_FORMAT_VERSION}");
        let _ = writeln!(out, "last_folder={}", self.last_used_folder_id().0);
        for node in &self.nodes {
            match &node.kind {
                BookmarkKind::Folder => {
                    let _ = writeln!(
                        out,
                        "F\t{}\t{}\t{}\t{}\t{}",
                        node.id.0,
                        node.parent_id.0,
                        node.created_at_ms,
                        node.updated_at_ms,
                        escape_field(&node.title),
                    );
                }
                BookmarkKind::Bookmark { url } => {
                    let _ = writeln!(
                        out,
                        "B\t{}\t{}\t{}\t{}\t{}\t{}",
                        node.id.0,
                        node.parent_id.0,
                        node.created_at_ms,
                        node.updated_at_ms,
                        escape_field(&node.title),
                        escape_field(url),
                    );
                }
            }
        }
        out
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut store = Self::new();
        let mut seen_ids = HashSet::new();
        let mut max_id = 0u64;
        let mut parsed_last_folder = BookmarkId::ROOT;

        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("version=") {
                let _ = rest;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("last_folder=") {
                if let Ok(id) = rest.trim().parse::<u64>() {
                    parsed_last_folder = BookmarkId(id);
                }
                continue;
            }

            let parts: Vec<&str> = line.split('\t').collect();
            match parts.first().copied() {
                Some("F") if parts.len() >= 6 => {
                    let Ok(id_val) = parts[1].parse::<u64>() else {
                        continue;
                    };
                    if id_val == 0 || !seen_ids.insert(id_val) {
                        continue;
                    }
                    let Ok(parent_val) = parts[2].parse::<u64>() else {
                        continue;
                    };
                    let created_at_ms = parts[3].parse::<i64>().unwrap_or(0);
                    let updated_at_ms = parts[4].parse::<i64>().unwrap_or(created_at_ms);
                    let title = unescape_field(parts[5]);
                    if title.trim().is_empty() {
                        continue;
                    }
                    max_id = max_id.max(id_val);
                    store.nodes.push(BookmarkNode {
                        id: BookmarkId(id_val),
                        parent_id: BookmarkId(parent_val),
                        title,
                        kind: BookmarkKind::Folder,
                        created_at_ms,
                        updated_at_ms,
                    });
                }
                Some("B") if parts.len() >= 7 => {
                    let Ok(id_val) = parts[1].parse::<u64>() else {
                        continue;
                    };
                    if id_val == 0 || !seen_ids.insert(id_val) {
                        continue;
                    }
                    let Ok(parent_val) = parts[2].parse::<u64>() else {
                        continue;
                    };
                    let created_at_ms = parts[3].parse::<i64>().unwrap_or(0);
                    let updated_at_ms = parts[4].parse::<i64>().unwrap_or(created_at_ms);
                    let title = unescape_field(parts[5]);
                    let url = unescape_field(parts[6]);
                    if url.trim().is_empty() {
                        continue;
                    }
                    max_id = max_id.max(id_val);
                    store.nodes.push(BookmarkNode {
                        id: BookmarkId(id_val),
                        parent_id: BookmarkId(parent_val),
                        title: if title.trim().is_empty() {
                            url.clone()
                        } else {
                            title
                        },
                        kind: BookmarkKind::Bookmark { url },
                        created_at_ms,
                        updated_at_ms,
                    });
                }
                _ => {}
            }
        }

        store.next_id = max_id.saturating_add(1).max(1);
        store.repair_tree();
        store.last_used_folder_id = if store.is_folder(parsed_last_folder) {
            parsed_last_folder
        } else {
            BookmarkId::ROOT
        };
        store
    }

    /// Repairs orphaned `parent_id` references (pointing to missing or non-folder nodes) and breaks
    /// any folder cycles by re-parenting affected nodes to [`BookmarkId::ROOT`].
    fn repair_tree(&mut self) {
        let folder_ids: HashSet<BookmarkId> = self
            .nodes
            .iter()
            .filter(|n| n.is_folder())
            .map(|n| n.id)
            .collect();
        for node in &mut self.nodes {
            if !node.parent_id.is_root()
                && (!folder_ids.contains(&node.parent_id) || node.parent_id == node.id)
            {
                node.parent_id = BookmarkId::ROOT;
            }
        }

        // Break any remaining multi-node folder cycles.
        let parent_map: HashMap<BookmarkId, BookmarkId> = self
            .nodes
            .iter()
            .filter(|n| n.is_folder())
            .map(|n| (n.id, n.parent_id))
            .collect();
        let mut cyclic_ids = HashSet::new();
        for &fid in parent_map.keys() {
            let mut visited = HashSet::new();
            let mut cur = fid;
            while !cur.is_root() {
                if !visited.insert(cur) {
                    cyclic_ids.insert(fid);
                    break;
                }
                cur = parent_map.get(&cur).copied().unwrap_or(BookmarkId::ROOT);
            }
        }
        if !cyclic_ids.is_empty() {
            for node in &mut self.nodes {
                if cyclic_ids.contains(&node.id) {
                    node.parent_id = BookmarkId::ROOT;
                }
            }
        }
    }

    #[must_use]
    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => Self::parse(&raw),
            Err(_) => Self::new(),
        }
    }

    /// Atomically saves the bookmark store to `path`.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if writing the file fails.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.serialize(), "bookmarks.cfg.tmp")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_bookmarkability_and_matching_rules() {
        assert!(is_bookmarkable_url("https://example.com"));
        assert!(is_bookmarkable_url("http://localhost:8080/app"));
        assert!(is_bookmarkable_url("file:///C:/docs/readme.html"));
        assert!(!is_bookmarkable_url(""));
        assert!(!is_bookmarkable_url("   "));
        assert!(!is_bookmarkable_url("vetra://newtab"));
        assert!(!is_bookmarkable_url("vetra://bookmarks"));
        assert!(!is_bookmarkable_url("vetra://settings/general"));

        assert_eq!(
            normalize_bookmark_url_key("HTTPS://Example.COM/"),
            normalize_bookmark_url_key("https://example.com")
        );
        assert_ne!(
            normalize_bookmark_url_key("https://example.com/a"),
            normalize_bookmark_url_key("https://example.com/b")
        );
        assert_eq!(
            normalize_bookmark_url_input("github.com/rust-lang").as_deref(),
            Some("https://github.com/rust-lang")
        );
        assert_eq!(normalize_bookmark_url_input("   "), None);
    }

    #[test]
    fn crud_nested_folders_and_cycle_prevention() {
        let mut store = BookmarkStore::new();
        let work = store.add_folder(BookmarkId::ROOT, "Work", 100).unwrap();
        let rust = store.add_folder(work, "Rust", 101).unwrap();
        let bm = store
            .add_bookmark(rust, "The Book", "https://doc.rust-lang.org/", 102)
            .unwrap();

        assert_eq!(store.last_used_folder_id(), rust);
        assert!(store.is_url_bookmarked("https://doc.rust-lang.org"));
        assert_eq!(
            store.find_by_url("https://DOC.RUST-LANG.ORG/").unwrap().id,
            bm
        );
        assert_eq!(store.count_descendants(work), (1, 1));
        assert_eq!(
            store.folder_breadcrumbs(rust, "Bookmarks"),
            vec![
                (BookmarkId::ROOT, "Bookmarks".to_string()),
                (work, "Work".to_string()),
                (rust, "Rust".to_string()),
            ]
        );

        // Cannot move parent folder into its own descendant or self.
        assert_eq!(
            store.update_folder(work, "Work", rust, 103),
            Err(BookmarkError::CycleDetected)
        );
        assert!(!store.move_node_into_folder(work, rust));
        assert!(!store.move_node_into_folder(work, work));

        // Excluding `work` hides both `work` and `rust` from parent dropdown options.
        let opts = store.folder_tree_options(Some(work), "Bookmarks");
        assert_eq!(opts.len(), 1);
        assert_eq!(opts[0].id, BookmarkId::ROOT);

        // Updating bookmark moves it and updates last_used_folder_id.
        assert!(
            store
                .update_bookmark(bm, "Rust Docs", "https://docs.rs", BookmarkId::ROOT, 104)
                .unwrap()
        );
        assert_eq!(store.last_used_folder_id(), BookmarkId::ROOT);
        assert_eq!(store.children_of(rust).len(), 0);
        assert!(store.is_url_bookmarked("https://docs.rs/"));

        // Recursive folder delete removes folder and subfolders.
        let removed = store.delete_node(work);
        assert_eq!(removed, 2);
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn move_reorder_and_cross_folder_transfer() {
        let mut store = BookmarkStore::new();
        let a = store
            .add_bookmark(BookmarkId::ROOT, "A", "https://a.test", 1)
            .unwrap();
        let b = store
            .add_bookmark(BookmarkId::ROOT, "B", "https://b.test", 2)
            .unwrap();
        let c = store
            .add_bookmark(BookmarkId::ROOT, "C", "https://c.test", 3)
            .unwrap();
        let folder = store.add_folder(BookmarkId::ROOT, "Folder", 4).unwrap();

        // Same-position relative moves are detected as no-ops upfront.
        assert!(!store.would_move_relative_to_sibling_change(a, b, false));
        assert!(!store.would_move_relative_to_sibling_change(b, a, true));
        assert!(!store.would_move_relative_to_sibling_change(b, c, false));
        assert!(!store.would_move_relative_to_sibling_change(c, b, true));
        assert!(store.would_move_relative_to_sibling_change(a, c, true));
        assert!(store.would_move_relative_to_sibling_change(c, a, false));

        // Move A after C -> [B, C, A, Folder]
        assert!(store.move_node_relative_to_sibling(a, c, true));
        let root_ids: Vec<_> = store
            .children_of(BookmarkId::ROOT)
            .iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(root_ids, vec![b, c, a, folder]);

        // Move Folder before B -> [Folder, B, C, A]
        assert!(store.move_node_relative_to_sibling(folder, b, false));
        let root_ids: Vec<_> = store
            .children_of(BookmarkId::ROOT)
            .iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(root_ids, vec![folder, b, c, a]);

        // Dropping into folder moves C into folder.
        assert!(store.move_node_into_folder(c, folder));
        assert!(!store.move_node_into_folder(c, folder)); // already direct child
        assert_eq!(
            store
                .children_of(folder)
                .iter()
                .map(|n| n.id)
                .collect::<Vec<_>>(),
            vec![c]
        );
    }

    #[test]
    fn search_folds_case_and_yo_and_includes_folder_path() {
        let mut store = BookmarkStore::new();
        let dev = store.add_folder(BookmarkId::ROOT, "Разработка", 1).unwrap();
        store
            .add_bookmark(dev, "Ёжик в тумане", "https://example.org/rust", 2)
            .unwrap();
        let hits = store.search("ежик rust", "Закладки");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].folder_path, "Закладки / Разработка");
    }

    #[test]
    fn serialize_parse_roundtrip_and_tree_repair() {
        let mut store = BookmarkStore::new();
        let f1 = store
            .add_folder(BookmarkId::ROOT, "Tab\tFolder", 10)
            .unwrap();
        store
            .add_bookmark(f1, "Line\nTitle", "https://example.com/a?b=1&c=2", 20)
            .unwrap();
        let raw = store.serialize();
        let parsed = BookmarkStore::parse(&raw);
        assert_eq!(parsed, store);

        // Corrupted file with orphan and cycle must repair gracefully.
        let corrupt = "\
version=1
last_folder=999
F\t1\t2\t10\t10\tCycleA
F\t2\t1\t10\t10\tCycleB
B\t3\t42\t10\t10\tOrphan\thttps://orphan.test
";
        let repaired = BookmarkStore::parse(corrupt);
        assert_eq!(repaired.len(), 3);
        assert_eq!(repaired.last_used_folder_id(), BookmarkId::ROOT);
        for node in repaired.nodes() {
            assert_eq!(node.parent_id, BookmarkId::ROOT);
        }
    }

    #[test]
    fn direct_bookmark_urls_returns_only_direct_bookmarks_in_order() {
        let mut store = BookmarkStore::new();
        let folder = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
        let nested = store.add_folder(folder, "Nested", 2).unwrap();
        store
            .add_bookmark(folder, "A", "https://a.example", 3)
            .unwrap();
        store
            .add_bookmark(nested, "Deep", "https://deep.example", 4)
            .unwrap();
        store
            .add_bookmark(folder, "B", "https://b.example", 5)
            .unwrap();

        assert_eq!(
            store.direct_bookmark_urls(folder),
            vec![
                "https://a.example".to_string(),
                "https://b.example".to_string()
            ]
        );
        assert_eq!(
            store.direct_bookmark_urls(nested),
            vec!["https://deep.example".to_string()]
        );
    }

    #[test]
    fn suggest_for_address_bar_ranks_deduplicates_skips_folders_and_folds_yo() {
        let mut store = BookmarkStore::new();
        let dev = store
            .add_folder(BookmarkId::ROOT, "GitHub Folder", 10)
            .unwrap();
        store
            .add_bookmark(
                dev,
                "Vetra repo",
                "https://github.com/vetra-browser/vetra",
                20,
            )
            .unwrap();
        store
            .add_bookmark(BookmarkId::ROOT, "GitHub Old", "https://github.com", 30)
            .unwrap();
        store
            .add_bookmark(dev, "GitHub", "https://github.com/", 40)
            .unwrap();
        store
            .add_bookmark(dev, "Ёжик Docs", "https://docs.rs/hedgehog", 50)
            .unwrap();

        assert_eq!(store.suggest_for_address_bar("", 8), []);
        assert_eq!(store.suggest_for_address_bar("   ", 8), []);

        let results = store.suggest_for_address_bar("git", 8);
        assert_eq!(results.len(), 2);
        // Root domain ranks first and deduplicates https://github.com vs https://github.com/,
        // keeping the more recently updated bookmark title.
        assert_eq!(results[0].url, "https://github.com/");
        assert_eq!(results[0].title, "GitHub");
        assert_eq!(results[0].display_url, "github.com");
        assert_eq!(results[1].url, "https://github.com/vetra-browser/vetra");

        // Multi-term query with ё/е folding matches bookmark title + URL.
        let yo_results = store.suggest_for_address_bar("ежик docs", 8);
        assert_eq!(yo_results.len(), 1);
        assert_eq!(yo_results[0].url, "https://docs.rs/hedgehog");
    }
}
