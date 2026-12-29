//! Danh sách mục thử và nội dung file kết quả.

use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Ô gần như trong suốt đè lên nút Start.
    Cover,
    /// Nghe chuột cả máy, giữ lại cú bấm trúng nút Start.
    Mouse,
}

impl Way {
    pub const ALL: [Self; 2] = [Self::Cover, Self::Mouse];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cover => "Cách 1: ô đè lên nút",
            Self::Mouse => "Cách 2: nghe chuột",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Skip,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "ĐẠT",
            Self::Fail => "HỎNG",
            Self::Skip => "BỎ QUA",
        }
    }
}

pub struct Step {
    pub title: &'static str,
    pub how: &'static str,
    /// Hỏng mục này thì cách đang thử không dùng được.
    pub required: bool,
}

/// Mục cuối làm sau khi file thử đã đóng, nên do một tiến trình khác hỏi và ghi.
pub const LAST: usize = STEPS.len() - 1;
/// Mục cần hai màn hình.
pub const TWO_MONITORS: usize = 8;

pub const STEPS: [Step; 10] = [
    Step {
        title: "Bấm nút Start 10 lần",
        how: "Bấm chuột trái vào nút Start 10 lần, chậm rãi.\n\n\
              ĐẠT nếu: lần lẻ hiện ô \"Menu thử\", lần chẵn ô đó ẩn đi, và menu Start của Windows không hiện lần nào.",
        required: true,
    },
    Step {
        title: "Bấm taskbar rồi bấm nút Start",
        how: "1. Bấm vào biểu tượng một ứng dụng trên taskbar, rồi bấm nút Start.\n\
              2. Bấm vào chỗ trống trên taskbar, rồi bấm nút Start.\n\n\
              ĐẠT nếu: cả hai lần đều hiện \"Menu thử\", không hiện menu của Windows.",
        required: true,
    },
    Step {
        title: "Chuột phải vào nút Start",
        how: "Bấm chuột phải vào nút Start.\n\n\
              ĐẠT nếu: hiện danh sách của Windows như mọi khi (Apps and Features, Device Manager, Task Manager...).",
        required: false,
    },
    Step {
        title: "Lúc menu Start của Windows đang mở",
        how: "1. Bấm Ctrl+Esc để mở menu Start của Windows.\n\
              2. Bấm nút Start.\n\n\
              ĐẠT nếu: menu của Windows đóng lại và hiện \"Menu thử\".\n\
              HỎNG nếu: chỉ đóng menu của Windows, hoặc không có gì xảy ra.",
        required: false,
    },
    Step {
        title: "Taskbar tự ẩn",
        how: "1. Chuột phải chỗ trống trên taskbar > Taskbar settings, bật \"Automatically hide the taskbar in desktop mode\".\n\
              2. Bấm vào một cửa sổ khác cho taskbar ẩn đi, đưa chuột xuống mép dưới cho nó hiện lại, rồi bấm nút Start.\n\
              3. Tắt lại lựa chọn đó.\n\n\
              ĐẠT nếu: taskbar vẫn ẩn hiện bình thường, và bấm nút Start ra \"Menu thử\".",
        required: false,
    },
    Step {
        title: "Video hoặc game toàn màn hình",
        how: "1. Mở một video trên YouTube, bấm phím F để phóng toàn màn hình (hoặc mở một game).\n\
              2. Bấm chuột trái vào góc dưới bên trái màn hình, đúng chỗ nút Start.\n\
              3. Thoát toàn màn hình, bấm nút Start.\n\n\
              ĐẠT nếu: ở bước 2 video nhận cú bấm (dừng hoặc chạy), không hiện \"Menu thử\"; ở bước 3 lại hiện \"Menu thử\".",
        required: true,
    },
    Step {
        title: "Khởi động lại Windows Explorer",
        how: "1. Bấm Ctrl+Shift+Esc để mở Task Manager. Nếu cửa sổ nhỏ, bấm More details.\n\
              2. Tìm \"Windows Explorer\", chuột phải > Restart. Taskbar sẽ mất vài giây.\n\
              3. Taskbar hiện lại thì bấm nút Start.\n\n\
              ĐẠT nếu: hiện \"Menu thử\", không hiện menu của Windows.",
        required: true,
    },
    Step {
        title: "Lúc đang dùng cửa sổ quyền quản trị",
        how: "1. Bấm vào cửa sổ Task Manager (nó chạy quyền quản trị).\n\
              2. Bấm chuột trái vào nút Start.\n\n\
              ĐẠT nếu: hiện \"Menu thử\", không hiện menu của Windows.",
        required: false,
    },
    Step {
        title: "Hai màn hình",
        how: "Bấm nút Start ở cả hai màn hình. Chỉ có một màn hình thì bấm Bỏ qua.\n\n\
              ĐẠT nếu: \"Menu thử\" hiện đúng ở màn hình vừa bấm.",
        required: false,
    },
    Step {
        title: "Đóng file thử",
        how: "Bấm \"Đóng file thử\" bên dưới. Cửa sổ này sẽ tắt và một câu hỏi nhỏ hiện ra.\n\n\
              Khi đó bấm nút Start, xem menu của Windows có hiện như trước không, rồi trả lời câu hỏi.",
        required: true,
    },
];

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Còn mục bắt buộc chưa thử hoặc bỏ qua.
    Unfinished,
    Pass,
    Fail,
}

