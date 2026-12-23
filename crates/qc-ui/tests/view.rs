//! Trạng thái cửa sổ: gõ, nhận kết quả, chọn, mở.

use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_ui::view::{Action, ROWS, View};

fn hits(names: &[&str]) -> Vec<FileHit> {
    names.iter().map(|n| FileHit { path: format!(r"D:\{n}").into_bytes(), is_dir: false, size: 1, mtime: 0 }).collect()
}

fn files(id: u32, names: &[&str]) -> Response {
    let hits = hits(names);
    Response { id, body: Answer::Files { total: hits.len() as u64, updating: false, hits } }
}

fn many(id: u32, n: usize) -> Response {
    let names: Vec<String> = (0..n).map(|i| format!("{i}.txt")).collect();
    files(id, &names.iter().map(String::as_str).collect::<Vec<_>>())
}

fn view() -> View {
    let mut v = View::new(25200);
    v.connected();
    v
}

fn open(name: &str) -> Action {
    Action::Open(format!(r"D:\{name}").into_bytes())
}

/// Gõ và trả về số thứ tự của truy vấn được gửi.
fn typed(v: &mut View, text: &str) -> u32 {
    v.typed(text).expect("phải gửi truy vấn").id
}

#[test]
fn typing_asks_the_service_with_the_local_time_zone() {
    let Some(Request { body: Ask::Search { limit, utc_offset, text }, .. }) = view().typed("hoa don") else { panic!() };
    assert_eq!((limit, utc_offset, text.as_str()), (50, 25200, "hoa don"));
}

#[test]
fn an_unchanged_text_is_not_asked_again() {
    let mut v = view();
    typed(&mut v, "a");
    assert_eq!(v.typed("a"), None);
}

#[test]
fn late_answers_to_older_queries_are_ignored() {
    let mut v = view();
    let old = typed(&mut v, "a");
    let new = typed(&mut v, "ab");
    assert_eq!(v.answer(files(new, &["ab.txt"])), Action::None);
    v.answer(files(old, &["a.txt", "b.txt"]));
    assert_eq!(v.hits(), hits(&["ab.txt"]));
}

#[test]
fn clearing_the_text_clears_the_list_at_once() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt"]));
    assert_eq!(v.typed("  "), None);
    assert!(v.hits().is_empty());
    v.answer(files(id, &["a.txt"]));
    assert!(v.hits().is_empty(), "câu trả lời muộn không được hiện lại");
}

#[test]
fn enter_opens_the_selected_file_and_ctrl_enter_its_folder() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt", "b.txt"]));
    assert_eq!(v.enter(false), open("a.txt"));
    v.step(1);
    assert_eq!(v.enter(false), open("b.txt"));
    assert_eq!(v.enter(true), Action::Reveal(br"D:\b.txt".to_vec()));
}

/// Gõ nhanh rồi Enter ngay không được mở nhầm file của lần tìm trước.
#[test]
fn enter_before_the_answer_waits_for_it() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["sai.txt"]));
    let id = typed(&mut v, "ab");
    assert_eq!(v.enter(false), Action::None);
    assert_eq!(v.answer(files(id, &["dung.txt"])), open("dung.txt"));
}

#[test]
fn typing_more_cancels_a_waiting_enter() {
    let mut v = view();
    typed(&mut v, "a");
    v.enter(false);
    let id = typed(&mut v, "ab");
    assert_eq!(v.answer(files(id, &["x.txt"])), Action::None);
}

#[test]
fn enter_without_results_does_nothing() {
    let mut v = view();
    assert_eq!(v.enter(false), Action::None);
    let id = typed(&mut v, "a");
    v.answer(files(id, &[]));
    assert_eq!(v.enter(false), Action::None);
    assert!(v.footer().contains("Không tìm thấy"), "{}", v.footer());
}

#[test]
fn selection_stays_inside_the_list_and_scrolls_with_it() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(many(id, 20));
    v.step(-1);
    assert_eq!((v.selected(), v.top()), (0, 0));
    v.step(ROWS as isize);
    assert_eq!((v.selected(), v.top()), (ROWS, 1));
    v.step(100);
    assert_eq!((v.selected(), v.top()), (19, 20 - ROWS));
    v.step(-100);
    assert_eq!((v.selected(), v.top()), (0, 0));
}

