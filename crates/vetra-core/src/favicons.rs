use crate::storage::write_atomic;
use crate::url::{SearchEngine, normalize_favicon_url_key, url_origin_key};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

const CACHE_MAGIC: &[u8; 5] = b"VFIC\x01";
const MAX_FAVICON_PNG_BYTES: usize = 128 * 1024;
const MAX_URL_ENTRIES: usize = 1024;
const MAX_ORIGIN_ENTRIES: usize = 512;

fn hash_favicon_bytes(bytes: &[u8]) -> u128 {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4 ^ (bytes.len() as u64);
    for &b in bytes {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 = h2
            .wrapping_add(u64::from(b))
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    (u128::from(h1) << 64) | u128::from(h2 ^ (bytes.len() as u64))
}

/// Builds an ordered list of standalone favicon candidate URLs for an HTTP(S) `url`.
///
/// Prefers curated high-resolution icons when `url` matches a known search provider origin,
/// then falls back to `<origin>/favicon.ico` and, for subdomains, `<scheme>://<apex>/favicon.ico`.
#[must_use]
pub fn standalone_favicon_candidate_urls(url: &str) -> Vec<String> {
    let Some(origin_key) = url_origin_key(url) else {
        return Vec::new();
    };
    let origin_slash = format!("{origin_key}/");
    let mut urls: Vec<String> = Vec::with_capacity(3);

    // Prefer curated high-resolution icons whenever the URL origin matches a known provider.
    for preset in SearchEngine::ALL {
        if preset.origin_url() == origin_slash {
            for &cand in preset.favicon_candidate_urls() {
                let s = cand.to_string();
                if !urls.contains(&s) {
                    urls.push(s);
                }
            }
        }
    }

    let direct_ico = format!("{origin_slash}favicon.ico");
    if !urls.contains(&direct_ico) {
        urls.push(direct_ico);
    }

    // Fallback to parent domain `/favicon.ico` for subdomains (e.g. `www.youtube.com` -> `youtube.com`,
    // `search.example.org` -> `example.org`) in case the subdomain itself has no `/favicon.ico`.
    if let Some((scheme, host_port)) = origin_key.split_once("://")
        && !host_port.contains(':')
    {
        let labels: Vec<&str> = host_port.split('.').collect();
        if labels.len() >= 3 {
            let apex = format!(
                "{scheme}://{}.{}/favicon.ico",
                labels[labels.len() - 2],
                labels[labels.len() - 1]
            );
            if !urls.contains(&apex) {
                urls.push(apex);
            }
        }
    }

    urls
}

#[derive(Debug, Clone, Default)]
pub struct FaviconCache {
    blobs: HashMap<u128, Arc<[u8]>>,
    by_url: HashMap<String, (u128, u64)>,
    by_origin: HashMap<String, (u128, u64)>,
    next_seq: u64,
    max_url_entries: usize,
    max_origin_entries: usize,
}

impl FaviconCache {
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(MAX_URL_ENTRIES, MAX_ORIGIN_ENTRIES)
    }

    #[must_use]
    pub fn with_limits(max_url_entries: usize, max_origin_entries: usize) -> Self {
        Self {
            blobs: HashMap::new(),
            by_url: HashMap::new(),
            by_origin: HashMap::new(),
            next_seq: 1,
            max_url_entries: max_url_entries.max(1),
            max_origin_entries: max_origin_entries.max(1),
        }
    }

    fn bump_seq(&mut self) -> u64 {
        let s = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        s
    }

    #[must_use]
    pub fn blob_count(&self) -> usize {
        self.blobs.len()
    }

    /// Looks up a cached PNG favicon and its content hash for `url`
    /// (exact normalized URL first, then HTTP(S) origin fallback).
    #[must_use]
    pub fn get_with_hash(&self, url: &str) -> Option<(u128, Arc<[u8]>)> {
        if let Some(url_key) = normalize_favicon_url_key(url)
            && let Some(&(hash, _)) = self.by_url.get(&url_key)
            && let Some(blob) = self.blobs.get(&hash)
        {
            return Some((hash, Arc::clone(blob)));
        }
        let origin_key = url_origin_key(url)?;
        let &(hash, _) = self.by_origin.get(&origin_key)?;
        self.blobs.get(&hash).map(|blob| (hash, Arc::clone(blob)))
    }

    /// Looks up a cached PNG favicon for `url` (exact normalized URL first, then HTTP(S) origin fallback).
    #[must_use]
    pub fn get(&self, url: &str) -> Option<Arc<[u8]>> {
        self.get_with_hash(url).map(|(_, bytes)| bytes)
    }

    /// Inserts or updates the cached PNG favicon for `url` and its HTTP(S) origin.
    /// Returns `true` only when stored mappings or PNG bytes changed (skipping redundant disk writes).
    pub fn insert(&mut self, url: &str, png_bytes: Arc<[u8]>) -> bool {
        if png_bytes.is_empty() || png_bytes.len() > MAX_FAVICON_PNG_BYTES {
            return false;
        }
        let (Some(url_key), Some(origin_key)) =
            (normalize_favicon_url_key(url), url_origin_key(url))
        else {
            return false;
        };

        let hash = hash_favicon_bytes(&png_bytes);
        let seq = self.bump_seq();
        let mut changed = false;

        let blob_matches = self
            .blobs
            .get(&hash)
            .is_some_and(|existing| existing.as_ref() == png_bytes.as_ref());
        if !blob_matches {
            self.blobs.insert(hash, png_bytes);
            changed = true;
        }

        if let Some((prev_hash, prev_seq)) = self.by_url.get_mut(&url_key) {
            if *prev_hash != hash {
                *prev_hash = hash;
                changed = true;
            }
            *prev_seq = seq;
        } else {
            self.by_url.insert(url_key, (hash, seq));
            changed = true;
        }

        if let Some((prev_hash, prev_seq)) = self.by_origin.get_mut(&origin_key) {
            if *prev_hash != hash {
                *prev_hash = hash;
                changed = true;
            }
            *prev_seq = seq;
        } else {
            self.by_origin.insert(origin_key, (hash, seq));
            changed = true;
        }

        if changed {
            self.evict_and_gc();
        }
        changed
    }

    fn evict_and_gc(&mut self) {
        Self::evict_map(&mut self.by_url, self.max_url_entries);
        Self::evict_map(&mut self.by_origin, self.max_origin_entries);

        let mut live_hashes =
            HashSet::with_capacity(self.by_url.len().saturating_add(self.by_origin.len()));
        for &(hash, _) in self.by_url.values() {
            live_hashes.insert(hash);
        }
        for &(hash, _) in self.by_origin.values() {
            live_hashes.insert(hash);
        }
        self.blobs.retain(|hash, _| live_hashes.contains(hash));
    }

    fn evict_map(map: &mut HashMap<String, (u128, u64)>, limit: usize) {
        if map.len() <= limit {
            return;
        }
        let excess = map.len() - limit;
        let mut entries: Vec<(String, u64)> =
            map.iter().map(|(k, &(_, seq))| (k.clone(), seq)).collect();
        entries.sort_by_key(|(_, seq)| *seq);
        for (key, _) in entries.into_iter().take(excess) {
            map.remove(&key);
        }
    }

    pub fn load_from_file(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::new();
        };
        Self::deserialize(&bytes).unwrap_or_else(Self::new)
    }

    /// Persists the favicon cache atomically to `path`.
    ///
    /// # Errors
    ///
    /// Returns an error if writing the cache file to `path` fails.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.serialize(), "favicons.cache.tmp")
    }

    #[must_use]
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.blobs.len() * 1024);
        out.extend_from_slice(CACHE_MAGIC);

        let mut blob_entries: Vec<(&u128, &Arc<[u8]>)> = self.blobs.iter().collect();
        blob_entries.sort_by_key(|&(&h, _)| h);
        out.extend_from_slice(&crate::num::usize_to_u32(blob_entries.len()).to_le_bytes());
        for (&hash, png) in blob_entries {
            out.extend_from_slice(&hash.to_le_bytes());
            out.extend_from_slice(&crate::num::usize_to_u32(png.len()).to_le_bytes());
            out.extend_from_slice(png);
        }

        Self::write_mapping_section(&mut out, &self.by_url);
        Self::write_mapping_section(&mut out, &self.by_origin);
        out
    }

    fn write_mapping_section(out: &mut Vec<u8>, map: &HashMap<String, (u128, u64)>) {
        let mut ordered: Vec<(&String, u128, u64)> = map
            .iter()
            .filter(|(k, _)| u16::try_from(k.len()).is_ok())
            .map(|(k, &(hash, seq))| (k, hash, seq))
            .collect();
        ordered.sort_by_key(|&(_, _, seq)| seq);

        out.extend_from_slice(&crate::num::usize_to_u32(ordered.len()).to_le_bytes());
        for (key, hash, _) in ordered {
            out.extend_from_slice(&crate::num::usize_to_u16(key.len()).to_le_bytes());
            out.extend_from_slice(key.as_bytes());
            out.extend_from_slice(&hash.to_le_bytes());
        }
    }

    #[must_use]
    pub fn deserialize(data: &[u8]) -> Option<Self> {
        if data.len() < CACHE_MAGIC.len() + 12 || &data[..CACHE_MAGIC.len()] != CACHE_MAGIC {
            return None;
        }
        let mut cursor = CACHE_MAGIC.len();

        let read_u16 = |buf: &[u8], pos: &mut usize| -> Option<u16> {
            let slice = buf.get(*pos..pos.checked_add(2)?)?;
            *pos += 2;
            Some(u16::from_le_bytes([slice[0], slice[1]]))
        };
        let read_u32 = |buf: &[u8], pos: &mut usize| -> Option<u32> {
            let slice = buf.get(*pos..pos.checked_add(4)?)?;
            *pos += 4;
            Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
        };
        let read_u128 = |buf: &[u8], pos: &mut usize| -> Option<u128> {
            let slice = buf.get(*pos..pos.checked_add(16)?)?;
            *pos += 16;
            let mut arr = [0u8; 16];
            arr.copy_from_slice(slice);
            Some(u128::from_le_bytes(arr))
        };

        let blob_count = read_u32(data, &mut cursor)? as usize;
        if blob_count > MAX_URL_ENTRIES + MAX_ORIGIN_ENTRIES {
            return None;
        }

        let mut cache = Self::new();
        for _ in 0..blob_count {
            let hash = read_u128(data, &mut cursor)?;
            let len = read_u32(data, &mut cursor)? as usize;
            if len == 0 || len > MAX_FAVICON_PNG_BYTES {
                return None;
            }
            let end = cursor.checked_add(len)?;
            let bytes = data.get(cursor..end)?;
            cursor = end;
            cache.blobs.insert(hash, Arc::from(bytes));
        }

        let url_count = read_u32(data, &mut cursor)? as usize;
        if url_count > MAX_URL_ENTRIES * 2 {
            return None;
        }
        for _ in 0..url_count {
            let key_len = read_u16(data, &mut cursor)? as usize;
            let end = cursor.checked_add(key_len)?;
            let key = std::str::from_utf8(data.get(cursor..end)?)
                .ok()?
                .to_string();
            cursor = end;
            let hash = read_u128(data, &mut cursor)?;
            if cache.blobs.contains_key(&hash) {
                let seq = cache.bump_seq();
                cache.by_url.insert(key, (hash, seq));
            }
        }

        let origin_count = read_u32(data, &mut cursor)? as usize;
        if origin_count > MAX_ORIGIN_ENTRIES * 2 {
            return None;
        }
        for _ in 0..origin_count {
            let key_len = read_u16(data, &mut cursor)? as usize;
            let end = cursor.checked_add(key_len)?;
            let key = std::str::from_utf8(data.get(cursor..end)?)
                .ok()?
                .to_string();
            cursor = end;
            let hash = read_u128(data, &mut cursor)?;
            if cache.blobs.contains_key(&hash) {
                let seq = cache.bump_seq();
                cache.by_origin.insert(key, (hash, seq));
            }
        }

        cache.evict_and_gc();
        Some(cache)
    }
}

