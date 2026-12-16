//! The in-game names of the session types and the controller screen, against the real
//! `Bin\frontend.dll` (read only, nothing is run).
//!
//! 1. the drawing table `0x10093fd0 + screen*4` (one 5-byte `JMP rel32` thunk each) points to
//!    the drawing functions that were used: screens 3 (*Controller Options*), 10/24 (*Time
//!    Attack/Challenge*), 25, 28, 34, 37 (*Calibration*), 40, 41, 42;
//! 2. type 1 = Time Attack and type 2 = Challenge.

use std::path::{Path, PathBuf};

const IMAGE: u32 = 0x1000_0000;
const DRAWING_TABLE: u32 = 0x1009_3fd0;

struct Section {
    va: u32,
    vsize: u32,
    raw: u32,
    rawsize: u32,
}

struct Image {
    bytes: Vec<u8>,
    base: u32,
    sections: Vec<Section>,
}

impl Image {
    fn open(p: &Path) -> Image {
        let bytes = std::fs::read(p).expect("frontend.dll should be readable");
        let u16 = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]) as usize;
        let u32 = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let pe = u32(0x3c) as usize;
        assert_eq!(&bytes[pe..pe + 4], b"PE\0\0", "not a PE");
        let nsec = u16(pe + 6);
        let optsize = u16(pe + 20);
        let base = u32(pe + 24 + 28);
        let ini = pe + 24 + optsize;
        let mut sections = Vec::new();
        for i in 0..nsec {
            let o = ini + i * 40;
            sections.push(Section {
                vsize: u32(o + 8),
                va: u32(o + 12),
                rawsize: u32(o + 16),
                raw: u32(o + 20),
            });
        }
        Image { bytes, base, sections }
    }

    fn offset(&self, va: u32) -> usize {
        assert_eq!(self.base, IMAGE, "the image base changed");
        let rva = va - IMAGE;
        for s in &self.sections {
            if rva >= s.va && rva < s.va + s.rawsize {
                return (s.raw + (rva - s.va)) as usize;
            }
            assert!(
                !(rva >= s.va && rva < s.va + s.vsize),
                "VA 0x{va:x} falls in the virtual-only part of the section (not in the file)"
            );
        }
        panic!("VA 0x{va:x} outside all sections");
    }

    fn bytes(&self, va: u32, n: usize) -> &[u8] {
        let o = self.offset(va);
        &self.bytes[o..o + n]
    }

    fn dword(&self, va: u32) -> u32 {
        u32::from_le_bytes(self.bytes(va, 4).try_into().unwrap())
    }

    fn cstr(&self, va: u32) -> String {
        let o = self.offset(va);
        let end = self.bytes[o..]
            .iter()
            .position(|b| *b == 0)
            .expect("string without NUL");
        assert!(end < 200, "string too long at 0x{va:x}");
        self.bytes[o..o + end].iter().map(|b| *b as char).collect()
    }

    fn en(&self, table: u32) -> String {
        self.cstr(self.dword(table))
    }

    fn languages(&self, table: u32) -> Vec<String> {
        (0..6)
            .map(|i| self.cstr(self.dword(table + i * 4)))
            .collect()
    }

    fn drawing(&self, screen: u32) -> u32 {
        let thunk = self.dword(DRAWING_TABLE + screen * 4);
        let b = self.bytes(thunk, 5);
        assert_eq!(b[0], 0xE9, "0x{thunk:x} is not a JMP (screen {screen})");
        let rel = i32::from_le_bytes([b[1], b[2], b[3], b[4]]);
        (thunk as i64 + 5 + rel as i64) as u32
    }

    fn references(&self, va: u32) -> usize {
        let target = va.to_le_bytes();
        self.bytes.windows(4).filter(|w| *w == target).count()
    }

    fn has(&self, va: u32, pattern: &[u8]) {
        let found = self.bytes(va, pattern.len());
        assert_eq!(
            found,
            pattern,
            "different bytes at 0x{va:x}: {:02x?} != {:02x?}",
            found,
            pattern
        );
    }
}

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn frontend() -> Option<Image> {
    let p = game_root()?.join("Bin/frontend.dll");
    if !p.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", p.display());
        return None;
    }
    Some(Image::open(&p))
}


