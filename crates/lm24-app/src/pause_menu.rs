//! Race pause menu: pure logic (page, item, keys, actions; `FUN_00472f80` turns keys into actions).
//! The lines with only ← → (volumes and CD) do nothing with *Enter*.

/// Audio page (`DAT_009fd680 = 0xb`).
pub const AUDIO_PAGE: u32 = 0xb;
/// Pages `< 10` resume the race with the pause key.
pub const SUBMENU_FIRST_PAGE: u32 = 10;

/// Action of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// `0x472600`: pause=0, `SoundPause(0)`, `ComPause(0)`.
    Resume,
    /// `0x472490`: as resume + `DAT_006fd414=1`, `FUN_004668a0()`, `DAT_006ee0dc=0`.
    Restart,
    /// `0x4725a0`: goes to the audio page (0xb), item 0.
    AudioOptions,
    /// `0x4724d0` BACK/NO: returns to the base page of the mode.
    Return,
    /// `0x472620` YES; `0x472db0/dc0/dd0/de0/df0/e00` (RETIRE / END PRACTICE of each mode) all call
    /// the same routine.
    Remove(u32),
    /// END QUALIFYING: `0x472cc0`, `0x472d10` and `0x472d60` are the same code.
    QualifyingEnd(u32),
    /// A line with only ← → (volumes and CD, [`MenuPause::arrow`]): the address of the routine that
    /// raises it.
    OnlyArrows(u32),
}

/// An item: the English text (the 6 languages are in the game tables) and the action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub text_en: &'static str,
    pub action: Action,
}

impl Item {
    /// The text in `language` (0..5), from the installed `lemans.exe`; without it, English.
    pub fn text(&self, language: u8) -> String {
        crate::translations::translate_from_race(self.text_en, language)
    }
}

const fn it(text_en: &'static str, action: Action) -> Item {
    Item { text_en, action }
}

const RESUME: Item = it("RETURN TO GAME", Action::Resume);
const RESTART: Item = it("RESTART RACE", Action::Restart);
const AUDIO: Item = it("AUDIO OPTIONS", Action::AudioOptions);

static P0: [Item; 4] = [
    RESUME,
    RESTART,
    AUDIO,
    it("RETIRE FROM RACE", Action::Remove(0x472db0)),
];
static P2: [Item; 4] = [
    RESUME,
    RESTART,
    AUDIO,
    it("END PRACTICE", Action::Remove(0x472dc0)),
];
static P6: [Item; 4] = [
    RESUME,
    RESTART,
    AUDIO,
    it("RETIRE FROM RACE", Action::Remove(0x472df0)),
];
static P1: [Item; 3] = [
    RESUME,
    AUDIO,
    it("END QUALIFYING", Action::QualifyingEnd(0x472cc0)),
];
static P3: [Item; 3] = [
    RESUME,
    AUDIO,
    it("END QUALIFYING", Action::QualifyingEnd(0x472d10)),
];
static P8: [Item; 3] = [
    RESUME,
    AUDIO,
    it("END QUALIFYING", Action::QualifyingEnd(0x472d60)),
];
static P4: [Item; 3] = [RESUME, AUDIO, it("RETIRE FROM RACE", Action::Remove(0x472dd0))];
static P5: [Item; 3] = [RESUME, AUDIO, it("RETIRE FROM RACE", Action::Remove(0x472de0))];
static P7: [Item; 3] = [RESUME, AUDIO, it("RETIRE FROM RACE", Action::Remove(0x472e00))];
static P10: [Item; 2] = [it("NO", Action::Return), it("YES", Action::Remove(0x472620))];
static P11: [Item; 6] = [
    it("EFFECTS VOLUME", Action::OnlyArrows(0x4726d0)),
    it("COMMENTARY VOLUME", Action::OnlyArrows(0x4727c0)),
    it("MUSIC VOLUME", Action::OnlyArrows(0x4728f0)),
    it("CD TRACK", Action::OnlyArrows(0x472be0)),
    it("CD MODE", Action::OnlyArrows(0x4729e0)),
    it("--- BACK ---", Action::Return),
];

/// Items of page `p`. Pages 9, 12, 13: 0 items; `> 13`: none.
pub fn items(p: u32) -> &'static [Item] {
    match p {
        0 => &P0,
        1 => &P1,
        2 => &P2,
        3 => &P3,
        4 => &P4,
        5 => &P5,
        6 => &P6,
        7 => &P7,
        8 => &P8,
        10 => &P10,
        11 => &P11,
        _ => &[],
    }
}

