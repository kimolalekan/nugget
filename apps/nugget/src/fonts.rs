//! Bundled manuscript-font families, registered with GPUI at startup.

use std::borrow::Cow;

use gpui::App;

const FONT_FILES: &[&[u8]] = &[
    include_bytes!("../assets/fonts/SourceSerif4-Regular.ttf"),
    include_bytes!("../assets/fonts/SourceSerif4-Italic.ttf"),
    include_bytes!("../assets/fonts/SourceSerif4-SemiBold.ttf"),
    include_bytes!("../assets/fonts/SourceSerif4-Bold.ttf"),
    include_bytes!("../assets/fonts/SourceSerif4-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/Fraunces-Regular.ttf"),
    include_bytes!("../assets/fonts/PlayfairDisplay-Regular.ttf"),
    include_bytes!("../assets/fonts/CormorantGaramond-Regular.ttf"),
    include_bytes!("../assets/fonts/DMSerifDisplay-Regular.ttf"),
    include_bytes!("../assets/fonts/LibreCaslonDisplay-Regular.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-Regular.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-Italic.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-Bold.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/Literata-Regular.ttf"),
    include_bytes!("../assets/fonts/Literata-Italic.ttf"),
    include_bytes!("../assets/fonts/Literata-Bold.ttf"),
    include_bytes!("../assets/fonts/Literata-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-Regular.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-Medium.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-Bold.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/Lora-Italic.ttf"),
    include_bytes!("../assets/fonts/CrimsonPro-Regular.ttf"),
    include_bytes!("../assets/fonts/CrimsonPro-Italic.ttf"),
    include_bytes!("../assets/fonts/CrimsonPro-Bold.ttf"),
    include_bytes!("../assets/fonts/CrimsonPro-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/LibertinusSerif-Regular.ttf"),
    include_bytes!("../assets/fonts/LibertinusSerif-Bold.ttf"),
    include_bytes!("../assets/fonts/LibertinusSerif-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/CharisSIL-Regular.ttf"),
    include_bytes!("../assets/fonts/CharisSIL-Bold.ttf"),
    include_bytes!("../assets/fonts/CharisSIL-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/TeXGyrePagella-Regular.otf"),
    include_bytes!("../assets/fonts/TeXGyrePagella-Bold.otf"),
    include_bytes!("../assets/fonts/TeXGyrePagella-BoldItalic.otf"),
    // Screenplays: the industry's Courier, redrawn for screens (OFL).
    include_bytes!("../assets/fonts/CourierPrime-Regular.ttf"),
    include_bytes!("../assets/fonts/CourierPrime-Bold.ttf"),
    include_bytes!("../assets/fonts/CourierPrime-Italic.ttf"),
];

pub fn install(cx: &mut App) {
    for bytes in FONT_FILES {
        let font: Vec<Cow<'static, [u8]>> = vec![Cow::Borrowed(*bytes)];
        if let Err(err) = cx.text_system().add_fonts(font) {
            tracing::error!("couldn't load a bundled font: {err}");
        }
    }
}

/// The bundled font files, for export engines that build their own font store.
pub fn export_bytes() -> Vec<Vec<u8>> {
    FONT_FILES.iter().map(|bytes| bytes.to_vec()).collect()
}
