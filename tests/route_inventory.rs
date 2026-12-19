//! Route inventory snapshot gate (ADR-0041 Decision 6).
//!
//! Ensures every route addition or retirement in `src/routes/mod.rs` and
//! `src/routes/v1/mod.rs` is explicit and auditable in `docs/route-inventory.txt`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn extract_routes(source: &str, rel_path: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(pos) = rest.find(".route(") {
        let after = &rest[pos + ".route(".len()..];
        let trimmed = after.trim_start();
        if let Some(quoted) = trimmed.strip_prefix('"') {
            if let Some(end) = quoted.find('"') {
                let path = &quoted[..end];
                found.push(format!("{path}  [{rel_path}]"));
            }
        }
        rest = after;
    }
    found
}

#[test]
fn route_inventory_snapshot_is_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut actual = BTreeSet::new();
    for rel in ["src/routes/mod.rs", "src/routes/v1/mod.rs"] {
        let text = fs::read_to_string(root.join(rel)).expect("read route module");
        for entry in extract_routes(&text, rel) {
            actual.insert(entry);
        }
    }

    let snapshot = fs::read_to_string(root.join("docs/route-inventory.txt"))
        .expect("read docs/route-inventory.txt");
    let expected: BTreeSet<String> = snapshot
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(ToOwned::to_owned)
        .collect();

    let added: Vec<&String> = actual.difference(&expected).collect();
    let removed: Vec<&String> = expected.difference(&actual).collect();
    assert!(
        added.is_empty() && removed.is_empty(),
        "Route inventory drift detected!\n  Added: {added:?}\n  Removed: {removed:?}\nUpdate docs/route-inventory.txt."
    );
}
