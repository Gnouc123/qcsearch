use qc_ui::chord::{Alone, Chord, Verdict::*};

const LEFT: u32 = 0x5B;
const RIGHT: u32 = 0x5C;

#[test]
fn space_while_holding_win_fires_once_and_is_hidden_from_windows() {
    let mut c = Chord::default();
    assert_eq!(c.key(true, true), Fire);
    assert_eq!(c.key(true, true), Swallow, "giữ phím không được bật tắt liên tục");
    assert_eq!(c.key(false, true), Swallow);
    assert_eq!(c.key(true, true), Fire);
}

#[test]
fn letting_go_of_win_first_still_hides_the_whole_press() {
    let mut c = Chord::default();
    assert_eq!(c.key(true, true), Fire);
    assert_eq!(c.key(true, false), Swallow);
    assert_eq!(c.key(false, false), Swallow);
    assert_eq!(c.key(true, false), Pass);
}

#[test]
fn ordinary_spaces_are_untouched() {
    let mut c = Chord::default();
    assert_eq!([c.key(true, false), c.key(true, true), c.key(false, true)], [Pass, Pass, Pass]);
    assert_eq!(c.key(true, true), Fire);
}

#[test]
fn win_alone_counts_once_even_when_held_long() {
    let mut a = Alone::default();
    a.press(LEFT, true, true);
    a.press(LEFT, false, true);
    assert!(a.release(LEFT));
    assert!(!a.release(LEFT), "lần nhả thứ hai do chính QCsearch gửi, phải để Windows nhận");
}

#[test]
fn win_with_any_other_key_belongs_to_windows() {
    let mut a = Alone::default();
    a.press(LEFT, true, true);
    a.disturb();
    a.press(LEFT, false, true);
    assert!(!a.release(LEFT), "Win+E, giữ lâu");
    a.press(LEFT, true, false);
    assert!(!a.release(LEFT), "Ctrl được giữ sẵn");
    a.press(LEFT, true, true);
    a.press(RIGHT, true, true);
    assert!(!a.release(RIGHT));
    assert!(!a.release(LEFT), "hai phím Win cùng lúc");
}

#[test]
fn a_release_lost_on_the_lock_screen_does_not_spoil_the_next_press() {
    let mut a = Alone::default();
    a.press(LEFT, true, true);
    a.disturb();
    a.press(LEFT, true, true);
    assert!(a.release(LEFT));
}
