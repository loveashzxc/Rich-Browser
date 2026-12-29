use super::*;
use zephium_core::page_menu::{PageMenu, PageMenuAction, PageMenuCommand, PageMenuItem};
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
    let emit = std::mem::replace(&mut shell.emit_port, Box::new(|_| {}));
    shell.emit_port = Box::new(move |projection| {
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

fn choose(shell: &mut Shell, id: ItemId, action: zephium_core::page_menu::PageMenuAction) {
    shell.handle(Command::Engine(EngineEvent::PageMenuChosen { id, action }));
}

/// The tab the engine was last sent to `url` in.
fn sent_to(engine: &FakeEngine, url: &str) -> Option<String> {
    let calls = engine.calls();
    let call = calls.iter().rev().find(|call| call.contains(url))?;
    call.split_whitespace().nth(1).map(str::to_owned)
}

fn tab_urls(screen: &Screen) -> Vec<Option<String>> {
    last(screen).tabs.into_iter().map(|tab| tab.url).collect()
}

#[test]
fn a_link_opens_beside_the_page_it_was_on() {
    let (mut shell, engine, screen, id, _) = menus();
    let link = "https://b.example/lakes".to_owned();
    choose(&mut shell, id, PageMenuAction::OpenLinkBeside(link.clone()));
    assert_eq!(active_id(&screen), id, "the page stays in front");
    let tabs = shell.pane_tree().unwrap().tabs();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0], id);
    assert_eq!(sent_to(&engine, &link), Some(tabs[1].to_string()));
}

#[test]
fn a_private_link_leaves_nothing_among_the_regular_tabs() {
    let (mut shell, engine, screen, id, _) = menus();
    let link = "https://b.example/quiet".to_owned();
    let regular = tab_urls(&screen).len();
    choose(
        &mut shell,
        id,
        PageMenuAction::OpenLinkPrivate(link.clone()),
    );
    assert!(shell.private_shown());
    assert_eq!(shell.private_tab_count(), Some(1), "no empty tab is left");
    assert_eq!(
        sent_to(&engine, &link),
        Some(active_id(&screen).to_string())
    );

    shell.handle(Command::Run("window.showRegular".into()));
    assert_eq!(tab_urls(&screen).len(), regular);
    assert!(!tab_urls(&screen).contains(&Some(link.clone())));

    // The window set aside takes the next link in a tab of its own.
    choose(&mut shell, id, PageMenuAction::OpenLinkPrivate(link));
    assert_eq!(shell.private_tab_count(), Some(2));
}

#[test]
fn a_page_cannot_name_an_address_the_browser_refuses() {
    let (mut shell, _, screen, id, _) = menus();
    let before = tab_urls(&screen);
    for url in ["javascript:alert(1)", "file:///c:/secret"] {
        choose(&mut shell, id, PageMenuAction::OpenLinkBeside(url.into()));
        choose(&mut shell, id, PageMenuAction::OpenLinkPrivate(url.into()));
    }
    assert_eq!(tab_urls(&screen), before);
    assert!(!shell.private_shown());
}

#[test]
fn the_selection_is_searched_for_and_never_opened() {
    let (mut shell, engine, screen, id, _) = menus();
    choose(
        &mut shell,
        id,
        PageMenuAction::SearchSelection("b.example".into()),
    );
    let front = active_id(&screen);
    assert_ne!(front, id);
    let search = "https://www.google.com/search?q=b.example";
    assert_eq!(sent_to(&engine, search), Some(front.to_string()));
}

#[test]
fn the_pages_own_rows_act_on_the_page_the_menu_was_on() {
    let (mut shell, engine, _, id, _) = menus();
    choose(&mut shell, id, PageMenuAction::PrintPage);
    choose(&mut shell, id, PageMenuAction::SavePage);
    let calls = engine.calls();
    assert!(calls.contains(&format!("print {id}")), "{calls:?}");
    assert!(calls.contains(&format!("save {id}")), "{calls:?}");

    // A tab no longer in front answers nothing.
    shell.handle(Command::Open);
    let before = engine.calls().len();
    choose(&mut shell, id, PageMenuAction::PrintPage);
    assert_eq!(engine.calls().len(), before);
}

#[test]
fn translation_is_asked_of_the_tab_the_menu_was_on() {
    let (mut shell, _engine, _screen, id, _) = menus();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    shell.emit_port = Box::new(move |projection| {
        if let Projection::UiCommand(command) = projection {
            seen.lock().unwrap().push(command);
        }
    });
    choose(&mut shell, id, PageMenuAction::TranslateSelection(true));
    choose(&mut shell, id, PageMenuAction::TranslateSelection(false));
    choose(&mut shell, id, PageMenuAction::TranslatePage);
    assert_eq!(
        *asked.lock().unwrap(),
        [
            format!("translate.selection:{id}"),
            format!("translate.page:{id}")
        ]
    );
}

