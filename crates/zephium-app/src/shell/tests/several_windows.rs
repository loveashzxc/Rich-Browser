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

use zephium_ipc::ItemsState;

type Sent = Arc<Mutex<Vec<Projection>>>;

fn record(shell: &mut Shell) -> Sent {
    let sent = Sent::default();
    let sink = sent.clone();
    let previous = std::mem::replace(&mut shell.emit_port, Box::new(|_| {}));
    shell.emit_port = Box::new(move |projection| {
        sink.lock().unwrap().push(projection.clone());
        previous(projection);
    });
    sent
}

fn opened(sent: &Sent) -> Option<zephium_core::ids::WindowId> {
    sent.lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|projection| match projection {
            Projection::OpenWindow(window) => Some(*window),
            _ => None,
        })
}

/// The last sidebar a window other than the first was told.
fn sidebar_of(sent: &Sent, id: zephium_core::ids::WindowId) -> ItemsState {
    sent.lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|projection| match projection {
            Projection::ForWindow { window, projection } if *window == id => {
                match projection.as_ref() {
                    Projection::Items(state) => Some(state.clone()),
                    _ => None,
                }
            }
            _ => None,
        })
        .expect("the window was told its tabs")
}

fn tab_ids(state: &ItemsState) -> Vec<ItemId> {
    state
        .tabs
        .iter()
        .map(|tab| ItemId::parse(&tab.id).unwrap())
        .collect()
}

fn active_of(shell: &Shell, window: zephium_core::ids::WindowId) -> Option<ItemId> {
    shell.windows.get(window).unwrap().active
}

fn new_window(shell: &mut Shell, sent: &Sent) -> zephium_core::ids::WindowId {
    shell.handle(from(FIRST_WINDOW, Command::Run("window.new".into())));
    let window = opened(sent).expect("a native window was asked for");
    shell.handle(Command::WindowReady(window));
    window
}

/// A started browser with two tabs in its first window.
fn two_tabs() -> (Shell, Arc<FakeEngine>, Screen, Sent, ItemId, ItemId) {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    shell.handle(Command::Open);
    let second = active_id(&screen);
    let sent = record(&mut shell);
    (shell, engine, screen, sent, first, second)
}

#[test]
fn a_new_window_exists_only_once_its_native_window_does() {
    let (mut shell, _engine, screen, sent, ..) = two_tabs();
    let before = tab_ids(&screen.lock().unwrap());

    shell.handle(Command::Run("window.new".into()));
    let window = opened(&sent).unwrap();
    assert_eq!(shell.windows.len(), 1);
    shell.handle(Command::WindowFailed(window));
    shell.handle(Command::WindowReady(window));
    assert_eq!(shell.windows.len(), 1);
    assert_eq!(tab_ids(&screen.lock().unwrap()), before);

    let window = new_window(&mut shell, &sent);
    assert_eq!(shell.windows.len(), 2);
    assert_eq!(shell.windows.front().unwrap().id, window);
    let own = active_of(&shell, window).unwrap();
    assert!(!before.contains(&own));
    assert_eq!(tab_ids(&sidebar_of(&sent, window)), [own]);
    // The first window keeps its own tabs and never lists the other's.
    assert_eq!(tab_ids(&screen.lock().unwrap()), before);
}

#[test]
fn a_moved_tab_leaves_one_window_for_the_other_and_keeps_its_page() {
    let (mut shell, engine, screen, sent, first, second) = two_tabs();
    let closed = format!("close {second}");
    shell.handle(Command::Navigate {
        id: second,
        input: "example.com".into(),
    });
    let made = |engine: &FakeEngine| {
        let create = format!("create {second} ");
        engine
            .calls()
            .iter()
            .filter(|call| call.starts_with(&create))
            .count()
    };
    assert_eq!(made(&engine), 1);

    shell.handle(Command::MoveToNewWindow(second));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));

    assert_eq!(active_of(&shell, window), Some(second));
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(first));
    assert_eq!(tab_ids(&sidebar_of(&sent, window)), [second]);
    assert_eq!(tab_ids(&screen.lock().unwrap()), [first]);
    assert!(!engine.calls().contains(&closed));
    // Each window is laid out on its own; the page is in the new one's.
    let layout = format!("layout@{window} ");
    let laid_out = engine
        .calls()
        .into_iter()
        .rev()
        .find(|call| call.starts_with(&layout))
        .unwrap();
    assert!(laid_out.contains(&second.to_string()));
    assert_eq!(made(&engine), 1);

    // Its only tab is already in a window of its own.
    let asked = sent.lock().unwrap().len();
    shell.handle(from(window, Command::MoveToNewWindow(second)));
    assert!(sent.lock().unwrap()[asked..]
        .iter()
        .all(|projection| !matches!(projection, Projection::OpenWindow(_))));
}

#[test]
fn closing_a_second_window_closes_its_tabs_and_leaves_the_first() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();
    let before = tab_ids(&screen.lock().unwrap());

    shell.handle(from(window, Command::CloseWindow));

    assert_eq!(shell.windows.len(), 1);
    assert!(sent
        .lock()
        .unwrap()
        .iter()
        .any(|p| matches!(p, Projection::CloseWindow(id) if *id == window)));
    assert!(shell.items.get(own).is_none());
    assert_eq!(tab_ids(&screen.lock().unwrap()), before);
    assert!(shell.items.get(first).is_some() && shell.items.get(second).is_some());
    assert_eq!(shell.windows.front().unwrap().id, FIRST_WINDOW);
}

