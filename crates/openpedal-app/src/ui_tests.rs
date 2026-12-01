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

/// Editor window with `n` pedals, sized like the smallest supported window.
fn small_editor(n: usize) -> AppWindow {
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1024.0, 680.0));
    ui.set_page(1);
    ui.set_has_device(true);
    let axes: Vec<AxisLive> = (0..n)
        .map(|i| axis(&format!("Axis {i}"), 0x00E1_0600, 0.5))
        .collect();
    ui.set_editor_axes(ModelRc::from(std::rc::Rc::new(VecModel::from(
        axes.clone(),
    ))));
    ui.set_wizard_axes(ModelRc::from(std::rc::Rc::new(VecModel::from(axes))));
    ui
}

/// Lowest bottom edge of every `Button` that is shown.
fn lowest_button(ui: &AppWindow) -> f32 {
    ElementHandle::find_by_element_type_name(ui, "Button")
        .filter(|b| b.computed_opacity() > 0.0 && b.size().height > 0.0)
        .map(|b| b.absolute_position().y + b.size().height)
        .fold(0.0, f32::max)
}

/// Dialogs keep their footer buttons on screen with many axes at the
/// minimum window size (inspection R015).
#[test]
fn dialogs_scroll_instead_of_overflowing() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = small_editor(12);
    let rows: Vec<crate::CalibRow> = (0..12)
        .map(|i| crate::CalibRow {
            name: format!("Axis {i}").into(),
            color: slint::Color::from_rgb_u8(225, 6, 0),
            progress: 0.5,
            range: "0 – 65535".into(),
            ok: false,
        })
        .collect();
    ui.set_calib_rows(ModelRc::from(std::rc::Rc::new(VecModel::from(rows))));
    ui.set_calib_open(true);
    assert!(
        lowest_button(&ui) <= 680.0,
        "calibration footer: {}",
        lowest_button(&ui)
    );
    ui.set_calib_open(false);

    ui.set_wizard_open(true);
    ui.set_wizard_step(1);
    ui.set_wizard_device_found(true);
    assert!(
        lowest_button(&ui) <= 680.0,
        "wizard footer: {}",
        lowest_button(&ui)
    );
}

/// An open dialog takes keyboard focus: Enter no longer reaches the
/// Calibrate button that opened it (inspection R012).
#[test]
fn dialog_takes_focus_from_its_opener() {
    use slint::platform::Key;
    i_slint_backend_testing::init_no_event_loop();
    let ui = small_editor(3);
    // Tall enough for the Calibrate button to be on screen.
    ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 1000.0));
    let starts = std::rc::Rc::new(std::cell::Cell::new(0));
    let s = starts.clone();
    let weak = ui.as_weak();
    ui.global::<crate::CalibState>().on_calib_start(move || {
        s.set(s.get() + 1);
        if let Some(ui) = weak.upgrade() {
            ui.set_calib_open(true);
        }
    });
    // The Calibrate button is the only Button with the calibrate icon in
    // the live panel; find it as the one whose click starts calibration.
    let calibrate = ElementHandle::find_by_element_type_name(&ui, "Button")
        .find(|b| {
            let before = starts.get();
            b.mock_single_click(slint::platform::PointerEventButton::Left);
            let hit = starts.get() > before;
            if !hit {
                ui.set_calib_open(false);
            }
            hit
        })
        .expect("Calibrate button");
    let _ = calibrate;
    assert_eq!(starts.get(), 1);
    assert!(ui.get_calib_open());
    press(&ui, Key::Return);
    press(&ui, Key::Space);
    assert_eq!(starts.get(), 1, "Enter/Space must not restart calibration");
}

/// Navigation rail and pedal tabs work from the keyboard (inspection R013).
#[test]
fn navigation_and_pedal_tabs_use_the_keyboard() {
    use slint::platform::Key;
    i_slint_backend_testing::init_no_event_loop();
    let ui = small_editor(3);
    ui.set_page(0);
    let first = ElementHandle::find_by_element_type_name(&ui, "NavItem")
        .next()
        .expect("nav item");
    first.mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(ui.get_page(), 0);
    press(&ui, Key::Tab);
    press(&ui, Key::Return);
    assert_eq!(ui.get_page(), 1, "Tab + Enter opens the next destination");

    let axis = std::rc::Rc::new(std::cell::Cell::new(-1));
    let a = axis.clone();
    ui.global::<crate::EditorState>()
        .on_select_axis(move |i| a.set(i));
    let tab = ElementHandle::find_by_element_type_name(&ui, "AxisTabs")
        .next()
        .expect("pedal tabs")
        .query_descendants()
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Tab)
        .find_first()
        .expect("first pedal tab");
    tab.mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(axis.get(), 0);
    press(&ui, Key::RightArrow);
    assert_eq!(axis.get(), 1, "Right selects the next pedal");
}

