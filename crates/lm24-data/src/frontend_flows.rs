//! Frontend tables read from `Bin\frontend.dll` (image base `0x10000000`): the sprites of the
//! `.pck`, which screen plays which `.avi`, the menu sounds, the session types, the *Championship*
//! and the arrival order after a race. Data only: nothing is drawn here.

/// Type of a `.pck` resource (the 3-byte field `char[3]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    /// Image `.f24` (id = index in the image array `DAT_1024ff40`, step `0xc`).
    F24,
    /// Font `.lmf` (id 0/1/2).
    Lmf,
    /// Sound `.wav` (id = key of the DirectSound buffer).
    Wav,
}

/// An entry of the sprite table (`FUN_10007700`). `index` is the position in the table in memory.
#[derive(Debug, Clone, Copy)]
pub struct Sprite {
    /// Position in the table (0..=66): the writing order, not the id.
    pub index: u8,
    /// Resource name (as in the `.pck`).
    pub name: &'static str,
    /// Type (the 3-byte code of the `.pck`).
    pub kind: ResourceKind,
    /// The id (field `+0x20` of the entry), numbered per type.
    pub id: u16,
}

/// Number of table entries (`0x96c / 0x24`; `DAT_1025493c` = `0x43` = 67).
pub const INPUTS: usize = 67;

