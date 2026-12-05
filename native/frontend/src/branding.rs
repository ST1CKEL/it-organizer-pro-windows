//! Product identity and the unchanged publisher mark have separate roles.
use eframe::egui::{self, Color32, RichText};

const PRODUCT_ICON: &[u8] = include_bytes!("../../../assets/app-icon/icon-256.png");
const PUBLISHER_LOGO: &[u8] = include_bytes!("../../../assets/stickelbroeck-mark.png");

pub(super) fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(PRODUCT_ICON)
        .expect("Bundled native product icon")
        .to_rgba8();
    egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}

pub(super) struct Branding {
    product: egui::TextureHandle,
    publisher: egui::TextureHandle,
}

impl Branding {
    pub fn new(ctx: &egui::Context) -> Self {
        let image = image::load_from_memory(PUBLISHER_LOGO)
            .expect("Bundled Stickelbroeck Labs logo")
            .to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        );
        Self {
            product: {
                let icon = app_icon();
                ctx.load_texture(
                    "it-organizer-product",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [icon.width as usize, icon.height as usize],
                        &icon.rgba,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            },
            publisher: ctx.load_texture(
                "stickelbroeck-labs-publisher",
                pixels,
                egui::TextureOptions::LINEAR,
            ),
        }
    }

    pub fn product(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((
                self.product.id(),
                egui::Vec2::splat(36.0),
            )));
            ui.label(RichText::new("IT-Organizer Pro").font(egui::FontId::new(
                21.0,
                egui::FontFamily::Name("Red Hat Medium".into()),
            )));
        });
    }

    pub fn home_button(&self, ui: &mut egui::Ui) -> egui::Response {
        let icon = egui::Image::new((self.product.id(), egui::Vec2::splat(32.0)));
        let name = RichText::new("IT-Organizer Pro").font(egui::FontId::new(
            21.0,
            egui::FontFamily::Name("Red Hat Medium".into()),
        ));
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(4.0, 2.0);
            ui.add(egui::Button::new((icon, name)).frame_when_inactive(false))
        })
            .inner
            .accessible_name("Zur Startseite")
            .on_hover_text("Zur Startseite")
    }

    pub fn publisher(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let size = self.publisher.size_vec2();
            egui::Frame::new()
                .fill(Color32::from_rgb(11, 59, 102))
                .corner_radius(10)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.add(
                        egui::Image::new((self.publisher.id(), size * (48.0 / size.x)))
                            .alt_text("Original-Logo von Stickelbroeck Labs"),
                    );
                });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.weak("Entwickelt von");
                ui.strong("Stickelbroeck Labs");
                let link = ui.hyperlink_to("stickelbroeck.com", "https://stickelbroeck.com/");
                crate::team_ui::track(ui, "publisher-website", &link);
                #[cfg(feature = "ui-test")]
                {
                    let focused = link.has_focus();
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::unique("test-publisher-link-focus"), focused);
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn product_icon_has_transparency_and_is_distinct_from_publisher() {
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert!(icon.rgba.chunks_exact(4).any(|pixel| pixel[3] == 0));
        assert_ne!(PRODUCT_ICON, PUBLISHER_LOGO);
    }

    #[test]
    fn original_publisher_logo_is_preserved() {
        assert_eq!(
            format!("{:x}", Sha256::digest(PUBLISHER_LOGO)),
            "32ed078065624d8f75874116b2b98e368f9271c3a576e84ee109b9fd1e6efa04"
        );
    }
}
