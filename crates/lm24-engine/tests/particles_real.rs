//! Particle tests against the installed game files. Skipped without a game installation.
//!
//! They check the clouds of the `SETMATERIAL` commands of the 14 tracks (only materials with `Life
//! > 0` have one), the `Always` field (12th: `TARMAC` is 0; `SNOW`, `SAND`, `GRAVEL`… are 1), and
//! the `SETFIRE`/`SETSPRAY` readings.

use std::path::PathBuf;

use lm24_data::ls::LevelScript;
use lm24_data::ls_actions::material_kind;

use lm24_engine::particles::{
    light, drawings, CarBody, CarEffectState, TimeState, Generator, EffectList, Cloud,
    Clouds, SmokeParameters, SprayParameters, MATERIAL_KIND_TARMAC,
};

fn root() -> Option<PathBuf> {
    let root = lm24_core::game_dir::root();
    lm24_core::game_dir::exists(&root).then_some(root)
}

fn track_ls() -> Option<Vec<(u32, String, PathBuf)>> {
    let root = root()?;
    let out: Vec<(u32, String, PathBuf)> = lm24_core::game_dir::tracks(&root)
        .into_iter()
        .map(|t| {
            let ls = t
                .trk
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .join(format!("{}.ls", t.dir_name));
            (t.number, t.dir_name, ls)
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

fn ls_clouds(ls: &LevelScript) -> Clouds {
    let mut clouds = Clouds::new();
    for m in ls.materials().expect("the SETMATERIAL commands should parse") {
        if let Some(kind) = material_kind(&m.name) {
            if let Some(n) = Cloud::from_extra(&m.extra) {
                clouds.set(kind, n);
            }
        }
    }
    clouds
}

fn ls_parameters(ls: &LevelScript) -> (Option<SmokeParameters>, Option<SprayParameters>) {
    let whole = |c: &lm24_data::ls::LsCommand| -> Vec<i32> {
        c.args
            .iter()
            .filter_map(|t| t.trim().parse::<i32>().ok())
            .collect()
    };
    let smoke = ls
        .with("SETFIRE")
        .next()
        .and_then(|c| SmokeParameters::from_fields(&whole(c)));
    let spray = ls
        .with("SETSPRAY")
        .next()
        .and_then(|c| SprayParameters::from_fields(&whole(c)));
    (smoke, spray)
}

#[test]
fn track_setmaterial_clouds_exit_from_ls() {
    let Some(tracks) = track_ls() else {
        eprintln!("[skip] no game installation");
        return;
    };

    let mut total_clouds = 0usize;
    let mut total_always = 0usize;
    let mut total_with_tarmac = 0usize;

    for (number, dir, ls) in &tracks {
        let script = LevelScript::open(ls).unwrap_or_else(|e| panic!("{}: {e}", ls.display()));
        let materials = script.materials().expect("the SETMATERIAL commands should parse");
        let clouds = ls_clouds(&script);

        for n in clouds.by_kind.iter().flatten() {
            assert!(n.life > 0, "{dir}: cloud without life");
            assert!(
                n.size_1 > 0 || n.size_2 > 0,
                "{dir}: cloud without size"
            );
            assert!(
                n.texture >= 99,
                "{dir}: odd texture id: {}",
                n.texture
            );
        }

        for m in &materials {
            let has_12 = m.extra.len() >= lm24_engine::particles::CLOUD_FIELDS;
            let declared_life: Option<i32> = m.extra.first().and_then(|t| t.trim().parse().ok());
            if !has_12 {
                assert_eq!(
                    Cloud::from_extra(&m.extra),
                    None,
                    "{dir}: {} with {} tokens cannot give a cloud",
                    m.name,
                    m.extra.len()
                );
            } else if declared_life.unwrap_or(0) <= 0 {
                assert_eq!(
                    Cloud::from_extra(&m.extra),
                    None,
                    "{dir}: {} has Life {}: the reader skips the block",
                    m.name,
                    declared_life.unwrap_or(0)
                );
            }
        }

        if let Some(t) = clouds.get(MATERIAL_KIND_TARMAC as i32) {
            total_with_tarmac += 1;
            assert!(
                !t.always,
                "{dir}: TARMAC should have Always = 0"
            );
            assert_eq!(t.life, 30, "{dir}: the TARMAC life should be 30");
        }

        for (name, kind) in [("SNOW", 6u8), ("SAND", 1), ("ROUGHSAND", 9)] {
            let has_in_file = materials.iter().any(|m| m.name.eq_ignore_ascii_case(name));
            if !has_in_file {
                continue;
            }
            match clouds.get(kind as i32) {
                Some(n) => {
                    assert!(
                        n.always,
                        "{dir}: {name} has a cloud and should always emit (Always = 1)"
                    );
                    total_always += 1;
                }
                None => panic!("{dir}: {name} has a SETMATERIAL with a cloud but gave none"),
            }
        }

        for (name, kind) in [("GRAVEL", 8u8), ("SPECIAL", 11)] {
            let Some(m) = materials.iter().find(|m| m.name.eq_ignore_ascii_case(name)) else {
                continue;
            };
            if m.extra.first().map(|t| t.as_str()) == Some("0") {
                assert_eq!(
                    clouds.get(kind as i32),
                    None,
                    "{dir}: {name} has Life 0 and cannot have a cloud"
                );
            }
        }

        total_clouds += clouds.how_many();
        eprintln!(
            "NOTE: track{number:02} \"{dir}\": {} materials; {} with a cloud; Always {}",
            materials.len(),
            clouds.how_many(),
            clouds
                .by_kind
                .iter()
                .flatten()
                .filter(|n| n.always)
                .count()
        );
    }

    eprintln!(
        "NOTE: 14 tracks, {total_clouds} clouds; {total_always} with Always = 1; {total_with_tarmac} tracks with TARMAC."
    );
    assert!(total_clouds > 0, "no cloud read from the 14 tracks");
    assert!(
        total_always > 0,
        "no material with Always = 1: the `force` path was not exercised"
    );
    assert!(
        total_with_tarmac > 0,
        "no track has TARMAC: the spray would have no material"
    );
}

#[test]
fn gravel_and_track02_special_has_life_to_zero_and_reader_skips_block() {
    let Some(tracks) = track_ls() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let Some((_, _, ls)) = tracks.iter().find(|(n, _, _)| *n == 2) else {
        eprintln!("[skip] track 02 is not installed");
        return;
    };
    let script = LevelScript::open(ls).expect("track02.ls should open");
    let materials = script.materials().expect("SETMATERIAL");
    for (name, kind) in [("GRAVEL", 8u8), ("SPECIAL", 11)] {
        let m = materials
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name))
            .unwrap_or_else(|| panic!("track02 has {name}"));
        assert!(
            m.extra.len() >= 12,
            "{name} carries the cloud block: {:?}",
            m.extra
        );
        assert_eq!(m.extra[0], "0", "the Life of {name} is 0");
        assert_eq!(
            Cloud::from_extra(&m.extra),
            None,
            "{name} cannot give a cloud with Life 0"
        );
        assert_eq!(m.extra[11], "1");
        assert!(ls_clouds(&script).get(kind as i32).is_none());
        eprintln!(
            "NOTE: {name} of track02, extra {:?}; the reader skips the block (Life 0)",
            m.extra
        );
    }
}

#[test]
fn setfire_and_real_file_setspray() {
    let Some(tracks) = track_ls() else {
        eprintln!("[skip] no game installation");
        return;
    };

    let mut with_smoke = 0usize;
    let mut with_spray = 0usize;
    for (number, dir, ls) in &tracks {
        let script = LevelScript::open(ls).unwrap_or_else(|e| panic!("{}: {e}", ls.display()));
        let (smoke, spray) = ls_parameters(&script);
        if let Some(f) = smoke {
            assert!(
                f.base_life > 0,
                "{dir}: SETFIRE with base life {}",
                f.base_life
            );
            with_smoke += 1;
        }
        if let Some(s) = spray {
            assert!(s.life > 0, "{dir}: SETSPRAY with life {}", s.life);
            assert!(
                s.size_1 > 0 && s.size_2 > 0,
                "{dir}: spray without size"
            );
            with_spray += 1;
        }
        eprintln!(
            "NOTE: track{number:02} — SETFIRE {:?}; SETSPRAY {:?}",
            smoke, spray
        );
    }
    assert!(
        with_smoke > 0 && with_spray > 0,
        "expected SETFIRE and SETSPRAY on at least one track"
    );
}

#[test]
fn track02_has_numbers_that_ls_shows() {
    let Some(tracks) = track_ls() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let Some((_, dir, ls)) = tracks.iter().find(|(n, _, _)| *n == 2) else {
        eprintln!("[skip] track 02 is not installed");
        return;
    };
    let script = LevelScript::open(ls).expect("track02.ls should open");

    let materials = script.materials().expect("SETMATERIAL");
    let tarmac = materials
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case("TARMAC"))
        .expect("track02 has TARMAC");
    let n = Cloud::from_extra(&tarmac.extra).expect("TARMAC has Clouds");
    assert_eq!(n.life, 30);
    assert_eq!(n.size_1, 100);
    assert_eq!(n.size_2, 150);
    assert_eq!(n.color, [32, 32, 32]);
    assert_eq!(n.derive, [20, 5, 20]);
    assert_eq!(n.alpha_mode, 2);
    assert_eq!(n.texture, 104);
    assert!(!n.always);

    let (smoke, spray) = ls_parameters(&script);
    let smoke = smoke.expect("track02 has SETFIRE");
    assert_eq!(smoke.base_life, 31);
    assert_eq!(smoke.derive, [20, 15, 20]);
    let spray = spray.expect("track02 has SETSPRAY");
    assert_eq!(spray.life, 15);
    assert_eq!(spray.size_1, 50);
    assert_eq!(spray.size_2, 150);
    assert_eq!(spray.color, [90, 90, 90]);

    let clouds = ls_clouds(&script);
    assert_eq!(materials.len(), 9, "track02 has 9 SETMATERIAL");
    assert_eq!(
        clouds.how_many(),
        4,
        "track02 has 4 materials with real Clouds (TARMAC, SNOW, SAND, ROUGHSAND)"
    );
    assert!(clouds.get(8).is_none(), "GRAVEL has Life 0");
    assert!(clouds.get(11).is_none(), "SPECIAL has Life 0");
    eprintln!("NOTE: track02 \"{dir}\", clouds {:?}", clouds.how_many());
}

