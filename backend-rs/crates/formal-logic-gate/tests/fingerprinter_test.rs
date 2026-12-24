//! Unit and integration tests for the `syn`-based AST fingerprinter.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use formal_logic_gate::{ItemKind, scan_source_file, scan_workspace};

#[test]
fn comments_docs_lint_attrs_and_whitespace_preserve_hash() {
    let a = "pub fn add_tax(x: i64) -> i64 { x + 1 }";
    let b = "/// Doc\n#[allow(clippy::all)]\n#[inline]\npub fn add_tax( x : i64 ) -> i64 {\n  // comment\n  x  +  1\n}\n";
    let ra = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", a).unwrap();
    let rb = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", b).unwrap();
    assert_eq!(ra, rb);
}

#[test]
fn operator_and_branch_changes_change_hash_and_branch_count() {
    let a = "pub fn calc(x: i64) -> i64 { x + 1 }";
    let b = "pub fn calc(x: i64) -> i64 { if x > 0 { x - 1 } else { 0 } }";
    let ra = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", a).unwrap();
    let rb = scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", b).unwrap();
    let k = "backend-rs/crates/portfolio-core/src/tax/sample.rs::calc";
    assert_ne!(ra[k].sha256, rb[k].sha256);
    assert!(rb[k].branch_count > ra[k].branch_count);
}

#[test]
fn cfg_test_modules_and_helpers_are_skipped() {
    let src = "pub fn real(x: i64) -> i64 { x }\n#[cfg(test)]\nmod tests { fn helper() {} #[test] fn t() {} }";
    let r = scan_source_file("backend-rs/crates/portfolio-exact/src/sample.rs", src).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r.contains_key("backend-rs/crates/portfolio-exact/src/sample.rs::real"));
}

#[test]
fn trait_impls_and_generic_impls_produce_distinct_keys() {
    let src = "struct Boxed<T>(T);\nimpl Boxed<i32> { pub fn val(&self) -> i32 { self.0 } }\nimpl Boxed<i64> { pub fn val(&self) -> i64 { self.0 } }\nimpl core::fmt::Display for Boxed<i32> { fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { write!(f, \"{}\", self.0) } }";
    let r = scan_source_file("backend-rs/crates/portfolio-core/src/types.rs", src).unwrap();
    assert_eq!(r.len(), 3);
    assert!(r.contains_key("backend-rs/crates/portfolio-core/src/types.rs::Boxed<i32>::val"));
    assert!(r.contains_key("backend-rs/crates/portfolio-core/src/types.rs::Boxed<i64>::val"));
    assert!(r.contains_key(
        "backend-rs/crates/portfolio-core/src/types.rs::core::fmt::Display as Boxed<i32>::fmt"
    ));
}

#[test]
fn const_and_static_items_in_tax_paths_are_hashed() {
    let src = "pub const NEW_SURCHARGE_RATE: i64 = 15;\npub static FLAG: bool = true;";
    let r = scan_source_file("backend-rs/crates/portfolio-core/src/tax/rules.rs", src).unwrap();
    assert_eq!(r.len(), 2);
    assert_eq!(
        r["backend-rs/crates/portfolio-core/src/tax/rules.rs::NEW_SURCHARGE_RATE"].kind,
        ItemKind::Const
    );
    assert_eq!(
        r["backend-rs/crates/portfolio-core/src/tax/rules.rs::FLAG"].kind,
        ItemKind::Static
    );
}

#[test]
fn const_and_static_items_outside_tax_paths_are_ignored() {
    let src = "pub const MAX_LEN: usize = 10;\npub static LABEL: &str = \"x\";\npub fn keep() {}";
    let r = scan_source_file("backend-rs/crates/portfolio-core/src/types.rs", src).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r.contains_key("backend-rs/crates/portfolio-core/src/types.rs::keep"));
}

#[test]
fn cfg_attr_wrapping_lints_or_docs_are_stripped_but_semantic_attrs_kept() {
    let base = "pub fn rate(x: i64) -> i64 { x }";
    let decorated = "#[doc = \"rate\"]\n#[warn(missing_docs)]\n#[expect(dead_code)]\n#[must_use]\n#[rustfmt::skip]\n#[cfg_attr(feature = \"strict\", allow(clippy::all), doc = \"alt\")]\npub fn rate(x: i64) -> i64 { x }";
    let semantic_cfg = "#[cfg_attr(feature = \"strict\", allow(clippy::all), derive(Clone))]\npub fn rate(x: i64) -> i64 { x }";
    let r_base =
        scan_source_file("backend-rs/crates/portfolio-core/src/tax/sample.rs", base).unwrap();
    let r_dec = scan_source_file(
        "backend-rs/crates/portfolio-core/src/tax/sample.rs",
        decorated,
    )
    .unwrap();
    let r_sem = scan_source_file(
        "backend-rs/crates/portfolio-core/src/tax/sample.rs",
        semantic_cfg,
    )
    .unwrap();
    assert_eq!(r_base, r_dec);
    assert_ne!(r_base, r_sem);
}

#[test]
fn kani_proof_and_test_attrs_and_cfg_test_impls_are_skipped() {
    let src = "\
pub fn live() -> i64 { 1 }
#[test]
fn unit_test_fn() {}
#[kani::proof]
fn proof_harness() {}
#[cfg(test)]
impl Foo { fn test_method() {} }
#[cfg(not(test))]
pub fn prod_only() -> i64 { 2 }
impl Bar {
    #[cfg(test)]
    fn helper(&self) {}
    #[kani::proof]
    fn kani_method(&self) {}
    pub fn keep(&self) -> i64 { 3 }
}
#[cfg(any(test, feature = \"extra\"))]
pub fn test_or_feature() -> i64 { 4 }
#[cfg(all(test, unix))]
fn all_test_only() {}
";
    let r = scan_source_file("backend-rs/crates/portfolio-exact/src/sample.rs", src).unwrap();
    let keys: Vec<&str> = r.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        vec![
            "backend-rs/crates/portfolio-exact/src/sample.rs::Bar::keep",
            "backend-rs/crates/portfolio-exact/src/sample.rs::live",
            "backend-rs/crates/portfolio-exact/src/sample.rs::prod_only",
            "backend-rs/crates/portfolio-exact/src/sample.rs::test_or_feature",
        ]
    );
}

