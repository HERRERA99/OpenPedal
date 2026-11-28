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
