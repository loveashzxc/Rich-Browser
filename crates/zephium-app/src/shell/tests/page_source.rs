use super::*;
use zephium_core::item::{BrowserOwnedTab, TabContent};

fn extracted(id: ItemId, html: &str) -> Command {
    Command::Engine(EngineEvent::HtmlExtracted {
        id,
        html: html.into(),
        truncated: false,
    })
}

fn source_of(shell: &mut Shell, id: ItemId) -> Option<Arc<crate::PageSource>> {
    let (send, receive) = std::sync::mpsc::channel();
    shell.handle(Command::PageSource {
        id,
        done: crate::SourceCompletion::new(move |document| {
            let _ = send.send(document);
        }),
    });
    receive.recv().unwrap()
}

#[test]
fn restored_local_file_stays_in_its_viewer_without_external_links() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, _) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let doc = ItemId::generate();
    shell.handle(Command::LocalDocument {
        id: doc,
        create: Some("test.html".into()),
        done: crate::DocumentScope::new(|scope| assert!(scope.is_some())),
    });
    shell.persist();
    drop(shell);

    let (mut restored, _, screen) = setup_with(store);
    let before = restored.browser_return_revision;
    restored.handle(Command::Bootstrap);
    assert_eq!(active_id(&screen), doc);
    assert_eq!(
        restored.active_browser_page(),
        Some(crate::BrowserPage::LocalFile)
    );
    // A return request switches the visible chrome to Browse even though
    // the local tab remains active in the shell.
    assert_eq!(restored.browser_return_revision, before);
    restored.handle(Command::OpenExternal(Vec::new()));
    assert_eq!(restored.browser_return_revision, before);
    restored.handle(Command::OpenExternal(vec!["https://example.org/".into()]));
    assert_ne!(active_id(&screen), doc);
    assert_eq!(restored.browser_return_revision, before + 1);
}

#[test]
fn a_document_that_launched_the_browser_waits_for_its_window() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    let (send, recv) = std::sync::mpsc::channel();
    let launch = |shell: &mut Shell, id| {
        let send = send.clone();
        shell.handle(Command::LocalDocument {
            id,
            create: Some("test.html".into()),
            done: crate::DocumentScope::new(move |scope| {
                let _ = send.send((id, scope.is_some()));
            }),
        });
    };
    let (first, second) = (ItemId::generate(), ItemId::generate());
    launch(&mut shell, first);
    launch(&mut shell, second);
    assert!(recv.try_recv().is_err(), "a launch document was refused");
    shell.handle(Command::Bootstrap);
    assert_eq!(recv.try_recv(), Ok((first, true)));
    assert_eq!(recv.try_recv(), Ok((second, true)));
    assert_eq!(active_id(&screen), second);
    assert!(shell.items.tab(first).is_some());
    shell.persist();
    drop(shell);

    // Restored tabs, "start with a new tab" included, leave it in front.
    let (mut restored, _, screen) = setup_with(store);
    restored.tab_preferences.start_with_new_tab = true;
    let third = ItemId::generate();
    launch(&mut restored, third);
    for _ in 1..zephium_core::navigation::MAX_EXTERNAL_TARGETS {
        launch(&mut restored, ItemId::generate());
    }
    assert!(recv.try_recv().is_err());
    let late = ItemId::generate();
    launch(&mut restored, late);
    assert_eq!(recv.try_recv(), Ok((late, false)), "the wait is bounded");
    restored.handle(Command::Bootstrap);
    assert_eq!(recv.try_recv(), Ok((third, true)));
    assert_eq!(
        restored.active_browser_page(),
        Some(crate::BrowserPage::LocalFile)
    );
    assert_ne!(active_id(&screen), second);
}

