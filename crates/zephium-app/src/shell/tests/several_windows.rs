//! Which window a command acts in.

use super::*;
use zephium_core::geometry::Size;
use zephium_core::windows::{WindowKind, FIRST_WINDOW};

fn from(window: zephium_core::ids::WindowId, command: Command) -> Command {
    Command::FromWindow {
        window,
        command: Box::new(command),
    }
}

#[test]
fn a_command_acts_in_the_window_it_came_from_not_the_one_in_front() {
    let (mut shell, _engine, _screen) = setup();
    shell.handle(Command::Bootstrap);
    let first = shell.windows.front().unwrap();
    let (profile, space, shown) = (first.profile, first.space, first.active);
    let second = shell
        .windows
        .create(WindowKind::Main, profile, space, Size::new(900.0, 700.0));

    shell.handle(from(FIRST_WINDOW, Command::Open));
    assert_ne!(shell.windows.get(FIRST_WINDOW).unwrap().active, shown);
    assert_eq!(shell.windows.get(second).unwrap().active, None);
    assert_eq!(shell.windows.current().unwrap().id, second);
}

#[test]
fn a_command_from_a_window_that_is_gone_changes_nothing_and_is_refused() {
    let (mut shell, _engine, screen, operations) =
        setup_with_operation_log(Arc::new(FakeStore::default()));
    shell.handle(Command::Bootstrap);
    let tabs = screen.lock().unwrap().tabs.len();
    let active = active_id(&screen);

    shell.handle(from(99, Command::Close(active)));
    shell.handle(from(
        99,
        Command::Operation {
            operation_id: "0000000000000001".into(),
            command: Box::new(Command::Open),
        },
    ));

    assert_eq!(screen.lock().unwrap().tabs.len(), tabs);
    assert_eq!(active_id(&screen), active);
    let operations = operations.lock().unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].operation_id, "0000000000000001");
    assert_eq!(operations[0].outcome, OperationOutcome::Rejected);
}

#[test]
fn chrome_that_speaks_before_the_first_window_is_heard() {
    let (mut shell, _engine, _screen) = setup();
    shell.handle(from(FIRST_WINDOW, Command::SetSidebarWidth(300.0, false)));
    shell.handle(Command::Bootstrap);
    assert_eq!(shell.windows.front().unwrap().metrics.sidebar_width, 300.0);
}

#[test]
fn before_the_first_window_only_its_own_chrome_is_heard() {
    let (mut shell, _engine, _screen) = setup();
    shell.handle(from(99, Command::SetSidebarWidth(300.0, false)));
    shell.handle(Command::Bootstrap);
    assert_ne!(shell.windows.front().unwrap().metrics.sidebar_width, 300.0);
}

#[test]
fn a_report_follows_its_tab_and_a_gone_tabs_report_reaches_no_window() {
    let (mut shell, _engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let tab = active_id(&screen);
    let report = |id| {
        Command::Engine(EngineEvent::TitleChanged {
            id,
            title: "title".into(),
        })
    };
    // One window: nothing to choose.
    assert!(shell.act_where_reported(&report(tab)).is_none());

    let first = shell.windows.front().unwrap();
    let (profile, space) = (first.profile, first.space);
    let second = shell
        .windows
        .create(WindowKind::Main, profile, space, Size::new(900.0, 700.0));
    let acting = shell.act_where_reported(&report(tab)).unwrap();
    assert_eq!(shell.windows.current().unwrap().id, FIRST_WINDOW);
    shell.windows.restore(acting);

    // Moved after the report was queued: the window is read when handled.
    shell.windows.get_mut(FIRST_WINDOW).unwrap().active = None;
    assert!(shell.windows.move_item(tab, second));
    let acting = shell.act_where_reported(&report(tab)).unwrap();
    assert_eq!(shell.windows.current().unwrap().id, second);
    shell.windows.restore(acting);

    let acting = shell
        .act_where_reported(&report(ItemId::from(424_242)))
        .unwrap();
    assert!(shell.windows.current().is_none());
    shell.windows.restore(acting);
}
