//! AST-based normalizer and SHA-256 fingerprinter for pure-domain Rust logic.
//!
//! Parses scoped Rust source files with `syn`, skips test and proof items, strips
//! non-semantic attributes (docs, lints, formatting hints), normalizes token spacing,
//! and emits deterministic SHA-256 digests plus lightweight `branch_count` metadata.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use quote::ToTokens;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{
    Attribute, BinOp, Block, ExprBinary, ExprIf, File, ImplItem, Item, ItemConst, ItemFn, ItemImpl,
    ItemMod, ItemStatic, Meta, Path as SynPath, Token, Type,
};

/// Generated source files excluded by default (already gated by codegen drift checks).
pub const DEFAULT_EXCLUDED_GENERATED: &[&str] = &[
    "backend-rs/crates/portfolio-exact/src/statutory_generated.rs",
    "backend-rs/crates/portfolio-core/src/xray/generated_catalog.rs",
];

/// Scoped directories scanned recursively for `.rs` files.
const SCOPED_DIRS: &[&str] = &[
    "backend-rs/crates/portfolio-exact/src",
    "backend-rs/crates/portfolio-core/src",
];

/// Scoped standalone `.rs` files outside `SCOPED_DIRS`.
const SCOPED_FILES: &[&str] = &["backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs"];

/// Kind of Rust item fingerprinted by the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    /// Free function or `impl` method.
    Fn,
    /// Constant item inside a `/tax/` module.
    Const,
    /// Static item inside a `/tax/` module.
    Static,
}

/// Fingerprint and lightweight structural metadata for a single Rust item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRecord {
    /// Hex-encoded SHA-256 digest of the normalized AST token stream.
    pub sha256: String,
    /// Kind of item (`fn`, `const`, or `static`).
    pub kind: ItemKind,
    /// Count of control-flow branches (`if`, `match` arms, `&&`, `||`) in function bodies.
    pub branch_count: usize,
}

/// Workspace-wide fingerprint report emitted as JSON by the CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanReport {
    /// Map from canonical item key to its fingerprint record.
    pub items: BTreeMap<String, ItemRecord>,
}

