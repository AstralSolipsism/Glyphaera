use anyhow::Result;
use draw::{Formation, Playback, Scene};
use serde_json::{Value, json};

const ONE: &str = include_str!("../examples/one.json");
const FIVE: &str = include_str!("../examples/five.json");
const SPIN: &str = include_str!("../examples/spin.json");
const GLIDE: &str = include_str!("../examples/glide.json");
const FOLD: &str = include_str!("../examples/fold.json");

fn layered(seed: u64, variant: usize, plan: Value) -> Result<Scene> {
    let composition: draw::Composition = serde_json::from_value(plan)?;
    let saved = composition.select(seed, Some(variant))?.winner.config;
    Ok(Scene::from_formation(&Formation::parse(&saved)?))
}

#[test]
fn release_turns_on_the_arc_without_cutting_a_chord() -> Result<()> {
    use std::time::Duration;
    for sweep in [197_f32, -197.] {
        let mut scene = layered(1, 1, json!({"rail":{"sweep":sweep,"relay":{"split":{}}}}))?;
        let original = scene.pose().clone();
        let mut show: draw::Show = serde_json::from_str(include_str!("../examples/cast.json"))?;
        scene.set_forms(serde_json::from_str(GLIDE)?)?;
        show.tick(&mut scene, Duration::ZERO, Some("charge"))?;
        show.tick(&mut scene, Duration::from_millis(750), None)?;
        let release = scene.pose().clone();
        show.tick(&mut scene, Duration::ZERO, Some("release"))?;
        assert_eq!(&release, scene.pose());
        let dot = original.satellites[1].center;
        let signed = |p: &draw::Pose| dot.cross(p.satellites[1].center).z * sweep.signum();
        assert!(signed(&release) < -0.05);
        for i in 1..=70 {
            show.tick(&mut scene, Duration::from_millis(50), None)?;
            if i == 1 {
                assert!(signed(scene.pose()) < signed(&release));
            }
            for seat in &scene.pose().satellites {
                assert!((seat.center.length() - dot.length()).abs() < 1e-5);
                assert_eq!(seat.center.z, 0.);
            }
            if i == 30 {
                assert!(signed(scene.pose()) > 0.1);
                let relay = scene.pose().satellites[2];
                assert!(relay.center.distance(original.satellites[2].center) > 0.08);
                assert!(relay.rotation.mul_vec3([0., 0., 1.].into()).z < 0.95);
            }
        }
        assert_eq!(scene.form_target(), Some("lean"));
        assert_eq!(scene.pose(), &original);
    }
    Ok(())
}

#[test]
fn wrong_action_preserves_the_running_form_and_spin() -> Result<()> {
    for (seed, variant, graph, wrong, reason) in [
        (1, None, GLIDE, FOLD, "requires a cell"),
        (15, None, FOLD, GLIDE, "requires on_arc"),
        (4, Some(1), ONE, FIVE, "unknown seat node0 (0 direct seats)"),
    ] {
        let spin = Some(serde_json::from_str(SPIN)?);
        let forms: draw::Forms = serde_json::from_str(graph)?;
        let selected = forms.select(seed, spin, variant)?.winner;
        let saved = Formation::parse(&selected.config)?;
        let mount = || -> Result<Scene> {
            let mut scene = Scene::from_formation(&saved);
            scene.set_forms(serde_json::from_str(graph)?)?;
            scene.set_rotation(spin)?;
            if graph != ONE {
                scene.select_form("rise")?;
            }
            Ok(scene)
        };
        let mut scene = mount()?;
        let mut control = mount()?;
        scene.advance(0.5);
        let before = scene.pose().clone();
        let error = scene.set_forms(serde_json::from_str(wrong)?).unwrap_err();
        assert!(format!("{error:#}").contains(reason), "{error:#}");
        assert_eq!(scene.pose(), &before);
        assert_eq!(scene.form_target(), control.form_target());
        scene.advance(0.25);
        control.advance(0.75);
        assert_eq!(scene.pose(), control.pose());
        assert!(scene.is_animating());
    }
    Ok(())
}

fn scene() -> Result<Scene> {
    Ok(Scene::from_formation(&Formation::parse(
        &draw::select(30, Playback::Static, Some(2))?.winner.config,
    )?))
}

#[test]
fn target_redirect_preserves_pose_and_rotation() -> Result<()> {
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(FIVE)?)?;
    a.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    a.select_form("rise")?;
    a.advance(0.75);
    let midway = a.pose().clone();
    assert!(a.select_form("lean").is_err());
    a.select_form("fan")?;
    assert_eq!(&midway, a.pose());
    a.advance(1.);
    a.select_form("fan")?;
    a.advance(0.5);
    assert_ne!(midway.satellites[0].spin, a.pose().satellites[0].spin);
    a.set_rotation(None)?;
    assert!(!a.is_animating());
    let end = a.pose().clone();
    a.advance(1.);
    assert_eq!(&end, a.pose());
    assert!(a.select_form("rise").is_err());
    a.select_form("lean")?;
    Ok(())
}

