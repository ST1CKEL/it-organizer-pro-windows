use super::*;
use eframe::egui::{Modifiers, MouseWheelUnit, pos2, vec2};

fn click(x: f32, y: f32, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, y),
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn wheel(y: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, y),
        modifiers: Modifiers::NONE,
        phase: eframe::egui::TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Unknown,
    }
}

fn canvas(rect: Rect) -> Canvas {
    Canvas {
        rect,
        size: [640, 360],
        keyboard_focus: true,
        points_per_line: 40.0,
    }
}

fn frame(pointer: &mut VncInput, events: &[Event]) {
    let rect = Rect::from_min_size(pos2(5.0, 10.0), vec2(320.0, 180.0));
    pointer.capture(events, None, canvas(rect), |pos| rect.contains(pos));
}

fn positions(pointer: &mut VncInput) -> Vec<(i32, i32, u8)> {
    pointer
        .batch()
        .into_iter()
        .map(|e| match e {
            InputEvent::Pointer { x, y, buttons, .. } => (x, y, buttons),
            _ => panic!("unexpected key"),
        })
        .collect()
}

#[test]
fn quick_clicks_wheels_and_drag_keep_wire_order_until_poll() {
    use PointerButton::{Primary, Secondary};
    let mut pointer = VncInput::default();
    frame(
        &mut pointer,
        &[
            click(10.0, 20.0, Primary, true),
            click(10.0, 20.0, Primary, false),
            click(30.0, 40.0, Secondary, true),
            wheel(1.0),
            wheel(-1.0),
            Event::PointerMoved(pos2(350.0, 210.0)),
            click(350.0, 210.0, Secondary, false),
        ],
    );
    frame(&mut pointer, &[]);
    assert_eq!(
        positions(&mut pointer),
        [
            (10, 20, 1),
            (10, 20, 0),
            (50, 60, 4),
            (50, 60, 12),
            (50, 60, 4),
            (50, 60, 20),
            (50, 60, 4),
            (639, 359, 4),
            (639, 359, 0),
        ]
    );
    assert!(pointer.batch().is_empty());
}

#[test]
fn moving_without_press_does_not_capture_external_clicks_and_focus_loss_releases_drag() {
    use PointerButton::{Middle, Primary};
    let mut pointer = VncInput::default();
    frame(
        &mut pointer,
        &[
            click(0.0, 0.0, Primary, true),
            Event::PointerMoved(pos2(7.0, 11.0)),
            Event::PointerMoved(pos2(9.0, 13.0)),
            click(9.0, 13.0, Primary, false),
            click(10.0, 20.0, Middle, true),
            Event::WindowFocused(false),
            wheel(1.0),
        ],
    );
    assert_eq!(
        positions(&mut pointer),
        [(8, 6, 0), (10, 20, 2), (10, 20, 0)]
    );
}

#[test]
fn limited_batches_retain_all_clicks_and_final_release_under_backpressure() {
    let mut pointer = VncInput::default();
    for i in 0..(BATCH_SIZE + 8) {
        pointer.buttons_at([0, 0], if i % 2 == 0 { 1 } else { 0 });
    }
    assert_eq!(pointer.batch().len(), BATCH_SIZE);
    assert_eq!(
        positions(&mut pointer)
            .iter()
            .map(|e| e.2)
            .collect::<Vec<_>>(),
        [1, 0, 1, 0, 1, 0, 1, 0]
    );
    for i in 0..(QUEUE_LIMIT * 2) {
        pointer.buttons_at([0, 0], if i % 2 == 0 { 1 } else { 0 });
    }
    assert_eq!(pointer.pending.len(), QUEUE_LIMIT);
    assert!(matches!(
        pointer.pending.back(),
        Some(InputEvent::Pointer { buttons: 0, .. })
    ));
}

