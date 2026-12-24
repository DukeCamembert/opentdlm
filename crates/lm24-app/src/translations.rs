//! The menu texts in the chosen language, read from the installed `Bin\frontend.dll` (read only: no
//! game text is stored in this repository).
//!
//! The original keeps each text in 6 versions (EN, FR, DE, ES, IT, PT): a table of 6 pointers, and
//! the code copies `table[DAT_1024f0c0]` (the language) to the item, e.g. `0x1004ccca`: `MOV EDX,
//! [ECX*4 + 0x100853e4]`. This module finds those tables and builds a dictionary from the English
//! text to the 6 versions. The engine only knows the English text.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

/// The dictionary: the English text (lower case, so that `MAIN MENU` finds `Main Menu`) → the 6
/// versions.
#[derive(Debug, Default)]
pub struct Translations {
    texts: HashMap<String, [String; 6]>,
    /// The race texts (literals `#EN|FR|…` of `lemans.exe`), kept apart: «YES», «NO» and others
    /// exist in both with different translations.
    from_race: HashMap<String, [String; 6]>,
}

/// The dictionary key: lower case and without trailing spaces.
fn key(text: &str) -> String {
    text.trim_end().to_lowercase()
}

/// The translations of the installation, read once ([`load`]).
static GLOBAL: OnceLock<Translations> = OnceLock::new();

impl Translations {
    /// Reads the tables of `frontend.dll` (the bytes of the file). `None` if it is not a valid PE.
    pub fn from_dll(dll: &[u8]) -> Option<Translations> {
        let s = sections(dll)?;
        let text_in = |v: u32| text_in_address(dll, &s, v, 200);
        // The addresses the code uses (every `u32` at any position of `.text`).
        let mut quoted = std::collections::HashSet::new();
        for (name, _, start, size) in &s {
            if name == ".text" {
                for window in dll[*start..start + size].windows(4) {
                    quoted.insert(u32::from_le_bytes([
                        window[0], window[1], window[2], window[3],
                    ]));
                }
            }
        }
        let mut texts = HashMap::new();
        for (name, va, start, size) in &s {
            if name != ".data" && name != ".rdata" {
                continue;
            }
            let mut p = 0;
            while p + 24 <= *size {
                let t = va + p as u32;
                if quoted.contains(&t) {
                    let versions: Option<Vec<String>> = (0..6)
                        .map(|i| read_u32(dll, start + p + i * 4).and_then(&text_in))
                        .collect();
                    if let Some(v) = versions {
                        let v: [String; 6] = v.try_into().expect("6 texts");
                        texts.entry(key(&v[0])).or_insert(v);
                    }
                }
                p += 4;
            }
        }
        // The tables that are there but that the game code does not use.
        for table in TABLES_WITHOUT_CALLER {
            if let Some(Ok(v)) = s
                .iter()
                .find(|(_, va, _, tam)| (*va..*va + *tam as u32).contains(&table))
                .and_then(|(_, va, start, _)| {
                    let o = start + (table - va) as usize;
                    (0..6)
                        .map(|i| read_u32(dll, o + i * 4).and_then(&text_in))
                        .collect::<Option<Vec<String>>>()
                })
                .map(<[String; 6]>::try_from)
            {
                texts.entry(key(&v[0])).or_insert(v);
            }
        }
        // The 4 «Antares» names (`FUN_1001c7e0` writes them in the track table by language).
        for addresses in NAMES_ANTARES {
            let v: Option<Vec<String>> = addresses.iter().map(|&a| text_in(a)).collect();
            if let Some(Ok(v)) = v.map(<[String; 6]>::try_from) {
                texts.entry(key(&v[0])).or_insert(v);
            }
        }
        Some(Translations {
            texts,
            from_race: HashMap::new(),
        })
    }