/// Slider and Select expose the actions assistive technology needs
/// (inspection R014), and segments keep a 32 px hit area (R016).
#[test]
fn controls_expose_accessibility_actions_and_hit_areas() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = small_editor(3);
    let set = std::rc::Rc::new(std::cell::Cell::new(-1.0_f32));
    let st = set.clone();
    ui.global::<crate::EditorState>()
        .on_set_dz_lower(move |v| st.set(v));
    let slider = ElementHandle::find_by_element_type_name(&ui, "Slider")
        .next()
        .expect("dead zone slider");
    assert!(slider.accessible_label().is_some_and(|l| !l.is_empty()));
    slider.invoke_accessible_increment_action();
    assert!(set.get() > 0.0, "increment reaches set-dz-lower");

    let select = ElementHandle::find_by_element_type_name(&ui, "Select")
        .next()
        .expect("profile select");
    ui.set_profile_names(ModelRc::from(std::rc::Rc::new(VecModel::from(vec![
        SharedString::from("A"),
        SharedString::from("B"),
    ]))));
    select.invoke_accessible_expand_action();
    let items = ElementHandle::find_by_element_type_name(&ui, "Rectangle")
        .filter(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::ListItem))
        .count();
    assert_eq!(items, 2, "expand opens the list");

    for control in ["SegmentedControl", "AxisTabs"] {
        let root = ElementHandle::find_by_element_type_name(&ui, control)
            .next()
            .expect(control);
        for t in root
            .query_descendants()
            .match_type_name("TouchArea")
            .find_all()
        {
            assert!(
                t.size().height >= 32.0,
                "{control} hit area {}",
                t.size().height
            );
        }
    }
}

/// Clicks every `Button` and returns the callbacks that fired, in order.
fn clicked_callbacks(
    ui: &AppWindow,
    log: &std::rc::Rc<std::cell::RefCell<Vec<String>>>,
) -> Vec<String> {
    log.borrow_mut().clear();
    for b in ElementHandle::find_by_element_type_name(ui, "Button") {
        b.mock_single_click(slint::platform::PointerEventButton::Left);
    }
    log.borrow().clone()
}

fn record(log: &std::rc::Rc<std::cell::RefCell<Vec<String>>>, name: &str) -> impl Fn() + 'static {
    let log = log.clone();
    let name = name.to_owned();
    move || log.borrow_mut().push(name.clone())
}

/// Devices page: every other controller offers the pedal setup, and only
/// cards of devices set up that way offer to run it again.
#[test]
fn other_controllers_offer_the_pedal_setup() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("AppWindow");
    ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 1400.0));
    ui.set_page(0);
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let l = log.clone();
    ui.global::<crate::HubState>()
        .on_setup_pedals(move |p| l.borrow_mut().push(format!("setup {p}")));
    let l = log.clone();
    ui.global::<crate::HubState>()
        .on_open_device(move |p| l.borrow_mut().push(format!("open {p}")));
    let l = log.clone();
    ui.global::<crate::HubState>()
        .on_share_pedals(move |p| l.borrow_mut().push(format!("share {p}")));
    let others = vec![
        crate::OtherDevice {
            path: "csl".into(),
            name: "Fanatec CSL Pedals".into(),
            ids: "0EB7:6205".into(),
            known: true,
        },
        crate::OtherDevice {
            path: "pad".into(),
            name: "Gamepad".into(),
            ids: "045E:028E".into(),
            known: false,
        },
    ];
    ui.set_other_devices(ModelRc::from(std::rc::Rc::new(VecModel::from(others))));
    let card = |path: &str, learned: bool| crate::DeviceCard {
        path: path.into(),
        name: path.into(),
        status: "Running".into(),
        healthy: true,
        backend: String::new().into(),
        placeholder: learned,
        learned,
        axes: ModelRc::default(),
    };
    ui.set_devices(ModelRc::from(std::rc::Rc::new(VecModel::from(vec![
        card("t3pm", false),
        card("diy", true),
    ]))));
    let mut fired = clicked_callbacks(&ui, &log);
    fired.sort();
    assert_eq!(
        fired,
        [
            "open diy",
            "open t3pm",
            "setup csl",
            "setup diy",
            "setup pad",
            "share diy"
        ]
    );
    // At the minimum window width the card's buttons stay inside it.
    ui.window().set_size(slint::LogicalSize::new(1024.0, 680.0));
    let right = ElementHandle::find_by_element_type_name(&ui, "Button")
        .filter(|b| b.size().width > 0.0)
        .map(|b| b.absolute_position().x + b.size().width)
        .fold(0.0, f32::max);
    assert!(right <= 1024.0, "a button ends at x = {right}");
}