/// The page the chrome shows, as the frame keeps it: a restored Browse chrome
/// drops the page, and only a later command brings one back.
#[derive(Clone, Default)]
struct Frame(Arc<Mutex<Option<String>>>);
impl GeometryChrome for Frame {
    fn position(&self, _: ChromeFrame) -> bool {
        true
    }
}
impl PresentationChrome for Frame {
    fn restore_browser_chrome(
        &self,
        _: zephium_core::ids::WindowId,
        _: u64,
        _: ItemsState,
        _: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        *self.0.lock().unwrap() = None;
        ChromePresentationDispatch::Applied
    }
    fn apply_tab_for_presentation(
        &self,
        _: ChromePresentation,
        _: ChromePresentationCallback,
    ) -> ChromePresentationDispatch {
        ChromePresentationDispatch::Applied
    }
}

#[test]
fn closing_one_document_shows_the_document_that_takes_its_place() {
    let (mut shell, _, _) = setup();
    shell.handle(Command::Bootstrap);
    let frame = Frame::default();
    let (shown, page) = (frame.clone(), || frame.0.lock().unwrap().clone());
    shell.chrome = Arc::new(frame.clone());
    shell.emit_port = Box::new(move |projection| {
        if let Projection::UiCommand(id) = projection {
            *shown.0.lock().unwrap() = Some(id).filter(|id| id != "browser.return");
        }
    });
    let open = |shell: &mut Shell| {
        let id = ItemId::generate();
        shell.handle(Command::LocalDocument {
            id,
            create: Some("test.html".into()),
            done: crate::DocumentScope::new(|scope| assert!(scope.is_some())),
        });
        id
    };
    let first = open(&mut shell);
    let second = open(&mut shell);
    assert_eq!(page().as_deref(), Some("browser.local_file"));
    shell.handle(Command::Close(second));
    assert_eq!(shell.windows.current().unwrap().active, Some(first));
    assert_eq!(page().as_deref(), Some("browser.local_file"));
    open(&mut shell);
    assert_eq!(page().as_deref(), Some("browser.local_file"));
}

#[test]
fn a_document_opened_while_another_closes_is_shown() {
    let (mut shell, _, _) = setup();
    shell.handle(Command::Bootstrap);
    let chrome = Arc::new(AsyncChrome::default());
    shell.chrome = chrome.clone();
    let frame = Arc::new(Mutex::new(None));
    let shown = frame.clone();
    shell.emit_port = Box::new(move |projection| {
        if let Projection::UiCommand(id) = projection {
            *shown.lock().unwrap() = Some(id);
        }
    });
    let open = |shell: &mut Shell| {
        let id = ItemId::generate();
        shell.handle(Command::LocalDocument {
            id,
            create: Some("test.html".into()),
            done: crate::DocumentScope::new(|scope| assert!(scope.is_some())),
        });
        id
    };
    open(&mut shell);
    for applied in [true, false] {
        let closing = open(&mut shell);
        shell.handle(Command::Close(closing));
        let next = open(&mut shell);
        // The frame drops its page only now, after it was told of the new one.
        let (revision, _) = chrome.complete_browser_return(applied);
        *frame.lock().unwrap() = None;
        shell.handle(Command::BrowserChromeRestored { revision, applied });
        assert_eq!(shell.windows.current().unwrap().active, Some(next));
        assert_eq!(frame.lock().unwrap().as_deref(), Some("browser.local_file"));
    }
}