#[test]
fn closing_the_first_window_moves_the_other_one_into_it() {
    let (mut shell, engine, screen, sent, first, second) = two_tabs();
    shell.handle(Command::MoveToNewWindow(second));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));

    shell.handle(from(FIRST_WINDOW, Command::CloseWindow));

    assert_eq!(shell.windows.len(), 1);
    assert!(sent
        .lock()
        .unwrap()
        .iter()
        .any(|p| matches!(p, Projection::AdoptWindow(id) if *id == window)));
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(second));
    assert_eq!(tab_ids(&screen.lock().unwrap()), [second]);
    assert!(shell.items.get(first).is_none());
    assert!(!engine.calls().contains(&format!("close {second}")));
}

#[test]
fn a_tab_of_another_window_is_shown_there_not_pulled_over() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    shell.handle(Command::MoveToNewWindow(second));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));
    shell.handle(Command::SetWindowFocused(true));

    shell.handle(from(FIRST_WINDOW, Command::Activate(second)));

    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(first));
    assert_eq!(active_of(&shell, window), Some(second));
    assert_eq!(shell.windows.front().unwrap().id, window);
    assert!(sent.lock().unwrap().iter().any(|p| matches!(
        p,
        Projection::ForWindow { window: id, projection }
            if *id == window && matches!(**projection, Projection::RaiseWindow)
    )));
}

#[test]
fn a_tab_opened_from_a_pinned_page_now_shown_elsewhere_returns_to_its_own_window() {
    let (mut shell, _engine, screen, sent, pinned, other) = two_tabs();
    pin(&mut shell, pinned);
    shell.handle(Command::Activate(pinned));
    shell.handle(Command::Open);
    let opened_here = active_id(&screen);
    let second = new_window(&mut shell, &sent);
    shell.handle(from(second, Command::Activate(pinned)));
    assert_eq!(active_of(&shell, second), Some(pinned));

    shell.handle(from(FIRST_WINDOW, Command::Close(opened_here)));

    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(other));
    assert_eq!(active_of(&shell, second), Some(pinned));
}

#[test]
fn a_window_that_is_hidden_or_covered_leaves_the_others_as_they_were() {
    let (mut shell, _engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);

    shell.handle(from(window, Command::SetWindowVisible(false)));
    shell.handle(from(window, Command::SetChromeModal(true)));

    let first = shell.windows.act_for(FIRST_WINDOW).unwrap();
    assert!(shell.window_visible() && !shell.chrome_modal());
    shell.windows.restore(first);
    let second = shell.windows.act_for(window).unwrap();
    assert!(!shell.window_visible() && shell.chrome_modal());
    shell.windows.restore(second);
}

#[test]
fn each_window_stands_on_its_own_browser_page() {
    let (mut shell, _engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);

    for (from_window, page) in [
        (FIRST_WINDOW, crate::BrowserPage::Settings),
        (window, crate::BrowserPage::History),
    ] {
        shell.handle(from(from_window, Command::ShowBrowserPage(Some(page))));
    }

    for (of, page) in [
        (FIRST_WINDOW, crate::BrowserPage::Settings),
        (window, crate::BrowserPage::History),
    ] {
        let acting = shell.windows.act_for(of).unwrap();
        assert_eq!(shell.active_browser_page(), Some(page));
        shell.windows.restore(acting);
    }
}

#[test]
fn reports_about_gone_tabs_still_clean_up_and_a_divider_names_its_window() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    let window = new_window(&mut shell, &sent);
    let tabs = shell.items.view_ids().len();

    // None of these is about a tab any more; none may touch a window.
    let gone = ItemId::from(424_242);
    for event in [
        EngineEvent::Crashed { id: gone },
        EngineEvent::ViewCreationFailed { id: gone },
        EngineEvent::FullscreenChanged {
            id: gone,
            active: false,
        },
    ] {
        shell.handle(Command::Engine(event));
    }
    let profile = shell.windows.front().unwrap().profile;
    for event in [
        EngineEvent::ExtensionPageClosed { profile, id: gone },
        EngineEvent::ExtensionPageChanged {
            profile,
            id: gone,
            title: "late".into(),
            loading: true,
            can_go_back: true,
            can_go_forward: true,
        },
        EngineEvent::ViewDiscarded {
            id: gone,
            profile,
            probe: zephium_core::ports::engine::DiscardProbeId(1),
        },
    ] {
        shell.handle(Command::Engine(event));
    }
    assert_eq!(shell.items.view_ids().len(), tabs);
    assert!(shell.items.get(first).is_some() && shell.items.get(second).is_some());

    let split = Command::Engine(EngineEvent::SplitChanged {
        window,
        tree: zephium_core::split::Pane::Leaf(first),
    });
    let acting = shell.act_where_reported(&split).unwrap();
    assert_eq!(shell.windows.current().unwrap().id, window);
    shell.windows.restore(acting);
}

#[test]
fn private_browsing_keeps_one_window() {
    let (mut shell, _engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);
    shell.handle(from(FIRST_WINDOW, Command::Run("window.newPrivate".into())));
    let private = shell.windows.get(FIRST_WINDOW).unwrap().profile;

    shell.handle(from(window, Command::Run("window.newPrivate".into())));

    assert_eq!(shell.windows.front().unwrap().id, FIRST_WINDOW);
    assert_eq!(shell.windows.get(FIRST_WINDOW).unwrap().profile, private);
    assert_ne!(shell.windows.get(window).unwrap().profile, private);
}