    /// Adds the pit menu texts, which live in `.rdata` literals of `lemans.exe` in the format
    /// `#EN|FR|DE|ES|IT|PT`.
    pub fn join_exe_pit(&mut self, exe: &[u8]) -> usize {
        let Some(s) = sections(exe) else {
            return 0;
        };
        let mut n = 0;
        for va in LITERAL_PIT {
            let Some(t) = text_in_address(exe, &s, va, 200) else {
                continue;
            };
            if let Some(v) = literal_part(&t) {
                if let std::collections::hash_map::Entry::Vacant(e) =
                    self.texts.entry(key(&v[0]))
                {
                    e.insert(v);
                    n += 1;
                }
            }
        }
        for va in PAUSE_LITERAL {
            if let Some(v) = text_in_address(exe, &s, va, 200).and_then(|t| literal_part(&t)) {
                self.from_race.insert(key(&v[0]), v);
            }
        }
        for addresses in CD_TEXTS {
            let v: Option<Vec<String>> = addresses
                .iter()
                .map(|&va| text_in_address(exe, &s, va, 0x7f))
                .collect();
            if let Some(Ok(v)) = v.map(<[String; 6]>::try_from) {
                self.from_race.insert(key(&v[0]), v);
            }
        }
        n
    }

    /// A text of the pause menu ([`PAUSE_LITERAL`]) in the `language`; without a translation,
    /// unchanged.
    pub fn translate_from_race(&self, text: &str, language: u8) -> String {
        self.from_race
            .get(&key(text))
            .map_or_else(|| text.to_string(), |v| v[usize::from(language).min(5)].clone())
    }

    /// Translates only the part before `separator` (the rest is a value: the key, the player name).
    pub fn translate_name(&self, text: &str, separator: &str, language: u8) -> String {
        match text.split_once(separator) {
            Some((a, b)) => format!("{}{separator}{b}", self.translate(a, language)),
            None => self.translate(text, language),
        }
    }

    /// Adds the [`IMPROVEMENT_TEXTS`]; a text the original already has keeps the original's
    /// version.
    pub fn join_improvements(&mut self) {
        for v in IMPROVEMENT_TEXTS {
            self.texts
                .entry(key(v[0]))
                .or_insert_with(|| v.map(str::to_string));
        }
    }

    /// A composite text (`"Channels - 16"`, `"Channels: Unavailable"`): each part through its own
    /// table.
    pub fn translate_composite(&self, text: &str, language: u8) -> String {
        if language == 0 || self.texts.contains_key(&key(text)) {
            return self.translate(text, language);
        }
        for s in [" - ", ": "] {
            if let Some((a, b)) = text.split_once(s) {
                return format!("{}{s}{}", self.translate(a, language), self.translate(b, language));
            }
        }
        self.translate(text, language)
    }

    /// How many different English texts there are.
    pub fn how_many(&self) -> usize {
        self.texts.len()
    }

    /// The `text` (English, as the engine has it) in the `language` (0..5). In English, or without
    /// a translation, it comes back unchanged.
    pub fn translate(&self, text: &str, language: u8) -> String {
        if language == 0 {
            return text.to_string();
        }
        match self.texts.get(&key(text)) {
            Some(v) => v[(language as usize).min(5)].clone(),
            None => text.to_string(),
        }
    }
}