#[test]
fn repeats_of_a_page_close_without_the_tab_asked_from() {
    let (mut shell, _, screen, id, _) = menus();
    for page in ["a.example", "b.example", "a.example"] {
        shell.handle(Command::Open);
        navigate_and_commit(&mut shell, active_id(&screen), page);
    }
    shell.handle_operation(Command::TabAction {
        id,
        action: crate::TabAction::CloseRepeats,
    });
    assert_eq!(active_id(&screen), id);
    assert_eq!(
        tab_urls(&screen),
        [
            Some("https://a.example/".into()),
            Some("https://b.example/".into())
        ]
    );
    let again = shell.handle_operation(Command::TabAction {
        id,
        action: crate::TabAction::CloseRepeats,
    });
    assert_eq!(again.outcome, OperationOutcome::NoOp);
}

fn last_shown(engine: &FakeEngine) -> Option<String> {
    engine
        .layout_actives
        .lock()
        .unwrap()
        .last()
        .copied()
        .flatten()
        .map(|id| id.to_string())
}

#[test]
fn a_quick_look_stands_over_its_page_and_closes_or_stays() {
    let (mut shell, engine, screen, id, _) = menus();
    let link = "https://b.example/peek".to_owned();
    let before = tab_urls(&screen).len();
    let look = |shell: &mut Shell| {
        choose(shell, id, PageMenuAction::PreviewLink(link.clone()));
        sent_to(&engine, &link).unwrap()
    };

    let tab = look(&mut shell);
    assert_eq!(active_id(&screen), id, "the page stays in front");
    assert_eq!(
        last_shown(&engine),
        Some(tab.clone()),
        "and the look is shown"
    );
    assert_eq!(tab_urls(&screen).len(), before, "it is in no list");

    // Closing the page under it closes the look, not the page.
    shell.handle(Command::Close(id));
    assert_eq!(tab_urls(&screen).len(), before);
    assert_eq!(active_id(&screen), id);
    assert_eq!(last_shown(&engine), Some(id.to_string()));

    let tab = look(&mut shell);
    let item = ItemId::parse(&tab).unwrap();
    shell.handle(Command::Engine(EngineEvent::ShortcutPressed {
        item,
        command: "preview.close".into(),
    }));
    assert!(shell.items.tab(item).is_none());
    shell.handle(Command::Run("tab.reopen".into()));
    assert!(
        !tab_urls(&screen).contains(&Some(link.clone())),
        "a closed look is not reopened"
    );

    // Switching to it keeps the same live page as a tab.
    let tab = look(&mut shell);
    let item = ItemId::parse(&tab).unwrap();
    shell.handle(Command::Activate(item));
    assert_eq!(active_id(&screen), item);
    assert_eq!(tab_urls(&screen).len(), before + 1);
    assert_eq!(last_shown(&engine), Some(tab));
}

#[test]
fn a_quick_look_ends_with_a_switch_and_refuses_what_is_not_a_page() {
    let (mut shell, engine, screen, id, _) = menus();
    let before = tab_urls(&screen).len();
    for url in [
        "javascript:alert(1)",
        "file:///c:/secret",
        "data:text/html,x",
    ] {
        choose(&mut shell, id, PageMenuAction::PreviewLink(url.into()));
        assert_eq!(tab_urls(&screen).len(), before, "{url}");
    }
    let link = "https://b.example/peek".to_owned();
    choose(&mut shell, id, PageMenuAction::PreviewLink(link.clone()));
    let tab = ItemId::parse(&sent_to(&engine, &link).unwrap()).unwrap();
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id,
        url: "https://c.example/".into(),
    }));
    assert!(shell.items.tab(tab).is_none(), "the look is gone");
    assert!(!tab_urls(&screen).contains(&Some(link.clone())));
}

#[test]
fn a_looks_page_opens_a_clicked_window_as_a_tab_and_is_asked_nothing() {
    let (mut shell, engine, screen, id, _) = menus();
    let link = "https://b.example/peek".to_owned();
    choose(&mut shell, id, PageMenuAction::PreviewLink(link.clone()));
    let tab = ItemId::parse(&sent_to(&engine, &link).unwrap()).unwrap();
    shell.handle(Command::Engine(EngineEvent::ExternalAppRequested {
        id: tab,
        url: "mailto:a@b.example".into(),
        app: Some("Mail".into()),
        user_gesture: true,
        initiator: zephium_core::navigation::AppLinkSource::Page,
    }));
    assert_eq!(shell.items.tab(tab).unwrap().page_request, None);

    // The engine only reports a window a click asked for.
    let target = "https://c.example/".to_owned();
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: tab,
        url: target.clone(),
    }));
    assert!(shell.items.tab(tab).is_none(), "the look gave way");
    assert_eq!(
        sent_to(&engine, &target),
        Some(active_id(&screen).to_string())
    );
}

