//! Từ điển ngoại tuyến (SPEC mục 10.5).

use qc_core::dictionary::{Dictionary, Fit, Language, Sense, build};

const ENGLISH: &str = "@run\t/rʌn/\n*  danh từ\n- sự chạy\n=at a run+ đang chạy\n=on the run+ chạy ngược xuôi\n- chuyến đi\n!in the long run\n- về lâu dài\n* nội động từ\n- chạy\n\
@runner\n- người chạy\n@ran\n* xem run\n@warehouse\t/'weəhaus/\n*  danh từ\n- kho hàng\ncó mái\n";
const VIETNAMESE: &str =
    "@run\n* verb\n- to tremble\n@khó\n- hard\n@kho\n* noun\n-store; warehouse\n@hóa đơn\n* noun\n- invoice\n";

fn dictionary() -> Dictionary<Vec<u8>> {
    Dictionary::new(build(ENGLISH, VIETNAMESE)).unwrap()
}

fn words(text: &str) -> Vec<String> {
    dictionary().find(text, 50).into_iter().map(|e| e.word).collect()
}

#[test]
fn a_word_is_found_with_its_sound_and_senses() {
    let e = &dictionary().find("Warehouse", 50)[0];
    assert_eq!((e.word.as_str(), e.sound.as_str(), e.from), ("warehouse", "/'weəhaus/", Language::English));
    let sense = Sense { kind: "danh từ".into(), meaning: "kho hàng có mái".into(), ..Sense::default() };
    assert_eq!(e.senses, [sense]);
}

#[test]
fn senses_keep_their_kind_phrase_and_first_example() {
    let e = &dictionary().find("run", 50)[0];
    let s: Vec<_> =
        e.senses.iter().map(|s| (s.kind.as_str(), s.phrase.as_str(), s.meaning.as_str(), s.example.as_str())).collect();
    assert_eq!(
        s,
        [
            ("danh từ", "", "sự chạy", "at a run: đang chạy"),
            ("danh từ", "", "chuyến đi", ""),
            ("", "in the long run", "về lâu dài", ""),
            ("nội động từ", "", "chạy", ""),
        ]
    );
}

#[test]
fn both_directions_are_searched_and_longer_words_follow() {
    let found = dictionary().find("run", 50);
    let list: Vec<_> = found.iter().map(|e| (e.word.as_str(), e.from)).collect();
    assert_eq!(list, [("run", Language::English), ("run", Language::Vietnamese), ("runner", Language::English)]);
    assert_eq!(found[1].senses[0].kind, "động từ", "tên từ loại luôn bằng tiếng Việt");
    assert_eq!(dictionary().find("run", 2).len(), 2);
}

#[test]
fn accents_are_optional_but_decide_the_order() {
    assert_eq!(words("hoa don"), ["hóa đơn"]);
    assert_eq!(words("hoá  đơn"), ["hóa đơn"]);
    assert_eq!(words("kho"), ["kho", "khó"]);
    assert_eq!(words("khó"), ["khó", "kho"]);
    let fits = |t| dictionary().find(t, 50).iter().map(|e| e.fit).collect::<Vec<_>>();
    assert_eq!(fits("khó"), [Fit::Exact, Fit::Accents]);
    assert_eq!(fits("runn"), [Fit::Longer]);
}

#[test]
fn an_irregular_form_points_to_its_base() {
    let e = &dictionary().find("ran", 50)[0];
    assert_eq!(e.senses[0].see, "run");
}

#[test]
fn nothing_is_found_for_unknown_or_empty_text() {
    assert!(words("zzz").is_empty() && words("  ").is_empty());
}

#[test]
fn a_broken_file_is_refused_or_harmless() {
    let good = build(ENGLISH, VIETNAMESE);
    assert!(Dictionary::new(Vec::new()).is_none());
    assert!(Dictionary::new(b"khong phai tu dien".to_vec()).is_none());
    for cut in 0..good.len() {
        if let Some(d) = Dictionary::new(good[..cut].to_vec()) {
            d.find("run", 50);
        }
    }
    let mut seed = 1u32;
    for _ in 0..20_000 {
        let mut bad = good.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (seed >> 8) as usize % bad.len();
            bad[at] = seed as u8;
        }
        if let Some(d) = Dictionary::new(bad) {
            d.find("run", 50);
        }
    }
}
