use super::*;

use zephium_core::media::MediaSnapshot;
use zephium_ipc::{MediaPlayerAction, MediaPlayerView};

fn ready() -> (Shell, Arc<FakeEngine>, Screen, ItemId) {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let item = active_id(&screen);
    navigate_and_commit(&mut shell, item, "https://www.music.example/");
    (shell, engine, screen, item)
}

/// A second tab in front, leaving `item` playing behind it.
fn behind(shell: &mut Shell, screen: &Screen) -> ItemId {
    shell.handle(Command::Open);
    let front = active_id(screen);
    navigate_and_commit(shell, front, "https://other.example/");
    front
}

fn media(item: &str, playing: bool) -> MediaSnapshot {
    MediaSnapshot {
        title: String::new(),
        artist: String::new(),
        duration: Some(200.0),
        position: 30.0,
        rate: 1.0,
        playing,
        waiting: false,
        ended: false,
        can_pip: true,
        in_pip: false,
        item: item.into(),
    }
}

fn report(shell: &mut Shell, id: ItemId, media: Option<MediaSnapshot>) {
    shell.handle(Command::Engine(EngineEvent::MediaChanged {
        id,
        media: media.map(Box::new),
    }));
}

fn player(shell: &Shell) -> Option<MediaPlayerView> {
    shell
        .presentation
        .last_media_player
        .borrow()
        .get(&FIRST_WINDOW)
        .cloned()
        .flatten()
}

fn watches(engine: &FakeEngine, id: ItemId) -> usize {
    let call = format!("media watch {id}");
    engine.calls().iter().filter(|c| **c == call).count()
}

#[test]
fn a_tab_is_watched_when_it_starts_making_sound_and_not_on_every_sound() {
    let (mut shell, engine, _screen, item) = ready();
    assert_eq!(watches(&engine, item), 0);
    shell.handle(Command::Engine(EngineEvent::AudioChanged {
        id: item,
        audible: true,
    }));
    assert_eq!(watches(&engine, item), 1);
    shell.handle(Command::Engine(EngineEvent::AudioChanged {
        id: item,
        audible: false,
    }));
    shell.handle(Command::Engine(EngineEvent::AudioChanged {
        id: item,
        audible: true,
    }));
    assert_eq!(watches(&engine, item), 1);
}

#[test]
fn the_player_shows_a_tab_playing_behind_and_hides_when_it_comes_to_front() {
    let (mut shell, _engine, screen, item) = ready();
    report(&mut shell, item, Some(media("1", true)));
    assert_eq!(player(&shell), None, "the playing tab is in front");
    let front = behind(&mut shell, &screen);
    let shown = player(&shell).expect("a player for the tab behind");
    assert_eq!(shown.tab_id, item.to_string());
    assert_eq!(shown.artist, "music.example");
    assert!(shown.playing && shown.can_pip && shown.can_mute && !shown.muted);
    assert_eq!(shown.duration, Some(200.0));
    shell.handle(Command::Activate(item));
    assert_eq!(player(&shell), None);
    shell.handle(Command::Activate(front));
    assert!(player(&shell).is_some());
}

#[test]
fn the_player_follows_its_page_and_goes_when_the_media_or_the_tab_does() {
    let (mut shell, _engine, screen, item) = ready();
    report(&mut shell, item, Some(media("1", true)));
    behind(&mut shell, &screen);
    report(&mut shell, item, Some(media("1", false)));
    assert!(!player(&shell).unwrap().playing, "paused keeps the player");
    let mut ended = media("1", false);
    ended.ended = true;
    report(&mut shell, item, Some(ended));
    assert_eq!(player(&shell), None);
    report(&mut shell, item, Some(media("1", true)));
    assert!(player(&shell).is_some());
    report(&mut shell, item, None);
    assert_eq!(player(&shell), None);
    report(&mut shell, item, Some(media("1", true)));
    shell.handle(Command::Close(item));
    assert_eq!(player(&shell), None);
}

#[test]
fn closing_the_player_holds_until_the_tab_plays_something_else() {
    let (mut shell, _engine, screen, item) = ready();
    report(&mut shell, item, Some(media("1", true)));
    behind(&mut shell, &screen);
    let closed = shell.operation_media_player(item, MediaPlayerAction::Close);
    assert_eq!(closed.outcome, OperationOutcome::Applied);
    assert_eq!(player(&shell), None);
    report(&mut shell, item, Some(media("1", false)));
    report(&mut shell, item, Some(media("1", true)));
    assert_eq!(player(&shell), None);
    report(&mut shell, item, Some(media("2", true)));
    assert!(player(&shell).is_some());
}