#[derive(Default)]
pub struct Report {
    /// Máy đang thử: bản Windows, màn hình, taskbar.
    machine: Vec<String>,
    results: [[Option<Verdict>; STEPS.len()]; Way::ALL.len()],
}

impl Report {
    pub fn new(machine: Vec<String>) -> Self {
        Self { machine, ..Self::default() }
    }

    pub fn set(&mut self, way: Way, step: usize, verdict: Verdict) {
        self.results[way as usize][step] = Some(verdict);
    }

    pub fn get(&self, way: Way, step: usize) -> Option<Verdict> {
        self.results[way as usize][step]
    }

    pub fn outcome(&self, way: Way) -> Outcome {
        let required = || (0..STEPS.len()).filter(|i| STEPS[*i].required).map(|i| self.get(way, i));
        if required().any(|v| v == Some(Verdict::Fail)) {
            Outcome::Fail
        } else if required().all(|v| v == Some(Verdict::Pass)) {
            Outcome::Pass
        } else {
            Outcome::Unfinished
        }
    }

    /// Nội dung file kết quả, xuống dòng kiểu Windows để Notepad nào cũng đọc được.
    pub fn text(&self, log: &[String]) -> String {
        let mut out = String::from("KẾT QUẢ THỬ NÚT START\n\n");
        for line in &self.machine {
            _ = writeln!(out, "{line}");
        }
        for way in Way::ALL {
            if self.results[way as usize].iter().all(Option::is_none) {
                continue;
            }
            let outcome = match self.outcome(way) {
                Outcome::Pass => "ĐẠT mọi mục bắt buộc",
                Outcome::Fail => "HỎNG ở mục bắt buộc",
                Outcome::Unfinished => "chưa thử hết mục bắt buộc",
            };
            _ = writeln!(out, "\n== {} == {outcome}", way.name());
            for (i, step) in STEPS.iter().enumerate() {
                let verdict = self.get(way, i).map_or("chưa thử", Verdict::name);
                let required = if step.required { " (bắt buộc)" } else { "" };
                _ = writeln!(out, "{}. {}{required}: {verdict}", i + 1, step.title);
            }
        }
        out.push_str("\n== Nhật ký cho AI đọc ==\n");
        for line in log {
            _ = writeln!(out, "{line}");
        }
        out.replace('\n', "\r\n")
    }
}

