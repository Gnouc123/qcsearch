//! Các ứng dụng ghim trên thanh: thứ tự, cách nhận ra cửa sổ của chúng, và file lưu.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pin {
    /// File chương trình, để nhận ra cửa sổ và lấy hình. Có thể trống nếu có `id`.
    pub program: String,
    /// Tên mà Windows dùng để gộp nút, trống nếu không có.
    pub id: String,
    /// Thứ được mở khi bấm.
    pub open: String,
    pub name: String,
}

impl Pin {
    /// Mã của nút; cửa sổ của ứng dụng này dùng cùng mã.
    pub fn key(&self) -> String {
        if self.id.is_empty() { self.program.to_lowercase() } else { self.id.clone() }
    }

    fn owns(&self, program: &str, id: &str) -> bool {
        if !self.id.is_empty() && !id.is_empty() {
            // Hai ứng dụng khác nhau có thể cùng chạy bằng một chương trình, như các app của trình duyệt.
            return self.id == id;
        }
        !program.is_empty() && self.program.to_lowercase() == program.to_lowercase()
    }
}

#[derive(Debug, Default)]
pub struct Pins {
    list: Vec<Pin>,
}

impl Pins {
    /// Mỗi dòng là một ứng dụng, các phần cách nhau bằng dấu tab. Dòng hỏng thì bỏ qua.
    pub fn load(text: &str) -> Self {
        let mut pins = Self::default();
        for line in text.lines() {
            if let [program, id, open, name] = line.split('\t').collect::<Vec<_>>()[..] {
                let [program, id, open, name] = [program, id, open, name].map(str::to_owned);
                pins.add(Pin { program, id, open, name });
            }
        }
        pins
    }

    pub fn save(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let line = |p: &Pin| [&p.program, &p.id, &p.open, &p.name].map(|s| clean(s)).join("\t") + "\n";
        self.list.iter().map(line).collect()
    }

    /// Thêm vào cuối. Sai nếu đã có, hoặc không mở được gì.
    pub fn add(&mut self, pin: Pin) -> bool {
        let key = pin.key();
        let good = !key.is_empty() && !pin.open.is_empty() && self.get(&key).is_none();
        if good {
            self.list.push(pin);
        }
        good
    }

    pub fn remove(&mut self, key: &str) -> Option<Pin> {
        let at = self.list.iter().position(|p| p.key() == key)?;
        Some(self.list.remove(at))
    }

    /// Dời nút thứ `from` tới chỗ của nút thứ `to`.
    pub fn shift(&mut self, from: usize, to: usize) -> bool {
        let good = from != to && from < self.list.len() && to < self.list.len();
        if good {
            let pin = self.list.remove(from);
            self.list.insert(to, pin);
        }
        good
    }

    pub fn get(&self, key: &str) -> Option<&Pin> {
        self.list.iter().find(|p| p.key() == key)
    }

    /// Mã của ứng dụng đã ghim mà cửa sổ này thuộc về.
    pub fn owner(&self, program: &str, id: &str) -> Option<String> {
        self.list.iter().find(|p| p.owns(program, id)).map(Pin::key)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Pin> {
        self.list.iter()
    }

    pub fn keys(&self) -> Vec<String> {
        self.list.iter().map(Pin::key).collect()
    }
}

/// Xếp tên các lối tắt theo thứ tự trên taskbar Windows. `band` là danh sách ghim mà Windows lưu, chứa tên từng
/// lối tắt theo đúng thứ tự; tên không thấy trong đó thì đứng cuối.
pub fn sort_as_taskbar(names: &mut [String], band: &[u8]) {
    let place = |name: &String| {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let whole = |at: usize| {
            // "Word.lnk" không được nhận nhầm là đuôi của "Microsoft Word.lnk".
            let before = at.checked_sub(2).map_or(0, |b| u16::from_le_bytes([band[b], band[b + 1]]));
            before < 0x20
        };
        let found = band.windows(name.len().max(1)).enumerate().find(|(at, part)| *part == name && whole(*at));
        found.map_or(usize::MAX, |(at, _)| at)
    };
    names.sort_by_cached_key(|n| (place(n), n.to_lowercase()));
}