#[test]
fn the_player_acts_only_on_the_tab_it_shows() {
    let (mut shell, engine, screen, item) = ready();
    report(&mut shell, item, Some(media("1", true)));
    let front = behind(&mut shell, &screen);
    let pause = shell.operation_media_player(front, MediaPlayerAction::Pause);
    assert_eq!(pause.outcome, OperationOutcome::Rejected);
    for (action, call) in [
        (MediaPlayerAction::Pause, "Pause"),
        (MediaPlayerAction::Play, "Play"),
        (MediaPlayerAction::Seek { seconds: 12.0 }, "Seek(12.0)"),
    ] {
        let done = shell.operation_media_player(item, action);
        assert_eq!(done.outcome, OperationOutcome::Applied, "{call}");
        assert!(
            engine.calls().contains(&format!("media {item} {call}")),
            "{call}"
        );
    }
    let out = shell.operation_media_player(item, MediaPlayerAction::PictureInPicture);
    assert_eq!(out.outcome, OperationOutcome::Applied);
    assert!(engine
        .calls()
        .contains(&format!("video-open {item} false None")));
    let wild = shell.operation_media_player(item, MediaPlayerAction::Seek { seconds: f64::NAN });
    assert_eq!(wild.outcome, OperationOutcome::Rejected);
    assert!(!engine.calls().iter().any(|call| call.contains("NaN")));
}

#[test]
fn the_player_mutes_its_tab_and_names_what_plays() {
    let (mut shell, engine, screen, item) = ready();
    let mut song = media("1", true);
    song.title = "Song".into();
    song.artist = "Band".into();
    report(&mut shell, item, Some(song));
    behind(&mut shell, &screen);
    let shown = player(&shell).unwrap();
    assert_eq!(
        (shown.title.as_str(), shown.artist.as_str()),
        ("Song", "Band")
    );
    let muted = shell.operation_set_tab_muted(item, true);
    assert_eq!(muted.outcome, OperationOutcome::Applied);
    assert!(engine.calls().contains(&format!("mute {item} true")));
    assert!(player(&shell).unwrap().muted);
}

#[test]
fn a_page_that_went_away_takes_its_player_with_it() {
    let (mut shell, _engine, screen, item) = ready();
    report(&mut shell, item, Some(media("1", true)));
    behind(&mut shell, &screen);
    assert!(player(&shell).is_some());
    shell.handle(Command::Engine(EngineEvent::Crashed { id: item }));
    assert_eq!(player(&shell), None);
    report(&mut shell, item, Some(media("1", true)));
    assert_eq!(player(&shell), None, "a report from a view that is gone");
}

#[test]
fn the_player_follows_its_tab_across_spaces_and_goes_to_it() {
    let (mut shell, _engine, _screen, item) = ready();
    let home = shell.windows.current().unwrap().space;
    report(&mut shell, item, Some(media("1", true)));
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
        name: "Work".into(),
        look: Default::default(),
    })));
    assert_ne!(shell.windows.current().unwrap().space, home);
    assert_eq!(player(&shell).unwrap().tab_id, item.to_string());
    let muted = shell.operation_set_tab_muted(item, true);
    assert_eq!(
        muted.outcome,
        OperationOutcome::Applied,
        "the player mutes it from here"
    );
    let shown = shell.operation_media_player(item, MediaPlayerAction::Show);
    assert_ne!(shown.outcome, OperationOutcome::Rejected);
    let window = shell.windows.current().unwrap();
    assert_eq!((window.space, window.active), (home, Some(item)));
    assert_eq!(player(&shell), None);
}

const VIDEO: &str = "https://video.example/watch";
const PLACES: &str = "tabs.media-places";

fn long(seconds: f64, duration: f64, playing: bool) -> MediaSnapshot {
    MediaSnapshot {
        position: seconds,
        duration: Some(duration),
        ..media("v", playing)
    }
}

fn audible(shell: &mut Shell, id: ItemId) {
    shell.handle(Command::Engine(EngineEvent::AudioChanged {
        id,
        audible: true,
    }));
}

fn quiet(engine: &FakeEngine) -> Vec<String> {
    let calls = engine.calls();
    let quiet = calls.iter().filter(|call| call.starts_with("quiet "));
    quiet.cloned().collect()
}

