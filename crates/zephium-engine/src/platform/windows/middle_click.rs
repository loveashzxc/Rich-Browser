//! WebView2 does not include mouse modifiers in its new-window event. Keep a
//! hint for each wheel click and Ctrl click delivered to the opener, so its
//! tab opens behind however late the page asks for it.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, VK_CONTROL, VK_MBUTTON, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetForegroundWindow, IsChild, WindowFromPoint, GA_ROOT,
    RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_LEFT_BUTTON_DOWN,
    RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP,
    RI_MOUSE_RIGHT_BUTTON_DOWN,
};

/// How long a released click waits for its page to ask for the tab. A press
/// waits for its release however long the button is held.
const MAX_AGE: Duration = Duration::from_secs(3);
/// Clicks on something other than a link are never asked about.
const MAX_CLICKS: usize = 16;

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Middle,
    /// The left button with Ctrl.
    ControlLeft,
}

#[derive(Clone, Copy)]
struct Click {
    button: Button,
    target: HWND,
    created: Instant,
    shift: bool,
    released: bool,
}

thread_local! {
    static OWNER: Cell<Option<HWND>> = const { Cell::new(None) };
    /// Oldest first; each answers for one tab.
    static CLICKS: RefCell<Vec<Click>> = const { RefCell::new(Vec::new()) };
}

/// Observe the foreground browser window from its UI thread. Child keyboard
/// focus may change in the middle of a click.
pub fn watch_middle_clicks(owner: Option<HWND>) {
    if OWNER.replace(owner) == owner {
        return;
    }
    forget_clicks();
    // The press that brings a window to the front came before its buttons
    // were listened to: only its release is still to be reported.
    if let Some(owner) = owner {
        // SAFETY: plain reads of the physical button, key and pointer state.
        unsafe {
            let mut position = POINT::default();
            if GetAsyncKeyState(i32::from(VK_MBUTTON.0)) < 0 && GetCursorPos(&mut position).is_ok()
            {
                let shift = GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0;
                press(
                    Button::Middle,
                    target_at(owner, position),
                    shift,
                    Instant::now(),
                );
            }
        }
    }
}

fn forget_clicks() {
    CLICKS.with_borrow_mut(Vec::clear);
}

/// Receives mouse button flags from the desktop's existing raw-input sink.
/// This notification runs after input delivery and cannot block the pointer.
/// The sink has already selected the foreground owner for this message.
pub fn record_middle_click(buttons: u16, position: POINT, shift: bool, age: Duration) {
    let Some(owner) = OWNER.get() else {
        return;
    };
    // SAFETY: reads this thread's queued modifier state, as `shift` was read.
    let control = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
    capture_message(buttons, position, (control, shift), age, |position| {
        target_at(owner, position)
    });
}

/// The view of `owner` at the message's cursor position, even if the physical
/// cursor has since moved.
fn target_at(owner: HWND, position: POINT) -> Option<HWND> {
    // SAFETY: native window queries on this UI thread.
    unsafe {
        let target = WindowFromPoint(position);
        eligible_target(owner, target, GetAncestor(target, GA_ROOT))
    }
}

fn capture_message(
    buttons: u16,
    position: POINT,
    keys: (bool, bool),
    age: Duration,
    target_at: impl FnOnce(POINT) -> Option<HWND>,
) {
    let now = Instant::now();
    let Some(created) = now.checked_sub(age).filter(|created| fresh(*created, now)) else {
        forget_clicks();
        return;
    };
    capture_input(buttons, target_at(position), keys, created);
}

fn eligible_target(owner: HWND, target: HWND, root: HWND) -> Option<HWND> {
    (!target.0.is_null() && root == owner).then_some(target)
}

fn capture_input(
    buttons: u16,
    target: Option<HWND>,
    (control, shift): (bool, bool),
    created: Instant,
) {
    let buttons = u32::from(buttons);
    let left = buttons & RI_MOUSE_LEFT_BUTTON_DOWN != 0;
    if (left && !control)
        || buttons & (RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_BUTTON_4_DOWN | RI_MOUSE_BUTTON_5_DOWN)
            != 0
    {
        forget_clicks();
        return;
    }
    if left {
        press(Button::ControlLeft, target, shift, created);
    }
    if buttons & RI_MOUSE_MIDDLE_BUTTON_DOWN != 0 {
        press(Button::Middle, target, shift, created);
    }
    if buttons & RI_MOUSE_LEFT_BUTTON_UP != 0 {
        // The page reads Ctrl at the release: without it this is a plain click.
        release(
            Button::ControlLeft,
            target.filter(|_| control),
            shift,
            created,
        );
    }
    if buttons & RI_MOUSE_MIDDLE_BUTTON_UP != 0 {
        release(Button::Middle, target, shift, created);
    }
}