#[test]
fn settled_redirect_and_reversal() -> Result<()> {
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(ONE)?)?;
    assert_eq!(a.form_names().count(), 1);
    assert!(!a.is_animating());
    assert!(a.select_form("rise").is_err());
    a.set_forms(serde_json::from_str(include_str!("../examples/two.json"))?)?;
    let base = a.pose().clone();
    a.select_form("rise")?;
    a.advance(0.75);
    assert_ne!(&base, a.pose());
    a.select_form("rest")?;
    a.advance(1.5);
    assert_eq!(&base, a.pose());
    let mut asset: Value = serde_json::from_str(FIVE)?;
    asset["redirect"] = json!("settled");
    a.set_forms(serde_json::from_value(asset)?)?;
    a.select_form("rise")?;
    a.advance(0.75);
    assert!(a.select_form("fan").is_err());
    a.select_form("lean")?;
    a.advance(1.5);
    a.select_form("sink")?;
    Ok(())
}

#[test]
fn only_reachable_curves_are_screened() -> Result<()> {
    let mut a = scene()?;
    let mut asset = json!({"seconds":1,"redirect":"target","initial":"a","forms":{
 "a":{}, "b":{"offsets":{"node0":[0,0,0,360]}}}});
    a.set_forms(serde_json::from_value(asset.clone())?)?;
    asset["initial"] = json!("b");
    a.set_forms(serde_json::from_value(asset.clone())?)?;
    asset["forms"]["b"]["to"] = json!(["a"]);
    let err = a.set_forms(serde_json::from_value(asset)?).unwrap_err();
    assert!(err.to_string().contains("b -> a"), "{err:#}");
    assert_eq!(a.form_target(), Some("b"));
    Ok(())
}

#[test]
fn spin_can_fail_on_a_non_initial_form() -> Result<()> {
    let mut a = scene()?;
    let mut asset: Value = serde_json::from_str(FIVE)?;
    asset["forms"]["lean"]["offsets"]["node0"] = json!([0, 0, 0.12, 28]);
    a.set_forms(serde_json::from_value(asset)?)?;
    let err = a
        .set_rotation(Some(serde_json::from_str(SPIN)?))
        .unwrap_err();
    assert!(err.to_string().contains("rotation in lean"));
    assert!(err.root_cause().to_string().contains("hides detail"));
    Ok(())
}

#[test]
fn timed_loop_splits_long_frames() -> Result<()> {
    use std::time::Duration;
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(FIVE)?)?;
    let mut show: draw::Show = serde_json::from_str(include_str!("../examples/ward.json"))?;
    show.tick(&mut a, Duration::from_millis(6750), None)?;
    let mut expected = scene()?;
    expected.set_forms(serde_json::from_str(FIVE)?)?;
    expected.select_form("rise")?;
    expected.advance(0.75);
    assert_eq!(a.pose(), expected.pose());
    assert_eq!(show.pending(), Some("rest"));
    assert!(!show.tick(&mut a, Duration::from_millis(1249), None)?);
    assert_eq!(a.form_target(), Some("rise"));
    assert!(show.tick(&mut a, Duration::from_millis(1), None)?);
    assert_eq!(a.form_target(), Some("rest"));
    Ok(())
}

#[test]
fn release_interrupts_only_after_charge() -> Result<()> {
    use std::time::Duration;
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(FIVE)?)?;
    let mut show: draw::Show = serde_json::from_str(include_str!("../examples/cast.json"))?;
    show.tick(&mut a, Duration::ZERO, Some("release"))?;
    assert_eq!(a.form_target(), Some("rest"));
    show.tick(&mut a, Duration::ZERO, Some("charge"))?;
    assert!(!show.timed());
    let mut expected = scene()?;
    expected.set_forms(serde_json::from_str(FIVE)?)?;
    expected.select_form("rise")?;
    expected.advance(0.75);
    show.tick(&mut a, Duration::from_millis(750), Some("release"))?;
    assert_eq!(a.pose(), expected.pose());
    assert!(show.timed());
    assert_eq!(a.form_target(), Some("fan"));
    show.tick(&mut a, Duration::from_secs(2), None)?;
    assert_eq!(a.form_target(), Some("lean"));
    assert_eq!(show.pending(), None);
    Ok(())
}