#[test]
fn work_opens_in_the_first_window() {
    let (mut shell, _engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);

    shell.handle(from(
        window,
        Command::ShowBrowserPage(Some(crate::BrowserPage::Work)),
    ));

    assert_eq!(shell.windows.front().unwrap().id, FIRST_WINDOW);
    let acting = shell.windows.act_for(window).unwrap();
    assert_eq!(shell.active_browser_page(), None);
    shell.windows.restore(acting);
    let acting = shell.windows.act_for(FIRST_WINDOW).unwrap();
    assert_eq!(shell.active_browser_page(), Some(crate::BrowserPage::Work));
    shell.windows.restore(acting);
}

#[test]
fn a_window_that_never_comes_up_keeps_the_tab_moved_into_it() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    shell.handle(Command::MoveToNewWindow(second));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));
    assert_eq!(shell.windows.owner_of(second), Some(window));

    shell.handle(Command::WindowFailed(window));

    assert_eq!(shell.windows.len(), 1);
    assert_eq!(shell.windows.front().unwrap().id, FIRST_WINDOW);
    assert!(shell.items.get(first).is_some() && shell.items.get(second).is_some());
    assert!(tab_ids(&screen.lock().unwrap()).contains(&second));
}

#[test]
fn only_the_window_in_front_tells_the_launcher_who_it_is_for() {
    let (mut shell, _engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);
    shell.handle(from(FIRST_WINDOW, Command::SetWindowFocused(true)));
    // The windows the launcher was told it is for, since the last look.
    let told = |sent: &Sent| {
        let mut sent = sent.lock().unwrap();
        let told: std::collections::BTreeSet<String> = sent
            .iter()
            .filter_map(|projection| match projection {
                Projection::PanelOwner(owner) => Some(owner.window_id.clone()),
                Projection::ForWindow { projection, .. } => match projection.as_ref() {
                    Projection::PanelOwner(owner) => Some(owner.window_id.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        sent.clear();
        told.into_iter().collect::<Vec<_>>()
    };
    told(&sent);

    shell.handle(from(window, Command::Open));
    assert_eq!(told(&sent), [FIRST_WINDOW.to_string()]);

    shell.handle(from(window, Command::SetWindowFocused(true)));
    assert_eq!(told(&sent), [window.to_string()]);
}

#[test]
fn a_tab_is_taken_from_where_it_is_when_the_new_window_is_ready() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    let other = new_window(&mut shell, &sent);
    shell.handle(from(FIRST_WINDOW, Command::MoveToNewWindow(second)));
    let window = opened(&sent).unwrap();
    assert_ne!(window, other);
    // Another window comes forward while the third is being built.
    shell.handle(from(other, Command::SetWindowFocused(true)));

    shell.handle(Command::WindowReady(window));

    assert_eq!(active_of(&shell, window), Some(second));
    assert_eq!(shell.windows.owner_of(second), Some(window));
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(first));
    assert!(!tab_ids(&screen.lock().unwrap()).contains(&second));
    assert_ne!(active_of(&shell, other), Some(second));
}

#[test]
fn work_hears_of_its_changes_while_another_window_is_in_front() {
    let (mut shell, _engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);
    let profile = shell.windows.get(FIRST_WINDOW).unwrap().profile;
    // The window in front shows another profile.
    shell.windows.get_mut(window).unwrap().profile = ProfileId::from(77);
    shell.windows.set_front(window);
    sent.lock().unwrap().clear();

    shell.handle(Command::WorkChanged(zephium_ipc::work::WorkChangedV1 {
        profile: profile.to_string(),
        work: zephium_core::ids::WorkId::from(1),
    }));

    // Unwrapped: for the first window.
    assert!(sent
        .lock()
        .unwrap()
        .iter()
        .any(|p| matches!(p, Projection::WorkChanged(_))));
}

fn to(item: ItemId, window: zephium_core::ids::WindowId) -> Command {
    Command::MoveToWindow {
        item,
        window,
        place: None,
    }
}

fn group(shell: &mut Shell, tabs: Vec<ItemId>) -> ItemId {
    shell.handle(Command::TabArrangement {
        tabs: tabs.clone(),
        action: crate::api::TabArrangementAction::Group {
            name: "Trip".into(),
            color: None,
        },
    });
    shell.items.get(tabs[0]).unwrap().parent.unwrap()
}

#[test]
fn a_tab_moves_into_another_open_window_and_keeps_its_page() {
    let (mut shell, engine, screen, sent, first, second) = two_tabs();
    shell.handle(Command::Navigate {
        id: second,
        input: "example.com".into(),
    });
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();

    shell.handle(from(FIRST_WINDOW, to(second, window)));

    assert_eq!(shell.windows.len(), 2);
    assert_eq!(active_of(&shell, window), Some(second));
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(first));
    assert_eq!(tab_ids(&screen.lock().unwrap()), [first]);
    assert_eq!(tab_ids(&sidebar_of(&sent, window)), [second, own]);
    assert_eq!(shell.windows.front().unwrap().id, window);
    let create = format!("create {second} ");
    let calls = engine.calls();
    assert_eq!(calls.iter().filter(|c| c.starts_with(&create)).count(), 1);
    assert!(!calls.contains(&format!("close {second}")));
}

#[test]
fn a_window_left_without_tabs_by_a_move_closes() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();

    shell.handle(from(window, to(own, FIRST_WINDOW)));

    assert_eq!(shell.windows.len(), 1);
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(own));
    assert!(tab_ids(&screen.lock().unwrap()).contains(&own));
    assert!(sent
        .lock()
        .unwrap()
        .iter()
        .any(|p| matches!(p, Projection::CloseWindow(id) if *id == window)));

    // The first window emptied this way takes the other one's place.
    let window = new_window(&mut shell, &sent);
    let group = group(&mut shell, vec![first]);
    for item in [second, own, group] {
        shell.handle(from(FIRST_WINDOW, to(item, window)));
    }
    assert_eq!(shell.windows.len(), 1);
    assert!(sent
        .lock()
        .unwrap()
        .iter()
        .any(|p| matches!(p, Projection::AdoptWindow(id) if *id == window)));
    let kept = tab_ids(&screen.lock().unwrap());
    assert!([first, second, own].iter().all(|id| kept.contains(id)));
}

