//! The mixer's name for real pages' sound, on disposable profiles. Silent:
//! the pages play at zero gain.
use super::{until, Host};
use crate::platform::windows::audio_sessions::{own_sessions, sound_began};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use wry::WebViewBuilder;

const PAGE: &str = "<!doctype html><script>
const sound = new AudioContext(), quiet = sound.createGain(), tone = sound.createOscillator();
quiet.gain.value = 0; tone.connect(quiet).connect(sound.destination); tone.start();</script>";

struct Player {
    view: wry::WebView,
    _context: wry::WebContext,
    _host: Host,
    _profile: tempfile::TempDir,
}

fn play() -> Player {
    let profile = tempfile::tempdir().unwrap();
    let host = Host::new();
    let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_focused(false)
        .with_autoplay(true)
        .with_html(PAGE)
        .build_as_child(&host)
        .unwrap();
    Player {
        view,
        _context: context,
        _host: host,
        _profile: profile,
    }
}

fn signed(processes: usize) -> bool {
    let sessions = own_sessions();
    let mut ids: Vec<u32> = sessions.iter().map(|session| session.0).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len() == processes
        && sessions
            .iter()
            .all(|(_, name, icon)| name == "Rich Browser" && icon.ends_with(".exe"))
}

#[test]
#[ignore = "opens WebView2 and needs an output device"]
fn native_sound_is_signed_in_every_profile_and_after_its_process_restarts() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .unwrap();
    let first = play();
    until(|| !own_sessions().is_empty());
    assert!(!signed(1), "WebView2 signs its own sound now");
    sound_began();
    until(|| signed(1));
    // A later profile has a browser and a sound process of its own.
    let second = play();
    until(|| signed(2));

    let (lost, ..) = own_sessions().remove(0);
    end(lost);
    for player in [&first, &second] {
        player.view.load_html(PAGE).unwrap();
    }
    until(|| signed(2) && own_sessions().iter().all(|session| session.0 != lost));
    if std::env::var_os("RICH_MIXER_HOLD").is_some() {
        println!("HOLD");
        let begin = std::time::Instant::now();
        until(|| begin.elapsed().as_secs() >= 18);
    }
}

/// Ends a sound process this test started.
fn end(id: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, false, id).unwrap();
        TerminateProcess(process, 1).unwrap();
        let _ = CloseHandle(process);
    }
}