#[test]
fn rejected_cue_keeps_rotation_running() -> Result<()> {
    use std::time::Duration;
    let mut a = scene()?;
    a.set_forms(serde_json::from_str(ONE)?)?;
    a.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    let mut expected = scene()?;
    expected.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    let mut show: draw::Show = serde_json::from_str(include_str!("../examples/ward.json"))?;
    assert!(show.tick(&mut a, Duration::from_secs(3), None).is_err());
    assert_eq!(show.pending(), None);
    expected.advance(3.);
    assert_eq!(a.pose(), expected.pose());
    assert!(!show.tick(&mut a, Duration::from_secs(1), None)?);
    expected.advance(1.);
    assert_eq!(a.pose(), expected.pose());
    Ok(())
}

#[test]
fn cast_keeps_the_focal_plate_above_the_flower() -> Result<()> {
    let mut scene = layered(
        31,
        1,
        json!({"cluster":{"links":[
            {"from":"node1","to":"node2","power":"always","bend":0.12},
            {"from":"node2","to":"node3","power":"always","route":{"beam":{"gauge":0.035,"rim":true}}}
        ]}}),
    )?;
    let mut five: Value = serde_json::from_str(FIVE)?;
    five["front_of"] = json!([["node0", "node1"]]);
    let mut before = five.clone();
    before["forms"]["rest"] = json!({});
    let err = scene
        .set_forms(serde_json::from_value(before)?)
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "intersecting plates");
    scene.set_forms(serde_json::from_value(five)?)?;
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    // Cover the interrupted cast, all settled edges and two late redirects.
    for (target, frames) in [
        ("rise", 18),
        ("fan", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        ("rise", 36),
        ("rest", 36),
        ("rise", 36),
        ("fan", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        // Release near the furthest rise control point.
        ("rise", 28),
        ("fan", 36),
        ("lean", 36),
        ("sink", 36),
        ("rest", 36),
        // Redirect late in fan starting from a settled rise.
        ("rise", 36),
        ("fan", 33),
        ("lean", 36),
    ] {
        scene.select_form(target)?;
        for frame in 0..=frames {
            if frame > 0 {
                scene.advance(1. / 24.);
            }
            // Both plates hinge about X. Spin leaves their depth spans unchanged.
            let [a, b] = [0, 1].map(|i| {
                let d = scene.pose().satellites[i];
                let reach = (d.point([0., d.radius].into()).z - d.center.z).abs();
                (d.center.z - reach, d.center.z + reach)
            });
            assert!(a.0 > b.1, "{target} frame {frame}: {a:?} vs {b:?}");
        }
    }
    Ok(())
}

const VESPER: &[u8] = include_bytes!("../examples/vesper.json");
const LIFT: &str = include_str!("../examples/lift.json");

#[test]
fn front_of_requires_solid_plates() -> Result<()> {
    for i in [0, 1] {
        let mut config: Value = serde_json::from_slice(VESPER)?;
        config["children"][i]["face"] = json!({"open":{"gap_deg":60}});
        let mut scene = Scene::from_formation(&Formation::parse(&serde_json::to_vec(&config)?)?);
        let err = scene.set_forms(serde_json::from_str(LIFT)?).unwrap_err();
        assert_eq!(err.root_cause().to_string(), "front_of requires two plates");
    }
    Ok(())
}

#[test]
fn a_plate_can_pass_through_a_bore_but_not_its_wall() -> Result<()> {
    let mut config: Value = serde_json::from_slice(VESPER)?;
    config["links"] = json!([]);
    config["children"] = json!([
        {"id":"rim","parent":"base","offset":[0,0,0],"scale":0.8,"face":{"annulus":{"inner":0.75}}},
        {"id":"pin","parent":"base","offset":[0,0,0],"scale":0.2,"face":"plate"}
    ]);
    let score = Formation::parse(&serde_json::to_vec(&config)?)?;
    let mut scene = Scene::from_formation(&score);
    let form = |x, z, angle| {
        serde_json::from_value(json!({
            "initial":"a","seconds":1,"redirect":"target",
            "forms":{"a":{"offsets":{"pin":[x,0,z,angle]}}}
        }))
    };
    for angle in [0, 75] {
        scene.set_forms(form(0., 0., angle)?)?;
        scene.set_forms(form(0.7, -0.25, angle)?)?;
        let err = scene.set_forms(form(0.5, 0., angle)?).unwrap_err();
        assert_eq!(err.root_cause().to_string(), "intersecting annulus");
    }
    Ok(())
}

#[test]
fn sockets_and_declared_layers_reject_broken_poses() -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(VESPER)?);
    scene.set_forms(serde_json::from_str(LIFT)?)?;
    let mut asset: Value = serde_json::from_str(LIFT)?;
    asset["forms"]["rest"]["to"] = json!([]);
    for (seat, offset, reason) in [
        ("key", json!([-0.35, 0.2, 0.32, 0]), "missing socket beam"),
        ("key", json!([-0.12, 0.08, 0., 0]), "occluded socket beam"),
        ("sun", json!([0, 0, 1e-6, 0]), "intersecting plates"),
        ("sun", json!([0, 0, 1e-6, 0.00001]), "intersecting plates"),
        ("sun", json!([0, 0, 0, 0]), "intersecting plates"),
        ("sun", json!([0, 0, -0.12, -20]), "intersecting plates"),
        ("sun", json!([0, 0, -0.25, 0]), "reversed plate order"),
    ] {
        let mut broken = asset.clone();
        broken["forms"]["rest"]["offsets"][seat] = offset;
        let err = scene
            .set_forms(serde_json::from_value(broken)?)
            .unwrap_err();
        assert_eq!(err.root_cause().to_string(), reason);
    }
    let mut config: Value = serde_json::from_slice(VESPER)?;
    config["links"][1]["power"] = json!({"lace":[false,true,false,false]});
    let mut inactive = Scene::from_formation(&Formation::parse(&serde_json::to_vec(&config)?)?);
    let err = inactive
        .set_forms(serde_json::from_value(asset.clone())?)
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "missing socket beam");

    // No solid plate at the start can hide the reversed beam.
    config["links"][1]["power"] = json!("always");
    config["children"][0]["face"] = json!("glass");
    asset["front_of"] = json!([]);
    asset["forms"]["rest"]["offsets"]["key"] = json!([-0.26, 0.16, 0., 0]);
    let mut reversed = Scene::from_formation(&Formation::parse(&serde_json::to_vec(&config)?)?);
    let err = reversed
        .set_forms(serde_json::from_value(asset)?)
        .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "reversed socket beam");
    Ok(())
}