/// A browser whose one tab left a video at `seconds`, and its store.
fn left_at(seconds: f64) -> (Arc<FakeStore>, ItemId) {
    let store = Arc::new(FakeStore::default());
    store.set_app_setting("tabs.startup".into(), "continue".into());
    let (mut shell, engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let tab = active_id(&screen);
    navigate_and_commit(&mut shell, tab, VIDEO);
    assert_eq!(quiet(&engine), [""; 0], "a page the person opens plays");
    audible(&mut shell, tab);
    report(&mut shell, tab, Some(long(seconds, 1712.0, false)));
    shell.persist();
    (store, tab)
}

#[test]
fn a_restored_page_waits_at_its_place_until_the_person_plays_it() {
    let (store, tab) = left_at(754.6);
    for _ in 0..2 {
        // Quitting again without playing loses nothing.
        let (mut shell, engine, _screen) = setup_with(store.clone());
        shell.handle(Command::Bootstrap);
        assert_eq!(
            quiet(&engine),
            [format!("quiet {tab} Some((754.0, 1712.0))")]
        );
        report(&mut shell, tab, Some(long(3.0, 1712.0, false)));
        shell.persist();
    }
    let (mut shell, engine, _screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    audible(&mut shell, tab);
    audible(&mut shell, tab);
    let release = format!("release media {tab}");
    assert_eq!(engine.calls().iter().filter(|c| **c == release).count(), 1);
    report(&mut shell, tab, Some(long(900.0, 1712.0, false)));
    report(&mut shell, tab, Some(long(4.0, 15.0, false)));
    shell.persist();
    assert!(store.app_setting(PLACES).unwrap().contains("900"));
}

#[test]
fn a_restored_tab_sent_to_another_address_is_an_ordinary_page() {
    let (store, tab) = left_at(754.0);
    store.set_app_setting("tabs.startup".into(), "new-tab".into());
    let (mut shell, engine, _screen) = setup_with(store);
    shell.handle(Command::Bootstrap);
    navigate_and_commit(&mut shell, tab, "https://other.example/");
    assert_eq!(quiet(&engine), [""; 0]);
}

#[test]
fn an_address_given_to_an_open_restored_tab_plays_as_any_page() {
    let (store, tab) = left_at(754.0);
    let (mut shell, engine, _screen) = setup_with(store);
    shell.handle(Command::Bootstrap);
    let release = format!("release media {tab}");
    assert!(!engine.calls().contains(&release));
    shell.handle(Command::Navigate {
        id: tab,
        input: "https://other.example/".into(),
    });
    let calls = engine.calls();
    let released = calls.iter().position(|call| *call == release);
    let gone = calls.iter().position(|call| call.contains("other.example"));
    assert!(released.is_some() && released < gone, "{calls:?}");
}

#[test]
fn pages_opened_by_the_launch_itself_wait_too() {
    let store = Arc::new(FakeStore::default());
    for (key, value) in [("tabs.startup", "pages"), ("tabs.startup-pages", VIDEO)] {
        store.set_app_setting(key.into(), value.into());
    }
    let (mut shell, engine, screen) = setup_with(store);
    shell.handle(Command::Bootstrap);
    let tab = active_id(&screen);
    assert_eq!(quiet(&engine), [format!("quiet {tab} None")]);
    shell.handle(Command::Open);
    let next = active_id(&screen);
    navigate_and_commit(&mut shell, next, VIDEO);
    assert_eq!(quiet(&engine).len(), 1);
}

#[test]
fn a_place_goes_with_its_page_and_tab_and_holds_no_address() {
    let (store, tab) = left_at(754.0);
    let saved = store.app_setting(PLACES).unwrap();
    assert!(saved.contains("754") && !saved.contains("video.example"));

    let (mut shell, _engine, _screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    navigate_and_commit(&mut shell, tab, "https://video.example/next");
    shell.persist();
    assert_eq!(store.app_setting(PLACES).unwrap(), "");
}

#[test]
fn a_private_tab_leaves_no_place() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let tab = active_id(&screen);
    let profile = shell.windows.current().unwrap().profile;
    let mut private = shell.profiles.remove(profile).unwrap();
    private.kind = ProfileKind::Incognito;
    assert!(shell.profiles.insert(private));
    navigate_and_commit(&mut shell, tab, VIDEO);
    audible(&mut shell, tab);
    report(&mut shell, tab, Some(long(754.0, 1712.0, false)));
    shell.persist();
    assert!(shell.media.get(tab).is_some());
    assert_eq!(store.app_setting(PLACES), None);
}

#[test]
fn damaged_places_are_dropped() {
    let (store, tab) = left_at(754.0);
    for damaged in [
        "{".to_owned(),
        format!(r#"{{"{tab}":{{"seconds":-1,"duration":10}}}}"#),
        format!(r#"{{"{tab}":{{"seconds":1e300,"duration":1e301}}}}"#),
    ] {
        store.set_app_setting(PLACES.into(), damaged);
        let (mut shell, engine, _screen) = setup_with(store.clone());
        shell.handle(Command::Bootstrap);
        assert_eq!(quiet(&engine), [format!("quiet {tab} None")]);
    }
}