#[cfg(test)]
mod tests {
    use super::FaviconCache;
    use std::sync::Arc;

    #[test]
    fn caches_exact_url_and_origin_fallback_deduplicates_blobs_and_round_trips_disk() {
        let mut cache = FaviconCache::new();
        let icon_a: Arc<[u8]> = Arc::from(vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4]);
        let icon_b: Arc<[u8]> = Arc::from(vec![0x89, b'P', b'N', b'G', 9, 8, 7, 6]);

        // Internal and non-HTTP(S) URLs are ignored.
        assert!(!cache.insert("vetra://settings", icon_a.clone()));
        assert!(!cache.insert("about:blank", icon_a.clone()));
        assert!(cache.get("vetra://settings").is_none());

        // Inserting same PNG across two pages on same origin deduplicates the stored PNG blob,
        // and re-inserting identical bytes for the same URL returns `false` (no redundant disk dirtying).
        assert!(cache.insert("https://Example.COM/docs/start#intro", icon_a.clone()));
        assert!(!cache.insert("https://example.com/docs/start#other-hash", icon_a.clone()));
        assert!(cache.insert("https://example.com/docs/guide", icon_a.clone()));
        assert_eq!(cache.blob_count(), 1);

        // Exact URL match and origin fallback for an unvisited path on the same origin both hit `icon_a`.
        assert_eq!(
            cache.get("https://example.com/docs/start").as_deref(),
            Some(icon_a.as_ref())
        );
        assert_eq!(
            cache.get("https://example.com/unvisited/page").as_deref(),
            Some(icon_a.as_ref())
        );