#[test]
fn a_folder_moves_whole_and_a_single_tab_leaves_its_folder() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    shell.handle(Command::Open);
    let folder = group(&mut shell, vec![first, second]);
    let window = new_window(&mut shell, &sent);

    shell.handle(from(FIRST_WINDOW, to(first, window)));
    assert_eq!(shell.items.get(first).unwrap().parent, None);
    assert_eq!(shell.items.get(second).unwrap().parent, Some(folder));
    assert_eq!(shell.windows.claimed(first), Some(window));
    assert_eq!(shell.windows.claimed(second), Some(FIRST_WINDOW));

    shell.handle(from(FIRST_WINDOW, to(folder, window)));
    assert_eq!(shell.items.get(second).unwrap().parent, Some(folder));
    assert_eq!(shell.windows.claimed(folder), Some(window));
    assert_eq!(shell.windows.claimed(second), Some(window));
}

#[test]
fn a_split_moves_whole() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    shell.handle(Command::Open);
    let third = active_id(&screen);
    for (tab, input) in [(first, "a.test"), (second, "b.test")] {
        navigate_and_commit(&mut shell, tab, &format!("https://{input}"));
    }
    shell.handle(Command::Activate(first));
    shell.handle(Command::SplitWith {
        other: second,
        axis: zephium_core::split::Axis::Row,
    });

    shell.handle(Command::MoveToNewWindow(second));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));

    let moved = shell.windows.get(window).unwrap();
    let tree = moved.splits.as_ref().unwrap();
    assert!(tree.contains(first) && tree.contains(second));
    assert_eq!(moved.active, Some(second));
    let stayed = shell.windows.get(FIRST_WINDOW).unwrap();
    assert!(stayed.splits.is_none());
    assert_eq!(stayed.active, Some(third));
}

#[test]
fn a_private_tab_and_a_normal_one_do_not_change_places() {
    let (mut shell, _engine, screen, sent, _first, second) = two_tabs();
    let window = new_window(&mut shell, &sent);
    shell.handle(from(FIRST_WINDOW, Command::Run("window.newPrivate".into())));
    let private = active_id(&screen);
    let owner = shell.windows.claimed(second);

    for command in [
        from(FIRST_WINDOW, to(private, window)),
        from(window, to(second, FIRST_WINDOW)),
        from(window, to(private, window)),
        from(window, Command::MoveToNewWindow(private)),
        from(FIRST_WINDOW, to(second, window)),
        from(window, to(second, 99)),
    ] {
        shell.handle(command);
    }

    assert_eq!(shell.windows.len(), 2);
    assert_eq!(shell.windows.claimed(second), owner);
    assert_ne!(active_of(&shell, window), Some(private));
    assert_ne!(active_of(&shell, window), Some(second));
}

#[test]
fn a_page_that_will_not_follow_goes_back_with_what_moved_it() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    shell.handle(Command::Open);
    navigate_and_commit(&mut shell, second, "https://b.test");
    let folder = group(&mut shell, vec![first, second]);
    shell.handle(Command::Activate(second));

    shell.handle(Command::MoveToNewWindow(second));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));
    shell.handle(Command::Engine(EngineEvent::ViewMoveRefused {
        id: second,
        stayed_in: FIRST_WINDOW,
    }));

    // The window made for it had nothing else, so it goes.
    assert_eq!(shell.windows.len(), 1);
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(second));
    assert_eq!(shell.items.get(second).unwrap().parent, Some(folder));
    assert!(tab_ids(&screen.lock().unwrap()).contains(&second));
}

fn moved(id: ItemId) -> Command {
    Command::Engine(EngineEvent::ViewMoved { id })
}

fn refused(id: ItemId, stayed_in: zephium_core::ids::WindowId) -> Command {
    Command::Engine(EngineEvent::ViewMoveRefused { id, stayed_in })
}

#[test]
fn a_window_left_empty_stays_until_its_page_has_left_it() {
    let (mut shell, engine, _screen, sent, ..) = two_tabs();
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();
    navigate_and_commit(&mut shell, own, "https://own.test");

    // Refused: the window is still there with its page in front.
    shell.handle(from(window, to(own, FIRST_WINDOW)));
    assert_eq!(shell.windows.len(), 2);
    shell.handle(refused(own, window));
    assert_eq!(shell.windows.len(), 2);
    assert_eq!(active_of(&shell, window), Some(own));
    assert!(!engine.calls().contains(&format!("close {own}")));

    // And it can be tried again.
    shell.handle(from(window, to(own, FIRST_WINDOW)));
    assert_eq!(shell.windows.len(), 2);
    shell.handle(moved(own));
    assert_eq!(shell.windows.len(), 1);
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(own));
}

#[test]
fn a_split_refused_halfway_goes_back_whole() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    for (tab, input) in [(first, "a.test"), (second, "b.test")] {
        navigate_and_commit(&mut shell, tab, &format!("https://{input}"));
    }
    let folder = group(&mut shell, vec![first, second]);
    shell.handle(Command::Open);
    let third = active_id(&screen);
    shell.handle(Command::Activate(first));
    shell.handle(Command::SplitWith {
        other: second,
        axis: zephium_core::split::Axis::Row,
    });
    shell.handle(Command::MoveToNewWindow(first));
    let window = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(window));
    // Both panes are the folder's, so it goes with them.
    assert_eq!(shell.windows.claimed(folder), Some(window));

    shell.handle(moved(second));
    shell.handle(refused(first, FIRST_WINDOW));

    assert_eq!(shell.windows.len(), 1);
    let stayed = shell.windows.get(FIRST_WINDOW).unwrap();
    let tree = stayed.splits.as_ref().unwrap();
    assert!(tree.contains(first) && tree.contains(second));
    assert_eq!(stayed.active, Some(first));
    for tab in [first, second] {
        assert_eq!(shell.items.get(tab).unwrap().parent, Some(folder));
    }
    assert!(shell.items.get(third).is_some());
}