/// Điền câu trả lời của mục cuối vào file đã ghi. Không thấy dòng cần sửa thì thêm vào cuối, để không mất câu trả lời.
pub fn answer_last(text: &str, way: Way, verdict: Verdict) -> String {
    let heading = format!("== {} ==", way.name());
    let prefix = format!("{}. {}", LAST + 1, STEPS[LAST].title);
    let mut inside = false;
    let mut done = false;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with("== ") {
            inside = line.starts_with(&heading);
        }
        if inside && !done && line.starts_with(&prefix) {
            lines.push(format!("{prefix} (bắt buộc): {}", verdict.name()));
            done = true;
        } else {
            lines.push(line.to_owned());
        }
    }
    if done && verdict == Verdict::Pass {
        // Chỉ thiếu đúng mục cuối thì dòng tóm tắt phải đổi theo.
        let begin = lines.iter().position(|l| l.starts_with(&heading)).expect("đã thấy ở trên");
        let results = &lines[begin + 1..=begin + STEPS.len()];
        let all =
            results.iter().zip(&STEPS).all(|(l, s)| !s.required || l.ends_with(&format!(": {}", Verdict::Pass.name())));
        if all {
            lines[begin] = format!("{heading} ĐẠT mọi mục bắt buộc");
        }
    } else if done {
        let begin = lines.iter().position(|l| l.starts_with(&heading)).expect("đã thấy ở trên");
        lines[begin] = format!("{heading} HỎNG ở mục bắt buộc");
    } else {
        lines.push(format!("{} - {prefix}: {}", way.name(), verdict.name()));
    }
    lines.join("\r\n") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(skip: &[usize]) -> Report {
        let mut r = Report::default();
        for i in (0..STEPS.len()).filter(|i| !skip.contains(i)) {
            r.set(Way::Cover, i, Verdict::Pass);
        }
        r
    }

    #[test]
    fn required_steps_match_the_plan() {
        let required: Vec<_> = (0..STEPS.len()).filter(|i| STEPS[*i].required).map(|i| i + 1).collect();
        assert_eq!(required, [1, 2, 6, 7, 10]);
        assert!(STEPS[TWO_MONITORS].title.contains("Hai màn hình"));
    }

    #[test]
    fn only_required_steps_decide() {
        assert_eq!(Report::default().outcome(Way::Cover), Outcome::Unfinished);
        let mut r = filled(&[]);
        r.set(Way::Cover, 3, Verdict::Fail);
        assert_eq!(r.outcome(Way::Cover), Outcome::Pass);
        assert_eq!(r.outcome(Way::Mouse), Outcome::Unfinished, "hai cách tính riêng");
        r.set(Way::Cover, 5, Verdict::Skip);
        assert_eq!(r.outcome(Way::Cover), Outcome::Unfinished, "bỏ qua mục bắt buộc chưa phải là đạt");
        r.set(Way::Cover, 0, Verdict::Fail);
        assert_eq!(r.outcome(Way::Cover), Outcome::Fail);
    }

    #[test]
    fn the_file_lists_only_tried_ways() {
        let text = filled(&[LAST]).text(&["0,1 giây: mở".into()]);
        assert!(text.contains("== Cách 1: ô đè lên nút == chưa thử hết mục bắt buộc\r\n"));
        assert!(text.contains("6. Video hoặc game toàn màn hình (bắt buộc): ĐẠT\r\n"));
        assert!(text.contains("10. Đóng file thử (bắt buộc): chưa thử\r\n"));
        assert!(!text.contains("Cách 2"));
        assert!(text.ends_with("0,1 giây: mở\r\n"));
        assert!(!text.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn the_last_answer_is_filled_in() {
        let before = filled(&[LAST]).text(&["nhật ký".into()]);
        let after = answer_last(&before, Way::Cover, Verdict::Pass);
        assert_eq!(after, filled(&[]).text(&["nhật ký".into()]));
        let failed = answer_last(&before, Way::Cover, Verdict::Fail);
        assert!(failed.contains("== HỎNG ở mục bắt buộc\r\n") && failed.contains("(bắt buộc): HỎNG\r\n"));
    }

    #[test]
    fn a_pass_does_not_hide_an_untried_step() {
        let after = answer_last(&filled(&[LAST, 5]).text(&[]), Way::Cover, Verdict::Pass);
        assert!(after.contains("== chưa thử hết mục bắt buộc"));
        assert!(after.contains("10. Đóng file thử (bắt buộc): ĐẠT"));
    }

    #[test]
    fn an_answer_is_never_lost() {
        for text in ["", "file bị sửa\r\n"] {
            assert!(answer_last(text, Way::Mouse, Verdict::Fail).ends_with("10. Đóng file thử: HỎNG\r\n"));
        }
    }
}