#[test]
fn branch_count_counts_if_match_arms_and_logical_ops() {
    let src = "\
pub fn classify(a: bool, b: bool, x: i64) -> i64 {
    if a && b || x > 0 {
        match x {
            1 => 10,
            2 => 20,
            _ => 30,
        }
    } else {
        0
    }
}
";
    let r = scan_source_file("backend-rs/crates/portfolio-exact/src/sample.rs", src).unwrap();
    let rec = &r["backend-rs/crates/portfolio-exact/src/sample.rs::classify"];
    // 1 `if` + 1 `&&` + 1 `||` + 3 `match` arms = 6
    assert_eq!(rec.branch_count, 6);
}

#[test]
fn scan_workspace_walks_scoped_paths_and_respects_exclusions() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root: PathBuf = std::env::temp_dir().join(format!("flg-test-{unique}"));
    let _ = fs::remove_dir_all(&root);

    let exact_dir = root.join("backend-rs/crates/portfolio-exact/src/sub");
    let core_tax_dir = root.join("backend-rs/crates/portfolio-core/src/tax");
    let worker_dir = root.join("backend-rs/crates/portfolio-worker/src/jobs");
    let ignored_dir = root.join("backend-rs/crates/portfolio-api/src");
    fs::create_dir_all(&exact_dir).unwrap();
    fs::create_dir_all(&core_tax_dir).unwrap();
    fs::create_dir_all(&worker_dir).unwrap();
    fs::create_dir_all(&ignored_dir).unwrap();

    fs::write(exact_dir.join("math.rs"), "pub fn exact_fn() -> i64 { 1 }").unwrap();
    fs::write(
        root.join("backend-rs/crates/portfolio-exact/src/statutory_generated.rs"),
        "pub const GEN: i64 = 42;",
    )
    .unwrap();
    fs::write(core_tax_dir.join("rules.rs"), "pub const RATE: i64 = 12;").unwrap();
    fs::write(worker_dir.join("timeline_policy.rs"), "pub fn policy() {}").unwrap();
    fs::write(worker_dir.join("other.rs"), "pub fn skipped_worker() {}").unwrap();
    fs::write(ignored_dir.join("handler.rs"), "pub fn skipped_api() {}").unwrap();

    let excluded = vec!["backend-rs/crates/portfolio-exact/src/statutory_generated.rs".to_string()];
    let report = scan_workspace(&root, &excluded).unwrap();
    let _ = fs::remove_dir_all(&root);

    let keys: Vec<&str> = report.items.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        vec![
            "backend-rs/crates/portfolio-core/src/tax/rules.rs::RATE",
            "backend-rs/crates/portfolio-exact/src/sub/math.rs::exact_fn",
            "backend-rs/crates/portfolio-worker/src/jobs/timeline_policy.rs::policy",
        ]
    );
}

#[test]
fn non_test_nested_mod_and_duplicate_keys_are_handled() {
    let src = "\
mod inner {
    pub fn helper() -> i64 { 1 }
}
pub fn helper() -> i64 { 2 }
";
    let r = scan_source_file("backend-rs/crates/portfolio-core/src/nested.rs", src).unwrap();
    assert_eq!(r.len(), 2);
    assert!(r.contains_key("backend-rs/crates/portfolio-core/src/nested.rs::inner::helper"));
    assert!(r.contains_key("backend-rs/crates/portfolio-core/src/nested.rs::helper"));

    let dup = "pub fn dup() -> i64 { 1 }\npub fn dup() -> i64 { 2 }";
    let err = scan_source_file("backend-rs/crates/portfolio-core/src/dup.rs", dup).unwrap_err();
    assert!(err.contains("duplicate canonical key"));
}

#[test]
fn inner_attrs_and_trailing_sig_commas_preserve_hash() {
    let a = "pub fn sum(x: i64, y: i64) -> i64 { let z = x + y; z }";
    let b = "pub fn sum(\n    x: i64,\n    y: i64,\n) -> i64 {\n    #[allow(clippy::let_and_return)]\n    /// local doc\n    let z = x + y;\n    z\n}";
    let ra = scan_source_file("backend-rs/crates/portfolio-exact/src/s.rs", a).unwrap();
    let rb = scan_source_file("backend-rs/crates/portfolio-exact/src/s.rs", b).unwrap();
    assert_eq!(ra, rb);
}

#[test]
fn const_generic_and_signature_changes_alter_hash() {
    let a = "pub fn f(x: i64) -> i64 { x }";
    let b = "pub const fn f(x: i64) -> i64 { x }";
    let c = "pub fn f(x: i32) -> i32 { x }";
    let ra = scan_source_file("backend-rs/crates/portfolio-exact/src/s.rs", a).unwrap();
    let rb = scan_source_file("backend-rs/crates/portfolio-exact/src/s.rs", b).unwrap();
    let rc = scan_source_file("backend-rs/crates/portfolio-exact/src/s.rs", c).unwrap();
    let k = "backend-rs/crates/portfolio-exact/src/s.rs::f";
    assert_ne!(ra[k].sha256, rb[k].sha256);
    assert_ne!(ra[k].sha256, rc[k].sha256);
}