#[test]
fn drawing_table_points_to_functions_that_were_read() {
    let Some(img) = frontend() else { return };
    let expected = [
        (3u32, 0x1002f330u32),
        (10, 0x100351d0),
        (24, 0x10037fb0),
        (25, 0x100385e0),
        (28, 0x1003f130),
        (34, 0x100526d0),
        (37, 0x1002ea50),
        (40, 0x10051c60),
        (41, 0x10034620),
        (42, 0x1004ca60),
    ];
    for (screen, function) in expected {
        assert_eq!(
            img.drawing(screen),
            function,
            "the drawing of screen {screen} (0x{:x} + {screen}*4) does not jump to 0x{function:x}",
            DRAWING_TABLE
        );
    }
}


#[test]
fn kind_1_is_time_attack_and_kind_2_and_challenge() {
    let Some(img) = frontend() else { return };

    assert_eq!(img.en(0x1008_5414), "Challenge");
    assert_eq!(img.en(0x1008_5444), "Time Attack");
    assert_eq!(
        img.languages(0x1008_5414),
        ["Challenge", "Challenge", "Challenge", "Reto", "Sfida", "Challenge"],
        "the 'Challenge' table must have the 6 languages"
    );
    assert_eq!(
        img.languages(0x1008_5444),
        [
            "Time Attack",
            "Contre la Montre",
            "Zeitfahren",
            "Prueba contrarreloj",
            "Corsa a Tempo",
            "Contra-relógio"
        ],
        "the 'Time Attack' table must have the 6 languages"
    );

    img.has(0x1001_fa62, &[0x8b, 0x0d, 0x2c, 0x33, 0x09, 0x10]); // MOV ECX,[0x1009332c]
    img.has(0x1001_fa6a, &[0x74, 0x12]);
    img.has(
        0x1001_fa72,
        &[0xc7, 0x82, 0xd8, 0x09, 0x02, 0x00, 0x02, 0x00, 0x00, 0x00],
    ); // MOV [EDX+0x209d8],2
    img.has(0x1001_fa84, &[0x89, 0x81, 0xd8, 0x09, 0x02, 0x00]); // MOV [ECX+0x209d8],EAX
    img.has(0x1001_fa22, &[0xb8, 0x01, 0x00, 0x00, 0x00]);

    for (reading, jz, challenge, time_attack) in [
        (
            0x1003_5225u32,
            0x1003_522fu32,
            0x1003_5237u32,
            0x1003_5246u32,
        ),
        (
            0x1003_808cu32,
            0x1003_8096u32,
            0x1003_809eu32,
            0x1003_80adu32,
        ),
    ] {
        img.has(reading, &[0xa1, 0x2c, 0x33, 0x09, 0x10]); // MOV EAX,[0x1009332c]
        img.has(jz, &[0x74, 0x10]);
        img.has(challenge, &[0x8b, 0x14, 0x8d, 0x14, 0x54, 0x08, 0x10]); // [reg*4+0x10085414] = Challenge
        img.has(time_attack, &[0x8b, 0x0c, 0x85, 0x44, 0x54, 0x08, 0x10]); // [reg*4+0x10085444] = Time Attack
    }

    img.has(0x1003_4770, &[0x8b, 0x3c, 0x85, 0x14, 0x54, 0x08, 0x10]); // item 0 -> "Challenge"
    img.has(0x1003_47c0, &[0x8b, 0x3c, 0x8d, 0x44, 0x54, 0x08, 0x10]); // item 1 -> "Time Attack"
    assert_eq!(img.dword(0x1003_45d0), 0x1003_451a);
    assert_eq!(img.dword(0x1003_45d4), 0x1003_454f);
    img.has(0x1003_4543, &[0xa3, 0x2c, 0x33, 0x09, 0x10]); // MOV [0x1009332c],EAX (EAX=1 -> Challenge)
    img.has(0x1003_4574, &[0x89, 0x0d, 0x2c, 0x33, 0x09, 0x10]); // MOV [0x1009332c],ECX (ECX=0 -> Time Attack)

}


