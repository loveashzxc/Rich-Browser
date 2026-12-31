use super::*;
use zephium_core::ports::engine::VideoWindowEvent;
use zephium_ipc::TabVideoView;

fn video(screen: &Screen, id: ItemId) -> Option<TabVideoView> {
    let screen = screen.lock().unwrap();
    let tab = screen.tabs.iter().find(|tab| tab.id == id.to_string());
    tab.and_then(|tab| tab.video)
}

fn said(shell: &mut Shell, id: ItemId, event: VideoWindowEvent) {
    shell.handle(Command::Engine(EngineEvent::VideoWindow { id, event }));
}

fn offered(shell: &mut Shell, id: ItemId, offered: bool) {
    shell.handle(Command::Engine(EngineEvent::VideoOffered { id, offered }));
}

fn with_video() -> (Shell, Arc<FakeEngine>, Screen, ItemId) {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let id = active_id(&screen);
    navigate_and_commit(&mut shell, id, "https://www.video.example/watch");
    offered(&mut shell, id, true);
    engine.calls.lock().unwrap().clear();
    (shell, engine, screen, id)
}

#[test]
fn only_the_page_in_front_offers_its_video() {
    let (mut shell, engine, screen, id) = with_video();
    assert_eq!(video(&screen, id), Some(TabVideoView::Offered));
    shell.handle(Command::Open);
    assert_eq!(video(&screen, id), None);
    offered(&mut shell, id, true);
    assert_eq!(video(&screen, id), None);
    shell.handle(Command::Activate(id));
    assert!(engine
        .calls
        .lock()
        .unwrap()
        .contains(&format!("videos {id}")));
}

#[test]
fn the_button_moves_the_video_out_and_back() {
    let (mut shell, engine, screen, id) = with_video();
    shell.handle(Command::ToggleVideoWindow(id));
    assert_eq!(
        *engine.calls.lock().unwrap(),
        [format!("video-open {id} false None")]
    );
    // Asked is not done: the window is there once the engine says so.
    assert_eq!(video(&screen, id), Some(TabVideoView::Offered));
    said(&mut shell, id, VideoWindowEvent::Opened);
    assert_eq!(video(&screen, id), Some(TabVideoView::Window));
    assert!(shell.keeps_running(id));
    engine.calls.lock().unwrap().clear();
    shell.handle(Command::ToggleVideoWindow(id));
    assert_eq!(
        *engine.calls.lock().unwrap(),
        [format!("video-close {id} false")]
    );
    said(&mut shell, id, VideoWindowEvent::Closed);
    assert_eq!(video(&screen, id), Some(TabVideoView::Offered));
}

#[test]
fn a_page_without_a_video_and_another_tab_are_refused() {
    let (mut shell, engine, _, id) = with_video();
    offered(&mut shell, id, false);
    shell.handle(Command::ToggleVideoWindow(id));
    shell.handle(Command::ToggleVideoWindow(ItemId::generate()));
    assert!(!engine
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|call| call.starts_with("video-")));
}

#[test]
fn a_window_opened_by_hand_stays_through_tab_changes_and_its_mark_with_it() {
    let (mut shell, engine, screen, id) = with_video();
    said(&mut shell, id, VideoWindowEvent::Opened);
    shell.handle(Command::Open);
    shell.handle(Command::Activate(id));
    assert_eq!(video(&screen, id), Some(TabVideoView::Window));
    assert!(!engine
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|call| call.starts_with("video-close")));
}

#[test]
fn the_return_button_brings_back_its_own_tab() {
    let (mut shell, _, screen, id) = with_video();
    said(&mut shell, id, VideoWindowEvent::Opened);
    shell.handle(Command::Open);
    assert_ne!(active_id(&screen), id);
    said(&mut shell, id, VideoWindowEvent::Returned);
    assert_eq!(active_id(&screen), id);
    assert_ne!(video(&screen, id), Some(TabVideoView::Window));
}

