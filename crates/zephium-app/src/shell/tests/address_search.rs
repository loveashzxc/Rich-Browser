//! Searching from the address field: over a page as well as over a blank tab,
//! and never in place of New Tab's or the launcher's own search.

use super::*;
use zephium_ipc::SearchContext;

type Seen = Arc<Mutex<Vec<SearchResults>>>;

fn browser(store: Arc<FakeStore>) -> (Shell, Arc<FakeEngine>, Seen) {
    let seen: Seen = Arc::default();
    let sink = seen.clone();
    let engine = Arc::new(FakeEngine::default());
    let mut shell = Shell::new(
        engine.clone(),
        store,
        Arc::new(FakeChrome),
        Box::new(move |projection| {
            if let Projection::Search(results) = projection {
                sink.lock().unwrap().push(results);
            }
        }),
    );
    shell.disable_native_notification_source_for_test();
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    (shell, engine, seen)
}

fn active(shell: &Shell) -> ItemId {
    shell.windows.focused().unwrap().active.unwrap()
}

fn visit(shell: &mut Shell, address: &str) -> ItemId {
    let id = active(shell);
    shell.handle(Command::Navigate {
        id,
        input: address.into(),
    });
    commit_url(shell, id, address);
    assert!(shell.items.tab(id).unwrap().url.is_some());
    id
}

fn context(shell: &Shell, session_id: String, request: &str) -> SearchContext {
    let window = shell.windows.focused().unwrap();
    SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id,
        request_id: request.into(),
    }
}

fn address(shell: &Shell, nonce: u64) -> SearchContext {
    let id = active(shell).to_string();
    context(
        shell,
        SearchContext::address_session(Some(&id), nonce),
        "request-1",
    )
}

fn search(shell: &mut Shell, query: &str, context: &SearchContext) {
    shell.handle(Command::SearchScoped {
        query: query.into(),
        context: Box::new(context.clone()),
    });
}

fn answers(seen: &Seen) -> usize {
    seen.lock().unwrap().len()
}

fn latest(seen: &Seen) -> SearchResults {
    seen.lock().unwrap().last().unwrap().clone()
}

fn run(shell: &mut Shell, context: SearchContext, action: SearchAction) -> OperationOutcome {
    shell
        .operation_run_search_action(context, action, false, None)
        .outcome
}

#[test]
fn it_answers_over_a_page_and_over_a_blank_tab() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let blank = address(&shell, 1);
    search(&mut shell, "rust", &blank);
    assert_eq!(latest(&seen).context, Some(blank));

    visit(&mut shell, "https://one.example/");
    let over_page = address(&shell, 2);
    search(&mut shell, "rust", &over_page);
    let answer = latest(&seen);
    assert_eq!(answer.context, Some(over_page));
    assert_eq!(answer.results[0].kind, "search");
}

#[test]
fn it_offers_places_only_and_not_the_tab_it_stands_over() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let first = visit(&mut shell, "https://one.example/");
    shell.handle(Command::Open);
    let second = visit(&mut shell, "https://two.example/");
    let current = address(&shell, 1);
    search(&mut shell, "example", &current);
    let tabs: Vec<_> = latest(&seen)
        .results
        .into_iter()
        .filter_map(|result| match result.action {
            SearchAction::ActivateTab { id } => Some(id),
            _ => None,
        })
        .collect();
    assert!(tabs.contains(&first.to_string()));
    assert!(!tabs.contains(&second.to_string()));

    search(&mut shell, "reload", &current);
    assert!(latest(&seen)
        .results
        .iter()
        .all(|result| result.kind != "command"));
    // A note is no address, whoever says it is a result.
    shell.handle(Command::SearchAdditional {
        context: Box::new(current),
        query: "reload".into(),
        results: vec![SearchResult {
            kind: "note".into(),
            title: "Reload".into(),
            detail: "Note".into(),
            icon: None,
            action: SearchAction::OpenNote {
                id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
            },
        }],
    });
    assert!(latest(&seen)
        .results
        .iter()
        .all(|result| result.kind != "note"));
}

#[test]
fn a_foreign_tab_profile_space_or_window_is_refused() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let first = visit(&mut shell, "https://one.example/");
    shell.handle(Command::Open);
    visit(&mut shell, "https://two.example/");
    let good = address(&shell, 1);
    let before = answers(&seen);
    for foreign in [
        SearchContext {
            session_id: SearchContext::address_session(Some(&first.to_string()), 1),
            ..good.clone()
        },
        SearchContext {
            session_id: SearchContext::address_session(None, 1),
            ..good.clone()
        },
        SearchContext {
            session_id: "address:".into(),
            ..good.clone()
        },
        SearchContext {
            session_id: format!("address:{}", active(&shell)),
            ..good.clone()
        },
        SearchContext {
            session_id: format!("address:{}:next", active(&shell)),
            ..good.clone()
        },
        SearchContext {
            profile_id: ProfileId::from(77).to_string(),
            ..good.clone()
        },
        SearchContext {
            space_id: SpaceId::from(77).to_string(),
            ..good.clone()
        },
        SearchContext {
            window_id: "77".into(),
            ..good.clone()
        },
    ] {
        search(&mut shell, "example", &foreign);
        assert_eq!(answers(&seen), before, "{foreign:?}");
        let action = SearchAction::ActivateTab {
            id: first.to_string(),
        };
        assert_eq!(run(&mut shell, foreign, action), OperationOutcome::Rejected);
    }
    search(&mut shell, "example", &good);
    assert!(answers(&seen) > before);
}

