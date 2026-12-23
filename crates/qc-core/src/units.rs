//! Đổi đơn vị: `5 ft sang m`, `5 ft to m`, `5ft=m` (SPEC mục 10.4).

use crate::number::{Figure, fixed, parse, show};
use crate::text::fold;

const DIGITS: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Length,
    Mass,
    Volume,
    Area,
    Temperature,
    Speed,
    Time,
    Data,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Length => "độ dài",
            Group::Mass => "khối lượng",
            Group::Volume => "thể tích",
            Group::Area => "diện tích",
            Group::Temperature => "nhiệt độ",
            Group::Speed => "tốc độ",
            Group::Time => "thời gian",
            Group::Data => "dữ liệu",
        }
    }
}

struct Unit {
    group: Group,
    symbol: &'static str,
    /// Trống nếu ký hiệu đã là tên.
    name: &'static str,
    /// Bằng bao nhiêu đơn vị gốc của nhóm. Với nhiệt độ: một độ bằng bao nhiêu độ K.
    factor: f64,
    /// Các cách gõ, đã bỏ dấu, viết thường và bỏ khoảng trắng.
    typed: &'static [&'static str],
}

const fn unit(
    group: Group,
    symbol: &'static str,
    name: &'static str,
    factor: f64,
    typed: &'static [&'static str],
) -> Unit {
    Unit { group, symbol, name, factor, typed }
}

const UNITS: &[Unit] = &[
    unit(Group::Length, "nm", "nano mét", 1e-9, &["nm"]),
    unit(Group::Length, "µm", "micro mét", 1e-6, &["um", "µm", "μm"]),
    unit(Group::Length, "mm", "mi li mét", 1e-3, &["mm"]),
    unit(Group::Length, "cm", "xen ti mét", 1e-2, &["cm"]),
    unit(Group::Length, "dm", "đề xi mét", 0.1, &["dm"]),
    unit(Group::Length, "m", "mét", 1.0, &["m", "met"]),
    unit(Group::Length, "km", "ki lô mét", 1e3, &["km"]),
    unit(Group::Length, "inch", "", 0.0254, &["inch", "in", "\"", "inches"]),
    unit(Group::Length, "ft", "foot", 0.3048, &["ft", "foot", "feet"]),
    unit(Group::Length, "yard", "", 0.9144, &["yard", "yd", "yards"]),
    unit(Group::Length, "dặm", "mile", 1609.344, &["dam", "mile", "miles", "mi"]),
    unit(Group::Length, "hải lý", "", 1852.0, &["haily", "nmi"]),
    unit(Group::Mass, "mg", "mi li gam", 1e-6, &["mg"]),
    unit(Group::Mass, "g", "gam", 1e-3, &["g", "gam", "gram"]),
    unit(Group::Mass, "kg", "ki lô gam", 1.0, &["kg", "ky", "kilogram"]),
    unit(Group::Mass, "lạng", "100 g", 0.1, &["lang"]),
    unit(Group::Mass, "yến", "10 kg", 10.0, &["yen"]),
    unit(Group::Mass, "tạ", "100 kg", 100.0, &["ta"]),
    unit(Group::Mass, "tấn", "1000 kg", 1000.0, &["tan", "t", "ton"]),
    unit(Group::Mass, "lb", "pound", 0.453_592_37, &["lb", "lbs", "pound", "pounds"]),
    unit(Group::Mass, "oz", "ounce", 0.028_349_523_125, &["oz", "ounce", "ounces"]),
    unit(Group::Volume, "ml", "mi li lít", 1e-3, &["ml", "cc", "cm3"]),
    unit(Group::Volume, "lít", "", 1.0, &["l", "lit", "liter", "litre", "dm3"]),
    unit(Group::Volume, "m³", "mét khối", 1000.0, &["m3", "metkhoi", "khoi"]),
    unit(Group::Volume, "gallon", "Mỹ", 3.785_411_784, &["gallon", "gal", "gallons"]),
    unit(Group::Volume, "fl oz", "Mỹ", 0.029_573_529_562_5, &["floz"]),
    unit(Group::Volume, "ft³", "foot khối", 28.316_846_592, &["ft3", "cuft"]),
    unit(Group::Area, "mm²", "mi li mét vuông", 1e-6, &["mm2"]),
    unit(Group::Area, "cm²", "xen ti mét vuông", 1e-4, &["cm2"]),
    unit(Group::Area, "m²", "mét vuông", 1.0, &["m2", "metvuong"]),
    unit(Group::Area, "ha", "héc ta", 1e4, &["ha", "hecta"]),
    unit(Group::Area, "km²", "ki lô mét vuông", 1e6, &["km2"]),
    unit(Group::Area, "ft²", "foot vuông", 0.092_903_04, &["ft2", "sqft"]),
    unit(Group::Area, "acre", "mẫu Anh", 4_046.856_422_4, &["acre", "acres"]),
    unit(Group::Temperature, "°C", "", 1.0, &["c", "°c", "doc"]),
    unit(Group::Temperature, "°F", "", 5.0 / 9.0, &["f", "°f", "dof"]),
    unit(Group::Temperature, "K", "", 1.0, &["k", "°k", "dok", "kelvin"]),
    unit(Group::Speed, "m/s", "", 1.0, &["m/s", "mps"]),
    unit(Group::Speed, "km/h", "", 1.0 / 3.6, &["km/h", "kmh", "kph", "km/gio"]),
    unit(Group::Speed, "mph", "dặm/giờ", 0.447_04, &["mph", "dam/gio"]),
    unit(Group::Speed, "knot", "hải lý/giờ", 1852.0 / 3600.0, &["knot", "knots", "kn", "haily/gio"]),
    unit(Group::Speed, "ft/s", "", 0.3048, &["ft/s", "fps"]),
    unit(Group::Time, "ms", "mi li giây", 1e-3, &["ms"]),
    unit(Group::Time, "giây", "", 1.0, &["giay", "s", "sec"]),
    unit(Group::Time, "phút", "", 60.0, &["phut", "min", "ph"]),
    unit(Group::Time, "giờ", "", 3600.0, &["gio", "h", "hour", "hours", "tieng"]),
    unit(Group::Time, "ngày", "", 86_400.0, &["ngay", "day", "days"]),
    unit(Group::Time, "tuần", "", 604_800.0, &["tuan", "week", "weeks"]),
    unit(Group::Data, "bit", "", 0.125, &["bit", "bits"]),
    unit(Group::Data, "byte", "", 1.0, &["byte", "b", "bytes"]),
    unit(Group::Data, "KB", "", 1e3, &["kb"]),
    unit(Group::Data, "MB", "", 1e6, &["mb"]),
    unit(Group::Data, "GB", "", 1e9, &["gb"]),
    unit(Group::Data, "TB", "", 1e12, &["tb"]),
    unit(Group::Data, "KiB", "", 1024.0, &["kib"]),
    unit(Group::Data, "MiB", "", 1_048_576.0, &["mib"]),
    unit(Group::Data, "GiB", "", 1_073_741_824.0, &["gib"]),
    unit(Group::Data, "TiB", "", 1_099_511_627_776.0, &["tib"]),
];