#[test]
fn vesper_releases_with_inherited_velocity() -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(VESPER)?);
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    for frame in [18, 28, 36] {
        scene.set_forms(serde_json::from_str(LIFT)?)?;
        scene.select_form("rise")?;
        scene.advance(frame as f64 / 24.);
        scene.select_form("fan")?;
        for step in 0..84 {
            if step == 48 {
                scene.select_form("lean")?;
            }
            scene.advance(1. / 24.);
            let pose = scene.pose();
            let [sun, moon] = [0, 1].map(|i| pose.satellites[i]);
            let reach = |i: usize| {
                let d = pose.satellites[i];
                (d.point([0., d.radius].into()).z - d.center.z).abs()
            };
            assert!(sun.center.z - reach(0) > moon.center.z + reach(1));
            assert!(moon.center.z - reach(1) > pose.rings[0].center.z);
        }
    }
    Ok(())
}

#[test]
fn zenith_keeps_both_clearances_during_a_release() -> Result<()> {
    let score = Formation::parse(include_bytes!("../examples/zenith.json"))?;
    let graph = include_str!("../examples/ascend.json");
    let mut scene = Scene::from_formation(&score);
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    // Halfway, near the farthest inherited control point, and settled.
    for charge in [0.75, 1.15, 1.5] {
        scene.set_forms(serde_json::from_str(graph)?)?;
        scene.select_form("rise")?;
        scene.advance(charge);
        let folded = scene.pose().satellites[1];
        scene.select_form("fan")?;
        for step in 0..=84 {
            if step == 48 {
                scene.select_form("lean")?;
            }
            let pose = scene.pose();
            let root = pose.rings[0];
            let normal = root.rotation.mul_vec3([0., 0., 1.].into());
            let [dais, rose] = [0, 1].map(|i| {
                let d = pose.satellites[i];
                let height = normal.dot(d.center - root.center);
                let extent = normal.dot(d.point([0., d.radius].into()) - d.center).abs();
                (height - extent, height + extent)
            });
            assert!(dais.0 > 0. && rose.0 > dais.1);
            if step == 36 {
                assert!(pose.satellites[1].center.y - folded.center.y > 0.35);
            }
            scene.advance(1. / 24.);
        }
    }
    Ok(())
}

const CORONET: &[u8] = include_bytes!("../examples/coronet.json");
const SURGE: &str = include_str!("../examples/surge.json");