#[test]
fn a_folder_refused_goes_back_as_it_was() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    for (tab, input) in [(first, "a.test"), (second, "b.test")] {
        navigate_and_commit(&mut shell, tab, &format!("https://{input}"));
    }
    shell.handle(Command::Open);
    let folder = group(&mut shell, vec![first, second]);
    let window = new_window(&mut shell, &sent);

    shell.handle(from(FIRST_WINDOW, to(folder, window)));
    let shown = active_of(&shell, window).unwrap();
    shell.handle(refused(shown, FIRST_WINDOW));

    assert_eq!(shell.windows.len(), 2);
    for item in [folder, first, second] {
        assert_eq!(shell.windows.claimed(item), Some(FIRST_WINDOW));
    }
    for tab in [first, second] {
        assert_eq!(shell.items.get(tab).unwrap().parent, Some(folder));
    }
}

#[test]
fn a_window_that_still_holds_a_folder_stays() {
    let (mut shell, _engine, screen, sent, first, second) = two_tabs();
    group(&mut shell, vec![first]);
    shell.handle(Command::Activate(second));
    let window = new_window(&mut shell, &sent);

    shell.handle(from(FIRST_WINDOW, to(second, window)));

    assert_eq!(shell.windows.len(), 2);
    assert_eq!(active_of(&shell, window), Some(second));
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(first));
    assert_eq!(tab_ids(&screen.lock().unwrap()), [first]);
}

fn pin(shell: &mut Shell, id: ItemId) {
    shell.handle(Command::SetTabPinned {
        id,
        pinned: true,
        before: None,
    });
}

#[test]
fn a_window_showing_a_pinned_page_stays_when_its_last_tab_leaves() {
    for existing in [false, true] {
        let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
        pin(&mut shell, first);
        shell.handle(Command::Activate(first));
        let window = existing.then(|| new_window(&mut shell, &sent));
        let window = match window {
            Some(window) => {
                shell.handle(from(FIRST_WINDOW, to(second, window)));
                window
            }
            None => {
                shell.handle(from(FIRST_WINDOW, Command::MoveToNewWindow(second)));
                let window = opened(&sent).expect("the only tab beside a pinned page moves");
                shell.handle(Command::WindowReady(window));
                window
            }
        };

        assert_eq!(shell.windows.len(), 2);
        assert_eq!(active_of(&shell, FIRST_WINDOW), Some(first));
        assert_eq!(active_of(&shell, window), Some(second));
    }
}

#[test]
fn a_page_gone_on_its_way_no_longer_holds_the_window_it_left() {
    type Lose = fn(&mut Shell, ItemId);
    let ways: [Lose; 4] = [
        |shell, id| shell.handle(from(FIRST_WINDOW, Command::Close(id))),
        |shell, id| shell.handle(Command::Engine(EngineEvent::Crashed { id })),
        |shell, id| shell.handle(Command::Engine(EngineEvent::ViewCreationFailed { id })),
        |shell, id| {
            let profile = shell.windows.front().unwrap().profile;
            shell.handle(Command::Engine(EngineEvent::ProfileProcessExited {
                profile,
                ids: vec![id],
            }))
        },
    ];
    for lose in ways {
        let (mut shell, _engine, _screen, sent, ..) = two_tabs();
        let window = new_window(&mut shell, &sent);
        let own = active_of(&shell, window).unwrap();
        navigate_and_commit(&mut shell, own, "https://own.test");
        shell.handle(from(window, to(own, FIRST_WINDOW)));
        assert_eq!(shell.windows.len(), 2);

        lose(&mut shell, own);

        assert_eq!(shell.windows.len(), 1);
    }
}

#[test]
fn once_a_move_has_landed_a_later_refusal_returns_only_that_tab() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    for (tab, input) in [(first, "a.test"), (second, "b.test")] {
        navigate_and_commit(&mut shell, tab, &format!("https://{input}"));
    }
    shell.handle(Command::Open);
    let folder = group(&mut shell, vec![first, second]);
    let window = new_window(&mut shell, &sent);
    shell.handle(from(FIRST_WINDOW, to(folder, window)));
    let shown = active_of(&shell, window).unwrap();
    let other = if shown == first { second } else { first };
    shell.handle(moved(shown));

    shell.handle(from(window, Command::Activate(other)));
    shell.handle(refused(other, FIRST_WINDOW));

    assert_eq!(shell.windows.claimed(folder), Some(window));
    assert_eq!(shell.items.get(shown).unwrap().parent, Some(folder));
    assert_eq!(shell.windows.claimed(shown), Some(window));
    assert_eq!(shell.items.get(other).unwrap().parent, None);
    assert_eq!(shell.windows.claimed(other), Some(FIRST_WINDOW));
}

/// A point over the current window's page: how far across it, at mid height.
fn over_page(shell: &Shell, window: zephium_core::ids::WindowId, across: f64) -> (f64, f64) {
    let window = shell.windows.get(window).unwrap();
    let region = layout::compute(window.size, window.mode, window.metrics, true)
        .content
        .unwrap();
    (
        region.x + region.width * across,
        region.y + region.height / 2.0,
    )
}