/// The texts of the options added by the rewrite (improvements; the original does not have them),
/// in the game's 6 languages.
pub const IMPROVEMENT_TEXTS: [[&str; 6]; 22] = [
    // The line of screen 3 with a wheel connected, on the model of *Define Controller*.
    [
        "Define Wheel",
        "Définir le Volant",
        "Lenkrad auswählen",
        "Definir volante",
        "Definisci il Volante",
        "Definir o Volante",
    ],
    // The three values of *Controller Type* on screen 3.
    ["Keyboard", "Clavier", "Tastatur", "Teclado", "Tastiera", "Teclado"],
    ["Gamepad", "Manette", "Gamepad", "Gamepad", "Joypad", "Gamepad"],
    ["Wheel", "Volant", "Lenkrad", "Volante", "Volante", "Volante"],
    // The *Channels* line of screen 2 (plural: «Canais - Ilimitados»).
    [
        "Unlimited",
        "Illimités",
        "Unbegrenzt",
        "Ilimitados",
        "Illimitati",
        "Ilimitados",
    ],
    // Line 2 of screen 1, *Display Mode*: windowed, borderless, full screen.
    [
        "Display Mode",
        "Mode d'Affichage",
        "Anzeigemodus",
        "Modo de Pantalla",
        "Modalità Schermo",
        "Modo de Ecrã",
    ],
    ["Windowed", "Fenêtré", "Fenster", "Ventana", "Finestra", "Janela"],
    ["Borderless", "Sans Bordure", "Randlos", "Sin Bordes", "Senza Bordi", "Sem Bordas"],
    ["Fullscreen", "Plein Écran", "Vollbild", "Pantalla Completa", "Schermo Intero", "Ecrã Inteiro"],
    // Line 7 of screen 2, *Music Source*, in the vocabulary of the original *Music Vol*.
    [
        "Music Source",
        "Source de la Musique",
        "Musikquelle",
        "Origen música",
        "Fonte Musica",
        "Origem da Música",
    ],
    ["Audio CD", "CD audio", "Audio-CD", "CD de audio", "CD audio", "CD áudio"],
    ["Folder", "Dossier", "Ordner", "Carpeta", "Cartella", "Pasta"],
    // The music player open in Windows (Spotify, browser…).
    [
        "Media App",
        "Appli multimédia",
        "Medien-App",
        "App multimedia",
        "App multimediale",
        "App multimédia",
    ],
    // Line 8 of screen 2, *CD Drive*, only with *Audio CD*.
    [
        "CD Drive",
        "Lecteur CD",
        "CD-Laufwerk",
        "Unidad de CD",
        "Unità CD",
        "Leitor de CD",
    ],
    [
        "Automatic",
        "Automatique",
        "Automatisch",
        "Automático",
        "Automatico",
        "Automático",
    ],
    // The *Pause Music* line of screen 2; On/Off comes from the original tables.
    [
        "Pause Music",
        "Pause Musique",
        "Musikpause",
        "Pausar música",
        "Pausa Musica",
        "Pausar Música",
    ],
    // The *HD Sky* line of screen 8; On/Off comes from the original tables.
    ["HD Sky", "Ciel HD", "HD-Himmel", "Cielo HD", "Cielo HD", "Céu HD"],
    // The *V-Sync* and *Frame Limit* lines of screen 8; On/Off and the numbers are not translated
    // (*Off* comes from the original tables).
    ["V-Sync", "Synchro V", "Vertikal-Sync", "Sincro V", "Sincro V", "Sincr. Vertical"],
    [
        "Frame Limit",
        "Limite d'Images",
        "Bildlimit",
        "Límite de Imágenes",
        "Limite Fotogrammi",
        "Limite de Imagens",
    ],
    // The *Interpolation* line of screen 8. French and German use the same word as English; On/Off
    // comes from the original tables.
    [
        "Interpolation",
        "Interpolation",
        "Interpolation",
        "Interpolación",
        "Interpolazione",
        "Interpolação",
    ],
    // The *Max Draw Distance* line of screen 8. "Maxi"/"Maximal" follows Car Detail Max; On/Off
    // comes from the original tables.
    [
        "Max Draw Distance",
        "Distance d'Affichage Maxi",
        "Maximale Sichtweite",
        "Distancia Visual Máxima",
        "Distanza Visiva Massima",
        "Distância Visual Máxima",
    ],
    // The 4th value of Car Detail on screen 8. The original has the whole line in one string per
    // value; this follows the shape of each language's "Car Detail High".
    [
        "Car Detail Max",
        "Détails des Voitures Maxi",
        "Wagendetails: Maximal",
        "Nivel de detalle del coche - Máximo",
        "Dettagli auto: Massimi",
        "Detalhes do Carro Máximos",
    ],
];

/// The CD texts in the pause menu (`Lang.SetupLanguages` `0x464114..0x464374`).
pub const CD_TEXTS: [[u32; 6]; 4] = [
    // *CD TRACK - * (`0x709710`).
    [0x4a0414, 0x4a0404, 0x4a03f8, 0x4a03e8, 0x4a03dc, 0x4a03d0],
    // *CD MODE - CD REPEAT* (`0x708e10`, mode 1).
    [0x4a049c, 0x4a0484, 0x4a0464, 0x4a044c, 0x4a0438, 0x4a0420],
    // *CD MODE - TRACK REPEAT* (`0x709410`, mode 0).
    [0x4a0534, 0x4a0518, 0x4a04fc, 0x4a04e4, 0x4a04c8, 0x4a04b0],
    // *CD MODE - RANDOM* (`0x709110`, mode 2).
    [0x4a05a8, 0x4a0598, 0x4a0584, 0x4a0574, 0x4a0560, 0x4a054c],
];