#[test]
fn the_windows_settings_are_opened_in_rich() {
    let (mut shell, _, _, id) = with_video();
    said(&mut shell, id, VideoWindowEvent::Opened);
    said(&mut shell, id, VideoWindowEvent::Settings);
    assert_eq!(
        shell.active_browser_page(),
        Some(crate::BrowserPage::Settings)
    );
}

#[test]
fn a_closed_or_crashed_tab_takes_its_window_and_a_late_one_is_closed() {
    let (mut shell, engine, _, id) = with_video();
    said(&mut shell, id, VideoWindowEvent::Opened);
    shell.handle(Command::Engine(EngineEvent::Crashed { id }));
    assert!(!shell.video_window.holds(id));
    said(&mut shell, id, VideoWindowEvent::Opened);
    shell.handle(Command::Open);
    shell.handle(Command::Close(id));
    assert!(!shell.video_window.holds(id));
    engine.calls.lock().unwrap().clear();
    said(&mut shell, id, VideoWindowEvent::Opened);
    assert!(!shell.video_window.holds(id));
    assert!(engine
        .calls
        .lock()
        .unwrap()
        .contains(&format!("video-close {id} true")));
}

#[test]
fn the_place_is_remembered_for_the_next_time() {
    let (mut shell, engine, _, id) = with_video();
    said(
        &mut shell,
        id,
        VideoWindowEvent::Placed([-900, 40, 640, 360]),
    );
    assert_eq!(
        shell.store.app_setting("video-window.place").as_deref(),
        Some("[-900,40,640,360]")
    );
    shell.video_window = super::super::video_window::VideoWindow::load(&*shell.store);
    shell.follow_video_offer();
    offered(&mut shell, id, true);
    shell.handle(Command::ToggleVideoWindow(id));
    assert!(engine
        .calls
        .lock()
        .unwrap()
        .contains(&format!("video-open {id} false Some([-900, 40, 640, 360])")));
}

#[test]
fn a_site_turned_off_is_kept_and_the_button_still_works_there() {
    let (mut shell, engine, screen, id) = with_video();
    said(&mut shell, id, VideoWindowEvent::Opened);
    said(&mut shell, id, VideoWindowEvent::SiteOff);
    assert_eq!(
        shell.store.app_setting("tabs.video-window-off").as_deref(),
        Some("video.example")
    );
    assert_eq!(video(&screen, id), Some(TabVideoView::Offered));
    shell.handle(Command::ToggleVideoWindow(id));
    assert!(engine
        .calls
        .lock()
        .unwrap()
        .contains(&format!("video-open {id} false None")));
}

fn private_video(shell: &mut Shell, screen: &Screen) -> ItemId {
    shell.operation_enter_private();
    let id = active_id(screen);
    navigate_and_commit(shell, id, "https://secret.example/watch");
    offered(shell, id, true);
    id
}

#[test]
fn a_private_sites_ban_is_never_saved_and_ends_with_the_session() {
    let (mut shell, engine, screen, id) = with_video();
    let saved = |shell: &Shell| shell.store.app_setting("tabs.video-window-off");
    let private = private_video(&mut shell, &screen);
    said(&mut shell, private, VideoWindowEvent::SiteOff);
    calls(&engine);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [""; 0], "banned for this private session");

    shell.operation_leave_private();
    said(&mut shell, id, VideoWindowEvent::SiteOff);
    assert_eq!(saved(&shell).as_deref(), Some("video.example"));
    // A regular tab goes by the saved list alone.
    navigate_and_commit(&mut shell, id, "https://secret.example/watch");
    offered(&mut shell, id, true);
    calls(&engine);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {id} true None")]);
    said(&mut shell, id, VideoWindowEvent::Closed);

    shell.operation_close_private();
    let again = private_video(&mut shell, &screen);
    calls(&engine);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {again} true None")]);
}

