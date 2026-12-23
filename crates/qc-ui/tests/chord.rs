use qc_ui::chord::{Chord, Verdict::*};

#[test]
fn space_while_holding_win_fires_once_and_is_hidden_from_windows() {
    let mut c = Chord::default();
    assert_eq!(c.space(true, true), Fire);
    assert_eq!(c.space(true, true), Swallow, "giữ phím không được bật tắt liên tục");
    assert_eq!(c.space(false, true), Swallow);
    assert_eq!(c.space(true, true), Fire);
}

#[test]
fn letting_go_of_win_first_still_hides_the_whole_press() {
    let mut c = Chord::default();
    assert_eq!(c.space(true, true), Fire);
    assert_eq!(c.space(true, false), Swallow);
    assert_eq!(c.space(false, false), Swallow);
    assert_eq!(c.space(true, false), Pass);
}

#[test]
fn ordinary_spaces_are_untouched() {
    let mut c = Chord::default();
    assert_eq!([c.space(true, false), c.space(true, true), c.space(false, true)], [Pass, Pass, Pass]);
    assert_eq!(c.space(true, true), Fire);
}
