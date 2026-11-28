//! Parity register integrity: all 136 upstream deviations are classified.

use std::path::Path;

#[test]
fn all_deviations_are_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let register = std::fs::read_to_string(root.join("parity/DEVIATIONS-136.md")).unwrap();
    let rows = register
        .lines()
        .filter(|line| line.starts_with("| ") && !line.starts_with("| #"))
        .count();
    assert_eq!(rows, 136, "expected 136 classified deviations");
    let documents = std::fs::read_dir(root.join("parity/deviations")).unwrap().count();
    assert_eq!(documents, 136);
}