/// Scans all scoped pure-domain Rust source files under `repo_root`.
pub fn scan_workspace(
    repo_root: &Path,
    excluded_generated: &[String],
) -> Result<ScanReport, String> {
    if !repo_root.is_dir() {
        return Err(format!(
            "repo root does not exist or is not a directory: {}",
            repo_root.display()
        ));
    }

    let excluded: BTreeSet<String> = excluded_generated
        .iter()
        .map(|path| normalize_rel_path(path))
        .collect();

    let mut files = Vec::new();
    for rel_dir in SCOPED_DIRS {
        let abs_dir = repo_root.join(rel_dir);
        if abs_dir.is_dir() {
            collect_rs_files(repo_root, &abs_dir, &mut files)?;
        }
    }
    for rel_file in SCOPED_FILES {
        let abs_file = repo_root.join(rel_file);
        if abs_file.is_file() {
            files.push((normalize_rel_path(rel_file), abs_file));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut items = BTreeMap::new();
    for (rel_path, abs_path) in files {
        if excluded.contains(&rel_path) {
            continue;
        }
        let source = fs::read_to_string(&abs_path)
            .map_err(|err| format!("failed to read {}: {err}", abs_path.display()))?;
        let file_items = scan_source_file(&rel_path, &source)?;
        for (key, record) in file_items {
            insert_unique(&mut items, key, record, &rel_path)?;
        }
    }

    Ok(ScanReport { items })
}

/// Parses and fingerprints all scoped items within a single Rust source string.
pub fn scan_source_file(
    rel_path: &str,
    source: &str,
) -> Result<BTreeMap<String, ItemRecord>, String> {
    let normalized_path = normalize_rel_path(rel_path);
    let ast: File = syn::parse_file(source)
        .map_err(|err| format!("failed to parse {normalized_path}: {err}"))?;

    let mut collector = FileCollector {
        rel_path: &normalized_path,
        is_tax: is_tax_path(&normalized_path),
        mod_stack: Vec::new(),
        items: BTreeMap::new(),
    };
    collector.visit_items(&ast.items)?;
    Ok(collector.items)
}

struct FileCollector<'a> {
    rel_path: &'a str,
    is_tax: bool,
    mod_stack: Vec<String>,
    items: BTreeMap<String, ItemRecord>,
}

impl FileCollector<'_> {
    fn visit_items(&mut self, items: &[Item]) -> Result<(), String> {
        for item in items {
            match item {
                Item::Mod(item_mod) => self.visit_mod(item_mod)?,
                Item::Fn(item_fn) => self.visit_free_fn(item_fn)?,
                Item::Impl(item_impl) => self.visit_impl(item_impl)?,
                Item::Const(item_const) if self.is_tax => self.visit_const(item_const)?,
                Item::Static(item_static) if self.is_tax => self.visit_static(item_static)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn visit_mod(&mut self, item_mod: &ItemMod) -> Result<(), String> {
        if has_skip_attr(&item_mod.attrs) {
            return Ok(());
        }
        let Some((_, content)) = &item_mod.content else {
            return Ok(());
        };
        self.mod_stack.push(item_mod.ident.to_string());
        let result = self.visit_items(content);
        self.mod_stack.pop();
        result
    }

    fn visit_free_fn(&mut self, item_fn: &ItemFn) -> Result<(), String> {
        if has_skip_attr(&item_fn.attrs) {
            return Ok(());
        }
        let mut normalized = item_fn.clone();
        strip_trailing_sig_commas(&mut normalized.sig);
        let sha256 = fingerprint_tokens(normalized.to_token_stream());
        let branch_count = count_branches(&item_fn.block);
        let key = self.qualified_key(&[&item_fn.sig.ident.to_string()]);
        insert_unique(
            &mut self.items,
            key,
            ItemRecord {
                sha256,
                kind: ItemKind::Fn,
                branch_count,
            },
            self.rel_path,
        )
    }

    fn visit_impl(&mut self, item_impl: &ItemImpl) -> Result<(), String> {
        if has_skip_attr(&item_impl.attrs) {
            return Ok(());
        }
        let scope = format_impl_scope(&item_impl.self_ty, item_impl.trait_.as_ref());
        for impl_item in &item_impl.items {
            match impl_item {
                ImplItem::Fn(method) => {
                    if has_skip_attr(&method.attrs) {
                        continue;
                    }
                    let mut normalized = method.clone();
                    strip_trailing_sig_commas(&mut normalized.sig);
                    let sha256 = fingerprint_tokens(normalized.to_token_stream());
                    let branch_count = count_branches(&method.block);
                    let key = self.qualified_key(&[&scope, &method.sig.ident.to_string()]);
                    insert_unique(
                        &mut self.items,
                        key,
                        ItemRecord {
                            sha256,
                            kind: ItemKind::Fn,
                            branch_count,
                        },
                        self.rel_path,
                    )?;
                }
                ImplItem::Const(item_const) if self.is_tax => {
                    if has_skip_attr(&item_const.attrs) {
                        continue;
                    }
                    let sha256 = fingerprint_tokens(item_const.to_token_stream());
                    let key = self.qualified_key(&[&scope, &item_const.ident.to_string()]);
                    insert_unique(
                        &mut self.items,
                        key,
                        ItemRecord {
                            sha256,
                            kind: ItemKind::Const,
                            branch_count: 0,
                        },
                        self.rel_path,
                    )?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn visit_const(&mut self, item_const: &ItemConst) -> Result<(), String> {
        if has_skip_attr(&item_const.attrs) {
            return Ok(());
        }
        let sha256 = fingerprint_tokens(item_const.to_token_stream());
        let key = self.qualified_key(&[&item_const.ident.to_string()]);
        insert_unique(
            &mut self.items,
            key,
            ItemRecord {
                sha256,
                kind: ItemKind::Const,
                branch_count: 0,
            },
            self.rel_path,
        )
    }

    fn visit_static(&mut self, item_static: &ItemStatic) -> Result<(), String> {
        if has_skip_attr(&item_static.attrs) {
            return Ok(());
        }
        let sha256 = fingerprint_tokens(item_static.to_token_stream());
        let key = self.qualified_key(&[&item_static.ident.to_string()]);
        insert_unique(
            &mut self.items,
            key,
            ItemRecord {
                sha256,
                kind: ItemKind::Static,
                branch_count: 0,
            },
            self.rel_path,
        )
    }

    fn qualified_key(&self, segments: &[&str]) -> String {
        let mut key = self.rel_path.to_string();
        for module in &self.mod_stack {
            key.push_str("::");
            key.push_str(module);
        }
        for segment in segments {
            key.push_str("::");
            key.push_str(segment);
        }
        key
    }
}

fn collect_rs_files(
    repo_root: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|err| format!("failed to read directory {}: {err}", dir.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", dir.display()))?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        if path.is_dir() {
            collect_rs_files(repo_root, &path, out)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            let rel = path
                .strip_prefix(repo_root)
                .map_err(|err| format!("failed to strip prefix {}: {err}", path.display()))?;
            let rel_str = normalize_rel_path(&rel.to_string_lossy());
            out.push((rel_str, path));
        }
    }
    Ok(())
}

fn insert_unique(
    map: &mut BTreeMap<String, ItemRecord>,
    key: String,
    record: ItemRecord,
    rel_path: &str,
) -> Result<(), String> {
    if map.contains_key(&key) {
        return Err(format!("duplicate canonical key '{key}' in {rel_path}"));
    }
    map.insert(key, record);
    Ok(())
}

fn normalize_rel_path(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    slashed.strip_prefix("./").unwrap_or(&slashed).to_string()
}

fn is_tax_path(rel_path: &str) -> bool {
    rel_path.contains("/tax/") || rel_path.starts_with("tax/")
}

fn format_impl_scope(
    self_ty: &Type,
    trait_: Option<&(Option<Token![!]>, SynPath, Token![for])>,
) -> String {
    let self_key = compact_type_tokens(self_ty.to_token_stream());
    match trait_ {
        Some((bang, trait_path, _)) => {
            let prefix = if bang.is_some() { "!" } else { "" };
            let trait_key = compact_type_tokens(trait_path.to_token_stream());
            format!("{prefix}{trait_key} as {self_key}")
        }
        None => self_key,
    }
}

/// Renders a type or trait path canonically without `quote`'s extra spaces around `::`, `<`, `>`.
fn compact_type_tokens(tokens: TokenStream) -> String {
    let raw = tokens.to_string();
    let mut out = String::with_capacity(raw.len());
    for token in raw.split_whitespace() {
        let needs_space = !out.is_empty()
            && !out.ends_with("::")
            && !out.ends_with('<')
            && !out.ends_with('(')
            && !out.ends_with('[')
            && !out.ends_with('&')
            && !out.ends_with('!')
            && !matches!(
                token,
                "::" | "<" | ">" | "(" | ")" | "[" | "]" | "," | ";" | "'" | ":"
            );
        if needs_space {
            out.push(' ');
        }
        out.push_str(token);
    }
    out
}

/// Clears trailing commas from `sig.inputs`, `generics.params`, and `where_clause.predicates`
/// so `rustfmt` single-line/multi-line wrapping does not alter function hashes.
fn strip_trailing_sig_commas(sig: &mut syn::Signature) {
    if sig.inputs.trailing_punct() {
        let _ = sig.inputs.pop_punct();
    }
    if sig.generics.params.trailing_punct() {
        let _ = sig.generics.params.pop_punct();
    }
    if let Some(where_clause) = &mut sig.generics.where_clause
        && where_clause.predicates.trailing_punct()
    {
        let _ = where_clause.predicates.pop_punct();
    }
}

fn fingerprint_tokens(tokens: TokenStream) -> String {
    let stripped = strip_non_semantic_attrs_in_stream(tokens);
    let canonical = stripped.to_string();
    let digest = Sha256::digest(canonical.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Recursively drops non-semantic `#[...]` and `#![...]` attributes from any token position.
fn strip_non_semantic_attrs_in_stream(tokens: TokenStream) -> TokenStream {
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    let mut out = Vec::with_capacity(trees.len());
    let mut idx = 0;

    while idx < trees.len() {
        if let TokenTree::Punct(punct) = &trees[idx]
            && punct.as_char() == '#'
        {
            let bracket_idx = match trees.get(idx + 1) {
                Some(TokenTree::Punct(next)) if next.as_char() == '!' => idx + 2,
                _ => idx + 1,
            };
            if let Some(TokenTree::Group(group)) = trees.get(bracket_idx)
                && group.delimiter() == Delimiter::Bracket
                && is_non_semantic_attr_tokens(group.stream())
            {
                idx = bracket_idx + 1;
                continue;
            }
        }

        let tree = match &trees[idx] {
            TokenTree::Group(group) => {
                let inner = strip_non_semantic_attrs_in_stream(group.stream());
                TokenTree::Group(Group::new(group.delimiter(), inner))
            }
            other => other.clone(),
        };
        out.push(tree);
        idx += 1;
    }

    out.into_iter().collect()
}

fn is_non_semantic_attr_tokens(tokens: TokenStream) -> bool {
    syn::parse2::<Meta>(tokens).is_ok_and(|meta| is_non_semantic_meta(&meta))
}

fn is_non_semantic_meta(meta: &Meta) -> bool {
    let path = meta.path();
    if let Some(ident) = path.get_ident() {
        let name = ident.to_string();
        if matches!(
            name.as_str(),
            "doc" | "allow" | "warn" | "expect" | "inline" | "must_use" | "rustfmt"
        ) {
            return true;
        }
        if name == "cfg_attr"
            && let Meta::List(list) = meta
            && let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        {
            let mut iter = args.iter();
            // Skip the predicate; strip only when every conditional attribute is non-semantic.
            let _predicate = iter.next();
            let mut has_attr = false;
            for nested in iter {
                has_attr = true;
                if !is_non_semantic_meta(nested) {
                    return false;
                }
            }
            return has_attr;
        }
        return false;
    }

    path.segments
        .first()
        .is_some_and(|first| first.ident == "rustfmt")
}

fn has_skip_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let path = attr.path();
        if path.is_ident("test") || path_matches(path, &["kani", "proof"]) {
            return true;
        }
        if path.is_ident("cfg")
            && let Ok(meta) = attr.parse_args::<Meta>()
        {
            return cfg_is_test_only(&meta);
        }
        false
    })
}

fn cfg_is_test_only(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) => {
            let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            else {
                return false;
            };
            if list.path.is_ident("all") {
                args.iter().any(cfg_is_test_only)
            } else if list.path.is_ident("any") {
                !args.is_empty() && args.iter().all(cfg_is_test_only)
            } else {
                false
            }
        }
        Meta::NameValue(_) => false,
    }
}

fn path_matches(path: &SynPath, expected: &[&str]) -> bool {
    path.segments.len() == expected.len()
        && path
            .segments
            .iter()
            .zip(expected.iter())
            .all(|(seg, name)| seg.ident == name)
}

struct BranchCounter {
    count: usize,
}

impl<'ast> Visit<'ast> for BranchCounter {
    fn visit_expr_if(&mut self, expr: &'ast ExprIf) {
        self.count += 1;
        visit::visit_expr_if(self, expr);
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.count += 1;
        visit::visit_arm(self, arm);
    }

    fn visit_expr_binary(&mut self, expr: &'ast ExprBinary) {
        if matches!(expr.op, BinOp::And(_) | BinOp::Or(_)) {
            self.count += 1;
        }
        visit::visit_expr_binary(self, expr);
    }
}

fn count_branches(block: &Block) -> usize {
    let mut counter = BranchCounter { count: 0 };
    counter.visit_block(block);
    counter.count
}