#[test]
fn kind_3_is_sprint_and_kind_4_and_endurance_by_screen_34_region() {
    let Some(img) = frontend() else { return };

    img.has(0x1002_2191, &[0x84, 0xc0]);
    img.has(0x1002_2193, &[0x75, 0x11]);
    img.has(
        0x1002_219a,
        &[0xc7, 0x80, 0xd8, 0x09, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00],
    ); // MOV [EAX+0x209d8],9
    img.has(
        0x1002_21ac,
        &[0xc7, 0x81, 0xd8, 0x09, 0x02, 0x00, 0x0a, 0x00, 0x00, 0x00],
    ); // MOV [ECX+0x209d8],10

    img.has(0x1002_2ba2, &[0xb8, 0x03, 0x00, 0x00, 0x00]); // MOV EAX,3
    img.has(0x1002_2ba7, &[0x84, 0xc9]);
    img.has(0x1002_2ba9, &[0x75, 0x0e]);
    img.has(0x1002_2bb1, &[0x89, 0x81, 0xd8, 0x09, 0x02, 0x00]); // MOV [ECX+0x209d8],EAX (3)
    img.has(
        0x1002_2bbf,
        &[0xc7, 0x82, 0xd8, 0x09, 0x02, 0x00, 0x04, 0x00, 0x00, 0x00],
    ); // MOV [EDX+0x209d8],4

    img.has(0x1005_1a71, &[0xc7, 0x80, 0xd8, 0x09, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00]);
    img.has(0x1005_1a83, &[0xc7, 0x81, 0xd8, 0x09, 0x02, 0x00, 0x0a, 0x00, 0x00, 0x00]);
    img.has(0x1005_1b05, &[0xc7, 0x80, 0xd8, 0x09, 0x02, 0x00, 0x03, 0x00, 0x00, 0x00]);
    img.has(0x1005_1b31, &[0xc7, 0x81, 0xd8, 0x09, 0x02, 0x00, 0x04, 0x00, 0x00, 0x00]);

    img.has(0x1005_270f, &[0xa0, 0x00, 0xf2, 0x21, 0x10]); // MOV AL,[0x1021f200]
    for (tab, expected) in [
        (0x1008_620c, "GT1 Sprint Season"),
        (0x1008_623c, "GT2 Sprint Season"),
        (0x1008_6224, "Prototype Sprint Season"),
        (0x1008_61c4, "GT1 Endurance Season"),
        (0x1008_61f4, "GT2 Endurance Season"),
        (0x1008_61dc, "Prototype Endurance Season"),
        (0x1008_61ac, "Champion"),
    ] {
        assert_eq!(img.en(tab), expected, "the string of screen 34 at 0x{tab:x} changed");
    }
    assert_eq!(img.references(0x1008_620c), 1, "GT1 Sprint Season is not used");
    assert_eq!(img.references(0x1008_61c4), 1, "GT1 Endurance Season is not used");
    assert_eq!(img.drawing(34), 0x1005_26d0);

}

#[test]
fn isolated_strings_sprint_and_endurance_are_not_used_by_code() {
    let Some(img) = frontend() else { return };

    assert_eq!(img.en(0x1008_5474), "Sprint");
    assert_eq!(img.languages(0x1008_5474), ["Sprint"; 6]);
    assert_eq!(img.en(0x1008_54bc), "Endurance");
    assert_eq!(
        img.languages(0x1008_54bc),
        ["Endurance", "Endurance", "Ausdauer", "Resistencia", "Resistenza", "Resistência"]
    );
    assert_eq!(img.en(0x1008_545c), "Sprint Championship");
    assert_eq!(img.en(0x1008_54a4), "Endurance Championship");

    assert_eq!(img.references(0x1008_5414), 3, "the positive control failed");
    assert_eq!(img.references(0x1008_5444), 3, "the positive control failed");
    for (va, name) in [
        (0x1008_5474u32, "Sprint"),
        (0x1008_54bc, "Endurance"),
        (0x1008_545c, "Sprint Championship"),
        (0x1008_54a4, "Endurance Championship"),
        (0x1008_54ec, "GT2 Sprint Championship"),
        (0x1008_5504, "Prototype Sprint Championship"),
        (0x1008_551c, "GT1 Sprint Championship"),
        (0x1008_5534, "GT1 Endurance Championship"),
        (0x1008_554c, "Prototype Endurance Championship"),
        (0x1008_5564, "GT2 Endurance Championship"),
    ] {
        assert_eq!(
            img.references(va),
            0,
            "the table '{name}' (0x{va:x}) is now referenced — the notes have to be reviewed"
        );
    }

    for (va, name, refs) in [
        (0x1008_548cu32, "New Sprint", 6usize),
        (0x1008_5594, "Continue Sprint", 2),
        (0x1008_54d4, "New Endurance", 4),
        (0x1008_55ac, "Continue Endurance", 1),
        (0x1008_61ac, "Champion", 3),
    ] {
        assert_eq!(img.references(va), refs, "'{name}' (0x{va:x}) changed usage");
    }
    assert_eq!(img.en(0x1008_548c), "New Sprint");
    assert_eq!(img.en(0x1008_5594), "Continue Sprint");
    assert_eq!(img.en(0x1008_54d4), "New Endurance");
    assert_eq!(img.en(0x1008_55ac), "Continue Endurance");
}