#[test]
fn coronet_rejects_degenerate_bores_and_unbound_sockets() -> Result<()> {
    for (path, value) in [
        ("/children/2/face/annulus/inner", json!(0)),
        ("/children/2/face/annulus/inner", json!(1)),
        ("/rings/0/motif/drawing/sockets", json!({"base":1.1})),
        ("/rings/0/motif/drawing/sockets", json!({"bloom":1})),
    ] {
        let mut config: Value = serde_json::from_slice(CORONET)?;
        *config.pointer_mut(path).unwrap() = value;
        assert!(
            Formation::parse(&serde_json::to_vec(&config)?).is_err(),
            "{path}"
        );
    }
    Ok(())
}

fn ink_renderer() -> Result<draw::Renderer> {
    use draw::{POSTER_SIZE, Renderer};
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/draw/tests/fixture");
    let pack = native::load(&fixture)?;
    let mut renderer = pollster::block_on(Renderer::new(pack, None, POSTER_SIZE))?;
    renderer.ink_only();
    Ok(renderer)
}

// Stay clear of antialiasing at both edges in moving seat coordinates.
fn seat_diff(
    pose: &draw::Pose,
    i: usize,
    band: std::ops::Range<f32>,
    frame: &image::RgbaImage,
    control: &image::RgbaImage,
) -> bool {
    use draw::POSTER_SIZE;
    let camera = draw::Camera::new(pose, POSTER_SIZE);
    let seat = pose.satellites[i];
    let extent = (48. * band.end).ceil() as i32;
    for y in -extent..=extent {
        for x in -extent..=extent {
            let (u, v) = (x as f32 / 48., y as f32 / 48.);
            if band.contains(&u.hypot(v)) {
                let q = camera.clip(seat.point([u * seat.radius, v * seat.radius].into()));
                let x = ((1. + q.x / q.w) * POSTER_SIZE[0] as f32 * 0.5) as u32;
                let y = ((1. - q.y / q.w) * POSTER_SIZE[1] as f32 * 0.5) as u32;
                if frame.get_pixel(x, y) != control.get_pixel(x, y) {
                    return true;
                }
            }
        }
    }
    false
}

#[test]
fn coronet_masks_only_the_inlay_and_walls() -> Result<()> {
    use draw::POSTER_SIZE;
    let mut renderer = ink_renderer()?;
    // Isolate the base ink and the rear arc. Blue ornaments on the wall are intentional.
    let mut sample = |config: &Value, time: f64| -> Result<_> {
        let score = Formation::parse(&serde_json::to_vec(config)?)?;
        let mut scene = Scene::from_formation(&score);
        scene.set_forms(serde_json::from_str(SURGE)?)?;
        scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
        scene.select_form("rise")?;
        scene.advance(0.75);
        scene.select_form("fan")?;
        scene.advance(time);
        let mut pose = scene.pose().clone();
        pose.yaw = 0.;
        let frame = native::capture(&mut renderer, &pose, POSTER_SIZE)?;
        let mut dark = config.clone();
        dark["rings"][0]["motif"]["drawing"]["intensity"] = 0.into();
        let mut control = pose.clone();
        control.formation = Formation::parse(&serde_json::to_vec(&dark)?)?;
        let no_base = native::capture(&mut renderer, &control, POSTER_SIZE)?;
        control = pose.clone();
        control.satellites[1].opacity = 0.;
        let no_arc = native::capture(&mut renderer, &control, POSTER_SIZE)?;
        let visible = |i, min, max| {
            [&no_base, &no_arc].map(|other| seat_diff(&pose, i, min..max, &frame, other))
        };
        Ok([
            visible(0, 0., 0.72),
            visible(2, 0., 0.64),
            visible(2, 0.75, 0.95),
        ])
    };
    let mut config: Value = serde_json::from_slice(CORONET)?;
    for time in [0., 1.5] {
        assert_eq!(
            sample(&config, time)?,
            [[false; 2], [true; 2], [false; 2]],
            "flower, bore, wall at {time}"
        );
    }
    let mut sealed = config.clone();
    sealed["children"][2]["face"] = "plate".into();
    assert_eq!(sample(&sealed, 0.)?, [[false; 2]; 3]);
    config["rings"][0]["motif"]["drawing"]["sockets"]
        .as_object_mut()
        .unwrap()
        .remove("bloom");
    let [flower, hole, wall] = sample(&config, 0.)?;
    assert!(flower[0], "base ink must leak into the unlined flower");
    assert_eq!([hole, wall], [[true; 2], [false; 2]]);
    Ok(())
}

