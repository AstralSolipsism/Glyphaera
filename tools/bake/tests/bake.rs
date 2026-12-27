use bake::{Recipe, bake};
use std::path::Path;

#[test]
fn order_invariant() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../art");
    let read =
        || -> Recipe { serde_json::from_str(include_str!("../../../art/recipe.json")).unwrap() };
    let original = bake(&root, read()).unwrap();
    let mut other = read();
    other.masters.reverse();
    let reversed = bake(&root, other).unwrap();
    assert!(original.0 == reversed.0 && original.1 == reversed.1);
    let mut conflict = read();
    conflict.masters.push(conflict.masters[0].clone());
    assert!(bake(&root, conflict).is_err());
}