#[test]
fn closing_a_document_retires_its_bookmark_only_once() {
    let (mut shell, _engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let doc = ItemId::generate();
    let (tx, rx) = std::sync::mpsc::channel();
    for create in [true, false] {
        let closed = tx.clone();
        shell.handle(Command::LocalDocument {
            id: doc,
            create: create.then(|| "test.html".into()),
            done: crate::DocumentScope::new(|scope| assert!(scope.is_some()))
                .on_close(move |_, private| closed.send(private).unwrap()),
        });
        assert_eq!(doc, active_id(&screen));
    }
    shell.handle(Command::Close(doc));
    assert!(!rx.try_recv().unwrap());
    assert!(rx.try_recv().is_err());
}

#[test]
fn local_documents_are_scoped_to_the_active_tab_and_have_no_web_address() {
    let (mut shell, _, screen) = setup();
    shell.handle(Command::Bootstrap);
    let web = active_id(&screen);
    let ask = |shell: &mut Shell, id, create: Option<String>| {
        let (send, recv) = std::sync::mpsc::channel();
        shell.handle(Command::LocalDocument {
            id,
            create,
            done: crate::DocumentScope::new(move |result| {
                let _ = send.send(result);
            }),
        });
        recv.recv().unwrap()
    };
    assert!(ask(&mut shell, web, None).is_none());
    let first = ItemId::generate();
    assert!(ask(&mut shell, first, Some("test.html".into())).is_some());
    assert_eq!(active_id(&screen), first);
    assert!(shell.items.tab(first).unwrap().url.is_none());
    assert!(source_of(&mut shell, first).is_none());
    assert!(ask(&mut shell, ItemId::generate(), Some("test.html".into())).is_some());
    assert!(ask(&mut shell, first, None).is_none());
    let result = shell.handle_operation(Command::ShowBrowserPage(Some(
        crate::BrowserPage::LocalFile,
    )));
    assert_eq!(result.outcome, OperationOutcome::Rejected);
}

fn extractions(engine: &FakeEngine) -> usize {
    engine
        .calls()
        .iter()
        .filter(|call| call.starts_with("extract "))
        .count()
}

#[test]
fn the_source_opens_in_a_new_tab_only_once_the_engine_has_read_the_page() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "docs.example/guide?x=1#top");

    let asked = shell.handle_operation(Command::Run("page.viewSource".into()));
    assert_eq!(asked.outcome, OperationOutcome::Deferred);
    assert_eq!(extractions(&engine), 1);
    assert_eq!(active_id(&screen), page, "nothing opens until the answer");

    shell.handle(extracted(page, "<html><body>\n<p>hi</p></body></html>"));

    let tab = active_id(&screen);
    assert_ne!(tab, page);
    let state = shell.items.tab(tab).unwrap();
    assert_eq!(
        state.content,
        TabContent::BrowserOwned(BrowserOwnedTab::Source)
    );
    assert!(state.url.is_none());
    assert_eq!(state.title, "view-source:docs.example/guide");
    assert!(
        shell.items.tab(page).is_some(),
        "the page stays where it was"
    );
    assert_eq!(
        shell.active_browser_page(),
        Some(crate::BrowserPage::Source)
    );

    let document = source_of(&mut shell, tab).expect("the tab's document");
    assert_eq!(document.text, "<html><body>\n<p>hi</p></body></html>");
    assert!(document.url.starts_with("https://docs.example/guide"));
    assert!(!document.truncated);
    // The page's own tab holds no document, and an unknown tab holds none.
    assert!(source_of(&mut shell, page).is_none());
    assert!(source_of(&mut shell, ItemId::generate()).is_none());
}

#[test]
fn an_answer_nobody_asked_for_opens_nothing_and_each_answer_opens_one_tab() {
    let (mut shell, _engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "docs.example");

    shell.handle(extracted(page, "<html></html>"));
    assert_eq!(active_id(&screen), page, "never asked");

    let _ = shell.handle_operation(Command::Run("page.viewSource".into()));
    shell.handle(extracted(ItemId::generate(), "<html>other</html>"));
    assert_eq!(active_id(&screen), page, "another tab's answer is stale");

    shell.handle(extracted(page, "<html>one</html>"));
    let first = active_id(&screen);
    assert_ne!(first, page);
    shell.handle(extracted(page, "<html>again</html>"));
    assert_eq!(
        active_id(&screen),
        first,
        "an answer settles its request once"
    );
}