/// Base page of the race mode `DAT_006ea98c` (`0x4724d0`).
pub fn base_page(mode: u32) -> u32 {
    match mode {
        2 => 0,
        9 => 1,
        0 => 2,
        10 => 3,
        3 => 4,
        4 => 5,
        1 => 6,
        5 => 7,
        0xb => 8,
        _ => 0,
    }
}

/// Menu keys (right, left, confirm, up, down + pause).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Right,
    Left,
    Confirm,
    GoUp,
    GoDown,
    Pause,
}

/// What the caller (the race) must do after a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Nothing,
    /// `DAT_00706255 = 0`, `SoundPause(0)`, `ComPause(0)`, `DAT_006ee0b7 = 0` (§15, §26c).
    Resume,
    /// `0x472490`: resume + restart the race (`FUN_004668a0`).
    Restart,
    /// `0x472620`/`0x472cc0`: end the session.
    Finish(Action),
    /// A volume of the audio page changed (`0x4726d0`/`0x472740` effects, `0x4727c0`/… commentary,
    /// `0x4728..` music).
    Volume { item: u32, value: u32 },
    /// The arrows of CD TRACK (`0x472be0` ←, `0x472c50` →): the track and `cd_Play`
    /// (`crate::music`).
    CdStrip { go_up: bool },
    /// The arrows of CD MODE (`0x4729e0` ←, `0x472ae0` →): the mode `DAT_004b0768`.
    CdMode { go_up: bool },
}

/// The step of each arrow on the volumes: 2 (5 with `DAT_0070850c == 1`, the camera's turbo key,
/// not wired).
pub const VOLUME_STEP: u32 = 2;

/// Menu state: `DAT_009fd680` (page) and `DAT_009fd684` (item).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuPause {
    pub page: u32,
    pub item: u32,
    /// The mode `DAT_006ea98c` with which it was opened (for BACK).
    pub mode: u32,
    /// `[DAT_009b7584 + page·0x2310]`: the return page of each page. Only read in pages `>= 10`.
    pub feedback: [u32; 14],
    /// `DAT_009fd690/694/698` (effects, commentary, music; 0..100), copied by `DoUserPauseMenu`
    /// when the pause opens.
    pub volumes: [u32; 3],
}

impl MenuPause {
    /// Opens the menu at the base page of the mode, item 0 (`0x4724d0`).
    pub fn open(mode: u32) -> Self {
        Self {
            page: base_page(mode),
            item: 0,
            mode,
            feedback: [0; 14],
            volumes: [100; 3],
        }
    }

    /// The same, with the volumes of the race (0..100), which `DoUserPauseMenu` copies on opening.
    pub fn open_with_volumes(mode: u32, volumes: [u32; 3]) -> Self {
        Self {
            volumes: volumes.map(|v| v.min(100)),
            ..Self::open(mode)
        }
    }

    /// The arrows on the audio page (right → table `0x9b7690`, left → `0x9b768c`).
    fn arrow(&mut self, go_up: bool) -> Output {
        if self.page != AUDIO_PAGE {
            return Output::Nothing;
        }
        match self.item {
            // CD TRACK and CD MODE: handled by the music.
            3 => return Output::CdStrip { go_up },
            4 => return Output::CdMode { go_up },
            5.. => return Output::Nothing,
            _ => {}
        }
        let v = &mut self.volumes[self.item as usize];
        *v = if go_up {
            (*v + VOLUME_STEP).min(100)
        } else {
            v.saturating_sub(VOLUME_STEP)
        };
        Output::Volume {
            item: self.item,
            value: *v,
        }
    }

    /// The arrows ← → repeat while held (level, not edge): `FUN_00472f80` skips the edge test for
    /// them.
    pub fn arrows_repeat(&self) -> bool {
        self.page == AUDIO_PAGE && self.item <= 2
    }

