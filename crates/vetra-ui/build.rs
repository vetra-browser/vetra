use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
struct LockPackage {
    name: String,
    version: String,
    is_external: bool,
    deps: Vec<(String, Option<String>)>,
}

#[derive(Debug)]
struct CollectedCrate {
    name: String,
    version: String,
    license: String,
    url: String,
    notice: String,
}

#[derive(Debug, Default, Clone)]
struct CrateMetadata {
    license: Option<String>,
    repository: Option<String>,
    homepage: Option<String>,
    authors: Vec<String>,
    notice: String,
    is_proc_macro: bool,
    normal_deps: BTreeSet<String>,
}

fn unquote(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let start = trimmed.find('"')?;
    let rest = &trimmed[start + 1..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_lockfile(contents: &str) -> Vec<LockPackage> {
    let mut packages = Vec::new();
    for block in contents.split("[[package]]").skip(1) {
        let mut pkg = LockPackage::default();
        let mut in_deps = false;
        for line in block.lines() {
            let t = line.trim();
            if in_deps {
                if t.starts_with(']') {
                    in_deps = false;
                    continue;
                }
                if let Some(spec) = unquote(t) {
                    let mut parts = spec.split_whitespace();
                    if let Some(dep_name) = parts.next() {
                        let dep_ver = parts
                            .next()
                            .filter(|s| !s.starts_with('('))
                            .map(str::to_string);
                        pkg.deps.push((dep_name.to_string(), dep_ver));
                    }
                }
            } else if let Some(rest) = t.strip_prefix("name =") {
                if let Some(v) = unquote(rest) {
                    pkg.name = v;
                }
            } else if let Some(rest) = t.strip_prefix("version =") {
                if let Some(v) = unquote(rest) {
                    pkg.version = v;
                }
            } else if t.starts_with("source =") {
                pkg.is_external = true;
            } else if let Some(rest) = t.strip_prefix("dependencies =") {
                if rest.contains('[') && !rest.contains(']') {
                    in_deps = true;
                } else if rest.contains('[') && rest.contains(']') {
                    for part in rest.split(',') {
                        if let Some(spec) = unquote(part) {
                            let mut parts = spec.split_whitespace();
                            if let Some(dep_name) = parts.next() {
                                let dep_ver = parts
                                    .next()
                                    .filter(|s| !s.starts_with('('))
                                    .map(str::to_string);
                                pkg.deps.push((dep_name.to_string(), dep_ver));
                            }
                        }
                    }
                }
            }
        }
        if !pkg.name.is_empty() && !pkg.version.is_empty() {
            packages.push(pkg);
        }
    }
    packages
}

fn target_spec_matches_build_os(spec: &str, target_os: &str) -> bool {
    let s = spec.trim().trim_matches('\'').trim_matches('"').trim();
    if s == "cfg(windows)" {
        return target_os == "windows";
    }
    if s == "cfg(unix)" {
        return target_os != "windows";
    }
    if s == "cfg(target_family = \"wasm\")" || s.starts_with("wasm32-") {
        return false;
    }
    if let Some(os) = s
        .strip_prefix("cfg(target_os = \"")
        .and_then(|r| r.strip_suffix("\")"))
    {
        return os == target_os;
    }
    if s.contains("apple-darwin") || s.contains("apple-ios") {
        return target_os == "macos" || target_os == "ios";
    }
    if s.contains("pc-windows") {
        return target_os == "windows";
    }
    if s.contains("unknown-linux") || s.contains("linux-android") {
        return target_os == "linux" || target_os == "android";
    }
    true
}

fn is_normal_dep_section(section: &str, target_os: &str) -> bool {
    if section == "dependencies" {
        return true;
    }
    if let Some(rest) = section.strip_prefix("dependencies.") {
        return !rest.is_empty() && !rest.contains('.');
    }
    if let Some(rest) = section.strip_prefix("target.") {
        if let Some(spec) = rest.strip_suffix(".dependencies") {
            return target_spec_matches_build_os(spec, target_os);
        }
        if let Some((spec, after)) = rest.rsplit_once(".dependencies.") {
            return !after.is_empty()
                && !after.contains('.')
                && target_spec_matches_build_os(spec, target_os);
        }
    }
    false
}

fn subtable_dep_key<'a>(section: &'a str, target_os: &str) -> Option<&'a str> {
    if let Some(dep) = section.strip_prefix("dependencies.") {
        return (!dep.contains('.')).then(|| dep.trim_matches('"').trim_matches('\''));
    }
    if let Some(rest) = section.strip_prefix("target.")
        && let Some((spec, dep)) = rest.rsplit_once(".dependencies.")
        && !dep.contains('.')
        && target_spec_matches_build_os(spec, target_os)
    {
        return Some(dep.trim_matches('"').trim_matches('\''));
    }
    None
}