#[test]
fn coronet_rejects_a_wall_crossing_between_clear_endpoints() -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(CORONET)?);
    scene.set_forms(serde_json::from_str(SURGE)?)?;
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    let mut broken: Value = serde_json::from_str(SURGE)?;
    broken["forms"]["rise"] = json!({"offsets":{"west":[0,0,-0.49,-19]}});
    broken["initial"] = "rise".into();
    scene.set_forms(serde_json::from_value(broken.clone())?)?;
    broken["initial"] = "rest".into();
    let err = scene
        .set_forms(serde_json::from_value(broken)?)
        .unwrap_err();
    assert!(err.to_string().contains("rest -> rise"));
    assert_eq!(err.root_cause().to_string(), "intersecting annulus");
    Ok(())
}

#[test]
fn a_valid_still_can_fail_during_a_flight() -> Result<()> {
    let forms: draw::Forms = serde_json::from_str(FIVE)?;
    let spin = serde_json::from_str(SPIN)?;
    let still = draw::select(42, Playback::Static, Some(0))?.winner;
    let mut scene = Scene::from_formation(&Formation::parse(&still.config)?);
    let error = scene.set_forms(serde_json::from_str(FIVE)?).unwrap_err();
    assert_eq!(error.root_cause().to_string(), "occluded center");
    assert_eq!(
        format!("{error:#}"),
        "fan -> lean at 15/24: occluded center"
    );
    let cast = forms.select(42, Some(spin), None)?;
    assert_eq!(cast.winner.index, 4);
    assert_eq!(
        cast.trials[still.index].as_ref().unwrap_err(),
        &format!("{error:#}")
    );
    assert_eq!(cast.trials.iter().flatten().count(), 3);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let (pack, selected) = native::forms(
        &root.join("../../crates/draw/tests/fixture"),
        42,
        &root.join("examples/five.json"),
        Some(&root.join("examples/spin.json")),
    )?;
    assert_eq!(pack.formation, Formation::parse(&cast.winner.config)?);
    assert_eq!(selected.form_target(), Some("rest"));
    Ok(())
}

#[test]
fn front_view_failures_are_replaced_without_diagnostics() -> Result<()> {
    let five: draw::Forms = serde_json::from_str(FIVE)?;
    let spin = serde_json::from_str(SPIN)?;
    five.select(36, None, Some(7))?;
    for (seed, index, reason) in [
        (12, 19, "front fan: occluded center"),
        (36, 7, "front quarter turn: occluded center"),
        (21, 2, "front fan: bridge through center"),
        (5, 13, "front rest: clipped seat"),
    ] {
        let cast = five.select(seed, Some(spin), None)?;
        assert_eq!(cast.trials[index].as_ref().unwrap_err(), reason);
        assert_eq!(cast.trials.iter().flatten().count(), 3);
        assert_ne!(cast.winner.index, index);
    }
    Ok(())
}

#[test]
fn rotation_can_disqualify_a_candidate_after_form_validation() -> Result<()> {
    let one: draw::Forms = serde_json::from_str(ONE)?;
    let spin = Some(draw::Rotation {
        period: 8.,
        primary: 1,
        others: -2,
    });
    let still = one.compare(54, None)?;
    assert_eq!(still.trials[2].as_ref().unwrap().change, None);

    let turning = one.select(54, spin, None)?;
    let reason = turning.trials[2].as_ref().unwrap_err();
    assert!(reason.contains("bridge through center"), "{reason}");
    assert_ne!(turning.winner.index, 2);
    let mut scene = Scene::from_formation(&Formation::parse(&turning.winner.config)?);
    scene.set_forms(one)?;
    scene.set_rotation(spin)?;
    Ok(())
}

