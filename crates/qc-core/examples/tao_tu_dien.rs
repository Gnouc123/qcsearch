//! Tạo file từ điển đi kèm bộ cài:
//! `cargo run --release -p qc-core --example tao_tu_dien -- tu-dien target/release/tu-dien.qcd`

use std::path::Path;

use qc_core::dictionary::{Dictionary, build};

fn main() -> std::io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = arguments.as_slice() else { panic!("cần: <thư mục tu-dien> <file kết quả>") };
    // Git trên Windows có thể đổi dấu xuống dòng.
    let read = |name| Ok::<_, std::io::Error>(std::fs::read_to_string(Path::new(from).join(name))?.replace('\r', ""));
    let data = build(&read("anh-viet.txt")?, &read("viet-anh.txt")?);
    std::fs::write(to, &data)?;
    let dictionary = Dictionary::new(data).expect("file vừa tạo phải đọc được");
    for word in ["warehouse", "hóa đơn"] {
        let found = dictionary.find(word, 1);
        println!("{word}: {}", found[0].senses[0].meaning);
    }
    Ok(())
}