/// The complete table: 67 entries, by index (`FUN_10007700`).
pub const SPRITES: [Sprite; INPUTS] = [
    Sprite {
        index: 0,
        name: "24.f24",
        kind: ResourceKind::F24,
        id: 65,
    },
    Sprite {
        index: 1,
        name: "aco.f24",
        kind: ResourceKind::F24,
        id: 64,
    },
    Sprite {
        index: 2,
        name: "arr_l.f24",
        kind: ResourceKind::F24,
        id: 5,
    },
    Sprite {
        index: 3,
        name: "arr_r.f24",
        kind: ResourceKind::F24,
        id: 6,
    },
    Sprite {
        index: 4,
        name: "envo.f24",
        kind: ResourceKind::F24,
        id: 15,
    },
    Sprite {
        index: 5,
        name: "envc.f24",
        kind: ResourceKind::F24,
        id: 14,
    },
    Sprite {
        index: 6,
        name: "fog.f24",
        kind: ResourceKind::F24,
        id: 68,
    },
    Sprite {
        index: 7,
        name: "goldcup.f24",
        kind: ResourceKind::F24,
        id: 25,
    },
    Sprite {
        index: 8,
        name: "rain.f24",
        kind: ResourceKind::F24,
        id: 69,
    },
    Sprite {
        index: 9,
        name: "silvercup.f24",
        kind: ResourceKind::F24,
        id: 26,
    },
    Sprite {
        index: 10,
        name: "storm.f24",
        kind: ResourceKind::F24,
        id: 70,
    },
    Sprite {
        index: 11,
        name: "sun.f24",
        kind: ResourceKind::F24,
        id: 67,
    },
    Sprite {
        index: 12,
        name: "teltrack.f24",
        kind: ResourceKind::F24,
        id: 23,
    },
    Sprite {
        index: 13,
        name: "voldark.f24",
        kind: ResourceKind::F24,
        id: 22,
    },
    Sprite {
        index: 14,
        name: "vollight.f24",
        kind: ResourceKind::F24,
        id: 21,
    },
    Sprite {
        index: 15,
        name: "britain.f24",
        kind: ResourceKind::F24,
        id: 12,
    },
    Sprite {
        index: 16,
        name: "france.f24",
        kind: ResourceKind::F24,
        id: 13,
    },
    Sprite {
        index: 17,
        name: "germany.f24",
        kind: ResourceKind::F24,
        id: 16,
    },
    Sprite {
        index: 18,
        name: "italy.f24",
        kind: ResourceKind::F24,
        id: 18,
    },
    Sprite {
        index: 19,
        name: "portugal.f24",
        kind: ResourceKind::F24,
        id: 19,
    },
    Sprite {
        index: 20,
        name: "spain.f24",
        kind: ResourceKind::F24,
        id: 17,
    },
    Sprite {
        index: 21,
        name: "car.f24",
        kind: ResourceKind::F24,
        id: 59,
    },
    Sprite {
        index: 22,
        name: "lang.f24",
        kind: ResourceKind::F24,
        id: 20,
    },
    Sprite {
        index: 23,
        name: "loadsave.f24",
        kind: ResourceKind::F24,
        id: 63,
    },
    Sprite {
        index: 24,
        name: "lose.f24",
        kind: ResourceKind::F24,
        id: 79,
    },
    Sprite {
        index: 25,
        name: "wincheat2.f24",
        kind: ResourceKind::F24,
        id: 78,
    },
    Sprite {
        index: 26,
        name: "no1.f24",
        kind: ResourceKind::F24,
        id: 60,
    },
    Sprite {
        index: 27,
        name: "no2.f24",
        kind: ResourceKind::F24,
        id: 61,
    },
    Sprite {
        index: 28,
        name: "no3.f24",
        kind: ResourceKind::F24,
        id: 66,
    },
    Sprite {
        index: 29,
        name: "no4.f24",
        kind: ResourceKind::F24,
        id: 71,
    },
    Sprite {
        index: 30,
        name: "track.f24",
        kind: ResourceKind::F24,
        id: 62,
    },
    Sprite {
        index: 31,
        name: "winarc.f24",
        kind: ResourceKind::F24,
        id: 74,
    },
    Sprite {
        index: 32,
        name: "winend.f24",
        kind: ResourceKind::F24,
        id: 76,
    },
    Sprite {
        index: 33,
        name: "winlemans.f24",
        kind: ResourceKind::F24,
        id: 73,
    },
    Sprite {
        index: 34,
        name: "winspr.f24",
        kind: ResourceKind::F24,
        id: 77,
    },
    Sprite {
        index: 35,
        name: "wincheat1.f24",
        kind: ResourceKind::F24,
        id: 75,
    },
    Sprite {
        index: 36,
        name: "fontbig.lmf",
        kind: ResourceKind::Lmf,
        id: 0,
    },
    Sprite {
        index: 37,
        name: "fontlarge.lmf",
        kind: ResourceKind::Lmf,
        id: 2,
    },
    Sprite {
        index: 38,
        name: "fontemail.lmf",
        kind: ResourceKind::Lmf,
        id: 1,
    },
    Sprite {
        index: 39,
        name: "tractionron.f24",
        kind: ResourceKind::F24,
        id: 27,
    },
    Sprite {
        index: 40,
        name: "glass08.wav",
        kind: ResourceKind::Wav,
        id: 13,
    },
    Sprite {
        index: 41,
        name: "crowdcheer01.wav",
        kind: ResourceKind::Wav,
        id: 15,
    },
    Sprite {
        index: 42,
        name: "gearclunk05.wav",
        kind: ResourceKind::Wav,
        id: 14,
    },
    Sprite {
        index: 43,
        name: "teltrack2.f24",
        kind: ResourceKind::F24,
        id: 24,
    },
    Sprite {
        index: 44,
        name: "lightclick02.wav",
        kind: ResourceKind::Wav,
        id: 12,
    },
    Sprite {
        index: 45,
        name: "brakeroff.f24",
        kind: ResourceKind::F24,
        id: 28,
    },
    Sprite {
        index: 46,
        name: "arr_up.f24",
        kind: ResourceKind::F24,
        id: 40,
    },
    Sprite {
        index: 47,
        name: "arr_d.f24",
        kind: ResourceKind::F24,
        id: 41,
    },
    Sprite {
        index: 48,
        name: "tchoc03.wav",
        kind: ResourceKind::Wav,
        id: 11,
    },
    Sprite {
        index: 49,
        name: "brakeron.f24",
        kind: ResourceKind::F24,
        id: 39,
    },
    Sprite {
        index: 50,
        name: "tractionroff.f24",
        kind: ResourceKind::F24,
        id: 38,
    },
    Sprite {
        index: 51,
        name: "auto.f24",
        kind: ResourceKind::F24,
        id: 29,
    },
    Sprite {
        index: 52,
        name: "manual.f24",
        kind: ResourceKind::F24,
        id: 30,
    },
    Sprite {
        index: 53,
        name: "moonstars.f24",
        kind: ResourceKind::F24,
        id: 31,
    },
    Sprite {
        index: 54,
        name: "down.f24",
        kind: ResourceKind::F24,
        id: 32,
    },
    Sprite {
        index: 55,
        name: "mph.f24",
        kind: ResourceKind::F24,
        id: 33,
    },
    Sprite {
        index: 56,
        name: "kmh.f24",
        kind: ResourceKind::F24,
        id: 34,
    },
    Sprite {
        index: 57,
        name: "fuel.f24",
        kind: ResourceKind::F24,
        id: 35,
    },
    Sprite {
        index: 58,
        name: "tyre.f24",
        kind: ResourceKind::F24,
        id: 36,
    },
    Sprite {
        index: 59,
        name: "steer.f24",
        kind: ResourceKind::F24,
        id: 37,
    },
    Sprite {
        index: 60,
        name: "laptop.f24",
        kind: ResourceKind::F24,
        id: 72,
    },
    Sprite {
        index: 61,
        name: "rarr_yell.f24",
        kind: ResourceKind::F24,
        id: 80,
    },
    Sprite {
        index: 62,
        name: "larr_yell.f24",
        kind: ResourceKind::F24,
        id: 81,
    },
    Sprite {
        index: 63,
        name: "progtick.f24",
        kind: ResourceKind::F24,
        id: 82,
    },
    Sprite {
        index: 64,
        name: "sp1.f24",
        kind: ResourceKind::F24,
        id: 42,
    },
    Sprite {
        index: 65,
        name: "sp2.f24",
        kind: ResourceKind::F24,
        id: 43,
    },
    Sprite {
        index: 66,
        name: "sp3.f24",
        kind: ResourceKind::F24,
        id: 44,
    },
];

