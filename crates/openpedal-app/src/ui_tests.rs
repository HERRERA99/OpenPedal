//! UI geometry tests on the real `AppWindow`, using Slint's headless testing
//! backend. They need the element debug metadata that `build.rs` enables for
//! non-release builds (review R005).

use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, AxisLive};

/// One editor row filled in the way `app.rs` does: normalized input/output
/// plus the formatted percentage and raw labels.
fn axis(name: &str, rgb: u32, value: f32) -> AxisLive {
    let pct = (value * 100.0).round();
    AxisLive {
        name: SharedString::from(name),
        color: slint::Color::from_argb_encoded(0xFF00_0000 | rgb),
        // The widest raw labels the T3PM produces.
        raw: SharedString::from(format!("raw {}", (value * 65535.0).round())),
        input: value,
        curve_input: value,
        output: value,
        output_text: SharedString::from(format!("{pct} %")),
    }
}

/// Size and absolute position of every `PedalMeter`, in model order.
fn meter_geometry(ui: &AppWindow) -> Vec<(f32, f32, f32, f32)> {
    ElementHandle::find_by_element_type_name(ui, "PedalMeter")
        .map(|m| {
            let s = m.size();
            let p = m.absolute_position();
            (p.x, p.y, s.width, s.height)
        })
        .collect()
}

/// The bug reported for 0.2.x: a pedal's bar column grew and shrank while it
/// was pressed, because its width followed the percentage text. Every meter
/// must keep exactly the same size and position for any mix of values.
#[test]
fn pedal_meters_keep_their_geometry_while_pressing() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.set_page(1);
    ui.set_has_device(true);
    ui.set_device_name("Test pedals".into());

    let states: [[f32; 3]; 5] = [
        [0.0, 0.0, 0.0],
        [0.5, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 0.5],
        [0.09, 0.5, 0.0],
    ];
    let model = std::rc::Rc::new(VecModel::<AxisLive>::default());
    ui.set_editor_axes(ModelRc::from(model.clone()));

    let mut reference: Option<Vec<(f32, f32, f32, f32)>> = None;
    for [t, b, c] in states {
        model.set_vec(vec![
            axis("Throttle", 0x0022_C55E, t),
            axis("Brake", 0x00FF_3B3B, b),
            axis("Clutch", 0x003B_82F6, c),
        ]);
        let geometry = meter_geometry(&ui);
        // Not vacuous: one meter per axis row.
        assert_eq!(
            geometry.len(),
            model.row_count(),
            "meters found: {geometry:?}"
        );
        for &(_, _, w, h) in &geometry {
            assert!(w > 0.0 && h > 0.0, "meter without size: {geometry:?}");
        }
        match &reference {
            None => reference = Some(geometry),
            Some(r) => assert_eq!(&geometry, r, "meters moved for values {t}/{b}/{c}"),
        }
    }
}

fn press(ui: &AppWindow, key: slint::platform::Key) {
    let text: SharedString = key.into();
    let w = ui.window();
    w.dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    w.dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
}

/// Vertical position of the row label `name`, if it is shown.
fn row_y(ui: &AppWindow, name: &str) -> Option<f32> {
    ElementHandle::find_by_accessible_label(ui, name)
        .next()
        .map(|e| e.absolute_position().y)
}

/// The profile drop-down with many profiles (reviews R006, R007, R010):
/// the popup is bounded, works from the keyboard, and keeps the highlighted
/// row visible even after the list was scrolled with the mouse wheel.
#[test]
fn profile_select_is_bounded_and_keyboard_driven() {
    use slint::platform::Key;
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.set_page(1);
    ui.set_has_device(true);
    ui.set_editor_axes(ModelRc::from(std::rc::Rc::new(VecModel::from(vec![axis(
        "Throttle",
        0x0022_C55E,
        0.0,
    )]))));
    let names: Vec<SharedString> = (0..40).map(|i| format!("Profile {i:02}").into()).collect();
    ui.set_profile_names(ModelRc::from(std::rc::Rc::new(VecModel::from(names))));
    ui.set_profile_index(0);
    let picked = std::rc::Rc::new(std::cell::Cell::new(-1));
    let p = picked.clone();
    ui.global::<crate::EditorState>()
        .on_select_profile(move |i| p.set(i));

    let select = ElementHandle::find_by_element_type_name(&ui, "Select")
        .next()
        .expect("profile Select on the editor page");
    // The popup is its own window here: rows are in popup coordinates, and
    // at most 8 rows of 34 px (plus 10 px padding) fit, wherever it scrolls.
    // Checks use rows other than the current value, which the closed Select
    // also shows as a label.
    let visible = |name: &str| {
        ElementHandle::find_by_accessible_label(&ui, name)
            .any(|e| (0.0..8.0 * 34.0 + 10.0).contains(&e.absolute_position().y))
    };

    // Open with the mouse; End + Enter picks the last profile.
    select.mock_single_click(slint::platform::PointerEventButton::Left);
    assert!(visible("Profile 01"), "first rows shown on open");
    assert!(!visible("Profile 38"), "popup must not show all 40 rows");
    press(&ui, Key::End);
    assert!(visible("Profile 38"), "End scrolls to the last rows");
    press(&ui, Key::Return);
    assert_eq!(picked.get(), 39);
    assert_eq!(ui.get_profile_index(), 39);

    // Focus came back to the Select: Enter reopens it at the selection.
    press(&ui, Key::Return);
    assert!(visible("Profile 38"), "selected row shown on reopen");
    // Scroll to the top with the wheel, then Up must bring row 38 back.
    let flick = ElementHandle::find_by_element_type_name(&ui, "Flickable")
        .find(|f| f.size().height < 300.0)
        .expect("popup list");
    flick.scroll(0.0, 2000.0);
    assert!(!visible("Profile 37"), "the wheel scrolled the list");
    press(&ui, Key::UpArrow);
    assert!(
        visible("Profile 37"),
        "keyboard reveals the highlight after scrolling"
    );
    press(&ui, Key::Escape);
    assert_eq!(ui.get_profile_index(), 39, "Escape keeps the choice");
}

/// Clicking the output mode that is already shown must still reach the app
/// (review R009): while the virtual output is paused from the tray the
/// selector shows "Monitor only", and clicking it confirms that choice.
#[test]
fn clicking_the_shown_output_mode_still_reports_it() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.set_page(1);
    ui.set_has_device(true);
    ui.set_backend_index(0);
    let chosen = std::rc::Rc::new(std::cell::Cell::new(-1));
    let c = chosen.clone();
    ui.global::<crate::EditorState>()
        .on_set_backend(move |i| c.set(i));

    // First segment of the output-mode control (labels are translated).
    let monitor = ElementHandle::find_by_element_type_name(&ui, "SegmentedControl")
        .next()
        .expect("output mode control")
        .query_descendants()
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Tab)
        .find_first()
        .expect("output mode segment");
    monitor.mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(chosen.get(), 0);
    assert_eq!(ui.get_backend_index(), 0);
}
