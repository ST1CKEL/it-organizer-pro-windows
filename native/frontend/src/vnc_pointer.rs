use eframe::egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect};
use serde::Serialize;
use std::collections::{BTreeSet, VecDeque};

const BATCH_SIZE: usize = 256;
const QUEUE_LIMIT: usize = BATCH_SIZE * 16;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum InputEvent {
    Pointer {
        x: i32,
        y: i32,
        buttons: u8,
        #[serde(skip)]
        motion: bool,
    },
    Key {
        code: u32,
        down: bool,
    },
}

pub(super) struct Canvas {
    pub rect: Rect,
    pub size: [usize; 2],
    pub keyboard_focus: bool,
    pub points_per_line: f32,
}

impl Canvas {
    fn remote(&self, pos: Pos2) -> [i32; 2] {
        let rel = (pos - self.rect.min) / self.rect.size();
        let [width, height] = self.size;
        [
            (rel.x * width as f32).clamp(0.0, width.saturating_sub(1) as f32) as i32,
            (rel.y * height as f32).clamp(0.0, height.saturating_sub(1) as f32) as i32,
        ]
    }
}

#[derive(Default)]
pub(super) struct VncInput {
    pending: VecDeque<InputEvent>,
    held_keys: BTreeSet<u32>,
    buttons: u8,
    pointer_pos: Option<Pos2>,
    remote_pos: [i32; 2],
    wheel_remainder: f64,
}

impl VncInput {
    // Every accepted press reserves a slot for its eventual release, even if the
    // backend stops polling. Never split a wheel pulse or a typed character on overflow.
    fn free_slots(&self) -> usize {
        QUEUE_LIMIT - self.pending.len() - self.held_keys.len() - self.buttons.count_ones() as usize
    }

    fn pointer(&mut self, [x, y]: [i32; 2], buttons: u8, motion: bool) {
        self.remote_pos = [x, y];
        let event = InputEvent::Pointer {
            x,
            y,
            buttons,
            motion,
        };
        if motion
            && matches!(
                self.pending.back(),
                Some(InputEvent::Pointer { motion: true, .. })
            )
        {
            *self.pending.back_mut().unwrap() = event;
        } else if !motion || self.free_slots() > 0 {
            self.pending.push_back(event);
        }
    }

    pub(super) fn buttons_at(&mut self, pos: [i32; 2], buttons: u8) {
        if self.buttons == buttons {
            return;
        }
        let added = (buttons & !self.buttons).count_ones() as usize;
        if added > 0 && self.free_slots() < added + 1 {
            return;
        }
        self.buttons = buttons;
        self.pointer(pos, buttons, false);
    }

    pub(super) fn key(&mut self, code: u32, down: bool) {
        if down {
            let required = if self.held_keys.contains(&code) { 1 } else { 2 };
            if self.free_slots() < required {
                return;
            }
            self.held_keys.insert(code);
        } else if !self.held_keys.remove(&code) {
            return;
        }
        self.pending.push_back(InputEvent::Key { code, down });
    }

    fn modifiers(&mut self, m: Modifiers) {
        for (code, down) in [
            (0xffe1, m.shift),
            (0xffe3, m.ctrl),
            (0xffe9, m.alt),
            (0xffeb, m.mac_cmd),
        ] {
            if self.held_keys.contains(&code) != down {
                self.key(code, down);
            }
        }
    }

    fn release_keys(&mut self) {
        while let Some(code) = self.held_keys.pop_first() {
            self.pending
                .push_back(InputEvent::Key { code, down: false });
        }
    }

    fn release_pointer(&mut self) {
        self.buttons_at(self.remote_pos, 0);
        self.pointer_pos = None;
        self.wheel_remainder = 0.0;
    }

    pub(super) fn release(&mut self) {
        self.release_pointer();
        self.release_keys();
    }

    pub(super) fn batch(&mut self) -> Vec<InputEvent> {
        self.pending
            .drain(..self.pending.len().min(BATCH_SIZE))
            .collect()
    }