struct CargoTomlParser<'a> {
    target_os: &'a str,
    workspace_license: Option<&'a str>,
    workspace_repo: Option<&'a str>,
    meta: CrateMetadata,
    section: String,
    current_subdep: Option<String>,
    current_subdep_pkg: Option<String>,
    in_authors_array: bool,
    current_feature: Option<String>,
    optional_deps: BTreeSet<String>,
    dep_alias_to_pkg: HashMap<String, String>,
    default_feature_items: BTreeSet<String>,
    test_only_feature_items: BTreeSet<String>,
}

impl<'a> CargoTomlParser<'a> {
    fn new(
        target_os: &'a str,
        workspace_license: Option<&'a str>,
        workspace_repo: Option<&'a str>,
    ) -> Self {
        Self {
            target_os,
            workspace_license,
            workspace_repo,
            meta: CrateMetadata::default(),
            section: String::new(),
            current_subdep: None,
            current_subdep_pkg: None,
            in_authors_array: false,
            current_feature: None,
            optional_deps: BTreeSet::new(),
            dep_alias_to_pkg: HashMap::new(),
            default_feature_items: BTreeSet::new(),
            test_only_feature_items: BTreeSet::new(),
        }
    }

    fn parse_line(&mut self, line: &str) {
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            self.enter_section(&line[1..line.len() - 1]);
            return;
        }
        if line.starts_with("[[") {
            self.reset_section();
            return;
        }
        if self.in_authors_array {
            self.parse_authors_continuation(line);
            return;
        }
        if self.section == "features" {
            self.parse_feature_line(line);
        } else if self.section == "package" {
            self.parse_package_line(line);
        } else if self.section == "lib" {
            self.parse_lib_line(line);
        } else if is_normal_dep_section(&self.section, self.target_os) {
            self.parse_dep_line(line);
        }
    }

    fn enter_section(&mut self, raw_section: &str) {
        self.in_authors_array = false;
        self.current_feature = None;
        self.section = raw_section.trim().to_string();
        self.current_subdep = subtable_dep_key(&self.section, self.target_os).map(str::to_string);
        self.current_subdep_pkg.clone_from(&self.current_subdep);
        if let Some(ref dep_key) = self.current_subdep {
            self.meta.normal_deps.insert(dep_key.clone());
        }
    }

    fn reset_section(&mut self) {
        self.in_authors_array = false;
        self.current_feature = None;
        self.section.clear();
        self.current_subdep = None;
        self.current_subdep_pkg = None;
    }

    fn parse_authors_continuation(&mut self, line: &str) {
        for part in line.split(',') {
            if let Some(author) = unquote(part)
                && !author.trim().is_empty()
            {
                self.meta.authors.push(author.trim().to_string());
            }
        }
        if line.contains(']') {
            self.in_authors_array = false;
        }
    }

    fn parse_feature_line(&mut self, line: &str) {
        let mut value_slice = line;
        if self.current_feature.is_none()
            && let Some((feat_name, rhs)) = line.split_once('=')
        {
            let feat = feat_name
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            self.current_feature = Some(feat);
            value_slice = rhs;
        }
        if let Some(ref feat) = self.current_feature {
            let is_default = feat == "default";
            let is_test_only = matches!(feat.as_str(), "test-support" | "bench-support" | "bench");
            if is_default || is_test_only {
                for part in value_slice.split(',') {
                    if let Some(item) = unquote(part) {
                        let dep = item
                            .strip_prefix("dep:")
                            .unwrap_or(item.as_str())
                            .split('/')
                            .next()
                            .unwrap_or("")
                            .trim_end_matches('?');
                        if !dep.is_empty() {
                            if is_default {
                                self.default_feature_items.insert(dep.to_string());
                            } else {
                                self.test_only_feature_items.insert(dep.to_string());
                            }
                        }
                    }
                }
            }
            if value_slice.contains(']') {
                self.current_feature = None;
            }
        }
    }

    fn parse_package_line(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("license") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                self.meta.license = unquote(val);
            } else if rest.starts_with(".workspace") {
                self.meta.license = self.workspace_license.map(str::to_string);
            }
        } else if let Some(rest) = line.strip_prefix("repository") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                self.meta.repository = unquote(val);
            } else if rest.starts_with(".workspace") {
                self.meta.repository = self.workspace_repo.map(str::to_string);
            }
        } else if let Some(rest) = line.strip_prefix("homepage") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                self.meta.homepage = unquote(val);
            }
        } else if let Some(rest) = line.strip_prefix("authors") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                for part in val.split(',') {
                    if let Some(author) = unquote(part)
                        && !author.trim().is_empty()
                    {
                        self.meta.authors.push(author.trim().to_string());
                    }
                }
                if val.contains('[') && !val.contains(']') {
                    self.in_authors_array = true;
                }
            }
        }
    }

    fn parse_lib_line(&mut self, line: &str) {
        if let Some(rest) = line
            .strip_prefix("proc-macro")
            .or_else(|| line.strip_prefix("proc_macro"))
            && let Some(val) = rest.trim_start().strip_prefix('=')
            && val.trim() == "true"
        {
            self.meta.is_proc_macro = true;
        }
    }

    fn parse_dep_line(&mut self, line: &str) {
        if let Some(ref subdep) = self.current_subdep {
            if let Some(rest) = line.strip_prefix("package")
                && let Some(val) = rest.trim_start().strip_prefix('=')
                && let Some(real_pkg) = unquote(val)
            {
                self.meta.normal_deps.remove(subdep);
                self.meta.normal_deps.insert(real_pkg.clone());
                self.dep_alias_to_pkg
                    .insert(subdep.clone(), real_pkg.clone());
                if self.optional_deps.remove(subdep) {
                    self.optional_deps.insert(real_pkg.clone());
                }
                self.current_subdep_pkg = Some(real_pkg);
            } else if let Some(rest) = line.strip_prefix("optional")
                && let Some(val) = rest.trim_start().strip_prefix('=')
                && val.trim() == "true"
            {
                let target_pkg = self
                    .current_subdep_pkg
                    .clone()
                    .unwrap_or_else(|| subdep.clone());
                self.optional_deps.insert(target_pkg);
            }
        } else if let Some((raw_key, rhs)) = line.split_once('=') {
            let raw_key = raw_key.trim();
            let key = raw_key
                .strip_suffix(".workspace")
                .unwrap_or(raw_key)
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            if key.is_empty() || key.contains('.') {
                return;
            }
            let pkg_name = if let Some((_, after_pkg)) = rhs.split_once("package") {
                after_pkg
                    .trim_start()
                    .strip_prefix('=')
                    .and_then(unquote)
                    .unwrap_or_else(|| key.to_string())
            } else {
                key.to_string()
            };
            if pkg_name != key {
                self.dep_alias_to_pkg
                    .insert(key.to_string(), pkg_name.clone());
            }
            if rhs.contains("optional") && rhs.contains("true") {
                self.optional_deps.insert(pkg_name.clone());
            }
            self.meta.normal_deps.insert(pkg_name);
        }
    }

    fn finish(mut self) -> CrateMetadata {
        for item in self.test_only_feature_items {
            if self.default_feature_items.contains(&item) {
                continue;
            }
            let pkg = self.dep_alias_to_pkg.get(&item).cloned().unwrap_or(item);
            if self.optional_deps.contains(&pkg) {
                self.meta.normal_deps.remove(&pkg);
            }
        }
        self.meta
    }
}