    /// The current item, if there is one.
    pub fn current_item(&self) -> Option<&'static Item> {
        items(self.page).get(self.item as usize)
    }

    /// Applies a key (edge).
    pub fn key(&mut self, t: Key) -> Output {
        let n = items(self.page).len() as u32;
        match t {
            // `FUN_00472f80`: ↓ (`0x7087a4` → `9fd6a5`) adds 1 and wraps from `n − 1` to 0; ↑
            // (`0x708784`) the opposite.
            Key::GoDown => {
                self.item = if self.item + 1 >= n { 0 } else { self.item + 1 };
                Output::Nothing
            }
            Key::GoUp => {
                self.item = if self.item == 0 { n.saturating_sub(1) } else { self.item - 1 };
                Output::Nothing
            }
            Key::Left => self.arrow(false),
            Key::Right => self.arrow(true),
            Key::Confirm => match self.current_item() {
                Some(i) => self.execute(i.action),
                None => Output::Nothing,
            },
            Key::Pause => {
                if self.page < SUBMENU_FIRST_PAGE {
                    Output::Resume
                } else {
                    // page = [DAT_009b7584 + page·0x2310], item 0.
                    self.page = self.feedback.get(self.page as usize).copied().unwrap_or(0);
                    self.item = 0;
                    Output::Nothing
                }
            }
        }
    }

    fn execute(&mut self, a: Action) -> Output {
        match a {
            Action::Resume => Output::Resume,
            Action::Restart => Output::Restart,
            Action::AudioOptions => {
                // `FUN_004725a0`: the page it comes from is the return page of the audio one
                // (`0x9cf734`); page 0xb, item 0.
                self.feedback[AUDIO_PAGE as usize] = self.page;
                self.page = AUDIO_PAGE;
                self.item = 0;
                Output::Nothing
            }
            Action::Return => {
                // `0x4724d0`: base page of the mode, item 0.
                self.page = base_page(self.mode);
                self.item = 0;
                Output::Nothing
            }
            Action::Remove(_) => {
                // `0x472620`: `9fd680 = 0`, `9fd684 = 0`.
                self.page = 0;
                self.item = 0;
                Output::Finish(a)
            }
            // `0x472cc0/d10/d60` touch neither the page nor the item.
            Action::QualifyingEnd(_) => Output::Finish(a),
            Action::OnlyArrows(_) => Output::Nothing,
        }
    }
}

// The drawing (`DoUserPauseMenu`).

/// The title of each page (`[0x9b7478 + page·0x2310]`, copied by `FUN_00473320`).
pub fn title(p: u32) -> &'static str {
    match p {
        0 => "#CHALLENGE CUP|COUPE CHALLENGE|CHALLENGE CUP|RETO|COPPA DELLA SFIDA|CHALLENGE CUP",
        1 => "#SPRINT QUALIFY|QUALIFICATIONS SPRINT|SPRINT-QUALIFIKATION|CALIFICAR PARA SPRINT|QUALIFICAZIONE SPRINT|QUALIFICAÇÃO SPRINT",
        2 => "#PRACTICE MODE|MODE ENTRAINEMENT|ÜBUNGSMODUS|MODO DE PRÁCTICA|MODO ESERCITAZIONE|MODO DE TREINO",
        3 => "#ENDURANCE QUALIFY|QUALIFICATIONS ENDURANCE|AUSDAUER-QUALIFIKATION|CALIFICAR PARA RESISTENCIA|QUALIFICAZIONE RESISTENZA|QUALIFICAÇÃO RESISTÊNCIA",
        4 => "#SPRINT CHAMPIONSHIP|CHAMPIONNAT SPRINT|SPRINT CHAMPIONSHIP|CAMPEONATO DE SPRINT|CAMPIONATO SPRINT|CAMPEONATO SPRINT",
        5 => "#ENDURANCE CHAMPIONSHIP|CHAMPIONNAT ENDURANCE|AUSDAUER-MEISTERSCHAFT|CAMPEONATO DE RESISTENCIA|CAMPIONATO RESISTENZA|CAMPEONATO RESISTÊNCIA",
        6 => "#TIME ATTACK|CONTRE LA MONTRE|ZEITRENNEN|PRUEBA CONTRARRELOJ|CORSA A TEMPO|ATAQUE CONTRA O TEMPO",
        7 => "LE MANS",
        8 => "#LE MANS QUALIFY|QUALIFICATIONS LE MANS|LE MANS QUALIFIKATION|CALIFICAR PARA LE MANS|QUALIFICAZIONE LE MANS|QUALIFICAÇÃO PARA LE MANS",
        10 => "#ARE YOU SURE?||ETES-VOUS SUR ?|SIND SIE SICHER?|¿ESTÁS SEGURO?|SEI SICURO?|TEM CERTEZA?",
        11 => "#AUDIO OPTIONS|OPTIONS AUDIO|AUDIO-EINSTELLUNGEN|OPCIONES DE AUDIO|OPZIONI AUDIO|OPÇÕES DE ÁUDIO",
        _ => "",
    }
}