/// The pit literals in `lemans.exe` (7 pages + 13 items with `#`; `FUEL` is a plain string and is
/// not here).
pub const LITERAL_PIT: [u32; 20] = [
    0x4a120c, 0x4a10fc, 0x4a1044, 0x4a0ffc, 0x4a0f58, 0x4a0ec0, 0x4a0e94,
    0x4a11e8, 0x4a11bc, 0x4a1190, 0x4a1164, 0x4a10d4, 0x4a10a4, 0x4a1078, // HARD..FAST
    0x4a0fd4, 0x4a0fa8, 0x4a0f84, 0x4a0f10, 0x4a1134, 0x4a0e38, // LOW..LEAVE PITS
];

/// The items of the pause menu in `lemans.exe` (`FUN_00463600`, each one referenced only once).
pub const PAUSE_LITERAL: [u32; 12] = [
    0x4a05f4, 0x4a062c, 0x4a069c, 0x4a0710, 0x4a0780, 0x4a0798, 0x4a0a90, 0x4a0b50, 0x4a0c48,
    0x4a0cb4, 0x4a0d18, 0x4a0d88,
];

/// The tables of 6 pointers of `frontend.dll` that no code references and that the rewrite uses,
/// such as *Select Language*.
pub const TABLES_WITHOUT_CALLER: [u32; 2] = [0x1008572c, 0x100871b0];

/// The names of tracks 6, 16, 8 and 18 in `frontend.dll`, per language (EN, FR, DE, ES, IT, PT):
/// the only translated ones.
pub const NAMES_ANTARES: [[u32; 6]; 4] = [
    [0x1009371c, 0x1009366c, 0x1009361c, 0x100935cc, 0x1009357c, 0x10093524],
    [0x100936a4, 0x10093658, 0x10093604, 0x100935b4, 0x10093564, 0x1009350c],
    [0x1009370c, 0x10093644, 0x100935f4, 0x100935a4, 0x10093550, 0x100934fc],
    [0x10093690, 0x10093630, 0x100935e0, 0x10093590, 0x10093538, 0x100934e8],
];

/// `#EN|FR|DE|ES|IT|PT` → the 6 versions (without the `#`). `None` without `#` and 6 parts.
pub fn literal_part(t: &str) -> Option<[String; 6]> {
    let v: Vec<String> = t
        .strip_prefix('#')?
        .split('|')
        .map(str::to_string)
        .collect();
    v.try_into().ok()
}

/// A PE section: (name, virtual address, start in the file, size in the file).
pub type Section = (String, u32, usize, usize);

/// The sections of a 32-bit PE (`None` if it is not a PE).
pub fn sections(dll: &[u8]) -> Option<Vec<Section>> {
    let pe = read_u32(dll, 0x3c)? as usize;
    if dll.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let n = read_u16(dll, pe + 6)? as usize;
    let optional = read_u16(dll, pe + 20)? as usize;
    let base = read_u32(dll, pe + 24 + 28)?;
    let mut s = Vec::new();
    for i in 0..n {
        let o = pe + 24 + optional + i * 40;
        let name = dll.get(o..o + 8)?;
        let name = String::from_utf8_lossy(name)
            .trim_end_matches('\0')
            .to_string();
        let va = base.wrapping_add(read_u32(dll, o + 12)?);
        let size = read_u32(dll, o + 16)? as usize;
        let start = read_u32(dll, o + 20)? as usize;
        if start + size <= dll.len() {
            s.push((name, va, start, size));
        }
    }
    Some(s)
}

/// The text (Latin-1, ended by `0`, 1 to `max` printable bytes) at the virtual address `v`.
pub fn text_in_address(dll: &[u8], s: &[Section], v: u32, max: usize) -> Option<String> {
    let o = s.iter().find_map(|(_, va, start, size)| {
        let d = v.checked_sub(*va)? as usize;
        (d < *size).then_some(start + d)
    })?;
    let end = dll[o..].iter().take(max + 1).position(|&b| b == 0)?;
    let bytes = &dll[o..o + end];
    if bytes.is_empty() || bytes.iter().any(|&b| b < 0x20 && b != b'\t' && b != b'\n') {
        return None;
    }
    // Latin-1: each byte is the character with that code.
    Some(bytes.iter().map(|&b| b as char).collect())
}

