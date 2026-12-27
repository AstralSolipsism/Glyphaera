use atlas::{Atlas, Manifest, digest};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::json;
use std::io::Cursor;

#[test]
fn reject_mixed_pack() {
    let encode = |value| {
        let mut buf = Cursor::new(Vec::new());
        RgbaImage::from_pixel(8, 8, Rgba([value, 128, 76, 255]))
            .write_to(&mut buf, ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    };
    let png = encode(170);
    let valid = json!({
        "version":1,"atlasId":"","inputDigest":"input","recipeDigest":"recipe","tool":"test","seed":5,
        "pages":[{"pageId":"silver","file":"atlas.png","width":8,"height":8,"format":"RGBA8",
            "sampling":"linear","mip":"none","digest":digest(&png)}],
        "sprites":[{"id":"owl","family":"F6","pageId":"silver","kind":"MSDF","channels":"RGB",
            "rectPx":[2,2,4,4],"paddingPx":2,"uv":[0.25,0.25,0.75,0.75],"pivot":[0.5,0.5],
            "pxRange":2,"plane":[0,0,1,1]}]
    });
    let load = |candidate, bytes: &[u8]| {
        let mut m: Manifest = serde_json::from_value(candidate).unwrap();
        Atlas::open(&m.seal().unwrap(), bytes)
    };
    let active = load(valid.clone(), &png).unwrap();
    assert!(load(valid.clone(), &encode(171)).is_err());
    // Keep UVs consistent so only the zero width invalidates this region.
    let mut empty = valid.clone();
    empty["sprites"][0]["rectPx"][2] = json!(0);
    empty["sprites"][0]["uv"][2] = json!(0.25);
    assert!(load(empty, &png).is_err());
    for (path, value) in [
        ("/version", json!(2)),
        ("/pages/0/sampling", json!("sRGB")),
        ("/sprites/0/channels", json!("A")),
        ("/sprites/0/pxRange", json!(0)),
        ("/sprites/0/rectPx/0", json!(u32::MAX)),
        ("/sprites/0/pageId", json!("missing")),
        ("/sprites/0/uv/1", json!(0.5)),
        (
            "/sprites",
            json!([valid["sprites"][0], valid["sprites"][0]]),
        ),
    ] {
        let mut bad = valid.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(load(bad, &png).is_err(), "{path}");
    }
    for (kind, channel, range) in [("SDF", "R", 2), ("Alpha", "A", 0)] {
        let mut candidate = valid.clone();
        let sprite = &mut candidate["sprites"][0];
        sprite["kind"] = json!(kind);
        sprite["pxRange"] = json!(range);
        assert!(load(candidate.clone(), &png).is_err());
        candidate["sprites"][0]["channels"] = json!(channel);
        assert!(load(candidate, &png).is_ok());
    }
    assert_eq!(active.sprites["owl"].rect_px, [2, 2, 4, 4]);
}