/// The `language` section of a game text, by the rule of `FUN_0048ee70`: after a `#` it skips
/// `language` bars `|`.
pub fn language_section(text: &str, language: u8) -> &str {
    let body = match text.strip_prefix('#') {
        Some(rest) => {
            let mut r = rest;
            for _ in 0..language {
                match r.find('|') {
                    Some(k) => r = &r[k + 1..],
                    None => return "",
                }
            }
            r
        }
        None => text,
    };
    body.split('|').next().unwrap_or("")
}

/// Bar width (`0x14a`) and half width to the left of the centre (`0xa5`).
pub const BAR_WIDTH: i32 = 0x14a;
/// Height of the item bars (`0x1e`) and of the header (`0x32`); step between items = `0x1e`.
pub const ITEM_HEIGHT: i32 = 0x1e;
pub const HEADER_HEIGHT: i32 = 0x32;

/// The bars of `FUN_00409dc0`: `0x29` item, `0x2a` chosen item, `0x2c` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Item,
    Chosen,
    Header,
}

/// A filled rectangle with a horizontal gradient (`FUN_00406df0`: `left` on the left vertices,
/// `right` on the others).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Box {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub left: (u8, u8, u8),
    pub right: (u8, u8, u8),
}

/// The 10 boxes of a bar (`FUN_00409dc0`): outer, inner (`+3`, `−6`) and the bevel lines.
pub fn bar_boxes(b: Bar, x: i32, y: i32, w: i32) -> Vec<Box> {
    let h = match b {
        Bar::Item | Bar::Chosen => ITEM_HEIGHT,
        Bar::Header => HEADER_HEIGHT,
    };
    panel_boxes(b, x, y, w, h)
}

impl Bar {
    /// The `id` of `FUN_0040a2a0(id, x, y, w, h)`: the same 10 boxes and the same colours.
    pub fn from_id(id: u32) -> Option<Bar> {
        match id {
            0x29 => Some(Bar::Item),
            0x2a => Some(Bar::Chosen),
            0x2b | 0x2c => Some(Bar::Header),
            _ => None,
        }
    }
}

/// The 10 boxes of a bar with the given height `h` (`FUN_0040a2a0`; `FUN_00409dc0` fixes it).
pub fn panel_boxes(b: Bar, x: i32, y: i32, w: i32, h: i32) -> Vec<Box> {
    type C = (u8, u8, u8);
    let (ext, int, chan): ((C, C), (C, C), (C, C)) = match b {
        Bar::Item => (
            ((99, 179, 251), (58, 120, 185)),
            ((17, 85, 242), (11, 46, 126)),
            ((0, 9, 216), (1, 10, 64)),
        ),
        Bar::Chosen => (
            ((2, 32, 233), (3, 19, 81)),
            ((17, 85, 241), (11, 46, 127)),
            ((48, 135, 247), (31, 89, 163)),
        ),
        Bar::Header => (
            ((246, 132, 132), (148, 51, 53)),
            ((231, 44, 44), (110, 21, 21)),
            ((210, 9, 9), (50, 3, 3)),
        ),
    };
    let cx = |x, y, w, h, (e, d): (C, C)| Box {
        x,
        y,
        w,
        h,
        left: e,
        right: d,
    };
    let mut v = vec![cx(x, y, w, h, ext), cx(x + 3, y + 3, w - 6, h - 6, int)];
    for k in 0..4 {
        v.push(cx(x + k, y + h - 1 - k, w - k, 1, chan));
    }
    for k in 0..4 {
        v.push(cx(x + w - 1 - k, y + k, 1, h - k, (chan.1, chan.1)));
    }
    v
}

/// Where each piece goes with `n` items and the centre `(cx, cy)` (`[0x6c9f8c]`, `[0x6c9f90]`).
pub fn geometry(n: usize, cx: i32, cy: i32) -> (i32, i32, i32, Vec<i32>) {
    let x0 = cx - 0xa5;
    let yc = cy - n as i32 * 15 - 15;
    let items = (0..n as i32)
        .map(|i| yc + HEADER_HEIGHT + i * ITEM_HEIGHT)
        .collect();
    (x0, yc, yc + 0x10, items)
}