#[test]
fn changing_diagnostics_does_not_change_a_compatible_cast() -> Result<()> {
    let five: draw::Forms = serde_json::from_str(FIVE)?;
    let spin = Some(serde_json::from_str(SPIN)?);
    let unspun = five.compare(30, None)?;
    let turning = five.compare(30, spin)?;
    for report in [&unspun, &turning] {
        assert_eq!(report.winner.index, 2);
        assert_eq!(report.trials.iter().flatten().count(), 3);
        assert!(report.trials[23].as_ref().unwrap().change.unwrap() > 0.);
    }
    assert_eq!(unspun.winner.config, turning.winner.config);
    assert_eq!(
        turning.winner.config,
        five.select(30, spin, None)?.winner.config
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for index in [24, 23, 2] {
        let (pack, _) = native::forms_with_variant(
            &root.join("../../crates/draw/tests/fixture"),
            30,
            &root.join("examples/five.json"),
            Some(&root.join("examples/spin.json")),
            Some(index),
        )?;
        let still = draw::select(30, Playback::Static, Some(index))?;
        assert_eq!(pack.formation, Formation::parse(&still.winner.config)?);
    }
    Ok(())
}

#[test]
fn no_forms_keeps_the_static_pick_and_allows_spin_but_not_a_show() -> Result<()> {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = app.join("../../crates/draw/tests/fixture");
    let off = "--none".as_ref();
    // This raw variant is valid at rest but fails automatic casting.
    let (_, still) = native::forms_with_variant(&root, 24, off, None, Some(3))?;
    let original = draw::select(24, Playback::Static, Some(3))?.winner;
    assert_eq!(
        still.pose(),
        &Formation::parse(&original.config)?.initial_pose()
    );
    assert!(!still.is_animating());
    assert_eq!(still.form_target(), None);

    let (_, mut spin) = native::forms(
        &root,
        app.join("examples/lyra.json").display(),
        off,
        Some(&app.join("examples/spin.json")),
    )?;
    assert_eq!(spin.form_target(), None);
    let before = spin.pose().clone();
    spin.advance(0.5);
    assert_ne!(spin.pose(), &before);
    spin.set_rotation(None)?;
    assert_eq!(spin.pose(), &before);

    let rejected = std::process::Command::new(env!("CARGO_BIN_EXE_native"))
        .arg(root)
        .args(["--show", "24", "--none"])
        .arg(app.join("examples/cast.json"))
        .output()?;
    assert!(!rejected.status.success());
    assert!(String::from_utf8(rejected.stderr)?.contains("show requires forms"));
    Ok(())
}

#[test]
fn auto_cast_keeps_the_same_variant_and_only_replans_unlocked_inputs() -> Result<()> {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/draw/tests/fixture");
    let load =
        |seed, variant| native::forms_with_variant(&root, seed, "--auto".as_ref(), None, variant);
    let (pack, mut scene) = load(2081002, Some(5))?;
    let still = draw::select(2081002, Playback::Static, Some(5))?.winner;
    assert_eq!(pack.formation, Formation::parse(&still.config)?);
    let original = scene.pose().clone();
    scene.select_form("rise")?;
    scene.advance(0.75);
    assert!(scene.pose().satellites[0].center.z > original.satellites[0].center.z);
    scene.clear_forms()?;
    assert_eq!(*scene.pose(), original);
    assert_eq!(draw::sample_for(24, Playback::Static)?.index, 3);
    for variant in [None, Some(3)] {
        let err = load(24, variant).err().unwrap();
        assert_eq!(err.root_cause().to_string(), "bridge through center");
    }
    let (planned, _) = load(24, Some(6))?;
    let locked = draw::select(24, Playback::Static, Some(6))?.winner;
    let original = Formation::parse(&locked.config)?;
    assert_ne!(planned.formation, original);
    let error = Scene::from_formation(&original)
        .set_forms(draw::Forms::cast(&original)?)
        .unwrap_err();
    assert_eq!(error.root_cause().to_string(), "intersecting plates");
    Ok(())
}

const LYRA: &[u8] = include_bytes!("../examples/lyra.json");
const PLUCK: &str = include_str!("../examples/pluck.json");

#[test]
fn lyra_clears_the_back_beam_through_release_and_return() -> Result<()> {
    let mut scene = Scene::from_formation(&Formation::parse(LYRA)?);
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    for charge in [0.75, 1.152, 1.5] {
        scene.set_forms(serde_json::from_str(PLUCK)?)?;
        scene.select_form("rise")?;
        scene.advance(charge);
        scene.select_form("fan")?;
        for step in 0..=84 {
            if step == 48 {
                scene.select_form("lean")?;
            }
            let seats = &scene.pose().satellites;
            let beam = seats[4].center.z.max(seats[6].center.z);
            for (i, gap) in [(0, 0.0351), (3, 0.0495), (5, 0.0495)] {
                let disc = seats[i];
                let normal = disc.rotation.mul_vec3([0., 0., 1.].into());
                let reach = disc.radius * normal.truncate().length();
                assert!(disc.center.z - reach > beam + gap, "{charge} {step} {i}");
            }
            scene.advance(1. / 24.);
        }
    }
    Ok(())
}

#[test]
fn lyra_preserves_front_ink_and_reveals_both_layers_in_the_bores() -> Result<()> {
    use draw::POSTER_SIZE;
    let config: Value = serde_json::from_slice(LYRA)?;
    let forms: Value = serde_json::from_str(PLUCK)?;
    let mut renderer = ink_renderer()?;
    let mut capture = |pose: &draw::Pose| native::capture(&mut renderer, pose, POSTER_SIZE);
    let mut scene = Scene::from_formation(&Formation::parse(LYRA)?);
    scene.set_forms(serde_json::from_value(forms.clone())?)?;
    scene.set_rotation(Some(serde_json::from_str(SPIN)?))?;
    let mut rest = scene.pose().clone();
    rest.yaw = 0.;
    scene.advance(0.5);
    scene.select_form("rise")?;
    scene.advance(0.75);
    scene.select_form("fan")?;
    scene.advance(1.5);
    let mut open = scene.pose().clone();
    open.yaw = 0.;

    let mut no_bar = config.clone();
    // A zero gauge still reserves space for lettering. Remove the entire beam.
    no_bar["links"].as_array_mut().unwrap().remove(1);
    let mut dark = config.clone();
    dark["rings"][0]["motif"]["drawing"]["intensity"] = 0.into();
    let mut single = config.clone();
    single["links"][0]["route"]["beam"]["gauge"] = 0.into();
    let parse = |value: Value| Formation::parse(&serde_json::to_vec(&value)?);
    let single = parse(single)?;
    let no_bar = parse(no_bar)?;
    let dark = parse(dark)?;
    for pose in [&rest, &open] {
        let frame = capture(pose)?;
        let mut control = pose.clone();
        control.formation = no_bar.clone();
        let bar = capture(&control)?;
        control.formation = dark.clone();
        let base = capture(&control)?;
        control = pose.clone();
        control.satellites[1].opacity = 0.;
        let arc = capture(&control)?;
        assert!(!seat_diff(pose, 0, 0.0..0.96, &frame, &bar));
        // Check the exposed floor of the socket in the base plane.
        let mut slot = pose.clone();
        slot.satellites[0].center.z = pose.rings[0].center.z;
        slot.satellites[0].rotation = pose.rings[0].rotation;
        assert!(!seat_diff(&slot, 0, 0.0..1.12, &frame, &base));
        for i in [3, 5] {
            assert!(seat_diff(pose, i, 0.0..0.64, &frame, &base));
            for layer in [&bar, &arc] {
                assert!(seat_diff(pose, i, 0.0..0.64, &frame, layer));
                assert!(!seat_diff(pose, i, 0.75..0.95, &frame, layer));
            }
        }
    }

    // Isolate one change at the settled fan pose, keeping the spin clock at F66.
    let offsets = &forms["forms"]["fan"]["offsets"];
    let mut fan = |values: Value| -> Result<_> {
        let mut graph = forms.clone();
        graph["initial"] = "fan".into();
        graph["forms"] = json!({"fan":{"offsets":values}});
        scene.set_forms(serde_json::from_value(graph)?)?;
        let mut pose = scene.pose().clone();
        pose.yaw = 0.;
        Ok(pose)
    };
    let mut low = offsets.clone();
    low["key"][2] = (-0.345).into();
    let mut level = low.clone();
    level["sun"][2] = 0.into();
    for (mut pose, visible) in [
        (rest, true),
        (open.clone(), true),
        (fan(level)?, true),
        (fan(low)?, false),
    ] {
        let frame = capture(&pose)?;
        pose.formation = single.clone();
        let control = capture(&pose)?;
        // The socket is 78% down the sun's negative Y radius.
        let seat = pose.satellites[0];
        let q = draw::Camera::new(&pose, POSTER_SIZE)
            .clip(seat.point([0., -0.78 * seat.radius].into()));
        let y = ((1. - q.y / q.w) * POSTER_SIZE[1] as f32 * 0.5) as u32;
        let x = POSTER_SIZE[0] / 2 + 5;
        assert_eq!(
            (y + 2..y + 16).any(|j| frame.get_pixel(x, j) != control.get_pixel(x, j)),
            visible
        );
    }
    let mut sleeve = config;
    sleeve["rings"][0]["motif"]["drawing"]["sockets"]["left"] = 3.6.into();
    let mut inward = offsets.clone();
    inward["left"][0] = 0.396.into();
    let moved = fan(inward)?;
    let mut lined = open.clone();
    lined.formation = parse(sleeve)?;
    let mut both = moved.clone();
    both.formation = lined.formation.clone();
    for (mut pose, visible) in [(lined, true), (moved, true), (both, false)] {
        let frame = capture(&pose)?;
        pose.satellites[1].opacity = 0.;
        let arc = capture(&pose)?;
        assert_eq!(seat_diff(&pose, 3, 0.0..0.64, &frame, &arc), visible);
        assert!(seat_diff(&pose, 5, 0.0..0.64, &frame, &arc));
    }
    let frame = capture(&open)?;
    for (x, y, cut) in [
        (0.572, -0.55, false),
        (-0.13, 0.427, false),
        (0.572, 0.427, true),
    ] {
        let mut horn = offsets.clone();
        horn["west"] = json!([x, y, 0.56, -39]);
        let other = capture(&fan(horn)?)?;
        assert_eq!(seat_diff(&open, 0, 0.0..0.71, &frame, &other), cut);
    }
    Ok(())
}