#[test]
fn a_video_still_waiting_for_fullscreen_to_end_does_not_hold_up_the_next() {
    let (mut shell, engine, screen, id) = with_video();
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {id} true None")]);
    // The engine, still waiting, drops the request without a word.
    shell.operation_set_app_setting("tabs.automatic-pip".into(), "false".into());
    assert_eq!(calls(&engine), [format!("video-close {id} false")]);
    shell.operation_set_app_setting("tabs.automatic-pip".into(), "true".into());
    let next = active_id(&screen);
    navigate_and_commit(&mut shell, next, "https://next.example/");
    offered(&mut shell, next, true);
    calls(&engine);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {next} true None")]);
}

#[test]
fn leaving_the_computer_pauses_videos_and_not_music() {
    let (mut shell, engine, _, id) = with_video();
    let media = |can_pip| zephium_core::media::MediaSnapshot {
        title: String::new(),
        artist: String::new(),
        duration: Some(200.0),
        position: 30.0,
        rate: 1.0,
        playing: true,
        waiting: false,
        ended: false,
        can_pip,
        in_pip: false,
        item: "v".into(),
    };
    for (can_pip, paused) in [(false, false), (true, true)] {
        shell.handle(Command::Engine(EngineEvent::MediaChanged {
            id,
            media: Some(Box::new(media(can_pip))),
        }));
        engine.calls.lock().unwrap().clear();
        shell.handle(Command::PauseVideos);
        let pause = format!("media {id} Pause");
        assert_eq!(engine.calls.lock().unwrap().contains(&pause), paused);
    }
    assert!(engine
        .calls
        .lock()
        .unwrap()
        .contains(&"video-pause".to_owned()));
}

fn calls(engine: &FakeEngine) -> Vec<String> {
    let mut calls = engine.calls.lock().unwrap();
    std::mem::take(&mut *calls)
        .into_iter()
        .filter(|call| call.starts_with("video-"))
        .collect()
}

fn sounding(shell: &mut Shell, id: ItemId) {
    shell.handle(Command::Engine(EngineEvent::AudioChanged {
        id,
        audible: true,
    }));
}

fn from(window: zephium_core::ids::WindowId, command: Command) -> Command {
    Command::FromWindow {
        window,
        command: Box::new(command),
    }
}

#[test]
fn a_video_with_sound_follows_the_person_to_another_tab_and_goes_back_by_itself() {
    let (mut shell, engine, screen, id) = with_video();
    sounding(&mut shell, id);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {id} true None")]);
    said(&mut shell, id, VideoWindowEvent::Opened);
    assert_eq!(video(&screen, id), Some(TabVideoView::Window));
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [""; 0]);
    shell.handle(Command::Activate(id));
    assert_eq!(calls(&engine), [format!("video-close {id} false")]);
}

#[test]
fn an_offered_video_is_asked_about_even_when_the_engine_reports_no_sound() {
    let (mut shell, engine, screen, id) = with_video();
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {id} true None")]);
    // The page answers that it is paused or silent: nothing is left waiting.
    said(&mut shell, id, VideoWindowEvent::Closed);
    assert_eq!(video(&screen, id), None);
    shell.handle(Command::Activate(id));
    assert!(!calls(&engine)
        .iter()
        .any(|call| call.starts_with("video-open")));
}

#[test]
fn a_page_without_video_a_muted_tab_an_excluded_site_and_the_setting_keep_the_video_in_its_page() {
    let (mut shell, engine, _, id) = with_video();
    offered(&mut shell, id, false);
    shell.handle(Command::Open);
    shell.handle(Command::Activate(id));
    assert_eq!(calls(&engine), [""; 0], "no video");
    offered(&mut shell, id, true);
    sounding(&mut shell, id);
    shell.items.set_muted(id, true);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [""; 0], "muted");
    shell.items.set_muted(id, false);
    for (key, value) in [
        ("tabs.video-window-off", "video.example"),
        ("tabs.automatic-pip", "false"),
    ] {
        shell.handle(Command::Activate(id));
        shell.operation_set_app_setting(key.into(), value.into());
        shell.handle(Command::Open);
        assert_eq!(calls(&engine), [""; 0], "{key}");
        shell.operation_set_app_setting("tabs.video-window-off".into(), String::new());
    }
}