/// The volume bar of item `i` (`FUN_00472e10(i, x0, y)`, called after the item bar and before its
/// text).
pub fn volume_bar(m: &MenuPause, i: u32, x0: i32, y: i32) -> Option<Box> {
    if m.page != AUDIO_PAGE || i > 2 {
        return None;
    }
    let v = m.volumes[i as usize].min(100);
    let (x, y) = if m.item == i {
        (x0 + 0xb, y + 9)
    } else {
        (x0 + 10, y + 8)
    };
    Some(Box {
        x,
        y,
        w: (v as f32 * 3.1) as i32,
        h: 0xe,
        left: (0xff, 0, 0),
        right: (0xff, (v * 0xff / 100) as u8, 0),
    })
}

/// The text of an item: centred on `cx` and `y + 7` if chosen; on `cx − 1` and `y + 6` otherwise.
pub fn text_position(chosen: bool, cx: i32, y: i32) -> (i32, i32) {
    if chosen {
        (cx, y + 7)
    } else {
        (cx - 1, y + 6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_change_volume_only_in_audio_page() {
        let mut m = MenuPause::open_with_volumes(0, [50, 100, 1]);
        assert_eq!(m.key(Key::Right), Output::Nothing, "outside the audio page");
        m.page = AUDIO_PAGE;
        assert_eq!(m.key(Key::Right), Output::Volume { item: 0, value: 52 });
        assert_eq!(m.key(Key::Left), Output::Volume { item: 0, value: 50 });
        m.item = 1;
        assert_eq!(m.key(Key::Right), Output::Volume { item: 1, value: 100 });
        m.item = 2;
        assert_eq!(m.key(Key::Left), Output::Volume { item: 2, value: 0 });
        m.item = 3;
        assert_eq!(m.key(Key::Right), Output::CdStrip { go_up: true });
        assert_eq!(m.key(Key::Left), Output::CdStrip { go_up: false });
        m.item = 4;
        assert_eq!(m.key(Key::Right), Output::CdMode { go_up: true });
        m.item = 5;
        assert_eq!(m.key(Key::Right), Output::Nothing, "o BACK");
    }

    #[test]
    fn volume_bar_only_in_audio_page() {
        let mut m = MenuPause::open_with_volumes(0, [100, 50, 0]);
        assert_eq!(volume_bar(&m, 0, 155, 200), None);
        m.page = AUDIO_PAGE;
        let b = volume_bar(&m, 0, 155, 200).unwrap();
        assert_eq!((b.x, b.y, b.w, b.h), (166, 209, 310, 14), "chosen: +11/+9");
        assert_eq!(b.right, (0xff, 0xff, 0));
        let b = volume_bar(&m, 1, 155, 230).unwrap();
        assert_eq!((b.x, b.y, b.w), (165, 238, 155));
        assert_eq!(b.right, (0xff, 127, 0));
        assert_eq!(volume_bar(&m, 3, 155, 290), None, "CD TRACK without a bar");
    }

    #[test]
    fn pages_26b_map() {
        let m = [
            (2, 0),
            (9, 1),
            (0, 2),
            (10, 3),
            (3, 4),
            (4, 5),
            (1, 6),
            (5, 7),
            (0xb, 8),
            (77, 0),
        ];
        for (mode, p) in m {
            assert_eq!(base_page(mode), p, "mode {mode}");
        }
    }

    #[test]
    fn items_26b_count() {
        for p in [0, 2, 6] {
            assert_eq!(items(p).len(), 4);
        }
        for p in [1, 3, 4, 5, 7, 8] {
            assert_eq!(items(p).len(), 3);
        }
        assert_eq!(items(10).len(), 2);
        assert_eq!(items(11).len(), 6);
        assert!(items(9).is_empty());
        assert_eq!(items(0)[0].action, Action::Resume);
        assert_eq!(items(0)[3].action, Action::Remove(0x472db0));
    }

    #[test]
    fn pause_with_page_less_that_10_resumes_15() {
        let mut m = MenuPause::open(2);
        assert_eq!(m.key(Key::Pause), Output::Resume);
    }

    #[test]
    fn pause_in_submenu_lap_kept_page_15() {
        let mut m = MenuPause::open(0);
        assert_eq!(m.key(Key::GoDown), Output::Nothing);
        assert_eq!(m.key(Key::GoDown), Output::Nothing);
        assert_eq!(m.key(Key::Confirm), Output::Nothing); // AUDIO OPTIONS §26c
        assert_eq!((m.page, m.item), (AUDIO_PAGE, 0));
        assert_eq!(m.feedback[AUDIO_PAGE as usize], 2, "0x4725d7: came from page 2");
        assert_eq!(m.key(Key::Pause), Output::Nothing);
        assert_eq!((m.page, m.item), (2, 0));
    }

    #[test]
    fn top_arrows_and_from_low_give_lap() {
        let mut m = MenuPause::open(2);
        m.key(Key::GoUp);
        assert_eq!(m.item, 3);
        m.key(Key::GoDown);
        assert_eq!(m.item, 0);
    }

    #[test]
    fn only_volumes_repeat_arrows() {
        let mut m = MenuPause::open(2);
        assert!(!m.arrows_repeat());
        m.key(Key::GoDown);
        m.key(Key::GoDown);
        m.key(Key::Confirm);
        assert!(m.arrows_repeat());
        m.key(Key::GoUp); // item 5 (BACK)
        assert!(!m.arrows_repeat());
    }

    #[test]
    fn confirm_resume_and_restart_26c() {
        let mut m = MenuPause::open(2);
        assert_eq!(m.key(Key::Confirm), Output::Resume);
        m.key(Key::GoDown);
        assert_eq!(m.key(Key::Confirm), Output::Restart);
    }

    #[test]
    fn back_lap_page_base_26c() {
        let mut m = MenuPause::open(9); // base 1
        m.key(Key::GoDown);
        m.key(Key::Confirm);
        assert_eq!(m.page, 11);
        for _ in 0..5 {
            m.key(Key::GoDown);
        }
        assert_eq!(m.item, 5);
        m.key(Key::Confirm); // --- BACK ---
        assert_eq!((m.page, m.item), (1, 0));
    }

    #[test]
    fn remove_finishes_and_zeros_26c() {
        let mut m = MenuPause::open(2);
        for _ in 0..3 {
            m.key(Key::GoDown);
        }
        assert_eq!(
            m.key(Key::Confirm),
            Output::Finish(Action::Remove(0x472db0))
        );
        assert_eq!((m.page, m.item), (0, 0));
    }

    #[test]
    fn retire_variants_and_from_end_qualifying_are_read() {
        let mut m = MenuPause::open(3);
        assert_eq!(m.key(Key::Left), Output::Nothing);
        assert_eq!(m.key(Key::Right), Output::Nothing);
        m.key(Key::GoDown);
        m.key(Key::GoDown);
        // `0x472dd0` = `CALL 0x472620; RET`
        assert_eq!(m.key(Key::Confirm), Output::Finish(Action::Remove(0x472dd0)));
        assert_eq!((m.page, m.item), (0, 0));
        for (p, a) in [(5, 0x472de0), (6, 0x472df0), (7, 0x472e00)] {
            assert!(items(p).iter().any(|i| i.action == Action::Remove(a)), "page {p}");
        }
        for (p, a) in [(1, 0x472cc0), (3, 0x472d10), (8, 0x472d60)] {
            assert!(items(p).iter().any(|i| i.action == Action::QualifyingEnd(a)), "page {p}");
        }
    }

    #[test]
    fn language_section_follows_ee70_with_page_10_gap() {
        assert_eq!(language_section(title(2), 0), "PRACTICE MODE");
        assert_eq!(language_section(title(2), 5), "MODO DE TREINO");
        assert_eq!(language_section(title(7), 3), "LE MANS");
        assert_eq!(language_section(title(10), 1), "");
        assert_eq!(language_section(title(10), 2), "ETES-VOUS SUR ?");
    }

    #[test]
    fn menu_geometry_and_from_0x472060() {
        let (x0, yc, yt, items) = geometry(4, 320, 240);
        assert_eq!((x0, yc, yt), (155, 165, 181));
        assert_eq!(items, vec![215, 245, 275, 305]);
        assert_eq!(text_position(true, 320, 215), (320, 222));
        assert_eq!(text_position(false, 320, 245), (319, 251));
    }

    #[test]
    fn bar_has_ten_boxes_with_bevel_in_low_and_right() {
        let c = bar_boxes(Bar::Item, 155, 215, BAR_WIDTH);
        assert_eq!(c.len(), 10);
        assert_eq!((c[0].w, c[0].h, c[0].left), (330, 30, (99, 179, 251)));
        assert_eq!((c[1].x, c[1].y, c[1].w, c[1].h), (158, 218, 324, 24));
        assert_eq!((c[2].y, c[2].w, c[5].y, c[5].x), (244, 330, 241, 158));
        assert_eq!((c[6].x, c[6].h, c[9].x, c[9].y), (484, 30, 481, 218));
        let cab = bar_boxes(Bar::Header, 0, 0, 330);
        assert_eq!((cab[0].h, cab[1].left), (50, (231, 44, 44)));
    }
}