fn parse_cargo_toml(
    contents: &str,
    target_os: &str,
    workspace_license: Option<&str>,
    workspace_repo: Option<&str>,
) -> CrateMetadata {
    let mut parser = CargoTomlParser::new(target_os, workspace_license, workspace_repo);
    for raw_line in contents.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if !line.is_empty() {
            parser.parse_line(line);
        }
    }
    parser.finish()
}

fn clean_copyright_line(raw: &str) -> Option<String> {
    let mut trimmed = raw.trim();
    loop {
        let next = trimmed
            .trim_start_matches("//")
            .trim_start_matches("/*")
            .trim_start_matches('*')
            .trim_start_matches('#')
            .trim();
        if next.len() == trimmed.len() {
            break;
        }
        trimmed = next;
    }
    let trimmed = trimmed.trim_end_matches("*/").trim();
    if trimmed.len() < 12 || trimmed.len() > 160 {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let starts_like_copyright =
        lower.starts_with("copyright") || lower.starts_with("(c)") || trimmed.starts_with('©');
    if !starts_like_copyright {
        return None;
    }
    for banned in [
        "[yyyy]",
        "<year>",
        "[name of",
        "<copyright",
        "copyright notice",
        "copyright holder",
        "copyright owner",
    ] {
        if lower.contains(banned) {
            return None;
        }
    }
    Some(trimmed.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn extract_license_copyright(crate_dir: &Path) -> String {
    let Ok(entries) = fs::read_dir(crate_dir) else {
        return String::new();
    };
    let mut candidate_files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    let up = n.to_ascii_uppercase();
                    up.starts_with("LICENSE") || up.starts_with("COPYING")
                })
        })
        .collect();
    candidate_files.sort();

    let mut collected: Vec<String> = Vec::new();
    for path in candidate_files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines().take(60) {
            if let Some(cleaned) = clean_copyright_line(line)
                && !collected
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&cleaned))
            {
                collected.push(cleaned);
                if collected.len() >= 2 {
                    return collected.join("; ");
                }
            }
        }
    }
    collected.join("; ")
}