fn press(button: Button, target: Option<HWND>, shift: bool, created: Instant) {
    CLICKS.with_borrow_mut(|clicks| {
        clicks.retain(|click| click.released && fresh(click.created, created));
        if clicks.len() == MAX_CLICKS {
            clicks.remove(0);
        }
        clicks.extend(target.map(|target| Click {
            button,
            target,
            created,
            shift,
            released: false,
        }));
    });
}

/// A callback may already have consumed the press. Its release must never
/// create a second hint for the next request from that opener.
fn release(button: Button, target: Option<HWND>, shift: bool, created: Instant) {
    CLICKS.with_borrow_mut(|clicks| {
        let Some(at) = clicks
            .iter()
            .position(|click| !click.released && click.button == button)
        else {
            return;
        };
        let pressed = clicks.remove(at);
        if target == Some(pressed.target) {
            clicks.push(Click {
                created,
                shift,
                released: true,
                ..pressed
            });
        }
    });
}

pub(crate) fn foreground(opener: HWND, clicked: bool, fallback: bool) -> bool {
    take_foreground(clicked, fallback, Instant::now(), |targets| {
        let owner = OWNER.get()?;
        // SAFETY: both calls only query window ownership on the UI thread.
        let (front, root) = unsafe { (GetForegroundWindow(), GetAncestor(opener, GA_ROOT)) };
        if owner != front {
            watch_middle_clicks(None);
            return None;
        }
        (owner == root)
            .then(|| {
                targets
                    .iter()
                    .position(|target| belongs_to(opener, *target))
            })
            .flatten()
    })
}

pub(crate) fn forget_view(opener: HWND) {
    CLICKS.with_borrow_mut(|clicks| clicks.retain(|click| !belongs_to(opener, click.target)));
}

fn belongs_to(opener: HWND, target: HWND) -> bool {
    // SAFETY: IsChild only queries the relationship between native handle values.
    target == opener || unsafe { IsChild(opener, target) }.as_bool()
}

fn fresh(created: Instant, now: Instant) -> bool {
    now.saturating_duration_since(created) < MAX_AGE
}