#[test]
fn a_pictures_text_does_not_push_aside_a_question() {
    use zephium_core::image_text::ImageText;
    let (mut shell, _, _, id, _) = menus();
    let read = || EngineEvent::ImageText {
        id,
        result: ImageText::Empty,
    };
    shell.handle(Command::Engine(EngineEvent::ExternalAppRequested {
        id,
        url: "mailto:a@b.example".into(),
        app: Some("Mail".into()),
        user_gesture: true,
        initiator: zephium_core::navigation::AppLinkSource::Page,
    }));
    let asked = shell.items.tab(id).unwrap().page_request.clone();
    assert!(asked.is_some());
    shell.handle(Command::Engine(read()));
    assert_eq!(shell.items.tab(id).unwrap().page_request, asked);
}

#[test]
fn escape_in_the_page_closes_a_pictures_text_and_nothing_else() {
    use zephium_core::image_text::ImageText;
    let (mut shell, _, _, id, _) = menus();
    let escape = || {
        Command::Engine(EngineEvent::ShortcutPressed {
            item: id,
            command: "card.close".into(),
        })
    };
    shell.handle(Command::Engine(EngineEvent::ExternalAppRequested {
        id,
        url: "mailto:a@b.example".into(),
        app: Some("Mail".into()),
        user_gesture: true,
        initiator: zephium_core::navigation::AppLinkSource::Page,
    }));
    shell.handle(escape());
    assert!(shell.items.tab(id).unwrap().page_request.is_some());
    shell.items.take_page_request(id);
    shell.handle(Command::Engine(EngineEvent::ImageText {
        id,
        result: ImageText::Empty,
    }));
    assert!(shell.items.tab(id).unwrap().page_request.is_some());
    shell.handle(escape());
    assert!(shell.items.tab(id).unwrap().page_request.is_none());
}

#[test]
fn a_look_opens_without_a_picture_when_none_comes() {
    let (mut shell, engine, _, id, _) = menus();
    shell.self_queue = Some(crate::actor::CommandQueue::new());
    let link = "https://b.example/slow".to_owned();
    choose(&mut shell, id, PageMenuAction::PreviewLink(link.clone()));
    assert_eq!(sent_to(&engine, &link), None, "it waits for the picture");

    // Another owner's early wake empties the timer; the look takes it again.
    let queue = crate::actor::CommandQueue::new();
    shell.self_queue = Some(queue.clone());
    let early = std::time::Instant::now();
    shell.expire_pending_look(early);
    assert_eq!(sent_to(&engine, &link), None);
    let wake = queue
        .dormancy_deadline()
        .expect("the deadline is set again");
    assert!(wake <= early + std::time::Duration::from_millis(300));

    let late = std::time::Instant::now() + std::time::Duration::from_secs(1);
    shell.expire_pending_look(late);
    let tab = sent_to(&engine, &link).unwrap();
    assert_eq!(last_shown(&engine), Some(tab));

    // The answer that comes after all changes nothing.
    shell.handle(Command::PreviewBackdrop {
        request: 1,
        bytes: Some(vec![1]),
    });
    assert!(shell.preview.as_ref().unwrap().backdrop.is_none());
}

#[test]
fn a_native_window_from_a_look_takes_its_place_once_it_shows() {
    let (mut shell, engine, screen, id, _) = menus();
    let link = "https://b.example/peek".to_owned();
    choose(&mut shell, id, PageMenuAction::PreviewLink(link.clone()));
    let tab = ItemId::parse(&sent_to(&engine, &link).unwrap()).unwrap();
    let child = ItemId::generate();
    shell.handle(Command::Engine(EngineEvent::NativeTabOpened {
        id: tab,
        child,
        foreground: true,
        adoption: zephium_core::ports::engine::NativeTabAdoption::new(|_| {}),
    }));
    shell.activate_presented_native_tab(child);
    assert_eq!(active_id(&screen), child);
    assert!(shell.items.tab(tab).is_none(), "the look gave way");
}

#[test]
fn full_screen_in_a_look_makes_it_a_tab_first() {
    let (mut shell, engine, screen, id, _) = menus();
    let link = "https://b.example/film".to_owned();
    choose(&mut shell, id, PageMenuAction::PreviewLink(link.clone()));
    let tab = ItemId::parse(&sent_to(&engine, &link).unwrap()).unwrap();
    shell.handle(Command::Engine(EngineEvent::FullscreenChanged {
        id: tab,
        active: true,
    }));
    assert_eq!(active_id(&screen), tab);
    assert!(shell.preview.is_none());
}
