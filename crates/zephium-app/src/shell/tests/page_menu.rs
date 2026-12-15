use super::*;
use zephium_core::page_menu::{PageMenu, PageMenuCommand, PageMenuItem};
use zephium_ipc::PageMenuCommandView;

type Shown = Arc<Mutex<Vec<Option<zephium_ipc::PageMenuView>>>>;

/// A shell with a page in front, and every menu it told chrome about.
fn menus() -> (Shell, Arc<FakeEngine>, Screen, ItemId, Shown) {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let id = active_id(&screen);
    navigate_and_commit(&mut shell, id, "a.example");
    let shown = Shown::default();
    let seen = shown.clone();
    let emit = std::mem::replace(&mut shell.emit, Box::new(|_| {}));
    shell.emit = Box::new(move |projection| {
        if let Projection::PageMenu(menu) = &projection {
            seen.lock().unwrap().push(menu.clone());
        }
        emit(projection);
    });
    (shell, engine, screen, id, shown)
}

fn ask(shell: &mut Shell, id: ItemId, request: u32) {
    let item = |command, selectable| PageMenuItem {
        command,
        parent: None,
        label: None,
        checked: None,
        selectable,
    };
    shell.handle(Command::Engine(EngineEvent::PageMenuRequested {
        id,
        menu: PageMenu {
            request,
            x: 40.0,
            y: 90.0,
            items: vec![
                item(PageMenuCommand::SaveImage, true),
                item(PageMenuCommand::Reload, true),
            ],
        },
    }));
}

fn answer(shell: &mut Shell, request: u32, choice: Option<u32>) {
    shell.handle(Command::AnswerPageMenu {
        request,
        choice,
        refocus: true,
    });
}

fn answers(engine: &FakeEngine) -> Vec<String> {
    engine
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("page-menu "))
        .collect()
}

#[test]
fn a_page_menu_is_answered_once_by_its_own_number() {
    let (mut shell, engine, _, id, shown) = menus();
    ask(&mut shell, id, 4);
    let menu = shown.lock().unwrap().last().cloned().flatten().unwrap();
    assert_eq!((menu.request, menu.x, menu.y), (4, 40.0, 90.0));
    assert_eq!(menu.items[0].command, PageMenuCommandView::SaveImage);

    answer(&mut shell, 3, Some(0));
    assert!(answers(&engine).is_empty(), "a foreign number goes nowhere");
    answer(&mut shell, 4, Some(1));
    assert_eq!(answers(&engine), [format!("page-menu {id} 4 Some(1) true")]);
    assert_eq!(shown.lock().unwrap().last(), Some(&None));
    answer(&mut shell, 4, Some(1));
    assert_eq!(answers(&engine).len(), 1, "and neither does a repeated one");
}

#[test]
fn the_engines_own_ending_takes_only_its_menu_down() {
    let (mut shell, engine, _, id, shown) = menus();
    ask(&mut shell, id, 4);
    let ended = |request| Command::Engine(EngineEvent::PageMenuEnded { id, request });
    shell.handle(ended(3));
    assert!(shown.lock().unwrap().last().unwrap().is_some());
    shell.handle(ended(4));
    assert_eq!(shown.lock().unwrap().last(), Some(&None));
    answer(&mut shell, 4, Some(0));
    assert!(
        answers(&engine).is_empty(),
        "a stale choice never leaves the shell"
    );
}

#[test]
fn leaving_or_losing_the_tab_takes_its_menu_down() {
    let closed = |id| Command::Close(id);
    let crashed = |id| Command::Engine(EngineEvent::Crashed { id });
    let opened = |_| Command::Open;
    let hidden = |_| Command::SetWindowVisible(false);
    let modal = |_| Command::SetChromeModal(true);
    let page = |_| Command::ShowBrowserPage(Some(crate::BrowserPage::Settings));
    let leaving: [(&str, &dyn Fn(ItemId) -> Command); 6] = [
        ("close", &closed),
        ("crash", &crashed),
        ("another tab", &opened),
        ("hidden window", &hidden),
        ("dialog", &modal),
        ("settings", &page),
    ];
    for (name, leave) in leaving {
        let (mut shell, engine, _, id, shown) = menus();
        ask(&mut shell, id, 9);
        shell.handle(leave(id));
        assert_eq!(shown.lock().unwrap().last(), Some(&None), "{name}");
        assert_eq!(shell.page_menu, None, "{name}");
        answer(&mut shell, 9, Some(0));
        assert!(
            answers(&engine).iter().all(|call| call.contains(" None ")),
            "{name}: nothing is chosen afterwards"
        );
    }
}

#[test]
fn another_profile_takes_the_menu_down() {
    let (mut shell, engine, _, id, shown) = menus();
    ask(&mut shell, id, 9);
    shell.handle(Command::CreateProfile {
        name: "Other".into(),
        avatar: zephium_core::profiles::ProfileAvatar::initial(
            zephium_core::ids::ProfileId::generate(),
        ),
        photo: None,
        switch: false,
    });
    let other = shell
        .profiles
        .iter()
        .map(|profile| profile.id)
        .find(|profile| Some(*profile) != shell.profile_of_item(id))
        .unwrap();
    shell.handle(Command::SwitchProfile(other));
    assert_eq!(shown.lock().unwrap().last(), Some(&None));
    assert_eq!(answers(&engine), [format!("page-menu {id} 9 None false")]);
}

#[test]
fn a_tab_that_is_not_in_front_opens_no_menu() {
    let (mut shell, engine, screen, id, shown) = menus();
    shell.handle(Command::Open);
    assert_ne!(active_id(&screen), id);
    ask(&mut shell, id, 2);
    assert!(shown.lock().unwrap().is_empty());
    assert_eq!(answers(&engine), [format!("page-menu {id} 2 None false")]);
}

#[test]
fn chrome_that_cannot_draw_the_menu_hands_it_back_to_the_engine() {
    let (mut shell, engine, _, id, shown) = menus();
    shell.handle(Command::SetPageMenuHost(true));
    ask(&mut shell, id, 5);
    shell.handle(Command::SetPageMenuHost(false));
    assert_eq!(shown.lock().unwrap().last(), Some(&None));
    assert!(engine.calls().contains(&"page-menu-host false".to_owned()));
}
