//! OpenHarmony / HarmonyOS: the fonts in `/system/fonts`. It has no fontconfig.

use super::{Candidates, Choices, Generics};
use crate::text::font_path::FontFile;

/// Returns the fonts of OpenHarmony.
pub(super) fn defaults() -> Candidates {
    let paths =
        |list: &[&str]| -> Vec<FontFile> { list.iter().copied().map(FontFile::first).collect() };
    let mono = paths(&[
        "/system/fonts/NotoSansMono[wdth,wght].ttf",
        "/system/fonts/DroidSansMono.ttf",
    ]);
    let ui = paths(&[
        "/system/fonts/HarmonyOS_Sans.ttf",
        "/system/fonts/HarmonyOS_Sans_SC.ttf",
        "/system/fonts/Roboto-Regular.ttf",
        "/system/fonts/NotoSans[wdth,wght].ttf",
    ]);
    let math = paths(&[
        "/system/fonts/NotoSansMath-Regular.ttf",
        "/system/fonts/DejaVuMathTeXGyre.ttf",
    ]);

    Candidates {
        mono,
        ui,
        math,
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: vec![
            paths(&[
                "/system/fonts/HarmonyOS_Sans_SC.ttf",
                "/system/fonts/HarmonyOS_Sans_TC.ttf",
                "/system/fonts/NotoSansCJK-Regular.ttc",
            ]),
            paths(&[
                "/system/fonts/HarmonyOS_Sans_Naskh_Arabic_UI.ttf",
                "/system/fonts/HarmonyOS_Sans_Naskh_Arabic.ttf",
                "/system/fonts/NotoNaskhArabicUI[wght].ttf",
            ]),
            paths(&["/system/fonts/NotoSansHebrew[wdth,wght].ttf"]),
            paths(&[
                "/system/fonts/NotoSansSymbols-Regular.ttf",
                "/system/fonts/NotoSansSymbols2-Regular.ttf",
            ]),
            paths(&[
                "/system/fonts/HMOSColorEmojiCompat.ttf",
                "/system/fonts/HMOSColorEmojiFlags.ttf",
                "/system/fonts/NotoColorEmoji.ttf",
            ]),
        ]
        .into_iter()
        .map(Choices::files)
        .collect(),
        emoji: 4,
    }
}

/// The fonts of each generic family on OpenHarmony, by priority.
pub(super) const GENERIC: Generics = Generics {
    serif: &["Noto Serif", "Noto Serif CJK SC", "HarmonyOS Sans"],
    sans_serif: &[
        "HarmonyOS Sans",
        "HarmonyOS Sans SC",
        "Noto Sans",
        "Noto Sans CJK SC",
    ],
    monospace: &["Noto Sans Mono", "Droid Sans Mono"],
    cursive: &["HarmonyOS Sans", "Noto Sans"],
    fantasy: &["HarmonyOS Sans", "Noto Sans"],
    system_ui: &[
        "HarmonyOS Sans",
        "HarmonyOS Sans SC",
        "Roboto",
        "Noto Sans",
    ],
};

/// OpenHarmony has no system font fallback query here; the fallback list covers the common scripts.
pub(super) fn font_for_char(_c: char) -> Option<FontFile> {
    None
}