fn open_setup(
    step: i32,
    can_next: bool,
    can_skip: bool,
    detected: &str,
) -> (AppWindow, std::rc::Rc<std::cell::RefCell<Vec<String>>>) {
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1024.0, 680.0));
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let st = ui.global::<crate::PedalSetupState>();
    st.on_next(record(&log, "next"));
    st.on_back(record(&log, "back"));
    st.on_skip(record(&log, "skip"));
    st.on_redo(record(&log, "redo"));
    st.on_cancel(record(&log, "cancel"));
    st.on_save(record(&log, "save"));
    st.set_device_name("Fanatec CSL Pedals".into());
    st.set_step(step);
    st.set_can_next(can_next);
    st.set_can_skip(can_skip);
    st.set_detected(detected.into());
    st.set_open(true);
    (ui, log)
}

/// The pedal setup dialog shows the right actions for each step, disables
/// "Next" until the pedal is detected and keeps its footer on screen at the
/// minimum window size.
#[test]
fn pedal_setup_dialog_actions_follow_the_step() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, log) = open_setup(0, true, false, "");
    assert_eq!(clicked_callbacks(&ui, &log), ["cancel", "next"]);
    assert!(
        lowest_button(&ui) <= 680.0,
        "footer: {}",
        lowest_button(&ui)
    );

    let (ui, log) = open_setup(2, false, true, "");
    assert_eq!(
        clicked_callbacks(&ui, &log),
        ["cancel", "back", "skip"],
        "Next is disabled while waiting"
    );

    let (ui, log) = open_setup(2, true, true, "Rz");
    assert_eq!(
        clicked_callbacks(&ui, &log),
        ["cancel", "back", "redo", "skip", "next"]
    );

    let (ui, log) = open_setup(4, true, false, "");
    let rows = vec![crate::SetupRow {
        name: "Brake".into(),
        color: slint::Color::from_rgb_u8(255, 59, 59),
        axis: "Z".into(),
        inverted: true,
    }];
    ui.global::<crate::PedalSetupState>()
        .set_rows(ModelRc::from(std::rc::Rc::new(VecModel::from(rows))));
    assert_eq!(clicked_callbacks(&ui, &log), ["cancel", "back", "save"]);
    assert!(
        lowest_button(&ui) <= 680.0,
        "footer: {}",
        lowest_button(&ui)
    );

    // A read error leaves only Cancel.
    let (ui, log) = open_setup(2, false, true, "");
    ui.global::<crate::PedalSetupState>()
        .set_error("device disconnected".into());
    assert_eq!(clicked_callbacks(&ui, &log), ["cancel"]);
}

/// The Games page (docs/game-profiles.md) lists the games, opens from the
/// rail, and sends the profile chosen for a game and its removal with the
/// right indices.
#[test]
fn games_page_lists_games_and_reports_choices() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.set_has_device(true);
    ui.set_device_name("Test pedals".into());
    let g = ui.global::<crate::GamesState>();
    g.set_profile_choices(ModelRc::new(VecModel::from(vec![
        SharedString::from("Keep current profile"),
        SharedString::from("Street"),
        SharedString::from("Race"),
    ])));
    let row = |name: &str, profile_index: i32, running: bool| crate::GameRow {
        name: name.into(),
        exe: format!("{}.exe", name.to_lowercase()).into(),
        profile_index,
        running,
        active: running,
    };
    g.set_games(ModelRc::new(VecModel::from(vec![
        row("ACC", 2, true),
        row("rFactor2", 0, false),
    ])));
    let picked = std::rc::Rc::new(std::cell::Cell::new((-1, -1)));
    let p = picked.clone();
    g.on_set_game_profile(move |i, c| p.set((i, c)));
    let removed = std::rc::Rc::new(std::cell::Cell::new(-1));
    let r = removed.clone();
    g.on_remove_game(move |i| r.set(i));

    // The rail's fourth entry (after Profiles) opens the page. Labels are
    // not compared: translations follow the language of the machine.
    let games_nav = ElementHandle::find_by_element_type_name(&ui, "NavItem")
        .nth(3)
        .expect("Games in the navigation rail");
    games_nav.mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(ui.get_page(), 5);

    // One profile picker per game ("Profile for <game>"), showing its choice.
    let picker = |game: &str| {
        ElementHandle::find_by_element_type_name(&ui, "Select")
            .find(|s| s.accessible_label().is_some_and(|l| l.ends_with(game)))
            .unwrap_or_else(|| panic!("picker for {game}"))
    };
    assert_eq!(picker("ACC").accessible_value().as_deref(), Some("Race"));
    let rf2 = picker("rFactor2");
    assert_eq!(
        rf2.accessible_value().as_deref(),
        Some("Keep current profile")
    );

    // Keyboard: Down on the focused picker chooses the next profile.
    rf2.mock_single_click(slint::platform::PointerEventButton::Left);
    press(&ui, slint::platform::Key::Escape);
    press(&ui, slint::platform::Key::DownArrow);
    assert_eq!(picked.get(), (1, 1), "game 1 -> Street");

    // The two Remove buttons are the only buttons with the same label.
    let buttons: Vec<_> = ElementHandle::find_by_element_type_name(&ui, "Button").collect();
    let labels: Vec<_> = buttons
        .iter()
        .map(ElementHandle::accessible_label)
        .collect();
    let removes: Vec<_> = buttons
        .iter()
        .zip(&labels)
        .filter(|(_, l)| labels.iter().filter(|o| o == l).count() == 2)
        .map(|(b, _)| b)
        .collect();
    assert_eq!(removes.len(), 2, "one Remove button per game");
    removes[1].mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(removed.get(), 1);
}