/// `matching` names the opener's oldest click among the targets it is given.
fn take_foreground(
    clicked: bool,
    fallback: bool,
    now: Instant,
    matching: impl FnOnce(&[HWND]) -> Option<usize>,
) -> bool {
    let targets: Vec<HWND> = CLICKS.with_borrow_mut(|clicks| {
        clicks.retain(|click| !click.released || fresh(click.created, now));
        clicks.iter().map(|click| click.target).collect()
    });
    if !clicked || targets.is_empty() {
        return fallback;
    }
    match matching(&targets) {
        Some(at) => CLICKS.with_borrow_mut(|clicks| clicks.remove(at)).shift,
        None => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(buttons: u16, target: Option<HWND>, shift: bool) {
        capture_input(buttons, target, (false, shift), Instant::now());
    }

    fn capture_with_control(buttons: u32, target: HWND, control: bool) {
        capture_input(
            buttons as u16,
            Some(target),
            (control, false),
            Instant::now(),
        );
    }

    fn clicks() -> Vec<Click> {
        CLICKS.with_borrow(Clone::clone)
    }

    fn disposition(opener: HWND, fallback: bool) -> bool {
        take_foreground(true, fallback, Instant::now(), |targets| {
            targets.iter().position(|target| *target == opener)
        })
    }

    #[test]
    fn queued_click_keeps_its_event_position_and_shift() {
        let target = HWND(std::ptr::dangling_mut());
        let event_position = POINT { x: -100, y: 50 };
        let current_position = POINT { x: 600, y: 50 };
        for buttons in [RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP] {
            capture_message(
                buttons as u16,
                event_position,
                (false, true),
                Duration::from_millis(20),
                |position| {
                    assert_eq!(position.x, event_position.x);
                    assert_ne!(position.x, current_position.x);
                    Some(target)
                },
            );
        }
        assert!(disposition(target, false));
    }

    #[test]
    fn queued_release_expires_from_message_creation() {
        let target = HWND(std::ptr::dangling_mut());
        for age in [MAX_AGE, MAX_AGE * 2] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
            capture_message(
                RI_MOUSE_MIDDLE_BUTTON_UP as u16,
                POINT::default(),
                (false, false),
                age,
                |_| panic!("an expired event must not look up a target"),
            );
            assert!(disposition(target, true));
            assert!(clicks().is_empty());
        }
    }

    #[test]
    fn raw_button_capture_requires_a_matching_press_and_release() {
        let target = HWND(std::ptr::dangling_mut());
        for shift in [false, true] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), shift);
            assert!(clicks().iter().all(|click| !click.released));
            assert_eq!(clicks().len(), 1);
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), shift);
            assert!(clicks().iter().all(|click| click.released));
            assert_eq!(clicks().len(), 1);
            assert_eq!(disposition(target, !shift), shift);
            assert_eq!(disposition(target, !shift), !shift);
        }
    }

    #[test]
    fn capture_rejects_other_owners_and_mismatched_targets() {
        let owner = HWND(std::ptr::dangling_mut());
        let other = HWND(2_usize as *mut _);
        assert_eq!(eligible_target(owner, other, owner), Some(other));
        assert_eq!(eligible_target(owner, other, other), None);
        assert_eq!(eligible_target(owner, HWND::default(), owner), None);
        for rejected in [None, Some(other)] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), false);
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, rejected, false);
            assert!(disposition(owner, true));
        }
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, None, false);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), false);
        assert!(disposition(owner, true));
    }

    #[test]
    fn another_button_cancels_pressed_and_released_middle_clicks() {
        let target = HWND(std::ptr::dangling_mut());
        for cancel in [
            RI_MOUSE_LEFT_BUTTON_DOWN,
            RI_MOUSE_RIGHT_BUTTON_DOWN,
            RI_MOUSE_BUTTON_4_DOWN,
            RI_MOUSE_BUTTON_5_DOWN,
        ] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
            capture(cancel as u16, Some(target), false);
            assert!(disposition(target, true));
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
            assert!(disposition(target, true));
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
            capture(cancel as u16, Some(target), false);
            assert!(disposition(target, true));
        }
    }

    #[test]
    fn released_middle_click_still_opens_in_background() {
        let target = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
        assert!(!disposition(target, true));
        assert!(disposition(target, true));
    }

    #[test]
    fn shift_middle_click_opens_in_foreground() {
        let target = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), true);
        assert!(disposition(target, false));
    }

    #[test]
    fn stale_or_missing_click_preserves_native_disposition() {
        let target = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
        let late = Instant::now() + MAX_AGE;
        assert!(take_foreground(true, true, late, |_| Some(0)));
        assert!(clicks().is_empty());
        assert!(!take_foreground(true, false, late, |_| Some(0)));
    }

    #[test]
    fn a_wheel_held_down_still_opens_in_the_background() {
        let target = HWND(std::ptr::dangling_mut());
        let released = Instant::now();
        let pressed = released - Duration::from_millis(900);
        capture_input(
            RI_MOUSE_MIDDLE_BUTTON_DOWN as u16,
            Some(target),
            (false, false),
            pressed,
        );
        capture_input(
            RI_MOUSE_MIDDLE_BUTTON_UP as u16,
            Some(target),
            (false, false),
            released,
        );
        assert!(!disposition(target, true));
    }

    #[test]
    fn a_page_that_answers_late_still_opens_in_the_background() {
        let target = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
        let late = Instant::now() + Duration::from_millis(1500);
        assert!(!take_foreground(true, true, late, |_| Some(0)));
    }

    #[test]
    fn control_click_opens_behind_even_when_the_key_is_let_go_first() {
        let target = HWND(std::ptr::dangling_mut());
        capture_with_control(RI_MOUSE_LEFT_BUTTON_DOWN, target, true);
        capture_with_control(RI_MOUSE_LEFT_BUTTON_UP, target, true);
        assert!(!disposition(target, true));
        assert!(disposition(target, true));
        // Let go before the button, the page sees a plain click.
        capture_with_control(RI_MOUSE_LEFT_BUTTON_DOWN, target, true);
        capture_with_control(RI_MOUSE_LEFT_BUTTON_UP, target, false);
        assert!(disposition(target, true));
    }

    #[test]
    fn a_plain_click_after_a_wheel_or_control_click_opens_in_front() {
        let target = HWND(std::ptr::dangling_mut());
        for (down, up, control) in [
            (
                RI_MOUSE_MIDDLE_BUTTON_DOWN,
                RI_MOUSE_MIDDLE_BUTTON_UP,
                false,
            ),
            (RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP, true),
        ] {
            capture_with_control(down, target, control);
            capture_with_control(up, target, control);
            capture_with_control(RI_MOUSE_LEFT_BUTTON_DOWN, target, false);
            capture_with_control(RI_MOUSE_LEFT_BUTTON_UP, target, false);
            assert!(disposition(target, true));
        }
    }

    #[test]
    fn a_press_whose_release_was_lost_does_not_outlive_the_next_one() {
        let target = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
        assert_eq!(clicks().len(), 1);
        for _ in 0..MAX_CLICKS * 2 {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
        }
        assert_eq!(clicks().len(), MAX_CLICKS);
    }

    #[test]
    fn click_for_another_view_preserves_native_disposition() {
        let target = HWND(std::ptr::dangling_mut());
        let other = HWND(2_usize as *mut _);
        for released in [false, true] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
            if released {
                capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
            }
            assert!(disposition(other, true));
            assert!(!disposition(target, true));
        }
    }

    #[test]
    fn foreground_updates_only_clear_input_when_the_owner_changes() {
        let owner = HWND(std::ptr::dangling_mut());
        watch_middle_clicks(Some(owner));
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), false);
        watch_middle_clicks(Some(owner));
        assert_eq!(clicks().first().map(|click| click.target), Some(owner));
        watch_middle_clicks(None);
        assert!(clicks().is_empty());
    }

    #[test]
    fn foreground_refusal_cannot_create_a_receipt() {
        let owner = HWND(std::ptr::dangling_mut());
        let other = HWND(2_usize as *mut _);
        watch_middle_clicks(Some(owner));
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), false);
        watch_middle_clicks(Some(other));
        capture(
            RI_MOUSE_MIDDLE_BUTTON_UP as u16,
            eligible_target(other, owner, owner),
            false,
        );
        assert!(disposition(owner, true));
        assert!(clicks().is_empty());
    }

    #[test]
    fn teardown_clears_pressed_and_released_input() {
        let owner = HWND(std::ptr::dangling_mut());
        for released in [false, true] {
            watch_middle_clicks(Some(owner));
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), false);
            if released {
                capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), false);
            }
            watch_middle_clicks(None);
            assert!(clicks().is_empty());
            assert!(disposition(owner, true));
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), false);
            assert!(disposition(owner, true));
        }
    }

    #[test]
    fn request_before_release_consumes_the_press_once() {
        let owner = HWND(std::ptr::dangling_mut());
        for shift in [false, true] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), shift);
            assert_eq!(disposition(owner, !shift), shift);
            assert_eq!(disposition(owner, !shift), !shift);
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), shift);
            assert_eq!(disposition(owner, !shift), !shift);
        }
    }

    #[test]
    fn automatic_request_leaves_the_hint_for_a_clicked_request() {
        let owner = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), false);
        assert!(take_foreground(false, true, Instant::now(), |_| {
            panic!("an automatic request must not match a click")
        }));
        assert!(!disposition(owner, true));
    }

    #[test]
    fn closing_the_view_clears_its_hint() {
        let target = HWND(std::ptr::dangling_mut());
        let other = HWND(2_usize as *mut _);
        for released in [false, true] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(target), false);
            if released {
                capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
            }
            forget_view(other);
            assert_eq!(clicks().len(), 1);
            forget_view(target);
            assert!(disposition(target, true));
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(target), false);
            assert!(disposition(target, true));
        }
    }

    #[test]
    fn two_rapid_clicks_are_consumed_with_either_callback_order() {
        let owner = HWND(std::ptr::dangling_mut());
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), false);
        assert!(!disposition(owner, true));
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), false);
        capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), true);
        capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), true);
        assert!(disposition(owner, false));
        assert!(!disposition(owner, false));
    }

    #[test]
    fn rapid_clicks_each_keep_their_own_receipt() {
        let owner = HWND(std::ptr::dangling_mut());
        for shift in [false, true, false] {
            capture(RI_MOUSE_MIDDLE_BUTTON_DOWN as u16, Some(owner), shift);
            capture(RI_MOUSE_MIDDLE_BUTTON_UP as u16, Some(owner), shift);
        }
        for shift in [false, true, false] {
            assert_eq!(disposition(owner, !shift), shift);
        }
        assert!(disposition(owner, true));
    }
}