#[test]
fn screen_3_controller_options_exits_from_code() {
    let Some(img) = frontend() else { return };
    assert_eq!(img.drawing(3), 0x1002_f330);

    img.has(0x1002_f37d, &[0x8b, 0x14, 0x8d, 0xc8, 0x71, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_71c8), "Controller Options");
    assert_eq!(
        img.languages(0x1008_71c8),
        [
            "Controller Options",
            "Options du Contrôleur",
            "Controller-Optionen",
            "Opciones del mando",
            "Opzioni del Controller",
            "Opções do Comando"
        ]
    );

    img.has(0x1002_f620, &[0x8b, 0x3c, 0x85, 0x70, 0x6f, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_6f70), "Define Controller");
    img.has(0x1002_f68c, &[0x8b, 0x3c, 0x8d, 0x20, 0x71, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_7120), "Calibrate Controller");
    img.has(0x1002_f695, &[0x8b, 0x3c, 0x8d, 0x38, 0x71, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_7138), "Calibrate Unavailable");
    img.has(0x1002_f72d, &[0x8b, 0x3c, 0x85, 0x90, 0x70, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_7090), "Force Feedback Off");
    img.has(0x1002_f758, &[0x8b, 0x3c, 0x85, 0x78, 0x70, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_7078), "Force Feedback On");
    img.has(0x1002_f791, &[0x8b, 0x3c, 0x8d, 0xa8, 0x70, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_70a8), "Force Feedback Unavailable");
    img.has(0x1002_f7e7, &[0x8b, 0x3c, 0x8d, 0x24, 0x5f, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_5f24), "Back");

    assert_eq!(img.en(0x1008_584c), "Up/Down - Move Menu");
    assert_eq!(img.en(0x1008_5834), "Enter - Select");
    img.has(0x1002_f455, &[0x8b, 0x0c, 0x85, 0x5c, 0x5d, 0x08, 0x10]);
    img.has(0x1002_f45c, &[0x8b, 0x14, 0x85, 0x38, 0x6e, 0x08, 0x10]);
    img.has(0x1002_f463, &[0x8b, 0x04, 0x85, 0x20, 0x6e, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_5d5c), "Select");
    assert_eq!(img.en(0x1008_6e38), "Right");
    assert_eq!(img.en(0x1008_6e20), "Left");
    assert_eq!(img.cstr(0x1009_5588), "%s/%s - %s");

    assert_eq!(img.en(0x1008_71b0), "Controller Type");
    assert_eq!(img.en(0x1008_7048), "Controller - Digital");
    assert_eq!(img.en(0x1008_6fe8), "Controller - Analog");
    assert_eq!(img.en(0x1008_7000), "Controller Not Detected");
    for (va, name) in [
        (0x1008_71b0u32, "Controller Type"),
        (0x1008_7048, "Controller - Digital"),
        (0x1008_6fe8, "Controller - Analog"),
        (0x1008_7000, "Controller Not Detected"),
    ] {
        assert_eq!(
            img.references(va),
            0,
            "'{name}' (0x{va:x}) is now referenced — the notes have to be reviewed"
        );
    }
}


