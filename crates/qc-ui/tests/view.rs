//! Trạng thái cửa sổ: gõ, nhận kết quả, chọn, mở.

use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_ui::apps::App;
use qc_ui::content::needle::Snippet;
use qc_ui::content::scan::{Progress, Skipped};
use qc_ui::history::{History, Item, Past};
use qc_ui::view::{Action, How, Line, ROWS, Scope, View, can_be_admin};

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
    assert_eq!(v.enter(How::Open), open("a.txt"));
    v.step(1);
    assert_eq!(v.enter(How::Open), open("b.txt"));
    assert_eq!(v.enter(How::Folder), Action::Reveal(br"D:\b.txt".to_vec()));
}

/// Gõ nhanh rồi Enter ngay không được mở nhầm file của lần tìm trước.
#[test]
fn enter_before_the_answer_waits_for_it() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["sai.txt"]));
    let id = typed(&mut v, "ab");
    assert_eq!(v.enter(How::Open), Action::None);
    assert_eq!(v.answer(files(id, &["dung.txt"])), open("dung.txt"));
}

#[test]
fn typing_more_cancels_a_waiting_enter() {
    let mut v = view();
    typed(&mut v, "a");
    v.enter(How::Open);
    let id = typed(&mut v, "ab");
    assert_eq!(v.answer(files(id, &["x.txt"])), Action::None);
}

#[test]
fn enter_without_results_does_nothing() {
    let mut v = view();
    assert_eq!(v.enter(How::Open), Action::None);
    let id = typed(&mut v, "ext:xyz");
    v.answer(files(id, &[]));
    assert_eq!(v.enter(How::Open), Action::None);
    assert!(v.footer().contains("Không tìm thấy"), "{}", v.footer());
}