/// Finds a sprite by name (ignoring case), as `FUN_10009e10` does.
pub fn sprite_per_name(name: &str) -> Option<&'static Sprite> {
    SPRITES.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

/// Finds a sprite by id within a type. Ids are only unique within the same type.
pub fn sprite_per_id(id: u16, kind: ResourceKind) -> Option<&'static Sprite> {
    SPRITES.iter().find(|s| s.kind == kind && s.id == id)
}

//
// 2. VIDEO: which screen plays which `.avi`
//

/// A row of the "screen → video" table. `file` is what is passed to the player; `%d` is the model
/// number of the car.
#[derive(Debug, Clone, Copy)]
pub struct ScreenVideo {
    /// Screen number (0..49) or 0xFF for startup.
    pub screen: u8,
    /// Where it is in the code (function + call site).
    pub spot: &'static str,
    /// File name (`%d` = car model number). Alternative names are separated when the screen may
    /// play more than one.
    pub file: &'static str,
    /// Under which condition.
    pub condition: &'static str,
}

/// The frontend startup (not one of the 50 screens: it is `frontend_init`).
pub const START_SCREEN: u8 = 0xFF;

/// The "screen → `.avi`" table, from the call sites of the player (`thunk_FUN_1002b580`).
pub const AVI_PER_SCREEN: &[ScreenVideo] = &[
    ScreenVideo {
        screen: START_SCREEN,
        spot: "FUN_100196a0 (0x10019ae1/0x10019aef)",
        file: "info.avi",
        condition: "frontend startup (intro)",
    },
    ScreenVideo {
        screen: START_SCREEN,
        spot: "FUN_100196a0 (0x10019aef)",
        file: "pc_lm_int.avi",
        condition: "frontend startup (PC intro)",
    },
    ScreenVideo {
        screen: 4,
        spot: "FUN_10035a00 / FUN_10035e40 (0x10035aa5…)",
        file: "%d.avi",
        condition: "car model number (table `[0x101ede60 + car*4]`)",
    },
    ScreenVideo {
        screen: 7,
        spot: "FUN_10038e60 (0x10038ee4, 0x10038ef5)",
        file: "%d.avi",
        condition: "`(&DAT_101ee2c0)[sel*5]` (model number); **if the file does not exist → `12.avi`**",
    },
    ScreenVideo {
        screen: 11,
        spot: "FUN_1003b450 / FUN_1003b7a0 (0x1003b4f9…)",
        file: "%d.avi",
        condition: "model number of the chosen car (page 1, ←/→)",
    },
    ScreenVideo {
        screen: 14,
        spot: "DrawViewCar (0x1004d51c)",
        file: "%d.avi",
        condition: "team car in *View Car* (trailer `+0x09` of the region)",
    },
    ScreenVideo {
        screen: 17,
        spot: "FUN_100546c0 (0x1005471d)",
        file: "%d.avi",
        condition: "`byte[0x1024dcc5]` (team in *View Car* of region 2)",
    },
    ScreenVideo {
        screen: 23,
        spot: "FUN_10057a50 / FUN_10057f50 (0x10057b94, 0x1005805d)",
        file: "%d.avi",
        condition: "car model number (Car Not Available)",
    },
    ScreenVideo {
        screen: 29,
        spot: "FUN_10037700 (0x10037778)",
        file: "trophy02.avi|trophy04.avi|trophy05.avi",
        condition: "`DAT_1021f201 >= 12` → trophy05 (Reverse); otherwise Time Attack (`DAT_1009332c == 0`) → trophy04; Challenge (`!= 0`) → trophy02; always plays",
    },
    ScreenVideo {
        screen: 34,
        spot: "FUN_100526d0 (0x10052729)",
        file: "trophy01.avi|trophy03.avi",
        condition: "region 0 (Sprint) → trophy03; region 1 (Endurance) → trophy01; only starts with a team (`(&DAT_1022e9b4)[region] != 0`), otherwise it is Game Over without video",
    },
    ScreenVideo {
        screen: 35,
        spot: "FUN_10057200 (0x10057269)",
        file: "trophy04.avi|trophy06.avi",
        condition: "`[+0x20d44] == [+0x20e04]` (the 1st of the arrival order is the player's car) → trophy06; otherwise trophy04; starts if the player won or `DAT_1024dcc0 != 0` (winning class)",
    },
    ScreenVideo {
        screen: 36,
        spot: "FUN_100468b0 / FUN_10046a80 (0x1004695d, 0x10046be4)",
        file: "flag%d.avi",
        condition: "language index 0..5 (read/written in `..\\data\\commentary\\lang.dat`)",
    },
];

