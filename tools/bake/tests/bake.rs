use bake::{Recipe, bake};
use std::path::Path;

#[test]
fn order_invariant() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../art");
    // Exercise every real outline and channel twice, at proof resolution.
    let read = || -> Recipe {
        let mut recipe: serde_json::Value =
            serde_json::from_str(include_str!("../../../art/recipe.json")).unwrap();
        for m in recipe["masters"].as_array_mut().unwrap() {
            m["size"] = (m["size"].as_u64().unwrap() / 4).into();
        }
        serde_json::from_value(recipe).unwrap()
    };
    let original = bake(&root, read()).unwrap();
    let atlas = atlas::Atlas::open(&original.0, &original.1).unwrap();
    assert_eq!(atlas.pixels.dimensions(), (2048, 2048));
    for (name, channel) in [("cloud", 0), ("hatch", 3), ("chart", 3)] {
        let sprite = &atlas.sprites[name];
        let [x, y, w, h] = sprite.rect_px;
        let at = |i, j| atlas.pixels.get_pixel(i, j)[channel];
        assert!(
            (x..x + w).any(|i| (y..y + h).any(|j| at(i, j) > 127)),
            "{name}"
        );
        if channel == 3 {
            for j in y..y + h {
                assert_eq!(at(x - 1, j), at(x + w - 1, j));
                assert_eq!(at(x + w, j), at(x, j));
            }
        }
    }
    // A flattened or empty mask would animate the entire crest or none of it.
    for sprite in atlas.sprites.values().filter(|s| s.family == "F6") {
        let [x, y, w, h] = sprite.rect_px;
        let mut coverage = [false; 2];
        for i in x..x + w {
            for j in y..y + h {
                let [r, g, b, a] = atlas.pixels.get_pixel(i, j).0;
                if [r, g, b].iter().filter(|&&v| v > 127).count() >= 2 {
                    coverage[usize::from(a > 127)] = true;
                }
            }
        }
        assert_eq!(coverage, [true, true], "{}", sprite.id);
    }
    let mut other = read();
    other.masters.reverse();
    let reversed = bake(&root, other).unwrap();
    assert!(original.0 == reversed.0 && original.1 == reversed.1);
    let mut conflict = read();
    conflict.masters.push(conflict.masters[0].clone());
    assert!(bake(&root, conflict).is_err());
}