#[test]
fn selection_stays_inside_the_list_and_scrolls_with_it() {
    let mut v = view();
    let id = typed(&mut v, "ext:a");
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
    let id = typed(&mut v, "ext:a");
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
    let id = typed(&mut v, "ext:ab");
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
fn a_lost_service_can_be_started_with_enter() {
    let mut v = view();
    let id = typed(&mut v, "a");
    v.answer(files(id, &["a.txt"]));
    v.disconnected();
    assert!(v.hits().is_empty());
    assert!(v.footer().contains("chưa chạy"), "{}", v.footer());
    assert_eq!(v.enter(How::Open), Action::StartService);
    let again = v.connected().expect("nối lại thì hỏi lại câu đang gõ");
    v.answer(files(again.id, &["a.txt"]));
    assert_eq!(v.enter(How::Open), open("a.txt"));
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
    assert_eq!(v.enter(How::Open), open("b.txt"));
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
    let id = typed(&mut v, "ext:a");
    v.answer(files(id, &["a.txt", "b.txt"]));
    typed(&mut v, "ext:ab");
    assert_eq!(v.click(1, How::Open), open("b.txt"));
    assert_eq!(v.click(1, How::Folder), Action::Reveal(br"D:\b.txt".to_vec()));
    assert_eq!(v.click(2, How::Open), Action::None);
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
    Progress { found, checked, skipped: Skipped::default(), pictures: false, done }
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
    assert_eq!(v.enter(How::Open), open("b.txt"));
    assert!(matches!(v.lines().next(), Some(Line::File(_, Some(s))) if &s.text[s.hit.clone()] == "abc"));
    assert_eq!(v.lines().count(), 3);
    assert!(v.footer().contains("Thấy 3"), "{}", v.footer());
}

#[test]
fn enter_before_any_content_result_does_not_open_a_later_one() {
    let mut v = view();
    assert_eq!(v.typed("nd:abc"), None);
    let id = v.start_content().unwrap().id;
    assert_eq!(v.enter(How::Open), Action::None);
    assert_eq!(v.answer(candidates(id, false, &["a.txt"])), Action::None);
    v.progress(id, progress(1, &["a.txt"], true));
    assert_eq!(v.enter(How::Open), open("a.txt"));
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
    for part in ["Không thấy", "3 file", "Desktop", "2 chỉ có trên OneDrive", "1 không đọc được", "nút lọc"]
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
    assert!(matches!(v.lines().last(), Some(Line::Offer(t)) if t.main.contains("hoa don") && !t.main.contains("ext")));
    assert_eq!(v.len(), 2);
    v.step(5);
    assert_eq!(v.enter(How::Open), Action::Look(Scope::Inside, "hoa don ext:pdf".into()));
    assert_eq!(v.click(1, How::Folder), Action::Look(Scope::Inside, "hoa don ext:pdf".into()));
    // Danh sách tự làm mới thì vẫn chọn dòng đó.
    let id = v.refresh().unwrap().id;
    v.answer(files(id, &["a.pdf", "b.pdf"]));
    assert_eq!(v.selected(), 2);
    let id = typed(&mut v, "ext:pdf");
    v.answer(files(id, &["a.pdf"]));
    assert_eq!(v.len(), 1, "không có chữ thì không mời");
}

// ----- Ứng dụng -----

const NOW: u64 = 1_800_000_000;

fn app_path(name: &str) -> Vec<u8> {
    format!("shell:AppsFolder\\{name}").into_bytes()
}

fn with_apps(names: &[&str]) -> View {
    let mut v = view();
    v.set_apps(names.iter().map(|n| App::new((*n).into(), app_path(n))).collect());
    v
}

/// Các dòng đang có, viết gọn.
fn shown(v: &View) -> Vec<String> {
    v.lines()
        .map(|l| match l {
            Line::App(a) => a.name.clone(),
            Line::File(h, _) => String::from_utf8_lossy(&h.path).into_owned(),
            Line::Offer(_) => "...".into(),
            Line::Card(c) => c.main.replace('\u{A0}', " "),
            Line::Past(Past::Query(q)) => format!("? {q}"),
            Line::Past(Past::Opened(i, _)) => {
                i.app.clone().unwrap_or_else(|| String::from_utf8_lossy(&i.path).into_owned())
            }
        })
        .collect()
}

#[test]
fn apps_are_listed_above_files_without_waiting_for_the_service() {
    let mut v = with_apps(&["Zalo", "Zoom"]);
    let id = typed(&mut v, "zalo");
    assert_eq!(shown(&v), ["Zalo"]);
    assert_eq!(v.enter(How::Open), Action::Open(app_path("Zalo")), "không phải chờ dịch vụ");
    v.answer(files(id, &["zalo.txt"]));
    assert_eq!(shown(&v), ["Zalo", r"D:\zalo.txt", "...", "..."]);
    assert_eq!(v.enter(How::Admin), Action::RunAsAdmin(app_path("Zalo")));
    v.step(1);
    assert_eq!(v.enter(How::Open), open("zalo.txt"));
    assert_eq!(v.enter(How::Folder), Action::Reveal(br"D:\zalo.txt".to_vec()));
    assert_eq!(v.click(0, How::Open), Action::Open(app_path("Zalo")));
}

#[test]
fn the_chosen_app_stays_chosen_when_files_arrive() {
    let mut v = with_apps(&["Word", "WordPad"]);
    let id = typed(&mut v, "word");
    v.step(1);
    v.answer(files(id, &["word.txt"]));
    assert_eq!(v.enter(How::Open), Action::Open(app_path("WordPad")));
    v.step(1);
    let id = v.refresh().unwrap().id;
    v.answer(files(id, &["moi.txt", "word.txt"]));
    assert_eq!(v.enter(How::Open), open("word.txt"), "làm mới vẫn giữ file đang chọn");
}

/// Đã đi xuống phần file thì Enter mở file của câu mới, không quay lên mở ứng dụng.
#[test]
fn enter_on_an_old_file_waits_for_the_new_ones() {
    let mut v = with_apps(&["Word"]);
    let id = typed(&mut v, "wor");
    v.answer(files(id, &["cu.txt"]));
    let id = typed(&mut v, "word");
    assert_eq!(v.selected(), 0);
    v.step(1);
    assert_eq!(v.enter(How::Open), Action::None);
    assert_eq!(v.answer(files(id, &["moi.txt"])), open("moi.txt"));
}

#[test]
fn apps_work_while_the_service_is_off() {
    let mut v = with_apps(&["Zalo"]);
    v.disconnected();
    v.typed("zalo");
    assert_eq!(shown(&v), ["Zalo", "...", "..."]);
    assert!(v.footer().contains("chưa chạy"), "{}", v.footer());
    assert_eq!(v.enter(How::Open), Action::Open(app_path("Zalo")));
    v.step(1);
    assert_eq!(v.enter(How::Open), Action::StartService);
    assert!(v.connected().is_some());
    assert_eq!(shown(&v), ["Zalo"]);
    v.disconnected();
    assert_eq!(shown(&v), ["Zalo", "...", "..."]);
    v.typed("khong co");
    assert_eq!(v.enter(How::Open), Action::StartService);
}

#[test]
fn a_new_app_list_is_used_at_once() {
    let mut v = view();
    let id = typed(&mut v, "zalo");
    v.answer(files(id, &["a.txt", "b.txt"]));
    v.step(1);
    v.set_apps(vec![App::new("Zalo".into(), app_path("Zalo"))]);
    assert_eq!(shown(&v)[0], "Zalo");
    assert_eq!(v.enter(How::Open), open("b.txt"), "dòng đang chọn không đổi");
}

#[test]
fn filters_and_content_searches_show_no_apps() {
    let mut v = with_apps(&["Zalo"]);
    for text in ["zalo ext:pdf", "nd:zalo", "g zalo", ""] {
        v.typed("zalo");
        v.typed(text);
        assert!(!shown(&v).contains(&"Zalo".into()), "{text}");
    }
}

#[test]
fn an_app_without_files_is_not_called_nothing_found() {
    let mut v = with_apps(&["Zalo"]);
    let id = typed(&mut v, "zalo");
    v.answer(files(id, &[]));
    assert!(!v.footer().contains("Không tìm thấy"), "{}", v.footer());
}

// ----- Lịch sử -----

/// Gõ, mở kết quả đầu tiên, rồi báo là đã mở được.
fn open_first(v: &mut View, text: &str, name: &str, now: u64) {
    let id = typed(v, text);
    v.answer(files(id, &[name]));
    let action = v.enter(How::Open);
    v.stop();
    v.typed("");
    v.done(&action, true, now);
}

#[test]
fn only_what_was_really_opened_is_remembered() {
    let mut v = view();
    assert!(v.take_changed_history().is_none());
    let id = typed(&mut v, "hoa");
    v.answer(files(id, &["a.pdf"]));
    assert!(v.history().is_empty(), "chỉ gõ thì không lưu");
    let action = v.enter(How::Open);
    v.done(&action, false, NOW);
    assert!(v.history().is_empty(), "không mở được thì không lưu");
    open_first(&mut v, "hoa don", "a.pdf", NOW);
    assert_eq!(History::parse(&v.take_changed_history().unwrap()), *v.history());
    assert!(v.take_changed_history().is_none(), "chỉ ghi file khi có thay đổi");
    v.typed("");
    assert!(v.recall());
    assert_eq!(shown(&v), [r"D:\a.pdf", "? hoa don"]);
}

#[test]
fn the_history_is_recalled_only_from_an_empty_box() {
    let mut v = view();
    assert!(v.recall());
    assert!(v.footer().contains("Chưa có"), "{}", v.footer());
    open_first(&mut v, "hoa don", "a.pdf", NOW);
    typed(&mut v, "b");
    assert!(!v.recall());
    v.typed("");
    assert!(v.recall());
    assert_eq!(v.selected(), 0);
    assert!(!v.recall(), "đang xem rồi thì phím lên chỉ di chuyển");
    assert_eq!(v.enter(How::Open), open("a.pdf"));
    v.step(1);
    assert_eq!(v.enter(How::Open), Action::Look(Scope::All, "hoa don".into()));
    typed(&mut v, "hoa don");
    assert!(shown(&v).is_empty(), "gõ chữ thì thôi xem lịch sử");
}

#[test]
fn leaving_the_history_goes_back_to_the_empty_box() {
    let mut v = view();
    open_first(&mut v, "hoa don", "a.pdf", NOW);
    v.recall();
    assert!(v.leave_history());
    assert!(v.is_empty() && !v.leave_history());
    v.recall();
    v.stop();
    assert!(v.is_empty(), "ẩn cửa sổ thì lần sau mở ra trống");
}

#[test]
fn one_entry_can_be_deleted() {
    let mut v = view();
    open_first(&mut v, "mot", "a.pdf", NOW);
    open_first(&mut v, "hai", "b.pdf", NOW + 1);
    v.take_changed_history();
    assert!(!v.delete(), "chưa xem lịch sử thì phím Delete vẫn của ô nhập");
    v.recall();
    v.step(3);
    assert!(v.delete());
    assert_eq!(shown(&v), [r"D:\b.pdf", "? hai", r"D:\a.pdf"]);
    assert_eq!(v.selected(), 2);
    assert_eq!(History::parse(&v.take_changed_history().unwrap()), *v.history());
    for _ in 0..3 {
        assert!(v.delete());
    }
    assert!(v.is_empty() && v.history().is_empty());
    assert_eq!(v.enter(How::Open), Action::None);
}

#[test]
fn the_history_can_be_cleared_and_turned_off() {
    let mut v = view();
    open_first(&mut v, "mot", "a.pdf", NOW);
    v.recall();
    v.clear_history();
    assert!(v.is_empty() && v.history().is_empty());
    assert!(v.take_changed_history().is_some());
    v.keep_history(false);
    open_first(&mut v, "hai", "b.pdf", NOW);
    assert!(v.history().is_empty());
    v.recall();
    assert!(v.footer().contains("tắt"), "{}", v.footer());
}

// ----- Mục mở gần đây khi chưa gõ gì -----

/// Đã mở b.pdf, rồi Zalo, rồi a.pdf.
fn with_recent() -> View {
    let mut v = with_apps(&["Zalo"]);
    let mut h = History::default();
    h.add("hai", Item { path: br"D:\b.pdf".into(), app: None, is_dir: false }, NOW);
    h.add("za", Item { path: app_path("Zalo"), app: Some("Zalo".into()), is_dir: false }, NOW + 1);
    h.add("mot", Item { path: br"D:\a.pdf".into(), app: None, is_dir: false }, NOW + 2);
    v.set_history(h);
    v.show_recent(true);
    v
}

#[test]
fn the_empty_box_lists_recently_opened_items_only_when_asked_to() {
    let mut v = with_recent();
    assert_eq!(shown(&v), [r"D:\a.pdf", "Zalo", r"D:\b.pdf"], "chỉ mục đã mở, không có câu đã gõ");
    assert!(v.footer().contains("Mở gần đây"), "{}", v.footer());
    assert_eq!(v.enter(How::Open), open("a.pdf"));
    v.show_recent(false);
    assert!(v.is_empty());
    v.show_recent(true);
    v.keep_history(false);
    assert!(v.is_empty(), "tắt lịch sử thì không hiện");
}

#[test]
fn recent_items_give_way_to_what_is_typed_and_come_back() {
    let mut v = with_recent();
    let id = typed(&mut v, "hoa");
    v.answer(files(id, &["hoa.txt"]));
    assert_eq!(shown(&v)[0], r"D:\hoa.txt");
    assert!(!shown(&v).contains(&r"D:\a.pdf".to_owned()));
    v.typed("");
    assert_eq!(shown(&v).len(), 3);
    v.look(Scope::Apps, "");
    assert_eq!(shown(&v), ["Zalo"]);
    v.look(Scope::Images, "");
    assert!(v.is_empty());
}

#[test]
fn recent_items_fit_the_window_and_follow_new_openings() {
    let mut v = view();
    v.show_recent(true);
    for i in 0..ROWS as u64 + 3 {
        open_first(&mut v, "x", &format!("{i}.txt"), NOW + i);
    }
    assert_eq!(v.len(), ROWS);
    assert_eq!(shown(&v)[0], format!(r"D:\{}.txt", ROWS + 2));
}

#[test]
fn recent_items_work_without_the_service() {
    let mut v = with_recent();
    v.disconnected();
    assert!(v.footer().contains("chưa chạy") && !v.footer().contains("Bấm Enter"), "{}", v.footer());
    assert_eq!(v.enter(How::Open), open("a.pdf"));
    v.step(1);
    v.connected();
    assert_eq!((v.len(), v.selected()), (3, 1));
}

#[test]
fn up_reaches_the_whole_history_only_from_the_first_recent_item() {
    let mut v = with_recent();
    v.step(1);
    assert!(!v.recall());
    v.step(-1);
    assert!(v.recall());
    assert_eq!(v.len(), 6);
    v.leave_history();
    assert_eq!(v.len(), 3);
}

#[test]
fn delete_removes_a_recent_item_only_after_it_was_chosen() {
    let mut v = with_recent();
    typed(&mut v, "x");
    v.typed("");
    assert!(!v.delete(), "giữ Delete để xóa chữ thì không được xóa lan sang danh sách");
    v.step(2);
    assert!(v.delete());
    assert_eq!((shown(&v), v.selected()), (vec![r"D:\a.pdf".into(), "Zalo".into()], 1));
    assert_eq!(History::parse(&v.take_changed_history().unwrap()), *v.history());
    v.clear_history();
    assert!(v.is_empty());
}

#[test]
fn opened_apps_and_files_rise_in_the_ranking() {
    let mut v = with_apps(&["Word", "WordPad"]);
    v.typed("wordp");
    let action = v.enter(How::Open);
    v.done(&action, true, NOW);
    open_first(&mut v, "bao cao", "a.pdf", NOW);
    v.typed("wor");
    assert_eq!(shown(&v), ["WordPad", "Word"]);
    let Request { id: 0, body: Ask::Usage(list) } = v.usage(NOW) else { panic!() };
    assert_eq!(list.iter().map(|(p, _)| p.as_slice()).collect::<Vec<_>>(), [br"D:\a.pdf"]);
    assert!(list[0].1 > 0);
}

#[test]
fn a_reopened_app_keeps_its_name() {
    let mut h = History::default();
    h.add("", Item { path: app_path("Zalo"), app: Some("Zalo".into()), is_dir: false }, NOW);
    let mut v = view();
    v.set_history(h);
    v.recall();
    let action = v.enter(How::Open);
    v.done(&action, true, NOW + 5);
    v.stop();
    v.recall();
    assert_eq!(shown(&v), ["Zalo"]);
}

// ----- Máy tính và đổi đơn vị -----

fn copy(text: &str) -> Action {
    Action::Copy(text.into())
}

#[test]
fn a_sum_is_answered_at_once_above_everything() {
    let mut v = with_apps(&["200 Game"]);
    let id = typed(&mut v, "15% * 200");
    assert_eq!(shown(&v), ["= 30"]);
    assert_eq!(v.enter(How::Open), copy("30"), "không phải chờ dịch vụ");
    v.answer(files(id, &["15% 200.txt"]));
    assert_eq!(shown(&v)[..2], ["= 30", r"D:\15% 200.txt"]);
    assert_eq!(v.enter(How::Open), copy("30"));
    v.step(1);
    assert_eq!(v.enter(How::Open), open("15% 200.txt"));
    typed(&mut v, "15");
    assert!(!shown(&v).contains(&"= 30".into()));
}

#[test]
fn units_are_converted_and_copied_with_the_decimal_mark_of_windows() {
    let mut v = view();
    v.typed("5 ft sang m");
    assert_eq!(shown(&v), ["1,524 m"]);
    assert_eq!(v.enter(How::Open), copy("1,524"));
    v.set_decimal('.');
    v.typed("5 ft to m");
    assert_eq!((shown(&v)[0].as_str(), v.enter(How::Open)), ("1,524 m", copy("1.524")));
}

#[test]
fn an_impossible_sum_is_explained_and_not_copied() {
    let mut v = view();
    v.typed("5/0");
    assert!(shown(&v)[0].contains("chia"));
    assert_eq!(v.enter(How::Open), Action::None);
}

#[test]
fn sums_work_while_the_service_is_off() {
    let mut v = view();
    v.disconnected();
    v.typed("2+3");
    assert_eq!(shown(&v)[0], "= 5");
    assert_eq!(v.enter(How::Open), copy("5"));
    v.connected();
    assert_eq!(shown(&v), ["= 5"]);
}

#[test]
fn a_new_app_list_does_not_move_the_choice_from_a_sum() {
    let mut v = view();
    let id = typed(&mut v, "2+3");
    v.answer(files(id, &["a.txt"]));
    v.set_apps(vec![App::new("2 3".into(), app_path("23"))]);
    assert_eq!(v.enter(How::Open), copy("5"));
    v.step(2);
    let before = v.enter(How::Open);
    assert_eq!(before, open("a.txt"));
    v.set_apps(Vec::new());
    assert_eq!(v.enter(How::Open), before);
}

#[test]
fn copying_is_not_kept_in_the_history() {
    let mut v = view();
    v.typed("2+3");
    let action = v.enter(How::Open);
    v.done(&action, true, NOW);
    assert!(v.history().is_empty());
}

// ----- Tìm trên web -----

fn browse(text: &str) -> Action {
    Action::Browse(qc_ui::web::Engine::Google.search_url(text))
}

#[test]
fn the_web_is_always_the_last_row_for_plain_words() {
    let mut v = view();
    let id = typed(&mut v, "hoa don");
    assert!(v.is_empty(), "chờ kết quả file để danh sách không nhảy");
    v.answer(files(id, &["a.pdf"]));
    v.step(9);
    assert!(matches!(v.lines().last(), Some(Line::Offer(c)) if c.main.contains("web") && c.main.contains("hoa don")));
    assert_eq!(v.enter(How::Open), browse("hoa don"));
    let id = v.refresh().unwrap().id;
    v.answer(files(id, &["a.pdf", "b.pdf"]));
    assert_eq!(v.enter(How::Open), browse("hoa don"), "làm mới vẫn giữ dòng đang chọn");
    for text in ["hoa ext:pdf", "!hoa", "a | b"] {
        let id = typed(&mut v, text);
        v.answer(files(id, &["a.pdf"]));
        assert_eq!(shown(&v)[0], r"D:\a.pdf");
        assert!(!v.lines().any(|l| matches!(l, Line::Offer(c) if c.main.contains("web"))), "{text}");
    }
}

/// Gõ nhanh rồi Enter mà không có file nào: không tự gửi chữ đã gõ ra ngoài.
#[test]
fn an_early_enter_never_opens_the_web() {
    let mut v = view();
    let id = typed(&mut v, "hoa don");
    assert_eq!(v.enter(How::Open), Action::None);
    assert_eq!(v.answer(files(id, &[])), Action::None);
    assert!(!v.is_empty());
}

#[test]
fn g_searches_the_web_even_without_the_service() {
    let mut v = view();
    v.disconnected();
    assert_eq!(v.typed("g thời tiết"), None);
    assert_eq!(shown(&v), ["..."]);
    assert_eq!(v.enter(How::Open), browse("thời tiết"));
    v.set_engine(qc_ui::web::Engine::Bing);
    v.typed("g abc");
    assert_eq!(v.enter(How::Open), Action::Browse("https://www.bing.com/search?q=abc".into()));
    v.typed("g ");
    assert!(v.is_empty());
    assert_eq!(v.enter(How::Open), Action::None);
    assert!(v.connected().is_none());
}

#[test]
fn suggestions_come_below_without_moving_the_choice() {
    let mut v = view();
    v.typed("g thoi");
    let (id, engine, text) = v.wants_suggestions().unwrap();
    assert_eq!((engine, text.as_str()), (qc_ui::web::Engine::Google, "thoi"));
    v.suggestions(id, vec!["thoi".into(), "thời tiết".into(), "thời trang".into()]);
    assert_eq!(v.len(), 3, "bỏ gợi ý trùng với chữ đã gõ");
    assert_eq!(v.enter(How::Open), browse("thoi"));
    v.step(1);
    assert_eq!(v.enter(How::Open), browse("thời tiết"));
    v.typed("g thoi t");
    v.suggestions(id, vec!["cũ".into()]);
    assert_eq!(v.len(), 3, "gợi ý muộn bị bỏ qua, gợi ý đang hiện giữ đến khi có gợi ý mới");
    let (id, ..) = v.wants_suggestions().unwrap();
    v.suggestions(id, Vec::new());
    assert_eq!(v.len(), 1);
}

#[test]
fn only_explicit_web_searches_ask_for_suggestions() {
    let mut v = view();
    for text in ["hoa don", "td warehouse", "g ", "", r"g D:\Kho\bí mật", r"g \\may\chung"] {
        v.typed(text);
        assert_eq!(v.wants_suggestions(), None, "{text}");
    }
}

// ----- Từ điển -----

fn entries(text: &str) -> Option<Vec<qc_core::dictionary::Entry>> {
    let english = "@go\t/gou/\n* động từ\n- đi\n=to go home+ về nhà\n- chạy\n!to go on\n- tiếp tục\n@went\n* xem go\n@good\n- tốt\n- ngoan\n";
    let data = qc_core::dictionary::build(english, "@kho\n- store\n@khó\n- hard\n@hóa đơn\n- invoice\n");
    Some(qc_core::dictionary::Dictionary::new(data).unwrap().find(text, 50))
}

fn looked_up(text: &str) -> View {
    let mut v = view();
    assert_eq!(v.typed(&format!("td {text}")), None);
    let (id, word) = v.take_lookup().expect("phải tra từ điển");
    assert_eq!(word, text);
    assert!(v.take_lookup().is_none(), "chỉ tra một lần");
    v.words(id, entries(text));
    v
}

#[test]
fn a_word_shows_its_meanings_then_similar_words() {
    let mut v = looked_up("go");
    assert_eq!(shown(&v), ["đi", "chạy", "tiếp tục", "good"]);
    let notes: Vec<String> = v.lines().map(|l| if let Line::Card(c) = l { c.note.clone() } else { panic!() }).collect();
    assert_eq!(notes[0], "go /gou/ · động từ · to go home: về nhà");
    assert_eq!(notes[2], "to go on");
    assert_eq!(notes[3], "tốt; ngoan");
    assert_eq!(v.enter(How::Open), copy("đi"));
    v.step(3);
    assert_eq!(v.enter(How::Open), Action::Look(Scope::Dictionary, "good".into()));
    assert!(v.footer().contains("Hồ Ngọc Đức"), "ghi nguồn dữ liệu: {}", v.footer());
}

#[test]
fn an_irregular_form_leads_to_its_base_word() {
    assert_eq!(looked_up("went").enter(How::Open), Action::Look(Scope::Dictionary, "go".into()));
}

#[test]
fn vietnamese_is_looked_up_without_accents() {
    assert_eq!(shown(&looked_up("hoa don")), ["invoice"]);
    assert_eq!(shown(&looked_up("kho")), ["store", "khó"]);
}

#[test]
fn unknown_words_and_a_missing_dictionary_are_explained() {
    let mut v = looked_up("zzz");
    assert!(v.is_empty() && v.footer().contains("Không có"), "{}", v.footer());
    assert_eq!(v.enter(How::Open), Action::None);
    v.typed("td a");
    let (id, _) = v.take_lookup().unwrap();
    v.words(id, None);
    assert!(v.footer().contains("Thiếu file từ điển"), "{}", v.footer());
    v.typed("td ");
    assert!(v.take_lookup().is_none());
}

#[test]
fn late_dictionary_answers_are_ignored_and_an_early_enter_waits() {
    let mut v = view();
    v.typed("td went");
    let (old, _) = v.take_lookup().unwrap();
    v.typed("td go");
    let (id, _) = v.take_lookup().unwrap();
    v.words(old, entries("went"));
    assert!(v.is_empty());
    assert_eq!(v.enter(How::Open), Action::None);
    assert_eq!(v.words(id, entries("go")), copy("đi"));
    v.typed("go");
    assert!(v.is_empty(), "thôi tra thì nghĩa biến mất");
}

#[test]
fn the_dictionary_works_while_the_service_is_off() {
    let mut v = looked_up("go");
    v.disconnected();
    assert_eq!(v.len(), 4);
    assert!(v.connected().is_none());
    assert_eq!(v.enter(How::Open), copy("đi"));
}

// ----- Gợi ý khi gõ bình thường, sao chép đường dẫn -----

#[test]
fn suggestions_while_typing_are_off_until_allowed() {
    let mut v = view();
    v.suggest_always(true);
    let id = typed(&mut v, "hoa don");
    let (asked, _, text) = v.wants_suggestions().unwrap();
    assert_eq!(text, "hoa don");
    // Gợi ý đến trước cả kết quả file vẫn nằm dưới cùng.
    v.suggestions(asked, vec!["hoa don dien tu".into()]);
    assert!(v.is_empty());
    v.answer(files(id, &["a.pdf"]));
    assert_eq!(shown(&v), [r"D:\a.pdf", "...", "...", "..."]);
    assert!(matches!(v.lines().last(), Some(Line::Offer(c)) if c.main == "hoa don dien tu"));
    let id = v.refresh().unwrap().id;
    v.answer(files(id, &["a.pdf"]));
    assert_eq!(v.len(), 4, "làm mới danh sách không làm mất gợi ý");
    let id = typed(&mut v, "hoa don x");
    v.answer(files(id, &["a.pdf"]));
    assert_eq!(v.len(), 3, "chữ mới thì bỏ gợi ý cũ");
    let (asked, ..) = v.wants_suggestions().unwrap();
    v.step(1);
    v.suggestions(asked, vec!["y".into()]);
    assert_eq!((v.len(), v.selected()), (4, 1));
    for text in ["hoa ext:pdf", r"D:\Kho", "a", "nd:abc", "!hoa", "5 ft sang m", "2+3"] {
        v.typed(text);
        assert_eq!(v.wants_suggestions(), None, "{text}");
    }
    v.suggest_always(false);
    v.typed("hoa don");
    assert_eq!(v.wants_suggestions(), None);
}

#[test]
fn the_path_of_the_chosen_row_can_be_copied() {
    let mut v = with_apps(&["Hoa"]);
    let id = typed(&mut v, "hoa");
    v.answer(files(id, &["Hóa đơn.pdf"]));
    assert_eq!(v.path(), None, "ứng dụng không có đường dẫn");
    v.step(1);
    assert_eq!(v.path().as_deref(), Some(r"D:\Hóa đơn.pdf"));
    v.step(1);
    assert_eq!(v.path(), None, "lời mời không có đường dẫn");
    open_first(&mut v, "b", "b.pdf", NOW);
    v.recall();
    assert_eq!(v.path().as_deref(), Some(r"D:\b.pdf"));
}

#[test]
fn only_apps_and_programs_can_be_opened_as_admin() {
    let item = |path: &str, app: Option<&str>, is_dir| Item { path: path.into(), app: app.map(Into::into), is_dir };
    assert!(can_be_admin(&item("shell:AppsFolder\\Zalo", Some("Zalo"), false)));
    for path in [r"D:\cai.exe", r"D:\CAI.EXE", r"D:\chay.bat", r"D:\Zalo.lnk"] {
        assert!(can_be_admin(&item(path, None, false)), "{path}");
    }
    for path in [r"D:\a.pdf", r"D:\exe", r"D:\a.exe.txt", "exe"] {
        assert!(!can_be_admin(&item(path, None, false)), "{path}");
    }
    assert!(!can_be_admin(&item(r"D:\thu muc.exe", None, true)));
}

#[test]
fn the_footer_tells_how_to_open_a_program_as_admin() {
    let mut v = with_apps(&["Zalo"]);
    let id = typed(&mut v, "zalo");
    v.answer(files(id, &["zalo.txt", "zalo.exe"]));
    let hinted = |v: &View| v.footer().contains("Ctrl+Shift+Enter: mở bằng quyền admin");
    assert!(hinted(&v), "{}", v.footer());
    v.step(1);
    assert!(!hinted(&v) && v.footer().contains("Ctrl+Enter: mở thư mục chứa"), "{}", v.footer());
    v.step(1);
    assert!(hinted(&v), "{}", v.footer());
}

/// Menu chuột phải còn mở thì danh sách có thể đổi; vẫn phải mở đúng thứ đã bấm.
#[test]
fn an_item_taken_earlier_is_opened_after_the_list_changed() {
    let mut v = with_apps(&["Zalo"]);
    typed(&mut v, "zalo");
    let item = v.item().unwrap();
    typed(&mut v, "khac");
    let action = v.open(item, How::Admin);
    assert_eq!(action, Action::RunAsAdmin(app_path("Zalo")));
    v.done(&action, true, NOW);
    assert!(v.history().boost(&app_path("Zalo"), NOW) > 0);
}

// ----- Các mục và tìm mọi thứ -----

fn asked(r: Option<Request>) -> (u32, String) {
    match r {
        Some(Request { id, body: Ask::Search { text, .. } }) => (id, text),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_scope_replaces_the_filter_words() {
    let mut v = with_apps(&["Hoa"]);
    typed(&mut v, "hoa");
    let (id, text) = asked(v.look(Scope::Images, "hoa"));
    assert_eq!((text.as_str(), v.text(), v.scope()), ("loai:anh hoa", "hoa", Scope::Images));
    v.answer(files(id, &["hoa.jpg"]));
    assert_eq!(shown(&v), [r"D:\hoa.jpg"], "không có ứng dụng, không có lời mời");
    assert_eq!(asked(v.typed("a | g b")).1, "loai:anh a | loai:anh g b");
    assert_eq!(asked(v.look(Scope::All, "hoa")).1, "hoa");
    assert_eq!(shown(&v)[0], "Hoa");
}

#[test]
fn every_scope_is_reached_with_tab_and_back() {
    let mut v = view();
    let mut seen = Vec::new();
    for _ in Scope::ALL {
        seen.push(v.scope());
        let next = v.next_scope(1);
        v.look(next, "abc");
    }
    assert_eq!(seen, Scope::ALL);
    assert_eq!(v.scope(), Scope::All);
    assert_eq!(v.next_scope(-1), Scope::Web);
    v.typed("td go");
    assert_eq!(v.scope(), Scope::Dictionary, "gõ tắt cũng làm sáng đúng mục");
}

#[test]
fn the_app_scope_works_without_the_service() {
    let mut v = with_apps(&["Zalo", "Excel", "Word", "Paint", "Chrome", "Zoom"]);
    v.disconnected();
    assert_eq!(v.look(Scope::Apps, ""), None);
    assert!(v.is_empty() && v.footer().contains("Gõ tên ứng dụng"), "{}", v.footer());
    v.typed("z");
    assert_eq!(shown(&v), ["Zalo", "Zoom"]);
    assert_eq!(v.enter(How::Open), Action::Open(app_path("Zalo")));
    v.typed("khong co");
    assert!(v.is_empty() && v.footer().contains("Không có ứng dụng"), "{}", v.footer());
    assert_eq!(v.enter(How::Open), Action::None);
}

#[test]
fn nothing_is_listed_until_something_is_typed() {
    let mut v = with_apps(&["Hoa"]);
    for scope in Scope::ALL {
        for text in ["", "  "] {
            let id = asked(v.look(Scope::Images, "hoa")).0;
            v.answer(files(id, &["hoa.jpg"]));
            assert_eq!(v.look(scope, text), None, "{scope:?}");
            assert!(v.is_empty(), "{scope:?}: {:?}", shown(&v));
            assert_eq!(v.refresh(), None, "{scope:?}");
            v.disconnected();
            assert!(v.is_empty(), "{scope:?}: {:?}", shown(&v));
            assert_eq!(v.connected(), None, "{scope:?}");
            assert!(v.is_empty(), "{scope:?}: {:?}", shown(&v));
        }
    }
    v.look(Scope::Images, "");
    assert!(v.footer().contains("mục Ảnh"), "{}", v.footer());
    assert_eq!(asked(v.typed("ngay:homnay")).1, "loai:anh ngay:homnay", "tự chọn bộ lọc thì vẫn liệt kê");
}

// ----- Gõ sai -----

fn similar(id: u32, list: &[&[(&str, &str)]]) -> Response {
    let words = |w: &&[(&str, &str)]| w.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    Response { id, body: Answer::Similar(list.iter().map(words).collect()) }
}

#[test]
fn a_mistyped_word_gets_a_suggestion_on_the_first_row() {
    let mut v = view();
    let id = asked(v.look(Scope::Documents, "hoa dno ext:pdf")).0;
    assert_eq!(v.take_similar(), None, "chưa biết có kết quả hay không");
    v.answer(files(id, &[]));
    let ask = v.take_similar().unwrap();
    assert_eq!(
        ask,
        Request { id, body: Ask::Similar { utc_offset: 7 * 3600, text: "loai:tailieu hoa dno ext:pdf".into() } }
    );
    assert_eq!(v.take_similar(), None, "chỉ hỏi một lần");
    v.answer(similar(id, &[&[("dno", "don")], &[("dno", "dna")]]));
    assert_eq!(v.len(), 2);
    assert_eq!(v.enter(How::Open), Action::Look(Scope::Documents, "hoa don ext:pdf".into()));
    let id = asked(v.look(Scope::Documents, "hoa don ext:pdf")).0;
    v.answer(files(id, &["hoa don.pdf"]));
    assert_eq!((v.take_similar(), shown(&v).len()), (None, 1), "có kết quả thì không gợi ý nữa");
}

#[test]
fn suggestions_for_older_words_are_ignored_and_a_refresh_keeps_new_ones() {
    let mut v = view();
    let old = typed(&mut v, "dno");
    v.answer(files(old, &[]));
    assert!(v.take_similar().is_some());
    let id = typed(&mut v, "dnoo");
    v.answer(files(id, &[]));
    assert!(v.take_similar().is_some());
    let before = v.len();
    v.answer(similar(old, &[&[("dno", "don")]]));
    assert_eq!(v.len(), before);
    v.answer(similar(id, &[&[("dnoo", "don")]]));
    assert_eq!(v.len(), before + 1);
    let again = asked(v.refresh()).0;
    v.answer(files(again, &[]));
    assert_eq!((v.len(), v.take_similar()), (before + 1, None));
    let again = asked(v.refresh()).0;
    v.answer(files(again, &["dnoo.txt"]));
    assert_eq!(v.enter(How::Open), open("dnoo.txt"), "file vừa có thì thay cho gợi ý");
}

#[test]
fn a_late_suggestion_does_not_move_the_choice() {
    let mut v = view();
    let id = typed(&mut v, "dno");
    v.answer(files(id, &[]));
    v.step(1);
    let chosen = v.enter(How::Open);
    v.answer(similar(id, &[&[("dno", "don")]]));
    assert_eq!(v.enter(How::Open), chosen);
}

#[test]
fn a_found_app_or_a_sum_needs_no_suggestion() {
    let mut v = with_apps(&["Zalo"]);
    for text in ["zal", "2+3"] {
        let id = typed(&mut v, text);
        v.answer(files(id, &[]));
        assert_eq!(v.take_similar(), None, "{text}");
    }
}

#[test]
fn the_other_scopes_need_no_prefix() {
    let mut v = view();
    assert_eq!(v.look(Scope::Web, "thời tiết"), None);
    assert_eq!(v.enter(How::Open), browse("thời tiết"));
    assert_eq!(v.look(Scope::Dictionary, "go"), None);
    assert_eq!(v.take_lookup().unwrap().1, "go");
    assert_eq!(v.look(Scope::Inside, ""), None);
    assert!(v.footer().contains("bên trong file"), "{}", v.footer());
    assert_eq!(v.typed("số lô ext:pdf"), None);
    let Some(Request { body: Ask::Content { text, .. }, .. }) = v.start_content() else { panic!() };
    assert_eq!(text, "nd:\"số lô\" ext:pdf");
}

#[test]
fn filters_come_from_a_menu() {
    let mut v = view();
    typed(&mut v, "hoa date:homqua");
    assert_eq!(v.filtered(Some("ngay:homnay")), (Scope::All, "hoa ngay:homnay".into()));
    assert_eq!(v.filtered(Some("ngay:")), (Scope::All, "hoa".into()));
    v.look(Scope::Images, "hoa ngay:homnay size:>1mb");
    assert_eq!(v.filtered(None), (Scope::Images, "hoa".into()));
    v.look(Scope::Web, "hoa");
    assert_eq!(v.filtered(Some("ext:pdf")).0, Scope::All);
}

/// Gõ khi tìm mọi thứ, nhận file khớp tên, rồi bắt đầu tìm trong nội dung. Trả về số của lượt đó.
fn everywhere(v: &mut View, text: &str, by_name: &[&str], to_read: &[&str]) -> u32 {
    v.look_inside(true);
    let id = typed(v, text);
    assert!(v.wants_inside());
    assert_eq!(v.start_inside(), None, "chờ kết quả tìm tên trước");
    v.answer(files(id, by_name));
    let Some(Request { id, body: Ask::Content { text: query, .. } }) = v.start_inside() else { panic!() };
    assert_eq!(query, format!("nd:\"{text}\""));
    v.answer(candidates(id, false, to_read));
    assert_eq!(v.take_job().unwrap().id, id);
    id
}

#[test]
fn plain_words_are_also_looked_up_inside_files() {
    let mut v = view();
    let id = everywhere(&mut v, "hoa don", &["hoa don.txt"], &["hoa don.txt", "b.txt", "c.txt"]);
    assert_eq!(shown(&v), [r"D:\hoa don.txt", "..."]);
    v.progress(id, progress(2, &["hoa don.txt", "b.txt"], false));
    assert_eq!(shown(&v), [r"D:\hoa don.txt", r"D:\b.txt", "..."], "không nêu lại file đã khớp tên");
    v.step(1);
    v.progress(id, progress(3, &["c.txt"], true));
    assert_eq!(v.enter(How::Open), open("b.txt"));
    assert!(v.footer().contains("2 file có chữ này bên trong"), "{}", v.footer());
    // Danh sách tên file tự làm mới: phần bên dưới còn nguyên.
    v.step(1);
    let again = v.refresh().unwrap().id;
    v.answer(files(again, &["moi.txt", "hoa don.txt"]));
    assert_eq!(v.enter(How::Open), open("c.txt"));
    typed(&mut v, "hoa don x");
    v.progress(id, progress(3, &["d.txt"], true));
    assert!(!shown(&v).contains(&r"D:\d.txt".into()), "kết quả của chữ cũ");
}

#[test]
fn rows_found_inside_do_not_move_the_choice() {
    let mut v = view();
    let id = everywhere(&mut v, "hoa don", &["a.txt"], &["b.txt"]);
    v.step(9);
    assert_eq!(v.enter(How::Open), browse("hoa don"));
    v.progress(id, progress(1, &["b.txt"], true));
    assert_eq!(v.enter(How::Open), browse("hoa don"));
}

/// Chưa ai chọn dòng nào thì Enter mở file vừa tìm thấy, không mở web.
#[test]
fn the_first_row_stays_chosen_until_someone_moves() {
    let mut v = view();
    let id = everywhere(&mut v, "hoa don", &[], &["b.txt"]);
    v.progress(id, progress(1, &["b.txt"], true));
    assert_eq!(v.enter(How::Open), open("b.txt"));
}

#[test]
fn a_refresh_waits_for_the_list_of_files_to_read() {
    let mut v = view();
    v.look_inside(true);
    let id = typed(&mut v, "hoa don");
    v.answer(files(id, &[]));
    let id = v.start_inside().unwrap().id;
    assert_eq!(v.refresh(), None, "câu hỏi mới sẽ hủy việc lấy danh sách");
    v.answer(candidates(id, false, &[]));
    assert!(v.refresh().is_some());
}

#[test]
fn some_texts_are_not_looked_up_inside_files() {
    let mut v = view();
    v.look_inside(true);
    for text in ["ab", "a | b", "ext:pdf", "nd:abc", "g abc", "td abc", "!abc", "*.txt"] {
        v.typed(text);
        assert!(!v.wants_inside(), "{text}");
    }
    v.look(Scope::Images, "abc");
    assert!(!v.wants_inside());
    v.look(Scope::All, "abc");
    assert!(v.wants_inside());
    v.stop();
    assert!(!v.wants_inside());
    v.look_inside(false);
    v.typed("abcd");
    assert!(!v.wants_inside());
}

#[test]
fn a_known_word_adds_its_meaning_below_the_files() {
    let mut v = view();
    let id = typed(&mut v, "go");
    let (word_id, word) = v.take_lookup().unwrap();
    assert_eq!(word, "go");
    v.words(word_id, entries("go"));
    assert!(v.is_empty(), "chờ kết quả file để danh sách không nhảy");
    v.answer(files(id, &["go.txt"]));
    let meaning = v.lines().find_map(|l| {
        if let Line::Offer(c) = l { Some(c.main.clone()).filter(|m| m.starts_with("go:")) } else { None }
    });
    assert_eq!(meaning.as_deref(), Some("go: đi; chạy"));
    v.step(2);
    assert_eq!(v.enter(How::Open), Action::Look(Scope::Dictionary, "go".into()));
    typed(&mut v, "zzz");
    let (word_id, _) = v.take_lookup().unwrap();
    v.words(word_id, None);
    assert!(!v.footer().contains("Thiếu"), "thiếu từ điển thì chỉ báo khi cần tra");
}

#[test]
fn pictures_are_only_listed_when_they_are_wanted() {
    let asked = |on: bool| {
        let mut v = view();
        v.read_pictures(on);
        v.typed("nd:so lo");
        let Some(Request { body: Ask::Content { text, .. }, .. }) = v.start_content() else { panic!() };
        text
    };
    assert_eq!(asked(true), "nd:so lo");
    assert_eq!(asked(false), "!loai:anh nd:so lo");
}