//
// 3. SESSION TYPES: the field `structure+0x209d8`
//

//
// 4. MENU SERVICES: DirectInput and DirectSound
//

/// Services of the menus (the input and the sound of the screens).
pub mod menus_services {
}

/// A row of the use of the menu sounds (id → when).
#[derive(Debug, Clone, Copy)]
pub struct MenuSound {
    /// Id in the sprite table (and index of the DirectSound buffer).
    pub id: u16,
    /// The resource.
    pub file: &'static str,
    /// Where it is played.
    pub spot: &'static str,
}

/// When the menu plays each `.wav`, from the call sites of `FUN_1002ce00` (thunk at `0x10001a6e`).
pub const MENU_SOUNDS: &[MenuSound] = &[
    MenuSound {
        id: 11,
        file: "tchoc03.wav",
        spot: "FUN_1001aa00 (0x1001ac7c, Esc); ProcessConfirmBox (0x1001c37f/0x1001c4c1/0x1001c5a7); FUN_10028050 (0x10028119, screen change); FUN_1001f570 (0x1001faa7) and FUN_10021a70 (0x100221d3) (race start)",
    },
    MenuSound {
        id: 12,
        file: "lightclick02.wav",
        spot: "FUN_1001aa00 (0x1001ad3a, moving in the list: both ↑ and ↓)",
    },
    MenuSound {
        id: 13,
        file: "glass08.wav",
        spot: "FUN_1001b200 (6 sites: 0x1001b245…0x1001b39f), FUN_10040750 (0x10040d59…; screen 45)",
    },
    MenuSound {
        id: 14,
        file: "gearclunk05.wav",
        spot: "FUN_1001aa00 (0x1001af63, ←/→ changed a list value; Enter has no sound), FUN_10040750 (0x10040ee7…)",
    },
    MenuSound {
        id: 15,
        file: "crowdcheer01.wav",
        spot: "FUN_10055880 (0x100559b4/0x10055a08/0x10055a4f, results screen)",
    },
];