#[test]
fn only_a_loaded_page_in_front_can_show_its_source() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let blank = active_id(&screen);
    let refused = shell.handle_operation(Command::Run("page.viewSource".into()));
    assert_eq!(refused.outcome, OperationOutcome::NoOp);

    navigate_and_commit(&mut shell, blank, "docs.example");
    shell.handle_operation(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));
    let covered = shell.handle_operation(Command::Run("page.viewSource".into()));
    assert_eq!(covered.outcome, OperationOutcome::NoOp);
    assert_eq!(extractions(&engine), 0);
}

#[test]
fn a_source_tab_cannot_be_asked_to_show_itself_or_be_opened_by_name() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "docs.example");
    let _ = shell.handle_operation(Command::Run("page.viewSource".into()));
    shell.handle(extracted(page, "<html></html>"));
    let tab = active_id(&screen);

    let again = shell.handle_operation(Command::Run("page.viewSource".into()));
    assert_eq!(again.outcome, OperationOutcome::NoOp);
    assert_eq!(extractions(&engine), 1);
    let named = shell.handle_operation(Command::ShowBrowserPage(Some(crate::BrowserPage::Source)));
    assert_eq!(named.outcome, OperationOutcome::Rejected);
    assert_eq!(active_id(&screen), tab);
}

#[test]
fn source_tabs_are_not_saved_with_the_session() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "docs.example");
    let _ = shell.handle_operation(Command::Run("page.viewSource".into()));
    shell.handle(extracted(page, "<html></html>"));
    let tab = active_id(&screen);

    shell.persist();

    let saved = store.saved.lock().unwrap().clone().expect("a session save");
    assert!(saved.items.iter().all(|item| item.id != tab));
    assert!(saved.items.iter().any(|item| item.id == page));
}

#[test]
fn old_documents_are_let_go_so_memory_stays_bounded() {
    let (mut shell, _engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "docs.example");
    let mut tabs = Vec::new();
    for at in 0..30 {
        shell.handle_operation(Command::Activate(page));
        let _ = shell.handle_operation(Command::Run("page.viewSource".into()));
        shell.handle(extracted(page, &format!("<html>{at}</html>")));
        tabs.push(active_id(&screen));
    }
    assert!(source_of(&mut shell, tabs[0]).is_none());
    assert_eq!(
        source_of(&mut shell, *tabs.last().unwrap()).unwrap().text,
        "<html>29</html>"
    );
}

#[test]
fn save_page_goes_to_the_engine_only_for_a_loaded_page_in_front() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    let saves = |engine: &FakeEngine| {
        engine
            .calls()
            .iter()
            .filter(|call| call.starts_with("save "))
            .count()
    };
    // A blank tab has nothing to save.
    let blank = shell.handle_operation(Command::Run("page.save".into()));
    assert_eq!(blank.outcome, OperationOutcome::NoOp);

    navigate_and_commit(&mut shell, page, "docs.example");
    let saved = shell.handle_operation(Command::Run("page.save".into()));
    assert_eq!(saved.outcome, OperationOutcome::Deferred);
    assert_eq!(saves(&engine), 1);

    // Nor does a browser page, or a source tab, hold a page to save.
    shell.handle_operation(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));
    let covered = shell.handle_operation(Command::Run("page.save".into()));
    assert_eq!(covered.outcome, OperationOutcome::NoOp);
    shell.handle_operation(Command::ShowBrowserPage(None));
    let _ = shell.handle_operation(Command::Run("page.viewSource".into()));
    shell.handle(extracted(page, "<html></html>"));
    let source_tab = shell.handle_operation(Command::Run("page.save".into()));
    assert_eq!(source_tab.outcome, OperationOutcome::NoOp);
    assert_eq!(saves(&engine), 1);
}