fn dropped(item: ItemId, x: f64, y: f64) -> Command {
    Command::DropInto {
        item,
        x,
        y,
        unheard: false,
    }
}

fn split_of(shell: &Shell, window: zephium_core::ids::WindowId) -> Vec<ItemId> {
    let split = shell.windows.get(window).unwrap().splits.as_ref();
    split.map_or_else(Vec::new, Pane::tabs)
}

fn different_spaces() -> (Shell, Sent, ItemId, zephium_core::ids::WindowId, ItemId) {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    navigate_and_commit(&mut shell, first, "https://a.test");
    navigate_and_commit(&mut shell, second, "https://b.test");
    let window = new_window(&mut shell, &sent);
    shell.handle(from(
        window,
        Command::Space(Box::new(crate::SpaceCommand::Create {
            name: "Studio".into(),
            look: Default::default(),
        })),
    ));
    assert_ne!(
        shell.windows.get(FIRST_WINDOW).unwrap().space,
        shell.windows.get(window).unwrap().space
    );
    let own = active_of(&shell, window).unwrap();
    navigate_and_commit(&mut shell, own, "https://c.test");
    sent.lock().unwrap().clear();
    (shell, sent, second, window, own)
}

#[test]
fn across_spaces_the_middle_opens_the_tabs_own_space() {
    let (mut shell, sent, tab, window, own) = different_spaces();
    let home = shell.windows.get(FIRST_WINDOW).unwrap().space;
    let (x, y) = over_page(&shell, window, 0.5);
    shell.handle(from(window, dropped(tab, x, y)));
    let third = opened(&sent).expect("a new window");
    shell.handle(Command::WindowReady(third));
    assert_eq!(shell.windows.get(third).unwrap().space, home);
    assert_eq!(active_of(&shell, third), Some(tab));
    assert_eq!(active_of(&shell, window), Some(own));
}

#[test]
fn across_spaces_the_edge_splits_in_the_receiving_space() {
    let (mut shell, _sent, tab, window, own) = different_spaces();
    let target = shell.items.get(own).unwrap().placement;
    let (x, y) = over_page(&shell, window, 0.01);
    shell.handle(from(window, dropped(tab, x, y)));
    assert_eq!(split_of(&shell, window), [tab, own]);
    assert_eq!(shell.items.get(tab).unwrap().placement, target);
    assert_eq!(shell.windows.claimed(tab), Some(window));
}

#[test]
fn across_spaces_a_refused_split_returns_only_the_moved_tab() {
    let (mut shell, _sent, tab, window, own) = different_spaces();
    let origin = shell.items.get(tab).unwrap().placement;
    let (x, y) = over_page(&shell, window, 0.01);
    shell.handle(from(window, dropped(tab, x, y)));
    assert_eq!(split_of(&shell, window), [tab, own]);
    shell.handle(refused(tab, FIRST_WINDOW));
    assert_eq!(shell.items.get(tab).unwrap().placement, origin);
    assert_eq!(active_of(&shell, FIRST_WINDOW), Some(tab));
    assert_eq!(active_of(&shell, window), Some(own));
    assert_eq!(shell.windows.claimed(own), Some(window));
    assert!(split_of(&shell, window).is_empty());
}

#[test]
fn across_spaces_an_unheard_window_appends_to_its_list() {
    let (mut shell, sent, tab, window, own) = different_spaces();
    shell.handle(from(
        window,
        Command::DropInto {
            item: tab,
            x: 1.0,
            y: 1.0,
            unheard: true,
        },
    ));
    assert_eq!(tab_ids(&sidebar_of(&sent, window)), [own, tab]);
    assert_eq!(active_of(&shell, window), Some(tab));
}

#[test]
fn across_spaces_a_folder_keeps_its_members_on_drop_and_refusal() {
    let (mut shell, _sent, tab, window, own) = different_spaces();
    let origin = shell.items.get(tab).unwrap().placement;
    let target = shell.items.get(own).unwrap().placement;
    let acting = shell.windows.act_for(FIRST_WINDOW).unwrap();
    let folder = group(&mut shell, vec![tab]);
    shell.windows.restore(acting);
    shell.handle(from(
        FIRST_WINDOW,
        Command::MoveToWindow {
            item: folder,
            window,
            place: Some(Some(own)),
        },
    ));
    for id in [folder, tab] {
        assert_eq!(shell.items.get(id).unwrap().placement, target);
        assert_eq!(shell.windows.claimed(id), Some(window));
    }
    shell.handle(refused(tab, FIRST_WINDOW));
    for id in [folder, tab] {
        assert_eq!(shell.items.get(id).unwrap().placement, origin);
        assert_eq!(shell.windows.claimed(id), Some(FIRST_WINDOW));
    }
    assert_eq!(shell.items.get(tab).unwrap().parent, Some(folder));
}

#[test]
fn across_spaces_a_private_or_foreign_tab_is_refused() {
    for private in [false, true] {
        let (mut shell, sent, _, window, own) = different_spaces();
        let switch = if private {
            Command::Run("window.newPrivate".into())
        } else {
            Command::CreateProfile {
                name: "Work".into(),
                avatar: zephium_core::profiles::ProfileAvatar::initial(ProfileId::from(9)),
                photo: None,
                switch: true,
            }
        };
        shell.handle(from(FIRST_WINDOW, switch));
        let tab = active_of(&shell, FIRST_WINDOW).unwrap();
        assert_ne!(
            shell.windows.get(FIRST_WINDOW).unwrap().profile,
            shell.windows.get(window).unwrap().profile
        );
        for across in [0.01, 0.5] {
            let (x, y) = over_page(&shell, window, across);
            shell.handle(from(window, dropped(tab, x, y)));
        }
        assert!(opened(&sent).is_none());
        assert!(split_of(&shell, window).is_empty());
        assert_eq!(active_of(&shell, window), Some(own));
        assert_eq!(active_of(&shell, FIRST_WINDOW), Some(tab));
    }
}

