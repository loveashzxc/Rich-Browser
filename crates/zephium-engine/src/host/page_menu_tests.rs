use super::*;

/// Records what a native request was told, in order.
#[derive(Clone, Default)]
struct Recorded(Rc<RefCell<Vec<String>>>);

impl NativeMenu for Recorded {
    fn select(&self, command: i32) {
        self.0.borrow_mut().push(format!("select {command}"));
    }
    fn complete(&self) {
        self.0.borrow_mut().push("complete".into());
    }
}

impl Recorded {
    fn told(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

fn navigation() -> NavigationEpochTracker {
    let navigation = NavigationEpochTracker::new();
    navigation.begin("https://fixture.example/").unwrap();
    navigation
}

fn pending(
    request: u32,
    navigation: &NavigationEpochTracker,
    told: &Recorded,
) -> Pending<Recorded> {
    let choice = |command, saves| Some(Choice::Native { command, saves });
    Pending {
        request,
        activity: navigation.activity_snapshot().unwrap(),
        choices: vec![
            choice(41, false),
            None,
            choice(43, true),
            Some(Choice::Own(PageMenuAction::PrintPage)),
        ],
        menu: Held(Some(told.clone())),
    }
}

#[test]
fn only_the_open_requests_own_row_is_taken_and_only_once() {
    let navigation = navigation();
    let told = Recorded::default();
    let table = PageMenuTable::default();
    table.open(pending(7, &navigation, &told));
    let current = |activity| navigation.matches_activity(activity);

    assert!(table.choose(6, 0, current).is_none());
    assert!(told.told().is_empty(), "a foreign number leaves it open");
    assert_eq!(table.request(), Some(7));

    let (choice, taken) = table.choose(7, 2, current).unwrap();
    let Choice::Native { command, saves } = choice else {
        panic!("the runtime's own command");
    };
    assert!(saves);
    taken.menu.finish(command);
    assert_eq!(told.told(), ["select 43", "complete"]);

    assert!(table.choose(7, 2, current).is_none());
    assert_eq!(told.told().len(), 2, "a repeated number does nothing");
}

#[test]
fn a_row_that_was_not_offered_ends_the_menu_without_a_choice() {
    let navigation = navigation();
    for row in [1, 4, u32::MAX] {
        let told = Recorded::default();
        let table = PageMenuTable::default();
        table.open(pending(1, &navigation, &told));
        let current = |activity| navigation.matches_activity(activity);
        assert!(table.choose(1, row, current).is_none());
        assert_eq!(told.told(), ["complete"]);
        assert_eq!(table.request(), None);
    }
}

#[test]
fn a_row_of_the_browsers_own_ends_the_request_without_a_command() {
    let navigation = navigation();
    let told = Recorded::default();
    let table = PageMenuTable::default();
    table.open(pending(1, &navigation, &told));
    let (choice, taken) = table
        .choose(1, 3, |activity| navigation.matches_activity(activity))
        .unwrap();
    assert_eq!(choice, Choice::Own(PageMenuAction::PrintPage));
    drop(taken);
    assert_eq!(told.told(), ["complete"]);
}

#[test]
fn a_choice_for_a_replaced_document_ends_the_menu_without_one() {
    let navigation = navigation();
    let told = Recorded::default();
    let table = PageMenuTable::default();
    table.open(pending(1, &navigation, &told));
    navigation.begin("https://fixture.example/next").unwrap();
    let current = |activity| navigation.matches_activity(activity);
    assert!(table.choose(1, 0, current).is_none());
    assert_eq!(told.told(), ["complete"]);
}

#[test]
fn every_other_ending_completes_exactly_once() {
    let navigation = navigation();
    let table = PageMenuTable::default();

    // A newer menu on the same view replaces the older one.
    let (first, second) = (Recorded::default(), Recorded::default());
    table.open(pending(1, &navigation, &first));
    table.open(pending(2, &navigation, &second));
    assert_eq!(first.told(), ["complete"]);

    // A timeout names the request it was set for, never a later one.
    assert!(table.take(Some(1)).is_none());
    drop(table.take(Some(2)));
    assert_eq!(second.told(), ["complete"]);

    // Navigation and a closing tab take whatever is open.
    let third = Recorded::default();
    table.open(pending(3, &navigation, &third));
    drop(table.take(None));
    assert_eq!(third.told(), ["complete"]);

    // A view torn down with its menu open.
    let fourth = Recorded::default();
    table.open(pending(4, &navigation, &fourth));
    drop(table);
    assert_eq!(fourth.told(), ["complete"]);
}

#[test]
fn chrome_shows_a_menu_only_while_ready_and_in_view() {
    let host = PageMenuHost::default();
    assert!(
        !host.can_show(),
        "the runtime's own menu until chrome says so"
    );
    host.set_ready(true);
    assert!(host.can_show());
    host.set_fullscreen(true);
    assert!(!host.can_show());
    host.set_fullscreen(false);
    assert!(host.can_show());
}

#[test]
fn a_dismissed_menu_takes_back_the_right_to_save() {
    let navigation = navigation();
    let save = ResourceSave::default();
    save.admit_for_test(navigation.activity_snapshot().unwrap());
    save.revoke();
    assert!(!save.authorize(&navigation, true));
}