#[test]
fn autofill_password_asks_the_engine_only_for_the_loaded_page_in_front() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    let asked = |engine: &FakeEngine| -> Vec<String> {
        engine
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("autofill "))
            .collect()
    };
    let run =
        |shell: &mut Shell| shell.handle_operation(Command::Run("page.autofillPassword".into()));

    assert_eq!(run(&mut shell).outcome, OperationOutcome::NoOp);
    navigate_and_commit(&mut shell, page, "login.example");
    assert_eq!(run(&mut shell).outcome, OperationOutcome::Deferred);
    assert_eq!(asked(&engine), [format!("autofill {page}")]);

    // Chrome's own pages are not web pages, and Work is never offered it.
    for covering in [crate::BrowserPage::Settings, crate::BrowserPage::Work] {
        shell.handle_operation(Command::ShowBrowserPage(Some(covering)));
        assert_eq!(run(&mut shell).outcome, OperationOutcome::NoOp);
    }
    shell.handle_operation(Command::ShowBrowserPage(None));
    assert_eq!(asked(&engine).len(), 1);

    // A private window's page gets the system's passwords like any other.
    shell.handle(Command::Run("window.newPrivate".into()));
    let private = active_id(&screen);
    assert!(shell.incognito_profile(shell.windows.current().unwrap().profile));
    navigate_and_commit(&mut shell, private, "login.example");
    assert_eq!(run(&mut shell).outcome, OperationOutcome::Deferred);
    assert_eq!(asked(&engine).last(), Some(&format!("autofill {private}")));
}

#[test]
fn autofill_on_a_page_that_is_not_encrypted_waits_for_the_person() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    shell.handle(Command::SetWindowFocused(true));
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "http://shop.example/login");
    let request = |screen: &Screen| {
        last(screen)
            .tabs
            .into_iter()
            .find(|tab| tab.id == page.to_string())
            .and_then(|tab| tab.page_request)
    };
    shell.handle(Command::Engine(EngineEvent::InsecureAutofillRequested {
        id: page,
    }));
    assert_eq!(
        request(&screen),
        Some(zephium_ipc::PageRequestView::InsecureAutofill {
            host: "shop.example".into()
        })
    );
    let filled = |engine: &FakeEngine| {
        engine
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("autofill-insecure "))
            .count()
    };
    shell.handle(Command::AnswerPageRequest {
        id: page,
        request: shown_serial(&shell, page),
        decision: crate::PageRequestDecision::Dismiss,
    });
    assert_eq!(request(&screen), None);
    assert_eq!(filled(&engine), 0, "cancelling fills nothing");

    shell.handle(Command::Engine(EngineEvent::InsecureAutofillRequested {
        id: page,
    }));
    shell.handle(Command::AnswerPageRequest {
        id: page,
        request: shown_serial(&shell, page),
        decision: crate::PageRequestDecision::Allow,
    });
    assert_eq!(filled(&engine), 1);

    // A tab the person switched away from is never filled, and keeps its
    // question for when it is in front again.
    shell.handle(Command::Engine(EngineEvent::InsecureAutofillRequested {
        id: page,
    }));
    shell.handle(Command::Open);
    shell.handle(Command::AnswerPageRequest {
        id: page,
        request: shown_serial(&shell, page),
        decision: crate::PageRequestDecision::Allow,
    });
    assert_eq!(filled(&engine), 1, "a tab not in front is not filled");
    assert!(request(&screen).is_some());
    shell.handle(Command::Activate(page));

    // Nor while a browser page such as Settings is in front of it.
    let _ = shell.handle_operation(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));
    shell.handle(Command::AnswerPageRequest {
        id: page,
        request: shown_serial(&shell, page),
        decision: crate::PageRequestDecision::Allow,
    });
    assert_eq!(filled(&engine), 1, "a page behind Settings is not filled");
    assert!(request(&screen).is_some());
    let _ = shell.handle_operation(Command::ShowBrowserPage(None));

    shell.handle(Command::AnswerPageRequest {
        id: page,
        request: shown_serial(&shell, page),
        decision: crate::PageRequestDecision::Allow,
    });
    assert_eq!(filled(&engine), 2);
}