//
// 5. THE CHAMPIONSHIP: the state in the `.sav` and the calendar
//

/// The *Championship*: where the progress lives (the `.sav`, `Data\Save\<name>.sav`, 192,640 bytes)
/// and how the calendar is built.
pub mod championship {
    // --- region 2 (the Le Mans race, 24 h) ---

    // --- the tail of block 2 ---

    // --- the calendar ---
    /// Number of rounds per season (`FUN_10021a70` walks them by `DAT_1021f201`).
    pub const ROUNDS_PER_SEASON: usize = 10;
    /// Size of a calendar block (a region/season).
    pub const CALENDAR_BLOCK: usize = 0xf4;
    /// Where the round records start, inside the block (`0x10209a24` = base `+0x04`).
    pub const ROUNDS: usize = 0x04;
    /// Step of a round (24 bytes).
    pub const ROUND_STEP: usize = 0x18;

    /// Time of day of the round.
    pub const ROUND_HOUR: usize = 0x04;
    /// Field `+0x20e58`.
    pub const ROUND_FIELD_08: usize = 0x08;
    /// Field `+0x20e54`.
    pub const ROUND_FIELD_0C: usize = 0x0c;
    /// Weather (`char`).
    pub const ROUND_WEATHER: usize = 0x10;
    /// `char` that goes to `+0x20e44`.
    pub const ROUND_FIELD_15: usize = 0x15;
}

//
// 6. THE CHOICE OF THE RENDERER
//

/// The choice of the renderer (Glide or Direct3D), `LoadGraphicsDll` (`0x44da90`): it comes from
/// the adapter field of `lemans.ini`.
pub mod renderer {
}

/// The arrival list after the race (`+0x20d44`), `FUN_1001f570`.
pub mod arrival {

    #[cfg(test)]
    mod tests {

   }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_kind_ids_are_single() {
        for kind in [ResourceKind::F24, ResourceKind::Lmf, ResourceKind::Wav] {
            let mut seen: Vec<u16> = Vec::new();
            for s in SPRITES.iter().filter(|s| s.kind == kind) {
                assert!(
                    !seen.contains(&s.id),
                    "id {} repeated in {:?}",
                    s.id,
                    kind
                );
                seen.push(s.id);
            }
        }
    }

    #[test]
    fn repeated_ids_between_kinds_are_measured() {
        for (id, a, b) in [
            (12u16, "lightclick02.wav", "britain.f24"),
            (13, "glass08.wav", "france.f24"),
            (14, "gearclunk05.wav", "envc.f24"),
            (15, "crowdcheer01.wav", "envo.f24"),
        ] {
            assert_eq!(sprite_per_name(a).unwrap().id, id);
            assert_eq!(sprite_per_name(b).unwrap().id, id);
        }
    }

    #[test]
    fn search_per_name_is_per_id() {
        assert_eq!(sprite_per_name("CAR.F24").unwrap().id, 59);
        assert_eq!(sprite_per_name("no4.f24").unwrap().id, 71);
        assert_eq!(sprite_per_id(71, ResourceKind::F24).unwrap().name, "no4.f24");
        assert_eq!(
            sprite_per_id(0, ResourceKind::Lmf).unwrap().name,
            "fontbig.lmf"
        );
        assert!(sprite_per_name("missing.f24").is_none());
    }
}