fn collect_registry_src_roots(workspace_root: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let vendor_dir = workspace_root.join("vendor");
    if vendor_dir.is_dir() {
        roots.push(vendor_dir);
    }

    let cargo_home = env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
        env::var_os("USERPROFILE")
            .or_else(|| env::var_os("HOME"))
            .map(|home| PathBuf::from(home).join(".cargo"))
    });

    if let Some(home) = cargo_home {
        let reg_src = home.join("registry").join("src");
        if let Ok(entries) = fs::read_dir(reg_src) {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            roots.extend(dirs);
        }
    }
    roots
}

fn find_unpacked_crate_dir(roots: &[PathBuf], name: &str, version: &str) -> Option<PathBuf> {
    let versioned = format!("{name}-{version}");
    for root in roots {
        let candidate = root.join(&versioned);
        if candidate.is_dir() {
            return Some(candidate);
        }
        let plain = root.join(name);
        if plain.is_dir() {
            return Some(plain);
        }
    }
    None
}

fn matches_dep_name(lock_dep_name: &str, toml_normal_deps: &BTreeSet<String>) -> bool {
    let normalized_lock = lock_dep_name.replace('-', "_");
    toml_normal_deps
        .iter()
        .any(|d| d == lock_dep_name || d.replace('-', "_") == normalized_lock)
}

fn build_crate_metadata_cache(
    workspace_root: &Path,
    lock_packages: &[LockPackage],
    target_os: &str,
) -> HashMap<usize, CrateMetadata> {
    let workspace_manifests: HashMap<&str, PathBuf> = HashMap::from([
        (
            "vetra-app",
            workspace_root.join("crates/vetra-app/Cargo.toml"),
        ),
        (
            "vetra-core",
            workspace_root.join("crates/vetra-core/Cargo.toml"),
        ),
        (
            "vetra-engine",
            workspace_root.join("crates/vetra-engine/Cargo.toml"),
        ),
        (
            "vetra-engine-cef",
            workspace_root.join("crates/vetra-engine-cef/Cargo.toml"),
        ),
        (
            "vetra-ui",
            workspace_root.join("crates/vetra-ui/Cargo.toml"),
        ),
    ]);

    let registry_roots = collect_registry_src_roots(workspace_root);
    let mut meta_cache: HashMap<usize, CrateMetadata> = HashMap::new();

    for (idx, pkg) in lock_packages.iter().enumerate() {
        if let Some(ws_toml_path) = workspace_manifests.get(pkg.name.as_str()) {
            if let Ok(toml_raw) = fs::read_to_string(ws_toml_path) {
                meta_cache.insert(idx, parse_cargo_toml(&toml_raw, target_os, None, None));
            }
        } else if pkg.is_external
            && let Some(crate_dir) =
                find_unpacked_crate_dir(&registry_roots, &pkg.name, &pkg.version)
            && let Ok(toml_raw) = fs::read_to_string(crate_dir.join("Cargo.toml"))
        {
            meta_cache.insert(
                idx,
                load_external_crate_metadata(&crate_dir, &toml_raw, target_os),
            );
        }
    }
    meta_cache
}

fn load_external_crate_metadata(
    crate_dir: &Path,
    toml_raw: &str,
    target_os: &str,
) -> CrateMetadata {
    let ws_toml = fs::read_to_string(crate_dir.join("Cargo.toml.orig")).ok();
    let mut parsed = parse_cargo_toml(toml_raw, target_os, None, None);
    if parsed.license.is_none()
        && let Some(ref orig) = ws_toml
    {
        let fallback = parse_cargo_toml(orig, target_os, None, None);
        if parsed.license.is_none() {
            parsed.license = fallback.license;
        }
        if parsed.repository.is_none() {
            parsed.repository = fallback.repository;
        }
    }
    let mut notice = extract_license_copyright(crate_dir);
    if notice.is_empty() && !parsed.authors.is_empty() {
        let shown: Vec<&str> = parsed.authors.iter().take(3).map(String::as_str).collect();
        notice = format!("Copyright / Authors: {}", shown.join(", "));
    }
    parsed.notice = notice;
    parsed
}