#[test]
fn closing_a_source_tab_releases_its_document_immediately() {
    for background in [false, true] {
        let (mut shell, _engine, screen) = setup();
        shell.handle(Command::Bootstrap);
        let page = active_id(&screen);
        navigate_and_commit(&mut shell, page, "docs.example");
        shell.handle(Command::Run("page.viewSource".into()));
        shell.handle(extracted(page, "<html>held only by the source tab</html>"));
        let tab = active_id(&screen);
        let document = Arc::downgrade(&source_of(&mut shell, tab).unwrap());
        if background {
            shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
                name: "Other space".into(),
                look: Default::default(),
            })));
            assert!(!shell.item_in_focused_scope(tab));
            shell.close_in_any_space(tab);
        } else {
            shell.handle(Command::Close(tab));
        }
        assert!(shell.items.tab(tab).is_none());
        assert!(
            document.upgrade().is_none(),
            "closed source document is released"
        );
    }
}

#[test]
fn removing_a_profile_releases_only_its_source_documents() {
    let (mut shell, _engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "docs.example");
    shell.handle(Command::Run("page.viewSource".into()));
    shell.handle(extracted(page, "<html>persistent</html>"));
    let persistent = active_id(&screen);
    let kept = Arc::downgrade(&source_of(&mut shell, persistent).unwrap());

    shell.handle(Command::Run("window.newPrivate".into()));
    let page = active_id(&screen);
    navigate_and_commit(&mut shell, page, "private.example");
    shell.handle(Command::Run("page.viewSource".into()));
    shell.handle(extracted(page, "<html>private</html>"));
    let tab = active_id(&screen);
    let released = Arc::downgrade(&source_of(&mut shell, tab).unwrap());
    shell.end_private_session();

    assert!(shell.items.tab(tab).is_none());
    assert!(released.upgrade().is_none());
    assert!(
        kept.upgrade().is_some(),
        "another profile keeps its document"
    );
}

#[test]
fn file_tabs_show_their_names_and_save_none_of_them() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, _) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let open = |shell: &mut Shell, name: &str| {
        let id = ItemId::generate();
        shell.handle(Command::LocalDocument {
            id,
            create: Some(name.into()),
            done: crate::DocumentScope::new(|scope| assert!(scope.is_some())),
        });
        id
    };
    let shown = |shell: &Shell, id: ItemId| {
        let tab = shell.items.tab(id).unwrap();
        shell.generic_tab_view(id, tab, None).title
    };
    let plan = open(&mut shell, "Смета-тайная.html");
    let photo = open(&mut shell, "gpj.\u{202e}secret-photo.png");
    assert_eq!(shown(&shell, plan), "Смета-тайная.html");
    assert_eq!(shown(&shell, photo), "gpj.secret-photo.png");
    assert!(shell
        .announced_windows
        .borrow()
        .iter()
        .any(|window| window.title == "gpj.secret-photo.png"));

    let profile = shell.windows.current().unwrap().profile;
    let metadata = shell.tab_metadata(profile, &[plan, photo]);
    assert!(metadata.iter().all(|tab| tab.title == "📄"));

    shell.handle(Command::Close(photo));
    assert_eq!(shell.sources.names.len(), 1, "a closed tab keeps no name");
    shell.persist();
    let saved = store.saved.lock().unwrap().clone().unwrap();
    // The account's copy is made from this same state.
    let kept = serde_json::to_string(&saved).unwrap();
    assert!(kept.contains("local_file"));
    assert!(!kept.contains("тайная") && !kept.contains("secret"));
    drop(shell);

    // A tab of an earlier run is named before anyone opens it, by the desktop's
    // own record of its path, and only where that record belongs.
    let (mut restored, _, _) = setup_with(store);
    restored.handle(Command::Bootstrap);
    assert_eq!(shown(&restored, plan), "📄");
    let name = |profile| Command::NameDocuments(vec![(profile, plan, "Смета-тайная.html".into())]);
    restored.handle(name(ProfileId::generate()));
    assert_eq!(shown(&restored, plan), "📄");
    restored.handle(name(profile));
    assert_eq!(shown(&restored, plan), "Смета-тайная.html");
}