#[test]
fn a_tab_let_go_in_another_windows_list_takes_the_place_aimed_at() {
    let (mut shell, _engine, _screen, sent, _first, second) = two_tabs();
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();

    shell.handle(from(
        FIRST_WINDOW,
        Command::MoveToWindow {
            item: second,
            window,
            place: Some(Some(own)),
        },
    ));

    assert_eq!(tab_ids(&sidebar_of(&sent, window)), [second, own]);
    assert_eq!(active_of(&shell, window), Some(second));
}

#[test]
fn a_tab_let_go_by_a_pane_edge_of_another_window_splits_it() {
    let (mut shell, engine, screen, sent, first, second) = two_tabs();
    navigate_and_commit(&mut shell, second, "https://b.test");
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();
    navigate_and_commit(&mut shell, own, "https://c.test");

    let (x, y) = over_page(&shell, window, 0.01);
    shell.handle(from(window, dropped(second, x, y)));

    assert_eq!(split_of(&shell, window), [second, own]);
    assert_eq!(tab_ids(&screen.lock().unwrap()), [first]);
    assert_eq!(engine.previews().pop(), Some(None));
}

#[test]
fn a_tab_let_go_over_the_middle_of_a_page_gets_a_window_of_its_own() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    navigate_and_commit(&mut shell, first, "https://a.test");
    let window = new_window(&mut shell, &sent);
    let asked = |sent: &Sent| {
        sent.lock()
            .unwrap()
            .iter()
            .filter(|p| matches!(p, Projection::OpenWindow(_)))
            .count()
    };
    let before = asked(&sent);

    // Over its own page: what the lone tab of a window cannot ask for.
    let (x, y) = over_page(&shell, window, 0.5);
    let own = active_of(&shell, window).unwrap();
    shell.handle(from(window, Command::DropTab { id: own, x, y }));
    assert_eq!(asked(&sent), before);

    // Over another window's page.
    shell.handle(from(window, dropped(second, x, y)));
    assert_eq!(asked(&sent), before + 1);
    let third = opened(&sent).unwrap();
    shell.handle(Command::WindowReady(third));
    assert_eq!(active_of(&shell, third), Some(second));

    // Over its own window's page.
    shell.handle(from(FIRST_WINDOW, Command::Open));
    let (x, y) = over_page(&shell, FIRST_WINDOW, 0.5);
    shell.handle(from(FIRST_WINDOW, Command::DropTab { id: first, x, y }));
    assert_eq!(asked(&sent), before + 2);
}

#[test]
fn a_tab_let_go_before_a_window_answers_is_not_lost() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    navigate_and_commit(&mut shell, first, "https://a.test");
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();

    // Above the page, where the window's lists stand.
    shell.handle(from(
        window,
        Command::DropInto {
            item: second,
            x: 1.0,
            y: 1.0,
            unheard: true,
        },
    ));

    assert_eq!(tab_ids(&sidebar_of(&sent, window)), [own, second]);
}

#[test]
fn a_carried_folder_keeps_the_place_aimed_at_and_splits_nothing() {
    let (mut shell, _engine, _screen, sent, first, second) = two_tabs();
    navigate_and_commit(&mut shell, second, "https://b.test");
    let folder = group(&mut shell, vec![second]);
    let window = new_window(&mut shell, &sent);
    let own = active_of(&shell, window).unwrap();
    navigate_and_commit(&mut shell, own, "https://c.test");

    shell.handle(from(
        FIRST_WINDOW,
        Command::MoveToWindow {
            item: folder,
            window,
            place: Some(Some(own)),
        },
    ));
    let roots = shell.items.roots(today(&shell));
    let at = |id| roots.iter().position(|root| *root == id).unwrap();
    assert!(at(folder) < at(own), "{roots:?} {first}");

    // By a pane's edge, where a tab would split it.
    let (x, y) = over_page(&shell, FIRST_WINDOW, 0.01);
    let before = opened(&sent);
    shell.handle(from(FIRST_WINDOW, dropped(folder, x, y)));
    assert_eq!(split_of(&shell, FIRST_WINDOW), []);
    assert_ne!(opened(&sent), before);
}

fn today(shell: &Shell) -> Placement {
    Placement::Space {
        space: shell.windows.front().unwrap().space,
        section: SpaceSection::Today,
    }
}

#[test]
fn each_window_keeps_its_own_search() {
    let (mut shell, engine, _screen, sent, _first, second) = two_tabs();
    let window = new_window(&mut shell, &sent);
    shell.handle(from(window, Command::Open));
    let theirs = active_of(&shell, window).unwrap();
    let ask = |query: &str| {
        Command::Find(Some(zephium_core::ports::engine::FindRequest {
            query: query.into(),
            forward: true,
        }))
    };
    let ended = |tab: ItemId| {
        let end = format!("find {tab} end");
        engine.calls().contains(&end)
    };

    shell.handle(from(FIRST_WINDOW, ask("one")));
    shell.handle(from(window, ask("two")));
    assert!(!ended(second) && !ended(theirs));
    // Each page still answers, to the window that asked about it.
    let mut answer = |tab: ItemId, query: &str| {
        sent.lock().unwrap().clear();
        shell.handle(Command::Engine(EngineEvent::FindResult {
            id: tab,
            query: query.into(),
            matches: 3,
            active: Some(1),
        }));
        let sent = sent.lock().unwrap();
        sent.iter().any(|projection| match projection {
            Projection::ForWindow { projection, .. } => {
                matches!(**projection, Projection::FindResult(_))
            }
            projection => matches!(projection, Projection::FindResult(_)),
        })
    };
    assert!(answer(second, "one"));
    assert!(answer(theirs, "two"));
}