#[test]
fn first_scroll_under_a_stationary_pointer_only_reaches_the_visible_desktop() {
    let rect = Rect::from_min_size(pos2(5.0, 10.0), vec2(320.0, 180.0));
    for (pos, visible, expected) in [
        (Some(pos2(10.0, 20.0)), true, vec![(10, 20, 8), (10, 20, 0)]),
        (Some(pos2(0.0, 0.0)), true, vec![]),
        (Some(pos2(10.0, 20.0)), false, vec![]),
        (None, true, vec![]),
    ] {
        let mut pointer = VncInput::default();
        pointer.capture(&[wheel(1.0)], pos, canvas(rect), |p| {
            visible && rect.contains(p)
        });
        assert_eq!(positions(&mut pointer), expected);
    }
}

#[test]
fn ctrl_click_in_one_frame_preserves_rfb_order_even_with_no_modifier_held_at_frame_end() {
    let mut input = VncInput::default();
    let ctrl = Modifiers::CTRL;
    let point = pos2(15.0, 20.0);
    let press = |pressed| Event::PointerButton {
        pos: point,
        button: PointerButton::Primary,
        pressed,
        modifiers: ctrl,
    };
    frame(
        &mut input,
        &[
            Event::ModifiersChanged(ctrl),
            press(true),
            press(false),
            Event::ModifiersChanged(Modifiers::NONE),
        ],
    );
    assert_eq!(
        serde_json::to_value(input.batch()).unwrap(),
        serde_json::json!([
            {"type":"key","code":65507,"down":true}, {"type":"pointer","x":20,"y":20,"buttons":1},
            {"type":"pointer","x":20,"y":20,"buttons":0}, {"type":"key","code":65507,"down":false}
        ])
    );
}

#[test]
fn losing_focus_releases_every_held_key_even_across_full_batches() {
    let mut input = VncInput::default();
    let arrow = Event::Key {
        key: eframe::egui::Key::ArrowDown,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    };
    frame(&mut input, &[arrow, Event::Paste("a".repeat(QUEUE_LIMIT))]);
    assert_eq!(input.free_slots(), 0);
    frame(&mut input, &[Event::WindowFocused(false)]);
    assert!(input.held_keys.is_empty());
    let mut sent = vec![];
    while !input.pending.is_empty() {
        let batch = input.batch();
        assert!(batch.len() <= BATCH_SIZE);
        sent.extend(batch);
    }
    assert_eq!(sent.len(), QUEUE_LIMIT);
    assert_eq!(
        sent[0],
        InputEvent::Key {
            code: 0xffe3,
            down: true
        }
    );
    assert_eq!(
        sent[1],
        InputEvent::Key {
            code: 0xff54,
            down: true
        }
    );
    assert_eq!(
        sent[sent.len() - 2],
        InputEvent::Key {
            code: 0xff54,
            down: false
        }
    );
    assert_eq!(
        sent[sent.len() - 1],
        InputEvent::Key {
            code: 0xffe3,
            down: false
        }
    );
}

#[test]
fn touchpad_distance_and_discrete_wheel_steps_do_not_depend_on_frame_count() {
    let make = |unit, y| {
        let mut e = wheel(y);
        if let Event::MouseWheel { unit: u, .. } = &mut e {
            *u = unit;
        }
        e
    };
    let delivered = |unit, y, repeats| {
        let mut input = VncInput::default();
        frame(&mut input, &[Event::PointerMoved(pos2(15.0, 20.0))]);
        input.batch();
        for _ in 0..repeats {
            frame(&mut input, &[make(unit, y)]);
        }
        positions(&mut input)
    };
    assert!(delivered(MouseWheelUnit::Point, 0.1, 10).is_empty());
    let three = delivered(MouseWheelUnit::Line, 3.0, 1);
    assert_eq!(three.len(), 6);
    assert_eq!(three, delivered(MouseWheelUnit::Line, 1.0, 3));
    assert_eq!(three, delivered(MouseWheelUnit::Point, 120.0, 1));
    assert_eq!(three, delivered(MouseWheelUnit::Point, 0.5, 240));
    assert_eq!(
        delivered(MouseWheelUnit::Line, -2.0, 1)
            .iter()
            .map(|p| p.2)
            .collect::<Vec<_>>(),
        [16, 0, 16, 0]
    );
}
