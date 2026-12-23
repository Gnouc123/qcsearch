//! Trạng thái cửa sổ: gõ, nhận kết quả, chọn, mở.

use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_ui::content::needle::Snippet;
use qc_ui::content::scan::{Progress, Skipped};
use qc_ui::view::{Action, Line, ROWS, View};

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
    let mut v = View::new(25200, vec![r"C:\Users\A\Desktop".into()]);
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
    for text in ["g thời tiết", "td warehouse"] {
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
    let mut v = View::new(0, Vec::new());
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

// ----- Tìm trong nội dung -----

/// Gõ câu tìm nội dung và nhận danh sách file cần đọc. Trả về số của lượt tìm.
fn reading(v: &mut View, text: &str, names: &[&str]) -> u32 {
    assert_eq!(v.typed(text), None, "chưa hỏi khi còn đang gõ");
    assert!(v.is_typing_content());
    let id = v.start_content().expect("phải hỏi danh sách file").id;
    v.answer(candidates(id, false, names));
    id
}

fn candidates(id: u32, more: bool, names: &[&str]) -> Response {
    let files = hits(names);
    Response { id, body: Answer::Candidates { total: files.len() as u64, more, updating: false, files } }
}

fn progress(checked: usize, names: &[&str], done: bool) -> Progress {
    let snippet = Snippet { text: "có abc ở đây".into(), hit: 4..7 };
    let found = hits(names).into_iter().map(|h| (h, snippet.clone())).collect();
    Progress { found, checked, skipped: Skipped::default(), done }
}

#[test]
fn a_content_search_asks_for_files_once_typing_pauses() {
    let mut v = view();
    assert_eq!(v.typed("nd:\"số lô\" ext:docx"), None);
    let Some(Request { id, body: Ask::Content { utc_offset, text, folders } }) = v.start_content() else { panic!() };
    assert_eq!((utc_offset, text.as_str()), (25200, "nd:\"số lô\" ext:docx"));
    assert_eq!(folders, [r"C:\Users\A\Desktop"]);
    assert!(!v.is_typing_content());
    assert!(v.take_job().is_none(), "chưa có danh sách file");
    v.answer(candidates(id, true, &["a.docx"]));
    assert!(v.take_job().is_none(), "danh sách chưa đủ");
    v.answer(candidates(id, false, &["b.docx"]));
    let job = v.take_job().unwrap();
    assert_eq!((job.id, job.files), (id, hits(&["a.docx", "b.docx"])));
    assert!(v.take_job().is_none(), "chỉ đọc một lần");
}

#[test]
fn content_results_are_added_below_without_moving_the_choice() {
    let mut v = view();
    let id = reading(&mut v, "nd:abc", &["a.txt", "b.txt", "c.txt"]);
    v.progress(id, progress(1, &["a.txt"], false));
    assert!(v.footer().contains("1/3"), "{}", v.footer());
    v.progress(id, progress(2, &["b.txt"], false));
    v.step(1);
    v.progress(id, progress(3, &["c.txt"], false));
    v.progress(id, progress(3, &[], true));
    assert_eq!(v.enter(false), open("b.txt"));
    assert!(matches!(v.lines().next(), Some(Line::File(_, Some(s))) if &s.text[s.hit.clone()] == "abc"));
    assert_eq!(v.lines().count(), 3);
    assert!(v.footer().contains("Thấy 3"), "{}", v.footer());
}

#[test]
fn enter_before_any_content_result_does_not_open_a_later_one() {
    let mut v = view();
    assert_eq!(v.typed("nd:abc"), None);
    let id = v.start_content().unwrap().id;
    assert_eq!(v.enter(false), Action::None);
    assert_eq!(v.answer(candidates(id, false, &["a.txt"])), Action::None);
    v.progress(id, progress(1, &["a.txt"], true));
    assert_eq!(v.enter(false), open("a.txt"));
}

#[test]
fn progress_of_an_older_content_search_is_ignored() {
    let mut v = view();
    let id = reading(&mut v, "nd:abc", &["a.txt"]);
    v.typed("nd:abcd");
    v.progress(id, progress(1, &["a.txt"], true));
    assert!(v.hits().is_empty());
    v.typed("abc");
    assert!(!v.is_typing_content());
    assert_eq!(v.start_content(), None);
}

#[test]
fn the_footer_tells_where_nothing_was_found_and_what_was_skipped() {
    let mut v = view();
    let id = reading(&mut v, "nd:abc", &["a.txt", "b.txt", "c.txt"]);
    let skipped = Skipped { big: 0, cloud: 2, unreadable: 1 };
    v.progress(id, Progress { skipped, ..progress(3, &[], true) });
    let text = v.footer();
    for part in ["Không thấy", "3 file", "Desktop", "2 chỉ có trên OneDrive", "1 không đọc được", "path:"]
    {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("50 MB"), "{text}");
    let id = reading(&mut v, "nd:\"số lô\" path:D:\\", &["a.txt"]);
    v.progress(id, progress(1, &[], true));
    assert!(!v.footer().contains("Desktop") && v.footer().contains("không dấu"), "{}", v.footer());
    reading(&mut v, "nd:abc ext:exe", &[]);
    assert!(v.take_job().is_none());
    assert!(v.footer().contains("Không có file"), "{}", v.footer());
}

#[test]
fn too_short_or_wrong_content_searches_are_explained() {
    let mut v = view();
    assert_eq!(v.typed("nd:a"), None);
    assert!(!v.is_typing_content());
    assert!(v.footer().contains("2 chữ"), "{}", v.footer());
    let id = v.typed("nd:abc size:xyz").expect("dịch vụ giải thích lỗi").id;
    v.answer(Response { id, body: Answer::BadQuery("Không hiểu size:xyz".into()) });
    assert_eq!(v.footer(), "Không hiểu size:xyz");
}

#[test]
fn a_hidden_window_stops_the_content_search() {
    let mut v = view();
    let id = reading(&mut v, "nd:abc", &["a.txt", "b.txt"]);
    v.progress(id, progress(1, &["a.txt"], false));
    v.stop();
    assert!(v.footer().contains("dừng"), "{}", v.footer());
    v.progress(id, progress(2, &["b.txt"], true));
    assert_eq!(v.hits().len(), 1);
}

#[test]
fn a_content_search_starts_again_after_reconnecting() {
    let mut v = view();
    let id = reading(&mut v, "nd:abc", &["a.txt"]);
    v.disconnected();
    v.progress(id, progress(1, &["a.txt"], true));
    assert!(v.hits().is_empty());
    assert!(matches!(v.connected(), Some(Request { body: Ask::Content { .. }, .. })));
}

#[test]
fn the_last_row_offers_to_look_inside_files() {
    let mut v = view();
    let id = typed(&mut v, "hoa don ext:pdf");
    v.answer(files(id, &["a.pdf"]));
    assert!(matches!(v.lines().last(), Some(Line::Offer(t)) if t.contains("hoa don") && !t.contains("ext")));
    assert_eq!(v.len(), 2);
    v.step(5);
    assert_eq!(v.enter(false), Action::Type("nd:\"hoa don\" ext:pdf".into()));
    assert_eq!(v.click(1, true), Action::Type("nd:\"hoa don\" ext:pdf".into()));
    // Danh sách tự làm mới thì vẫn chọn dòng đó.
    let id = v.refresh().unwrap().id;
    v.answer(files(id, &["a.pdf", "b.pdf"]));
    assert_eq!(v.selected(), 2);
    let id = typed(&mut v, "ext:pdf");
    v.answer(files(id, &["a.pdf"]));
    assert_eq!(v.len(), 1, "không có chữ thì không mời");
}