#[test]
fn a_search_in_the_old_window_cannot_end_the_moved_pages_new_search() {
    let (mut shell, engine, _screen, sent, _, tab) = two_tabs();
    let other = new_window(&mut shell, &sent);
    let search = || {
        Command::Find(Some(zephium_core::ports::engine::FindRequest {
            query: "page".into(),
            forward: true,
        }))
    };
    shell.handle(from(FIRST_WINDOW, search()));
    shell.handle(from(FIRST_WINDOW, to(tab, other)));
    shell.handle(from(other, search()));
    let before = engine.calls().len();
    shell.handle(from(FIRST_WINDOW, Command::Find(None)));
    assert!(!engine.calls()[before..].contains(&format!("find {tab} end")));
    assert_eq!(shell.find_targets.get(&other), Some(&tab));
    shell.handle(from(other, Command::CloseWindow));
    assert!(!shell.find_targets.contains_key(&other));
}

#[test]
fn a_failed_restore_leaves_all_tabs_once_even_if_windows_answer_out_of_order() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let sent = record(&mut shell);
    let main = active_id(&screen);
    let a = new_window(&mut shell, &sent);
    let b = new_window(&mut shell, &sent);
    let left = active_of(&shell, a).unwrap();
    let right = active_of(&shell, b).unwrap();
    for (tab, url) in [
        (main, "https://main.test"),
        (left, "https://left.test"),
        (right, "https://right.test"),
    ] {
        navigate_and_commit(&mut shell, tab, url);
    }
    shell.handle(from(a, Command::SetWindowFrame("left".into())));
    shell.persist();
    let saved = store.saved.lock().unwrap().clone().unwrap();
    assert_eq!(saved.windows.len(), 2);
    for failed_after_ready in [false, true] {
        let store = Arc::new(FakeStore {
            saved: Mutex::new(Some(saved.clone())),
            ..Default::default()
        });
        let (mut shell, _, screen) = setup_with(store.clone());
        let sent = record(&mut shell);
        shell.handle(Command::Bootstrap);
        let ids: Vec<_> = shell.pending_windows.keys().copied().collect();
        let [failed, healthy] = ids[..] else {
            panic!("both windows expected")
        };
        shell.handle(Command::WindowReady(healthy));
        if failed_after_ready {
            shell.handle(Command::WindowReady(failed));
        }
        shell.handle(Command::WindowFailed(failed));
        assert_eq!(shell.windows.len(), 2);
        assert_eq!(shell.windows.front().unwrap().id, FIRST_WINDOW);
        assert_eq!(active_of(&shell, healthy), Some(right));
        assert_eq!(tab_ids(&sidebar_of(&sent, healthy)), [right]);
        let first = tab_ids(&screen.lock().unwrap());
        for tab in [main, left] {
            assert_eq!(first.iter().filter(|&&id| id == tab).count(), 1);
        }
        assert!(!first.contains(&right));
        assert!(!shell.window_frames.contains_key(&failed));
        shell.persist();
        let saved = store.saved.lock().unwrap().clone().unwrap();
        assert_eq!(saved.windows.len(), 1);
        assert_eq!(saved.windows[0].tabs, [right]);
        for tab in [main, left, right] {
            assert_eq!(saved.items.iter().filter(|item| item.id == tab).count(), 1);
        }
    }
}

#[test]
fn every_window_is_written_and_comes_back() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let kept = active_id(&screen);
    let sent = record(&mut shell);
    let window = new_window(&mut shell, &sent);
    let theirs = active_of(&shell, window).unwrap();
    for (tab, url) in [
        (kept, "https://kept.example/"),
        (theirs, "https://theirs.example/"),
    ] {
        navigate_and_commit(&mut shell, tab, url);
    }
    shell.handle(from(window, Command::SetWindowFrame("there".into())));
    shell.persist();
    let saved = store.saved.lock().unwrap().clone().unwrap();
    assert_eq!(saved.windows.len(), 1);
    assert_eq!(saved.windows[0].tabs, [theirs]);
    assert_eq!(saved.windows[0].active, Some(theirs));
    assert_eq!(saved.windows[0].frame.as_deref(), Some("there"));
    assert_eq!(saved.active_item, Some(kept));

    // The next start.
    let store = Arc::new(FakeStore {
        saved: Mutex::new(Some(saved)),
        ..Default::default()
    });
    let (mut shell, _engine, screen) = setup_with(store.clone());
    let sent = record(&mut shell);
    shell.handle(Command::Bootstrap);
    let window = opened(&sent).expect("the other window is asked for");
    assert!(sent.lock().unwrap().iter().any(|projection| matches!(
        projection,
        Projection::PlaceWindow { frame, .. } if frame == "there"
    )));
    // Quitting before it is up does not lose it.
    shell.persist();
    let written = store.saved.lock().unwrap().clone().unwrap();
    assert_eq!(written.windows.len(), 1);

    shell.handle(Command::WindowReady(window));
    assert_eq!(active_of(&shell, window), Some(theirs));
    // The first one keeps its own tab, beside the new one it starts with.
    let first = tab_ids(&screen.lock().unwrap());
    assert!(
        first.contains(&kept) && !first.contains(&theirs),
        "{first:?}"
    );
}