#[test]
fn one_skid_frame_and_rain_lights_right_kinds() {
    let Some(tracks) = track_ls() else {
        eprintln!("[skip] no game installation");
        return;
    };
    let Some((_, _, ls)) = tracks.iter().find(|(n, _, _)| *n == 2) else {
        eprintln!("[skip] track 02 is not installed");
        return;
    };
    let script = LevelScript::open(ls).expect("track02.ls should open");
    let clouds = ls_clouds(&script);
    let (smoke, spray) = ls_parameters(&script);
    let smoke = smoke.expect("SETFIRE");
    let spray = spray.expect("SETSPRAY");

    let body = CarBody {
        position: [0, 0, 0],
        axes: [4096, 0, 0, 0, 4096, 0, 0, 0, 4096],
        smoke_point: [0, 20, -300],
        po_points: [[150, 10, -300], [-150, 10, -300]],
        wheel_material: [MATERIAL_KIND_TARMAC, MATERIAL_KIND_TARMAC],
    };
    let state = CarEffectState {
        speed: 20_000,
        low_damage: true,
        mean_damage: true,
        outside_track: false,
        skid: 5000,
    };
    let time = TimeState {
        rain: true,
        rain_class: 0,
        effects_on: true,
        frame: 0,
    };

    let mut list = EffectList::new();
    let mut rng = Generator::with_state(0x1234_5678);
    let r = light(
        &mut list, &body, &state, &time, &clouds, &smoke, &spray, &mut rng,
    );
    assert_eq!(r.smoke, 2, "the front wheels start 2 smokes");
    assert_eq!(r.smoke_2, 4, "2 from the front + 2 from the rear");
    assert_eq!(r.spray, 2, "the 2 TARMAC wheels make spray");
    assert_eq!(r.po, 0, "no dust in the rain or on the track");

    assert!(list.live() >= 6, "{}", list.summary());

    let ds = drawings(&list, &clouds, &spray, 2, 0, 1.0);
    assert!(!ds.is_empty());
    for d in &ds {
        assert!((0..=255).contains(&d.alpha));
        assert!(d.width_half > 0, "particle without size: {d:?}");
        assert!((0..4096).contains(&d.angle), "angle outside the turn: {d:?}");
    }
    eprintln!(
        "NOTE: 1 frame: {}; {}; drawing {}",
        r.summary(),
        list.summary(),
        lm24_engine::particles::drawing_summary(&ds)
    );
}