impl Unit {
    fn find(text: &str) -> Option<&'static Unit> {
        let key: String = fold(text).replace('²', "2").replace('³', "3").split_whitespace().collect();
        UNITS.iter().find(|u| u.typed.contains(&key.as_str()))
    }

    fn described(&self) -> String {
        if self.name.is_empty() { self.symbol.into() } else { format!("{} ({})", self.symbol, self.name) }
    }

    /// `1 MB = 1 000 000 byte`, vì nhiều nơi viết MB mà nghĩ là MiB.
    fn in_bytes(&self) -> Option<String> {
        let plural = self.group == Group::Data && self.factor > 1.0;
        plural.then(|| format!("1 {} = {} byte", self.symbol, show(self.factor, 15).text))
    }

    fn zero_in_kelvin(&self) -> f64 {
        match self.symbol {
            "°C" => 273.15,
            "°F" => 459.67 * 5.0 / 9.0,
            _ => 0.0,
        }
    }
}

/// `None` nếu chữ này không phải câu đổi đơn vị.
pub fn convert(text: &str) -> Option<Figure> {
    let (left, right) = [" sang ", " to ", "="].iter().find_map(|word| text.split_once(word))?;
    let left = left.trim();
    let (negative, left) = left.strip_prefix(['-', '−']).map_or((false, left), |rest| (true, rest.trim_start()));
    let (number, from) = left.split_at(left.find(|c: char| !c.is_ascii_digit() && !".,".contains(c))?);
    let size = parse(number)?;
    let value = if negative { -size } else { size };
    let (from, to) = (Unit::find(from)?, Unit::find(right)?);
    let mut note = format!("{} {} sang {}", show(value, 15).text, from.described(), to.described());
    let problem = |main: String, note: String| Some(Figure { main, note, copy: None });
    if from.group != to.group {
        return problem(format!("Không đổi được {} sang {}", from.group.name(), to.group.name()), note);
    }
    let shown = if from.group == Group::Temperature {
        let kelvin = value * from.factor + from.zero_in_kelvin();
        if kelvin < -1e-9 {
            return problem("Lạnh hơn độ không tuyệt đối".into(), note);
        }
        // Hai số thập phân là quá đủ, và bỏ được sai số của phép trừ.
        let degrees = (kelvin - to.zero_in_kelvin()) / to.factor;
        fixed((degrees * 1e9).round() / 1e9, 2)
    } else {
        show(value * from.factor / to.factor, DIGITS)
    };
    for bytes in [from, to].iter().filter_map(|u| u.in_bytes()) {
        note += &format!("   {bytes}");
    }
    let sign = if shown.rounded { "≈ " } else { "" };
    Some(Figure { main: format!("{sign}{} {}", shown.text, to.symbol), note, copy: Some(shown.plain) })
}
