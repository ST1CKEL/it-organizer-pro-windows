use eframe::egui::{self, Color32};
use std::num::NonZeroU16;

#[derive(Default)]
struct Callbacks {
    replies: Vec<u8>,
}
impl vt100::Callbacks for Callbacks {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        end: char,
    ) {
        let code = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        if end == 'n' && first.is_none() {
            if code == 5 {
                self.replies.extend_from_slice(b"\x1b[0n");
            }
            if code == 6 {
                let (row, col) = screen.cursor_position();
                self.replies
                    .extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
            }
        }
        if end == 'c' && first.is_none() {
            self.replies.extend_from_slice(b"\x1b[?1;2c");
        }
    }
    // OSC clipboard access and window operations intentionally have no callbacks.
}

pub(super) struct Terminal {
    parser: vt100::Parser<Callbacks>,
    size: (u16, u16),
    selection: Option<((u16, u16), (u16, u16))>,
}
pub(super) struct Actions {
    pub input: Vec<u8>,
    pub resized: Option<(u16, u16)>,
    pub copy: Option<String>,
    pub paste: bool,
}
impl Default for Terminal {
    fn default() -> Self {
        Self {
            parser: vt100::Parser::new_with_callbacks(
                NonZeroU16::new(24).unwrap(),
                NonZeroU16::new(80).unwrap(),
                10_000,
                Callbacks::default(),
            ),
            size: (80, 24),
            selection: None,
        }
    }
}
impl Terminal {
    #[cfg(feature = "ui-test")]
    pub fn test_state(&self) -> (String, bool) {
        (
            self.parser.screen().contents(),
            self.parser.screen().alternate_screen(),
        )
    }
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.parser.process(bytes);
        std::mem::take(&mut self.parser.callbacks_mut().replies)
    }
    pub fn paste(&self, text: &str) -> Vec<u8> {
        // Escape cannot terminate a bracketed paste early; preserve normal newlines.
        let text = text.replace('\x1b', "");
        if self.parser.screen().bracketed_paste() {
            format!("\x1b[200~{}\x1b[201~", text).into_bytes()
        } else {
            text.into_bytes()
        }
    }
    fn selected(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        Some(
            self.parser
                .screen()
                .contents_between(a.0, a.1, b.0, b.1.saturating_add(1)),
        )
    }
    pub fn ui(&mut self, ui: &mut egui::Ui, enabled: bool) -> Actions {
        let mut actions = Actions {
            input: Vec::new(),
            resized: None,
            copy: None,
            paste: false,
        };
        let font = egui::FontId::monospace(15.0);
        let cell = egui::vec2(ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'M')), 20.0);
        let size = egui::vec2(
            ui.available_width().max(80.0),
            ui.available_height().min(ui.clip_rect().bottom() - ui.cursor().top()).max(24.0),
        );
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        if response.clicked() && enabled {
            response.request_focus();
        }
        let columns = ((rect.width() - 16.0) / cell.x).floor().clamp(2.0, 500.0) as u16;
        let rows = ((rect.height() - 16.0) / cell.y).floor().clamp(2.0, 300.0) as u16;
        if self.size != (columns, rows) {
            self.size = (columns, rows);
            self.selection = None;
            self.parser.set_size(
                NonZeroU16::new(rows).unwrap(),
                NonZeroU16::new(columns).unwrap(),
            );
            if enabled {
                actions.resized = Some((columns, rows));
            }
        }
        let origin = rect.min + egui::vec2(8.0, 8.0);
        let position = |p: egui::Pos2| {
            (
                ((p.y - origin.y) / cell.y)
                    .floor()
                    .clamp(0.0, (rows - 1) as f32) as u16,
                ((p.x - origin.x) / cell.x)
                    .floor()
                    .clamp(0.0, (columns - 1) as f32) as u16,
            )
        };
        if response.drag_started() {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let p = position(p);
                self.selection = Some((p, p));
            }
        }
        if response.dragged() {
            if let (Some((start, _)), Some(p)) = (self.selection, response.interact_pointer_pos()) {
                self.selection = Some((start, position(p)));
            }
        }
        if response.double_clicked() {
            let row = response
                .interact_pointer_pos()
                .map(position)
                .unwrap_or((0, 0))
                .0;
            self.selection = Some(((row, 0), (row, columns - 1)));
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 && !self.parser.screen().alternate_screen() {
                let old = self.parser.screen().scrollback() as isize;
                self.parser
                    .screen_mut()
                    .set_scrollback((old + (scroll / 10.0).round() as isize).max(0) as usize);
                self.selection = None;
            }
        }
        if enabled && response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
            let events = ui.input(|i| i.events.clone());
            let native_paste = events
                .iter()
                .any(|event| matches!(event, egui::Event::Paste(_)));
            #[cfg(target_os = "linux")]
            let (control_copy, raw_interrupt) = {
                let plain_ctrl = |m: egui::Modifiers| m.ctrl && !m.shift && !m.alt;
                let mut control_copy = ui.input(|input| plain_ctrl(input.modifiers));
                let mut raw_interrupt = false;
                for event in &events {
                    if let egui::Event::Key { key: egui::Key::C, pressed, modifiers, .. } = event {
                        if plain_ctrl(*modifiers) {
                            // A release retains its modifiers even if Ctrl was released later in the frame.
                            control_copy = true;
                            raw_interrupt |= *pressed;
                        }
                    }
                }
                (control_copy, raw_interrupt)
            };
            for event in events {
                match event {
                    // egui-winit intercepts Linux Ctrl+C before sending the key press.
                    #[cfg(target_os = "linux")]
                    egui::Event::Copy if control_copy => {
                        if !raw_interrupt {
                            actions.input.push(3);
                        }
                    }
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    egui::Event::Copy => actions.copy = self.selected(),
                    egui::Event::Text(text) => {
                        if !cfg!(target_os = "macos")
                            && text.is_ascii()
                            && ui.input(|i| i.modifiers.alt && !i.modifiers.ctrl)
                        {
                            actions.input.push(27);
                        }
                        actions.input.extend_from_slice(text.as_bytes());
                    }
                    egui::Event::Paste(text) => actions.input.extend(self.paste(&text)),
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let copy = (modifiers.ctrl && modifiers.shift || modifiers.mac_cmd)
                            && key == egui::Key::C;
                        let paste = (modifiers.ctrl && modifiers.shift || modifiers.mac_cmd)
                            && key == egui::Key::V;
                        if copy {
                            actions.copy = self.selected();
                        } else if paste {
                            actions.paste = !native_paste;
                        } else {
                            actions.input.extend(key_bytes(
                                key,
                                modifiers,
                                self.parser.screen().application_cursor(),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            if !actions.input.is_empty() {
                self.parser.screen_mut().set_scrollback(0);
                self.selection = None;
            }
        }
        response.context_menu(|ui| {
            if ui
                .add_enabled(
                    self.selection.is_some(),
                    egui::Button::new("Auswahl kopieren"),
                )
                .clicked()
            {
                actions.copy = self.selected();
                ui.close();
            }
            if ui
                .add_enabled(enabled, egui::Button::new("Einfügen"))
                .clicked()
            {
                actions.paste = true;
                ui.close();
            }
        });
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(12, 18, 25));
        let selection = self
            .selection
            .map(|(a, b)| if a <= b { (a, b) } else { (b, a) });
        for row in 0..rows {
            for column in 0..columns {
                let Some(value) = self.parser.screen().cell(row, column) else {
                    continue;
                };
                if value.is_wide_continuation() {
                    continue;
                }
                let pos = origin + egui::vec2(column as f32 * cell.x, row as f32 * cell.y);
                let mut fg = color(value.fgcolor(), Color32::from_rgb(233, 241, 247));
                let mut bg = color(value.bgcolor(), Color32::from_rgb(12, 18, 25));
                if value.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if selection.is_some_and(|(a, b)| (row, column) >= a && (row, column) <= b) {
                    bg = Color32::from_rgb(31, 73, 93);
                }
                let area = egui::Rect::from_min_size(
                    pos,
                    egui::vec2(cell.x * if value.is_wide() { 2.0 } else { 1.0 }, cell.y),
                );
                painter.rect_filled(area, 0.0, bg);
                painter.text(
                    pos,
                    egui::Align2::LEFT_TOP,
                    value.contents(),
                    font.clone(),
                    fg,
                );
                if value.bold() {
                    painter.text(
                        pos + egui::vec2(0.5, 0.0),
                        egui::Align2::LEFT_TOP,
                        value.contents(),
                        font.clone(),
                        fg,
                    );
                }
                if value.underline() {
                    painter.line_segment(
                        [area.left_bottom(), area.right_bottom()],
                        egui::Stroke::new(1.0, fg),
                    );
                }
            }
        }
        let screen = self.parser.screen();
        if enabled && response.has_focus() && !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            let pos = origin + egui::vec2(col as f32 * cell.x, row as f32 * cell.y);
            painter.rect_stroke(
                egui::Rect::from_min_size(pos, cell),
                0.0,
                egui::Stroke::new(1.0, Color32::from_rgb(72, 218, 222)),
                egui::StrokeKind::Inside,
            );
        }
        ui.small(if response.has_focus(){"Terminal aktiv · Strg+C unterbricht · Auswahl: Strg+Umschalt+C · Einfügen: Strg+Umschalt+V / Kontextmenü · Strg+Umschalt+K: Server suchen"}else{"Zum Schreiben ins Terminal klicken. Doppelklick wählt eine Zeile."});
        actions
    }
}
fn color(value: vt100::Color, default: Color32) -> Color32 {
    match value {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(index) => {
            const ANSI: [[u8; 3]; 16] = [
                [12, 18, 25],
                [220, 80, 80],
                [110, 190, 120],
                [220, 185, 90],
                [95, 155, 225],
                [190, 125, 210],
                [80, 190, 195],
                [210, 218, 226],
                [105, 120, 135],
                [255, 110, 110],
                [150, 220, 150],
                [245, 220, 130],
                [140, 190, 255],
                [225, 165, 245],
                [130, 230, 235],
                [245, 248, 250],
            ];
            if index < 16 {
                let [r, g, b] = ANSI[index as usize];
                Color32::from_rgb(r, g, b)
            } else if index < 232 {
                let n = index - 16;
                let component = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Color32::from_rgb(component(n / 36), component(n / 6 % 6), component(n % 6))
            } else {
                Color32::from_gray(8 + (index - 232) * 10)
            }
        }
    }
}
pub(super) fn key_bytes(key: egui::Key, mods: egui::Modifiers, application: bool) -> Vec<u8> {
    use egui::Key::*;
    if mods.ctrl && !mods.alt {
        let name = key.name();
        if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() {
            return vec![name.as_bytes()[0].to_ascii_uppercase() - b'A' + 1];
        }
        if key == Space {
            return vec![0];
        }
    }
    let modifier =
        1 + usize::from(mods.shift) + 2 * usize::from(mods.alt) + 4 * usize::from(mods.ctrl);
    let arrow = match key {
        ArrowUp => Some('A'),
        ArrowDown => Some('B'),
        ArrowRight => Some('C'),
        ArrowLeft => Some('D'),
        Home => Some('H'),
        End => Some('F'),
        _ => None,
    };
    if let Some(end) = arrow {
        return if modifier > 1 {
            format!("\x1b[1;{modifier}{end}").into_bytes()
        } else if application {
            format!("\x1bO{end}").into_bytes()
        } else {
            format!("\x1b[{end}").into_bytes()
        };
    }
    let value = match key {
        Enter => "\r",
        Tab if mods.shift => "\x1b[Z",
        Tab => "\t",
        Backspace => "\x7f",
        Escape => "\x1b",
        Insert => "\x1b[2~",
        Delete => "\x1b[3~",
        PageUp => "\x1b[5~",
        PageDown => "\x1b[6~",
        F1 => "\x1bOP",
        F2 => "\x1bOQ",
        F3 => "\x1bOR",
        F4 => "\x1bOS",
        F5 => "\x1b[15~",
        F6 => "\x1b[17~",
        F7 => "\x1b[18~",
        F8 => "\x1b[19~",
        F9 => "\x1b[20~",
        F10 => "\x1b[21~",
        F11 => "\x1b[23~",
        F12 => "\x1b[24~",
        _ => "",
    };
    value.as_bytes().to_vec()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_color_unicode_and_alternate_screen() {
        let mut term = Terminal::default();
        term.feed(b"original\x1b[?1049h\x1b[2J\x1b[3;4H\x1b[31m");
        term.feed(&[0xe2, 0x82]);
        term.feed(&[0xac]);
        assert_eq!(term.parser.screen().cell(2, 3).unwrap().contents(), "€");
        assert_eq!(
            term.parser.screen().cell(2, 3).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
        term.feed(b"\x1b[?1049l");
        assert!(term.parser.screen().contents().contains("original"));
    }
    #[test]
    fn control_and_application_keys() {
        assert_eq!(
            key_bytes(egui::Key::C, egui::Modifiers::CTRL, false),
            vec![3]
        );
        assert_eq!(
            key_bytes(egui::Key::ArrowUp, egui::Modifiers::NONE, true),
            b"\x1bOA"
        );
    }
    #[test]
    fn bracketed_paste_and_queries() {
        let mut term = Terminal::default();
        term.feed(b"\x1b[?2004h");
        assert_eq!(term.paste("hello\n"), b"\x1b[200~hello\n\x1b[201~");
        assert_eq!(term.feed(b"\x1b[6n"), b"\x1b[1;1R");
    }
    #[test]
    fn terminal_keeps_focus_for_tab_arrows_and_escape() {
        let context = egui::Context::default();
        let mut terminal = Terminal::default();
        let mut frame = |events: Vec<egui::Event>| {
            let mut result = None;
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    result = Some(terminal.ui(ui, true));
                    let _ = ui.button("Next control");
                },
            );
            output.textures_delta.clear();
            result.unwrap()
        };
        frame(vec![]);
        frame(vec![
            egui::Event::PointerMoved(egui::pos2(30.0, 30.0)),
            egui::Event::PointerButton {
                pos: egui::pos2(30.0, 30.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        frame(vec![egui::Event::PointerButton {
            pos: egui::pos2(30.0, 30.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        frame(vec![]);
        let focus = context
            .memory(|memory| memory.focused())
            .expect("terminal focused");
        for (key, expected) in [
            (egui::Key::Tab, b"\t".as_slice()),
            (egui::Key::ArrowUp, b"\x1b[A".as_slice()),
            (egui::Key::Escape, b"\x1b".as_slice()),
        ] {
            let result = frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            assert_eq!(result.input, expected);
            assert_eq!(context.memory(|memory| memory.focused()), Some(focus));
        }
        #[cfg(target_os = "linux")]
        {
            let control_c = egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            };
            let release_c = egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            };
            assert!(frame(vec![egui::Event::Copy]).input.is_empty());
            assert_eq!(frame(vec![egui::Event::Copy, release_c]).input, b"\x03");
            assert_eq!(frame(vec![control_c.clone()]).input, b"\x03");
            assert_eq!(frame(vec![egui::Event::Copy, control_c]).input, b"\x03");
            let copy_selection = egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
            };
            assert!(frame(vec![copy_selection]).input.is_empty());
        }
        assert!(
            key_bytes(
                egui::Key::Q,
                egui::Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Default::default()
                },
                false
            )
            .is_empty(),
            "AltGr characters arrive through Text events"
        );
    }
    #[test]
    fn bounded_history() {
        let mut term = Terminal::default();
        for _ in 0..11000 {
            term.feed(b"line\r\n");
        }
        assert_eq!(term.parser.screen().scrollback_len(), 10000);
    }
}