#[test]
fn screen_37_calibration_exits_from_code() {
    let Some(img) = frontend() else { return };
    assert_eq!(img.drawing(37), 0x1002_ea50);

    img.has(0x1002_eaec, &[0x8b, 0x14, 0x8d, 0x08, 0x71, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_7108), "Calibration");
    assert_eq!(
        img.languages(0x1008_7108),
        ["Calibration", "Calibration", "Kalibrierung", "Calibrado", "Calibrazione", "Calibragem"]
    );

    img.has(0x1002_ec9d, &[0x8b, 0x3c, 0x8d, 0x68, 0x71, 0x08, 0x10]);
    img.has(0x1002_ed1c, &[0x8b, 0x3c, 0x8d, 0x98, 0x71, 0x08, 0x10]);
    img.has(0x1002_ed9b, &[0x8b, 0x3c, 0x85, 0x50, 0x71, 0x08, 0x10]);
    img.has(0x1002_ee17, &[0x8b, 0x3c, 0x85, 0x80, 0x71, 0x08, 0x10]);
    img.has(0x1002_ee69, &[0x8b, 0x3c, 0x8d, 0x24, 0x5f, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_7168), "X Sensitivity");
    assert_eq!(img.en(0x1008_7198), "Y Sensitivity");
    assert_eq!(img.en(0x1008_7150), "X Dead Zone");
    assert_eq!(img.en(0x1008_7180), "Y Dead Zone");
    assert_eq!(img.en(0x1008_5f24), "Back");

    img.has(0x1002_eb68, &[0x8b, 0x0c, 0x85, 0x5c, 0x57, 0x08, 0x10]);
    img.has(0x1002_eb6f, &[0x8b, 0x14, 0x85, 0x38, 0x6e, 0x08, 0x10]);
    img.has(0x1002_eb76, &[0x8b, 0x04, 0x85, 0x20, 0x6e, 0x08, 0x10]);
    assert_eq!(img.en(0x1008_575c), "Increase/Decrease");

    img.has(0x1002_e582, &[0x81, 0xff, 0xff, 0x0f, 0x00, 0x00]); // CMP EDI,0xFFF (sens.)
    img.has(0x1002_e58a, &[0xc7, 0x01, 0xff, 0x0f, 0x00, 0x00]); // MOV [ECX],0xFFF
    img.has(0x1002_e5e7, &[0x83, 0xfe, 0x28]);
    img.has(0x1002_e7e0, &[0x81, 0xfe, 0xd7, 0x0f, 0x00, 0x00]);
    img.has(0x1002_e7e8, &[0xc7, 0x01, 0xd7, 0x0f, 0x00, 0x00]); // MOV [ECX],0xFD7
}


#[test]
fn print_result_tables() {
    let Some(img) = frontend() else { return };
    println!("== type -> in-game name (EN) ==");
    println!("  1  Time Attack   screen 10/24  table 0x10085444  string 0x10092d14");
    println!("  2  Challenge     screen 10/24  table 0x10085414  string 0x10092dbc");
    println!("  3  Sprint        region 0    screen 34  0x1008620c  'GT1 Sprint Season'");
    println!("  4  Endurance     region 1    screen 34  0x100861c4  'GT1 Endurance Season'");
    println!("  9  Sprint        region 0    screen 40  0x10085474 (not referenced)");
    println!(" 10  Endurance     region 1    screen 40  0x100854bc (not referenced)");
    println!("== screen 3 (Controller Options) ==");
    println!("  title 0x{:08x} '{}'", img.dword(0x1008_71c8), img.en(0x1008_71c8));
    println!("  items: [controller list], '{}', '{}|{}', '{}|{}', '{}'",
        img.en(0x1008_6f70), img.en(0x1008_7120), img.en(0x1008_7138),
        img.en(0x1008_70a8), img.en(0x1008_7090), img.en(0x1008_5f24));
    println!("== screen 37 (Calibration) ==");
    println!("  title 0x{:08x} '{}'", img.dword(0x1008_7108), img.en(0x1008_7108));
    println!("  items: '{}', '{}', '{}', '{}', '{}'",
        img.en(0x1008_7168), img.en(0x1008_7198), img.en(0x1008_7150),
        img.en(0x1008_7180), img.en(0x1008_5f24));
}