fn collect_runtime_third_party_crates(
    lock_packages: &[LockPackage],
    by_name: &HashMap<String, Vec<usize>>,
    meta_cache: &HashMap<usize, CrateMetadata>,
) -> BTreeMap<(String, String, String), CollectedCrate> {
    // BFS from `vetra-app` across runtime `[dependencies]` only (skipping build-deps, dev-deps,
    // `download-cef`, and compile-time `proc-macro = true` crates).
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    if let Some(root_indices) = by_name.get("vetra-app") {
        for &idx in root_indices {
            visited.insert(idx);
            queue.push_back(idx);
        }
    }

    let mut collected: BTreeMap<(String, String, String), CollectedCrate> = BTreeMap::new();

    while let Some(idx) = queue.pop_front() {
        let pkg = &lock_packages[idx];
        let meta = meta_cache.get(&idx);
        if meta.is_some_and(|m| m.is_proc_macro) {
            continue;
        }

        if pkg.is_external {
            let license = meta
                .and_then(|m| m.license.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Permissive / See repository")
                .replace('/', " OR ");
            let url = meta
                .and_then(|m| m.repository.as_deref().or(m.homepage.as_deref()))
                .map(str::trim)
                .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
                .map_or_else(
                    || format!("https://crates.io/crates/{}", pkg.name),
                    str::to_string,
                );
            let notice = meta.map_or_default(|m| m.notice.clone());
            collected.insert(
                (
                    pkg.name.to_ascii_lowercase(),
                    pkg.name.clone(),
                    pkg.version.clone(),
                ),
                CollectedCrate {
                    name: pkg.name.clone(),
                    version: pkg.version.clone(),
                    license,
                    url,
                    notice,
                },
            );
        }

        for (dep_name, dep_ver) in &pkg.deps {
            if dep_name == "download-cef" {
                continue;
            }
            if let Some(m) = meta
                && !m.normal_deps.is_empty()
                && !matches_dep_name(dep_name, &m.normal_deps)
            {
                continue;
            }
            if let Some(candidates) = by_name.get(dep_name) {
                for &cand_idx in candidates {
                    if let Some(req_ver) = dep_ver
                        && &lock_packages[cand_idx].version != req_ver
                    {
                        continue;
                    }
                    if meta_cache.get(&cand_idx).is_some_and(|cm| cm.is_proc_macro) {
                        continue;
                    }
                    if visited.insert(cand_idx) {
                        queue.push_back(cand_idx);
                    }
                }
            }
        }
    }
    collected
}

fn format_third_party_crates_source(
    collected: BTreeMap<(String, String, String), CollectedCrate>,
) -> String {
    let mut out = String::from("pub const GENERATED_THIRD_PARTY_CRATES: &[ThirdPartyCrate] = &[\n");
    for entry in collected.into_values() {
        let CollectedCrate {
            name,
            version,
            license,
            url,
            notice,
        } = entry;
        let _ = writeln!(
            out,
            "    ThirdPartyCrate {{ name: {name:?}, version: {version:?}, license: {license:?}, url: {url:?}, notice: {notice:?} }},"
        );
    }
    out.push_str("];\n");
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    println!("cargo:rerun-if-changed=../../Cargo.lock");
    println!("cargo:rerun-if-changed=../vetra-app/Cargo.toml");
    println!("cargo:rerun-if-changed=../vetra-core/Cargo.toml");
    println!("cargo:rerun-if-changed=../vetra-engine/Cargo.toml");
    println!("cargo:rerun-if-changed=../vetra-engine-cef/Cargo.toml");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("workspace root");

    let lock_contents = fs::read_to_string(workspace_root.join("Cargo.lock"))
        .expect("failed to read workspace Cargo.lock");
    let lock_packages = parse_lockfile(&lock_contents);

    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, pkg) in lock_packages.iter().enumerate() {
        by_name.entry(pkg.name.clone()).or_default().push(idx);
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| "windows".to_string());
    let meta_cache = build_crate_metadata_cache(workspace_root, &lock_packages, &target_os);
    let collected = collect_runtime_third_party_crates(&lock_packages, &by_name, &meta_cache);
    let out = format_third_party_crates_source(collected);

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("third_party_crates.rs"), out)
        .expect("failed to write third_party_crates.rs");
}