    fn wheel(&mut self, pos: [i32; 2], lines: f64) {
        if !lines.is_finite() {
            return;
        }
        let sum = self.wheel_remainder + lines;
        // Point deltas can divide a single line into many fractional increments.
        let whole = (sum + sum.signum() * 1e-9).trunc();
        self.wheel_remainder = sum - whole;
        let bit = if whole > 0.0 { 8 } else { 16 };
        for _ in 0..(whole.abs() as usize).min(self.free_slots() / 2) {
            self.pointer(pos, self.buttons | bit, false);
            self.pointer(pos, self.buttons, false);
        }
    }

    pub(super) fn capture(
        &mut self,
        events: &[Event],
        hover_pos: Option<Pos2>,
        canvas: Canvas,
        image_at: impl Fn(Pos2) -> bool,
    ) {
        self.pointer_pos = self.pointer_pos.or(hover_pos);
        let mut active = true;
        for event in events {
            match event {
                Event::WindowFocused(focused) => {
                    active = *focused;
                    if !active {
                        self.release();
                    }
                }
                _ if !active => {}
                Event::PointerMoved(pos) => {
                    self.pointer_pos = Some(*pos);
                    if self.buttons != 0 || image_at(*pos) {
                        self.pointer(canvas.remote(*pos), self.buttons, true);
                    } else {
                        self.wheel_remainder = 0.0;
                    }
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } => {
                    self.pointer_pos = Some(*pos);
                    let bit = match button {
                        PointerButton::Primary => 1,
                        PointerButton::Middle => 2,
                        PointerButton::Secondary => 4,
                        _ => continue,
                    };
                    if *pressed && image_at(*pos) {
                        self.modifiers(*modifiers);
                        self.buttons_at(canvas.remote(*pos), self.buttons | bit);
                    } else if !pressed && self.buttons & bit != 0 {
                        self.modifiers(*modifiers);
                        self.buttons_at(canvas.remote(*pos), self.buttons & !bit);
                    }
                }
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } if delta.y != 0.0 => {
                    if let Some(pos) = self.pointer_pos.filter(|&pos| image_at(pos)) {
                        self.modifiers(*modifiers);
                        let points = canvas.points_per_line.max(1.0) as f64;
                        let amount = delta.y as f64;
                        let lines = match unit {
                            MouseWheelUnit::Line => amount,
                            MouseWheelUnit::Point => amount / points,
                            MouseWheelUnit::Page => amount * canvas.rect.height() as f64 / points,
                        };
                        self.wheel(canvas.remote(pos), lines);
                    }
                }
                Event::PointerGone => self.release_pointer(),
                Event::ModifiersChanged(m) if canvas.keyboard_focus || self.buttons != 0 => {
                    self.modifiers(*m)
                }
                Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } if canvas.keyboard_focus => {
                    self.modifiers(*modifiers);
                    let code = super::vnc_key(*key).or_else(|| {
                        let name = key.name().as_bytes();
                        if let [b] = name {
                            let code = b.to_ascii_lowercase() as u32;
                            if modifiers.ctrl
                                || modifiers.alt
                                || modifiers.mac_cmd
                                || (!pressed && self.held_keys.contains(&code))
                            {
                                return Some(code);
                            }
                        }
                        None
                    });
                    if let Some(code) = code {
                        self.key(code, *pressed);
                    }
                }
                Event::Text(text) | Event::Paste(text) if canvas.keyboard_focus => {
                    for character in text.chars() {
                        if self.free_slots() < 2 {
                            break;
                        }
                        let code = character as u32;
                        let code = if code <= 255 { code } else { 0x01000000 | code };
                        let was_held = self.held_keys.contains(&code);
                        self.key(code, true);
                        if !was_held {
                            self.key(code, false);
                        }
                    }
                }
                _ => {}
            }
        }
        if !canvas.keyboard_focus && self.buttons == 0 {
            self.release_keys();
        }
    }
}

#[cfg(test)]
#[path = "vnc_pointer_tests.rs"]
mod tests;