        // A second page on the same origin with its own distinct `<link rel="icon">` (e.g. `/svg` vs `/raster`)
        // keeps `/docs/start` mapped to `icon_a` while `/app` gets `icon_b`.
        assert!(cache.insert("https://example.com/app", icon_b.clone()));
        assert_eq!(cache.blob_count(), 2);
        assert_eq!(
            cache.get("https://example.com/docs/start").as_deref(),
            Some(icon_a.as_ref())
        );
        assert_eq!(
            cache.get("https://example.com/app").as_deref(),
            Some(icon_b.as_ref())
        );

        // Atomic round-trip to disk preserves both exact-URL mappings and origin fallbacks.
        let dir = std::env::temp_dir().join(format!(
            "vetra-favicon-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let cache_path = dir.join("favicons.cache");
        cache
            .save_to_file(&cache_path)
            .expect("save favicons.cache");
        assert!(!dir.join("favicons.cache.tmp").exists());

        let loaded = FaviconCache::load_from_file(&cache_path);
        assert_eq!(loaded.blob_count(), 2);
        assert_eq!(
            loaded.get("https://example.com/docs/start").as_deref(),
            Some(icon_a.as_ref())
        );
        assert_eq!(
            loaded.get("https://example.com/app").as_deref(),
            Some(icon_b.as_ref())
        );
        assert_eq!(
            loaded.get("https://example.com/new-route").as_deref(),
            Some(icon_b.as_ref())
        );

        // Corrupt or truncated file degrades cleanly to an empty cache without panicking.
        std::fs::write(&cache_path, b"VFIC\x01\xff\xff\xff").expect("write corrupt cache");
        let corrupt = FaviconCache::load_from_file(&cache_path);
        assert_eq!(corrupt.blob_count(), 0);
        assert!(corrupt.get("https://example.com/app").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn evicts_oldest_entries_and_garbage_collects_unreferenced_png_blobs() {
        let mut cache = FaviconCache::with_limits(2, 2);
        let p1: Arc<[u8]> = Arc::from(vec![1, 1, 1]);
        let p2: Arc<[u8]> = Arc::from(vec![2, 2, 2]);
        let p3: Arc<[u8]> = Arc::from(vec![3, 3, 3]);

        assert!(cache.insert("https://one.test/a", p1));
        assert!(cache.insert("https://two.test/b", p2.clone()));
        assert!(cache.insert("https://three.test/c", p3.clone()));

        assert_eq!(cache.blob_count(), 2);
        assert!(cache.get("https://one.test/a").is_none());
        assert_eq!(
            cache.get("https://two.test/b").as_deref(),
            Some(p2.as_ref())
        );
        assert_eq!(
            cache.get("https://three.test/c").as_deref(),
            Some(p3.as_ref())
        );
    }

    #[test]
    fn standalone_favicon_candidate_urls_resolves_origin_subdomain_presets_and_skips_non_http() {
        assert_eq!(
            super::standalone_favicon_candidate_urls("https://docs.example.org/guide?page=1"),
            vec![
                "https://docs.example.org/favicon.ico".to_string(),
                "https://example.org/favicon.ico".to_string(),
            ]
        );
        assert_eq!(
            super::standalone_favicon_candidate_urls("https://example.org/"),
            vec!["https://example.org/favicon.ico".to_string()]
        );
        assert_eq!(
            super::standalone_favicon_candidate_urls("vetra://bookmarks"),
            Vec::<String>::new()
        );
        assert_eq!(
            super::standalone_favicon_candidate_urls("file:///C:/index.html"),
            Vec::<String>::new()
        );
    }
}
