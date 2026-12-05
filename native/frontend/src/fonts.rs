//! Embedded primary faces and fallbacks, independent of fonts installed on the device.
use eframe::egui;
pub(super) fn definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "Red Hat Text",
            include_bytes!("../../../assets/fonts/RedHatText-Regular.otf").as_slice(),
        ),
        (
            "Source Code Pro",
            include_bytes!("../../../assets/fonts/SourceCodePro-Regular.otf").as_slice(),
        ),
        (
            "Unicode CJK fallback",
            include_bytes!("../../../assets/fonts/ITOrganizerUnicodeFallback.ttf").as_slice(),
        ),
        (
            "Noto Emoji fallback",
            include_bytes!("../../../assets/fonts/NotoEmoji-Regular.ttf").as_slice(),
        ),
        (
            "Red Hat Medium",
            include_bytes!("../../../assets/fonts/RedHatText-Medium.otf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
    }
    for (family, primary) in [
        (egui::FontFamily::Proportional, "Red Hat Text"),
        (egui::FontFamily::Monospace, "Source Code Pro"),
    ] {
        let names = fonts.families.get_mut(&family).unwrap();
        names.insert(0, primary.into());
        names.extend(["Unicode CJK fallback".into(), "Noto Emoji fallback".into()]);
    }
    let mut medium = fonts.families[&egui::FontFamily::Proportional].clone();
    medium.insert(0, "Red Hat Medium".into());
    fonts
        .families
        .insert(egui::FontFamily::Name("Red Hat Medium".into()), medium);
    fonts
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primary_faces_and_unicode_fallbacks_are_available_without_system_fonts() {
        let definitions = definitions();
        assert_eq!(
            definitions.families[&egui::FontFamily::Monospace][0],
            "Source Code Pro"
        );
        assert_eq!(
            definitions.families[&egui::FontFamily::Proportional][0],
            "Red Hat Text"
        );
        let context = egui::Context::default();
        context.set_fonts(definitions);
        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            ui.ctx().fonts_mut(|fonts| {
                for font in [
                    egui::FontId::monospace(14.0),
                    egui::FontId::proportional(16.0),
                    egui::FontId::new(24.0, egui::FontFamily::Name("Red Hat Medium".into())),
                ] {
                    for character in "Grüße € 漢字 日本語 한글 🔑".chars() {
                        assert!(
                            fonts.has_glyph(&font, character),
                            "missing {character:?} fallback glyph in {font:?}"
                        );
                    }
                }
            });
        });
        output.textures_delta.clear();
    }
}