#[test]
fn the_wheel_scrolls_and_the_mouse_selects_visible_rows() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(many(id, 20));
    v.scroll(3);
    assert_eq!((v.selected(), v.top()), (3, 3), "mục chọn phải luôn nhìn thấy");
    v.scroll(100);
    assert_eq!(v.top(), 20 - ROWS);
    v.scroll(-100);
    assert_eq!((v.selected(), v.top()), (ROWS - 1, 0));
    assert!(v.point(2));
    assert_eq!(v.selected(), 2);
    assert!(!v.point(ROWS), "ngoài vùng nhìn thấy");
    let id = typed(&mut v, "ab");
    v.answer(many(id, 2));
    assert_eq!((v.selected(), v.top()), (0, 0));
    assert!(!v.point(5));
}

#[test]
fn bad_filters_are_explained_in_place_of_results() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt"]));
    let id = typed(&mut v, "size:abc");
    v.answer(Response { id, body: Answer::BadQuery("Không hiểu size:abc".into()) });
    assert!(v.hits().is_empty());
    assert_eq!(v.footer(), "Không hiểu size:abc");
}

#[test]
fn features_of_later_versions_say_so() {
    for text in ["g thời tiết", "td warehouse", "nd:abc"] {
        let mut v = view();
        assert_eq!(v.typed(text), None, "{text}");
        assert!(v.footer().contains("chưa có"), "{text}: {}", v.footer());
    }
}

#[test]
fn a_lost_service_can_be_started_with_enter() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt"]));
    v.disconnected();
    assert!(v.hits().is_empty());
    assert!(v.footer().contains("chưa chạy"), "{}", v.footer());
    assert_eq!(v.enter(false), Action::StartService);
    let again = v.connected().expect("nối lại thì hỏi lại câu đang gõ");
    v.answer(files(again.id, &["a.txt"]));
    assert_eq!(v.enter(false), open("a.txt"));
}

#[test]
fn typing_while_disconnected_is_asked_after_reconnecting() {
    let mut v = View::new(0);
    v.typed("abc");
    let r = v.connected().unwrap();
    assert!(matches!(r.body, Ask::Search { text, .. } if text == "abc"));
}

fn drives(state: DriveState, problem: &str) -> Answer {
    let ready = DriveStatus { letter: 'C', state: DriveState::Ready, entries: 1, problem: String::new() };
    Answer::Status(vec![ready, DriveStatus { letter: 'D', state, entries: 0, problem: problem.into() }])
}

#[test]
fn unfinished_drives_are_reported_and_asked_again() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(Response { id, body: Answer::Files { total: 1, updating: true, hits: hits(&["a.txt"]) } });
    assert!(v.needs_refresh());
    v.answer(Response { id: 0, body: drives(DriveState::Scanning, "") });
    assert!(v.footer().contains("D:"), "{}", v.footer());
    assert!(v.needs_refresh());
    v.answer(Response { id: 0, body: drives(DriveState::Failed, "ổ bị khóa") });
    assert!(v.footer().contains("ổ bị khóa"), "{}", v.footer());
    assert!(!v.needs_refresh(), "ổ hỏng thì không hỏi lại liên tục");
}

#[test]
fn refreshing_keeps_the_chosen_file() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt", "b.txt", "c.txt"]));
    v.step(1);
    let id = v.refresh().unwrap().id;
    v.answer(files(id, &["moi.txt", "a.txt", "b.txt"]));
    assert_eq!(v.enter(false), open("b.txt"));
}

#[test]
fn the_footer_counts_results() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(Response { id, body: Answer::Files { total: 1_234_567, updating: false, hits: hits(&["a.txt"]) } });
    assert!(v.footer().contains("1.234.567"), "{}", v.footer());
}

#[test]
fn a_notice_stays_until_the_next_change() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt"]));
    v.notice("Không mở được".into());
    assert_eq!(v.footer(), "Không mở được");
    typed(&mut v, "ab");
    assert_ne!(v.footer(), "Không mở được");
}

#[test]
fn a_click_opens_what_is_under_the_mouse_even_while_searching() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt", "b.txt"]));
    typed(&mut v, "ab");
    assert_eq!(v.click(1, false), open("b.txt"));
    assert_eq!(v.click(1, true), Action::Reveal(br"D:\b.txt".to_vec()));
    assert_eq!(v.click(2, false), Action::None);
}