#[test]
fn a_chosen_address_opens_where_enter_takes_it() {
    let (mut shell, engine, seen) = browser(Arc::default());
    let id = visit(&mut shell, "https://one.example/");
    let calls = engine.calls().len();
    let views = shell.items.view_ids().len();
    let current = address(&shell, 1);
    search(&mut shell, "two.example", &current);
    let action = latest(&seen).results[0].action.clone();
    assert!(matches!(&action, SearchAction::OpenUrl { .. }));
    assert_ne!(
        run(&mut shell, current.clone(), action.clone()),
        OperationOutcome::Rejected
    );
    assert_eq!(active(&shell), id);
    assert_eq!(shell.items.view_ids().len(), views);
    assert!(engine.calls()[calls..]
        .iter()
        .any(|call| call.contains(&id.to_string()) && call.contains("two.example")));
    // The same row does not run twice.
    assert_eq!(run(&mut shell, current, action), OperationOutcome::Rejected);
}

#[test]
fn an_open_tab_is_switched_to() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let first = visit(&mut shell, "https://one.example/");
    shell.handle(Command::Open);
    visit(&mut shell, "https://two.example/");
    let current = address(&shell, 1);
    search(&mut shell, "one.example", &current);
    let action = latest(&seen)
        .results
        .into_iter()
        .map(|result| result.action)
        .find(|action| matches!(action, SearchAction::ActivateTab { .. }))
        .expect("the open tab is offered");
    assert_ne!(run(&mut shell, current, action), OperationOutcome::Rejected);
    assert_eq!(active(&shell), first);
}

#[test]
fn leaving_the_tab_or_navigating_it_retires_the_search() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let first = visit(&mut shell, "https://one.example/");
    let current = address(&shell, 1);
    search(&mut shell, "two.example", &current);
    let action = latest(&seen).results[0].action.clone();
    shell.handle(Command::Navigate {
        id: first,
        input: "https://three.example/".into(),
    });
    assert_eq!(
        run(&mut shell, current, action.clone()),
        OperationOutcome::Rejected
    );

    let current = address(&shell, 2);
    search(&mut shell, "two.example", &current);
    shell.handle(Command::Open);
    assert_eq!(
        run(&mut shell, current.clone(), action),
        OperationOutcome::Rejected
    );
    let before = answers(&seen);
    shell.handle(Command::SearchAdditional {
        context: Box::new(current),
        query: "two.example".into(),
        results: Vec::new(),
    });
    assert_eq!(answers(&seen), before);
}

#[test]
fn new_tab_the_launcher_and_the_field_keep_to_their_own_results() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let id = active(&shell);
    let newtab = context(&shell, format!("newtab:{id}:1"), "request-1");
    let field = address(&shell, 2);
    search(&mut shell, "one.example", &newtab);
    let action = latest(&seen).results[0].action.clone();
    search(&mut shell, "one.example", &field);

    // New Tab's row is not taken for the field's, and its late goodbye does
    // not end the search that followed it.
    assert_eq!(
        run(&mut shell, newtab.clone(), action.clone()),
        OperationOutcome::Rejected
    );
    shell.handle(Command::CancelSearch {
        session_id: newtab.session_id.clone(),
    });
    let before = answers(&seen);
    shell.handle(Command::SearchAdditional {
        context: Box::new(newtab),
        query: "one.example".into(),
        results: Vec::new(),
    });
    assert_eq!(answers(&seen), before);
    shell.search_supplementary_finished(field.clone(), "one.example".into());
    assert_eq!(latest(&seen).context, Some(field.clone()));

    let panel = context(&shell, "panel-session".into(), "request-1");
    search(&mut shell, "one.example", &panel);
    assert_eq!(
        run(&mut shell, field.clone(), action),
        OperationOutcome::Rejected
    );
    shell.handle(Command::CancelSearch {
        session_id: field.session_id,
    });
    assert_eq!(shell.search.context, Some(panel));
}

#[test]
fn new_tab_is_still_refused_over_a_page() {
    let (mut shell, _engine, seen) = browser(Arc::default());
    let id = visit(&mut shell, "https://one.example/");
    let newtab = context(&shell, format!("newtab:{id}:1"), "request-1");
    let before = answers(&seen);
    search(&mut shell, "example", &newtab);
    assert_eq!(answers(&seen), before);
    assert!(shell.search.context.is_none());

    shell.handle(Command::Open);
    let id = active(&shell);
    let newtab = context(&shell, format!("newtab:{id}:2"), "request-1");
    shell.handle(Command::ShowBrowserPage(Some(crate::BrowserPage::History)));
    search(&mut shell, "example", &newtab);
    assert_eq!(answers(&seen), before);
}

#[test]
fn a_private_window_searches_itself_and_keeps_nothing() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, seen) = browser(store.clone());
    let public = visit(&mut shell, "https://public.example/");
    let outside = address(&shell, 1);
    search(&mut shell, "seen", &outside);
    let action = latest(&seen).results[0].action.clone();
    run(&mut shell, outside, action);
    assert_eq!(store.recorded_searches.lock().unwrap().len(), 1);

    assert_eq!(active(&shell), public);
    let outside = address(&shell, 1);
    shell.handle(Command::Run("window.newPrivate".into()));
    assert!(shell.incognito_profile(shell.windows.focused().unwrap().profile));

    let before = answers(&seen);
    search(&mut shell, "example", &outside);
    assert_eq!(answers(&seen), before);

    let inside = address(&shell, 2);
    search(&mut shell, "example", &inside);
    let answer = latest(&seen);
    assert_eq!(answer.context, Some(inside.clone()));
    assert_eq!(answer.results[0].kind, "search");
    assert!(answer.results.iter().all(|result| result.kind != "tab"));
    assert_ne!(
        run(&mut shell, inside, answer.results[0].action.clone()),
        OperationOutcome::Rejected
    );
    assert_eq!(store.recorded_searches.lock().unwrap().len(), 1);
}