/// The Practice page (docs/practice.md) shows an empty state without a
/// brake, one bar per press, and reports target changes and Reset.
#[test]
fn practice_page_shows_presses_and_reports_changes() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("AppWindow");
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.set_has_device(true);
    ui.set_page(6);
    let p = ui.global::<crate::PracticeState>();
    assert_eq!(
        ElementHandle::find_by_element_type_name(&ui, "Slider").count(),
        0,
        "no brake: empty state"
    );
    p.set_has_brake(true);
    p.set_attempts(ModelRc::new(VecModel::from(vec![
        crate::AttemptBar {
            peak: 0.7,
            hit: true,
        },
        crate::AttemptBar {
            peak: 0.9,
            hit: false,
        },
    ])));
    p.set_stat_count(2);
    let target = std::rc::Rc::new(std::cell::Cell::new(-1.0_f32));
    let t = target.clone();
    p.on_set_target(move |v| t.set(v));
    let resets = std::rc::Rc::new(std::cell::Cell::new(0));
    let r = resets.clone();
    p.on_reset(move || r.set(r.get() + 1));

    let sliders: Vec<_> = ElementHandle::find_by_element_type_name(&ui, "Slider").collect();
    assert_eq!(sliders.len(), 2, "target and tolerance");
    sliders[0].invoke_accessible_increment_action();
    assert!(target.get() > 0.7, "target slider reaches set-target");

    // The reset button is the only Button on the page.
    let buttons: Vec<_> = ElementHandle::find_by_element_type_name(&ui, "Button").collect();
    assert_eq!(buttons.len(), 1);
    buttons[0].mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(resets.get(), 1);
}

/// While the virtual output is being turned on (in the background), the
/// window says so and the output switch cannot be clicked twice.
#[test]
fn background_work_is_visible_and_blocks_double_clicks() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = small_editor(3);
    assert_eq!(
        ElementHandle::find_by_element_type_name(&ui, "BusyPill").count(),
        0,
        "no pill when idle"
    );
    ui.set_busy("Turning on the virtual output…".into());
    let pill = ElementHandle::find_by_element_type_name(&ui, "BusyPill")
        .next()
        .expect("activity pill");
    assert_eq!(
        pill.accessible_label().as_deref(),
        Some("Turning on the virtual output…")
    );
    let p = pill.absolute_position();
    assert!(
        p.y < 80.0 && p.x + pill.size().width <= 1024.0,
        "top right, inside"
    );

    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let c = clicks.clone();
    ui.global::<crate::EditorState>()
        .on_set_backend(move |_| c.set(c.get() + 1));
    ui.global::<crate::EditorState>().set_backend_busy(true);
    assert!(ElementHandle::find_by_element_type_name(&ui, "Spinner").count() >= 2);
    let switch = ElementHandle::find_by_element_type_name(&ui, "SegmentedControl")
        .next()
        .expect("output switch");
    let segments: Vec<_> = switch
        .query_descendants()
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Tab)
        .find_all();
    for s in &segments {
        s.mock_single_click(slint::platform::PointerEventButton::Left);
    }
    assert_eq!(clicks.get(), 0, "disabled while busy");
    assert!(!segments.is_empty());
    ui.global::<crate::EditorState>().set_backend_busy(false);
    // Found again: the spinner left the header, so the switch moved.
    ElementHandle::find_by_element_type_name(&ui, "SegmentedControl")
        .next()
        .expect("output switch")
        .query_descendants()
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Tab)
        .find_first()
        .expect("segment")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(clicks.get(), 1, "enabled again");
}