/// Reads the installed `Bin\frontend.dll` (read only) once and logs how many texts it found.
pub fn load(root: &Path) {
    GLOBAL.get_or_init(|| {
        let path = root.join("Bin").join("frontend.dll");
        match std::fs::read(&path)
            .ok()
            .and_then(|b| Translations::from_dll(&b))
        {
            Some(mut t) => {
                // The pit: literals of `lemans.exe` (if it exists).
                let pit = std::fs::read(root.join("Bin").join("lemans.exe"))
                    .map(|e| t.join_exe_pit(&e))
                    .unwrap_or(0);
                if pit > 0 {
                    println!("translations: +{pit} pit texts (lemans.exe)");
                }
                println!(
                    "translations: {} texts in 6 languages from {}",
                    t.how_many(),
                    path.display()
                );
                t.join_improvements();
                t
            }
            None => {
                println!(
                    "translations: no {} — the menus stay in English",
                    path.display()
                );
                Translations::default()
            }
        }
    });
}

/// The `text` in the `language`, with the loaded translations (without them, unchanged).
pub fn translate(text: &str, language: u8) -> String {
    match GLOBAL.get() {
        Some(t) => t.translate(text, language),
        None => text.to_string(),
    }
}

/// [`Translations::translate_composite`] with the loaded translations (without them, unchanged).
pub fn translate_composite(text: &str, language: u8) -> String {
    match GLOBAL.get() {
        Some(t) => t.translate_composite(text, language),
        None => text.to_string(),
    }
}

/// [`Translations::translate_from_race`] with the loaded translations (without them, unchanged).
pub fn translate_from_race(text: &str, language: u8) -> String {
    match GLOBAL.get() {
        Some(t) => t.translate_from_race(text, language),
        None => text.to_string(),
    }
}

/// [`Translations::translate_name`] with the loaded translations (without them, unchanged).
pub fn translate_name(text: &str, separator: &str, language: u8) -> String {
    match GLOBAL.get() {
        Some(t) => t.translate_name(text, separator, language),
        None => text.to_string(),
    }
}

fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn read_u16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pit_part_literal_in_6_versions() {
        let v = literal_part("#TYRES|PNEUS|REIFEN|NEUM|PNEUMAT|PNEUS").unwrap();
        assert_eq!(v[0], "TYRES");
        assert_eq!(v[5], "PNEUS");
        assert!(literal_part("FUEL").is_none());
        assert!(literal_part("#A|B").is_none());
        assert_eq!(LITERAL_PIT.len(), 20);
    }

    fn test_pe(quote: bool) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x86..0x88].copy_from_slice(&2u16.to_le_bytes());
        b[0x94..0x96].copy_from_slice(&0xe0u16.to_le_bytes());
        b[0x98 + 28..0x98 + 32].copy_from_slice(&0x1000_0000u32.to_le_bytes()); // base
        let section = |b: &mut Vec<u8>, i: usize, name: &[u8], va: u32, start: u32| {
            let o = 0x98 + 0xe0 + i * 40;
            b[o..o + name.len()].copy_from_slice(name);
            b[o + 12..o + 16].copy_from_slice(&va.to_le_bytes());
            b[o + 16..o + 20].copy_from_slice(&0x100u32.to_le_bytes());
            b[o + 20..o + 24].copy_from_slice(&start.to_le_bytes());
        };
        section(&mut b, 0, b".text", 0x1000, 0x200);
        section(&mut b, 1, b".data", 0x2000, 0x300);
        let table = 0x1000_2000u32;
        if quote {
            b[0x210..0x214].copy_from_slice(&table.to_le_bytes());
        }
        let texts: [&[u8]; 6] = [
            b"Go Back",
            b"Retour",
            b"Zur\xfcck",
            b"Volver",
            b"Indietro",
            b"Voltar",
        ];
        let mut o = 0x340;
        for (i, t) in texts.iter().enumerate() {
            let v = 0x1000_2000 + (o - 0x300) as u32;
            b[0x300 + i * 4..0x304 + i * 4].copy_from_slice(&v.to_le_bytes());
            b[o..o + t.len()].copy_from_slice(t);
            o += t.len() + 1;
        }
        b
    }

    #[test]
    fn one_quoted_table_in_6_language_code() {
        let t = Translations::from_dll(&test_pe(true)).expect("valid PE");
        assert_eq!(t.how_many(), 1);
        assert_eq!(t.translate("Go Back", 5), "Voltar");
        assert_eq!(
            t.translate("GO BACK", 2),
            "Zurück",
            "ignoring case; Latin-1"
        );
        assert_eq!(t.translate("GO BACK", 0), "GO BACK", "in English it stays the same");
        assert_eq!(t.translate("Outro", 3), "Outro", "without a table it stays the same");
    }

    #[test]
    fn one_table_that_code_does_not_quote_not_count() {
        let t = Translations::from_dll(&test_pe(false)).expect("valid PE");
        assert_eq!(t.how_many(), 0);
        assert!(Translations::from_dll(b"not a PE").is_none());
    }

    #[test]
    fn pause_and_tracks_translate_if_from_install() {
        let bin = lm24_core::game_dir::root().join("Bin");
        let (Ok(dll), Ok(exe)) = (
            std::fs::read(bin.join("frontend.dll")),
            std::fs::read(bin.join("lemans.exe")),
        ) else {
            return;
        };
        let mut t = Translations::from_dll(&dll).expect("frontend.dll is a PE");
        t.join_exe_pit(&exe);
        assert_eq!(t.from_race.len(), PAUSE_LITERAL.len() + CD_TEXTS.len());
        for page in 0..12 {
            for i in crate::pause_menu::items(page) {
                if i.text_en.starts_with("CD ") {
                    continue;
                }
                assert_eq!(t.translate_from_race(i.text_en, 0), i.text_en);
                assert_ne!(t.translate_from_race(i.text_en, 1), i.text_en);
                assert_ne!(t.translate_from_race(i.text_en, 5), i.text_en);
            }
        }
        for n in [6, 8, 16, 18] {
            let en = lm24_engine::frontend::track_name(n);
            for i in 1..6 {
                let l = t.translate(en, i);
                assert!(l != en && l.starts_with("Antares"), "{n} {i}: {l}");
            }
        }
        assert_ne!(t.translate("Are You Sure?", 5), "Are You Sure?");
        for i in 1..6 {
            assert_ne!(t.translate("Select Language", i), "Select Language");
        }
    }

    #[test]
    fn channel_line_translates_if_in_6_languages() {
        for v in IMPROVEMENT_TEXTS {
            assert!(v.iter().all(|t| !t.is_empty()), "{v:?}");
            assert!(
                v.iter().all(|t| t.chars().all(|c| (c as u32) < 256)),
                "the game fonts are Latin-1: {v:?}"
            );
        }
        let path = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours\Bin\frontend.dll");
        let Ok(b) = std::fs::read(path) else {
            return;
        };
        let mut t = Translations::from_dll(&b).expect("frontend.dll is a PE");
        t.join_improvements();
        let line = |i| t.translate_composite("Channels - Unlimited", i);
        assert_eq!(line(0), "Channels - Unlimited");
        for i in 1..6u8 {
            let l = line(i);
            println!("{i}: {l} | {}", t.translate_composite("Channels - 16", i));
            assert!(!l.contains("Channels") && !l.contains("Unlimited"), "{l}");
        }
        assert_eq!(line(5), "Canais - Ilimitados");
        for i in 1..6u8 {
            assert_ne!(t.translate("Car Detail Max", i), "Car Detail Max", "language {i}");
        }
        assert_eq!(t.translate("Car Detail Max", 5), "Detalhes do Carro Máximos");
        for i in 1..6u8 {
            let l = t.translate_composite("HD Sky - On", i);
            println!("{i}: {l}");
            assert!(!l.contains("HD Sky"), "{l}");
            for name in ["V-Sync", "Frame Limit"] {
                assert_ne!(t.translate(name, i), name, "language {i}");
            }
        }
        // French and German write "Interpolation" like English; the other three translate it.
        for i in 3..6u8 {
            assert_ne!(t.translate("Interpolation", i), "Interpolation", "language {i}");
        }
        assert_eq!(t.translate("Interpolation", 5), "Interpolação");
        for i in 1..6u8 {
            let l = t.translate_composite("Max Draw Distance - On", i);
            println!("{i}: {l}");
            assert!(!l.contains("Draw Distance"), "{l}");
        }
        assert_eq!(t.translate("Max Draw Distance", 5), "Distância Visual Máxima");
        assert_eq!(t.translate_composite("Channels - 16", 5), "Canais - 16");
        for i in 1..6u8 {
            assert_ne!(t.translate_composite("Define Wheel", i), "Define Wheel", "language {i}");
            let l = t.translate_composite("Controller Type - Wheel", i);
            println!("{i}: {l} | {}", t.translate_composite("Controller Type - Gamepad", i));
            assert!(!l.contains("Controller Type") && !l.contains("Wheel"), "{l}");
            let l = t.translate_composite("Controller Type - Keyboard", i);
            println!("{i}: {l}");
            assert!(!l.contains("Controller Type") && !l.contains("Keyboard"), "{l}");
        }
    }

    /// Line 2 of screen 1 (*Display Mode*) is translated part by part in the 6 languages.
    #[test]
    fn display_mode_line_translates_in_6_languages() {
        let path = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours")
            .join("Bin")
            .join("frontend.dll");
        let Ok(b) = std::fs::read(path) else {
            return;
        };
        let mut t = Translations::from_dll(&b).expect("frontend.dll is a PE");
        t.join_improvements();
        for value in ["Windowed", "Borderless", "Fullscreen"] {
            let english = format!("Display Mode - {value}");
            assert_eq!(t.translate_composite(&english, 0), english);
            for i in 1..6u8 {
                let l = t.translate_composite(&english, i);
                println!("{i}: {l}");
                assert!(!l.contains("Display Mode") && !l.contains(value), "{l}");
            }
        }
        assert_eq!(t.translate_composite("Display Mode - Borderless", 5), "Modo de Ecrã - Sem Bordas");
    }

    #[test]
    fn music_line_translates_if_in_6_languages() {
        let path = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours")
            .join("Bin")
            .join("frontend.dll");
        let Ok(b) = std::fs::read(path) else {
            return;
        };
        let mut t = Translations::from_dll(&b).expect("frontend.dll is a PE");
        t.join_improvements();
        for value in ["Audio CD", "Folder", "Media App"] {
            let english = format!("Music Source - {value}");
            assert_eq!(t.translate_composite(&english, 0), english);
            for i in 1..6u8 {
                let l = t.translate_composite(&english, i);
                println!("{i}: {l}");
                assert!(!l.contains("Music Source") && !l.contains(value), "{l}");
            }
        }
        assert_eq!(t.translate_composite("Music Source - Folder", 5), "Origem da Música - Pasta");
        for i in 1..6u8 {
            let l = t.translate_composite("CD Drive - Automatic", i);
            println!("{i}: {l}");
            assert!(!l.contains("CD Drive") && !l.ends_with("- Automatic"), "{l}");
        }
        assert_eq!(t.translate_composite("CD Drive - J:", 5), "Leitor de CD - J:");
        for v in ["On", "Off"] {
            let english = format!("Pause Music - {v}");
            for i in 1..6u8 {
                let l = t.translate_composite(&english, i);
                println!("{i}: {l}");
                assert!(!l.contains("Pause Music"), "{l}");
                assert!(l.ends_with(&format!(" - {}", t.translate(v, i))), "{l}");
            }
        }
    }

    #[test]
    fn pause_cd_texts_comes_from_lemans_exe() {
        let Ok(exe) = std::fs::read(r"C:\Infogrames Games\Le Mans 24 Hours\Bin\lemans.exe") else {
            return;
        };
        let mut t = Translations {
            texts: HashMap::new(),
            from_race: HashMap::new(),
        };
        t.join_exe_pit(&exe);
        for english in [
            lm24_engine::cd_music::STRIP_EN_LABEL,
            "CD MODE - CD REPEAT",
            "CD MODE - TRACK REPEAT",
            "CD MODE - RANDOM",
        ] {
            assert_eq!(t.translate_from_race(english, 0), english);
            assert!(t.from_race.contains_key(&key(english)), "{english}");
            for i in [1u8, 5] {
                assert_ne!(t.translate_from_race(english, i), english, "{english} in language {i}");
            }
        }
    }

    #[test]
    fn frontend_real_dll_translates_main_menu() {
        let path = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours\Bin\frontend.dll");
        let Ok(b) = std::fs::read(path) else {
            return;
        };
        let t = Translations::from_dll(&b).expect("frontend.dll is a PE");
        println!("translations: {} texts", t.how_many());
        assert!(t.how_many() > 200);
        assert_eq!(t.translate("Championship", 5), "Campeonato");
        assert_eq!(t.translate("Options", 5), "Opções");
        assert_eq!(t.translate("MAIN MENU", 5), "Menu Principal");
        assert_eq!(
            t.translate("Speedo", 5),
            "Speedo",
            "internal label, never drawn alone: no table"
        );
    }
}
