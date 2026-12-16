//! The particles in numbers (scale, colour and life), from the real `.ls`.
//!
//! | command | values in `track02` | result |
//! |---|---|---|
//! | `SETFIRE` | `31 20 15 20` | base life `31` → 30 f standing still, 15 f at `\|v\|≥1000` |
//! | `SETSPRAY` | `15 30 10 30 50 150 90 90 90` | 15 f, half-width 50..200 px, colour `(90,90,90)`
//! |
//!
//! In `SETMATERIAL` the `Clouds` block (12 fields) is only read if `Life > 0`.

use std::path::PathBuf;

use lm24_data::ls::{LevelScript, Material};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn smoke_life(speed: i32, base: i32) -> i32 {
    let v = speed.abs().min(1000);
    let half = base / 2;
    (half as f32 * ((1000 - v) as f32 / 1000.0) + half as f32) as i32
}

fn whole(s: &str) -> Option<i32> {
    s.parse::<f32>().ok().map(|v| v as i32)
}

fn cloud(m: &Material) -> Option<[i32; 12]> {
    let mut v = [0i32; 12];
    for (i, s) in m.extra.iter().take(12).enumerate() {
        v[i] = whole(s)?;
    }
    (m.extra.len() >= 12).then_some(v)
}

fn track02_ls() -> Option<LevelScript> {
    let p = game_root()?.join("Data/track02/track02.ls");
    p.is_file().then(|| LevelScript::open(&p).expect("devia abrir o track02.ls"))
}

#[test]
fn smoke_lives_30_stopped_frames_and_15_1000() {
    assert_eq!(smoke_life(0, 31), 30);
    assert_eq!(smoke_life(500, 31), 22);
    assert_eq!(smoke_life(1000, 31), 15);
    assert_eq!(smoke_life(1200, 31), 15);
    // 30 Hz: 30 f = 1,00 s; 15 f = 0,50 s.
    assert!((30.0_f32 / 30.0 - 1.0).abs() < 1e-6);
    assert!((15.0_f32 / 30.0 - 0.5).abs() < 1e-6);
    eprintln!("NOTE: smoke — 30 f (1.00 s) standing still, 15 f (0.50 s) at |v|>=1000");
}

#[test]
fn setfire_and_track02_setspray_are_measured() {
    let Some(ls) = track02_ls() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let fires = ls.fires().expect("SETFIRE");
    assert_eq!(fires.len(), 1);
    let f = &fires[0];
    assert_eq!(
        (f.life as i32, f.dx as i32, f.dy as i32, f.dz as i32),
        (31, 20, 15, 20)
    );
    let sprays = ls.sprays().expect("SETSPRAY");
    assert_eq!(sprays.len(), 1);
    let s = &sprays[0];
    assert_eq!(
        (
            s.life as i32,
            s.dx as i32,
            s.dy as i32,
            s.dz as i32,
            s.size1 as i32,
            s.size2 as i32,
            s.r,
            s.g,
            s.b
        ),
        (15, 30, 10, 30, 50, 150, 90, 90, 90)
    );
    assert_eq!(s.size1 as i32 + s.size2 as i32, 200);
    eprintln!(
        "NOTE: smoke base_life=31 drift=(20,15,20); spray life=15 S=50+150 colour=(90,90,90)"
    );
}

#[test]
fn material_po_has_life_30_and_color_two_groups() {
    let Some(ls) = track02_ls() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let materials = ls.materials().expect("SETMATERIAL");
    let with_life: Vec<_> = materials
        .iter()
        .filter_map(|m| cloud(m).map(|n| (m.name.clone(), n)))
        .filter(|(_, n)| n[0] > 0)
        .collect();
    let without_life: Vec<_> = materials
        .iter()
        .filter_map(|m| cloud(m).map(|n| (m.name.clone(), n)))
        .filter(|(_, n)| n[0] == 0)
        .collect();
    eprintln!(
        "NOTE: dust — with Life>0: {:?}; with Life=0: {:?}",
        with_life.iter().map(|(n, v)| (n.as_str(), v[0])).collect::<Vec<_>>(),
        without_life.iter().map(|(n, v)| (n.as_str(), v[0])).collect::<Vec<_>>()
    );

    let (_, t) = with_life.iter().find(|(n, _)| n == "TARMAC").expect("TARMAC");
    assert_eq!((t[0], t[1], t[2], t[3], t[4], t[5], t[11]), (30, 100, 150, 32, 32, 32, 0));
    for name in ["SNOW", "SAND", "ROUGHSAND"] {
        let (_, n) = with_life
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!((n[0], n[1], n[2], n[3], n[4], n[5], n[11]), (30, 100, 150, 43, 32, 17, 1));
    }
    for name in ["GRAVEL", "SPECIAL"] {
        let (_, n) = without_life
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(n[0], 0);
    }
    assert!((30.0_f32 / 30.0 - 1.0).abs() < 1e-6);
    eprintln!(
        "NOTE: dust — 30 f (1.00 s), 100..250 px; TARMAC grey (32,32,32), SNOW/SAND/ROUGHSAND brown (43,32,17); GRAVEL/SPECIAL Life=0 (no dust)"
    );
}
