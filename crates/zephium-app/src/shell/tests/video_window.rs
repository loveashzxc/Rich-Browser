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