#[test]
fn a_minimised_or_covered_window_lets_its_video_out_and_a_visible_one_keeps_it() {
    let (mut shell, engine, _, id) = with_video();
    sounding(&mut shell, id);
    // Another program is in use while Rich stays in sight.
    shell.handle(Command::SetWindowFocused(false));
    assert_eq!(calls(&engine), [""; 0]);
    for (away, back) in [
        (
            Command::SetWindowVisible(false),
            Command::SetWindowVisible(true),
        ),
        (
            Command::SetWindowCovered(true),
            Command::SetWindowCovered(false),
        ),
    ] {
        shell.handle(away);
        assert_eq!(calls(&engine), [format!("video-open {id} true None")]);
        said(&mut shell, id, VideoWindowEvent::Opened);
        shell.handle(back);
        assert_eq!(calls(&engine), [format!("video-close {id} false")]);
        said(&mut shell, id, VideoWindowEvent::Closed);
    }
}

#[test]
fn a_person_back_before_the_window_is_out_gets_the_video_in_its_page() {
    let (mut shell, engine, _, id) = with_video();
    sounding(&mut shell, id);
    shell.handle(Command::Open);
    shell.handle(Command::Activate(id));
    calls(&engine);
    said(&mut shell, id, VideoWindowEvent::Opened);
    assert_eq!(calls(&engine), [format!("video-close {id} false")]);
}

#[test]
fn the_one_window_is_not_taken_over_by_the_next_tab_left() {
    let (mut shell, engine, screen, id) = with_video();
    said(&mut shell, id, VideoWindowEvent::Opened);
    shell.handle(Command::Open);
    let next = active_id(&screen);
    navigate_and_commit(&mut shell, next, "https://other.example/");
    sounding(&mut shell, next);
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [""; 0]);
    // Closed by the person, the next one may come out again.
    said(&mut shell, id, VideoWindowEvent::Closed);
    shell.handle(Command::Activate(next));
    shell.handle(Command::Open);
    assert_eq!(calls(&engine), [format!("video-open {next} true None")]);
}

#[test]
fn each_window_is_looked_at_on_its_own_and_the_return_goes_to_the_right_one() {
    let (mut shell, engine, screen, id) = with_video();
    let first = shell.windows.front().unwrap();
    let (profile, space) = (first.profile, first.space);
    let second = shell.windows.create(
        zephium_core::windows::WindowKind::Main,
        profile,
        space,
        zephium_core::geometry::Size::new(900.0, 700.0),
    );
    sounding(&mut shell, id);
    shell.handle(from(second, Command::SetWindowVisible(false)));
    assert_eq!(calls(&engine), [""; 0]);
    let home = zephium_core::windows::FIRST_WINDOW;
    shell.handle(from(home, Command::Open));
    assert_eq!(calls(&engine), [format!("video-open {id} true None")]);
    said(&mut shell, id, VideoWindowEvent::Opened);
    said(&mut shell, id, VideoWindowEvent::Returned);
    assert_eq!(shell.windows.get(home).unwrap().active, Some(id));
    assert_ne!(shell.windows.get(second).unwrap().active, Some(id));
    let _ = screen;
}

#[test]
fn going_to_a_private_window_shows_no_video_of_the_other_side() {
    let (mut shell, engine, _, id) = with_video();
    sounding(&mut shell, id);
    said(&mut shell, id, VideoWindowEvent::Opened);
    shell.close_video_of_scope();
    assert_eq!(calls(&engine), [format!("video-close {id} false")]);
}
