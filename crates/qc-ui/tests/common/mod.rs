//! Tạo file mẫu cho các bài thử.
#![allow(dead_code)]

/// `qcsearch.exe` vừa biên dịch. Khi chép bài thử sang máy khác thì đặt đường dẫn của nó vào `QC_APP`.
pub fn app() -> std::path::PathBuf {
    std::env::var_os("QC_APP").map_or_else(|| env!("CARGO_BIN_EXE_qcsearch").into(), Into::into)
}

/// `(tên, nội dung, nén hay không)`.
pub fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data, packed) in files {
        let body = if *packed { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
        let mut common = Vec::new();
        common.extend(20u16.to_le_bytes());
        common.extend(0u16.to_le_bytes());
        common.extend((if *packed { 8u16 } else { 0 }).to_le_bytes());
        // Giờ, ngày, mã kiểm tra: QCsearch không dùng.
        common.extend([0; 8]);
        common.extend((body.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&common);
        list.extend([0; 10]);
        list.extend((out.len() as u32).to_le_bytes());
        list.extend(name.as_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(body);
    }
    let start = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

pub fn docx(text: &str) -> Vec<u8> {
    let xml = format!("<w:document><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>");
    zip(&[("word/document.xml", xml.as_bytes(), true)])
}

/// PDF một trang, chữ Unicode, như Word và trình duyệt xuất ra (nhưng không kèm hình của phông chữ).
pub fn pdf(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    // Mỗi chữ mang mã là số thứ tự của nó; bảng ToUnicode cho biết đó là chữ gì.
    let codes: String = (1..=units.len()).map(|i| format!("{i:04X}")).collect();
    let map: String = units.iter().enumerate().map(|(i, u)| format!("<{:04X}> <{u:04X}>\n", i + 1)).collect();
    let page = format!("BT /F1 12 Tf 50 700 Td <{codes}> Tj ET");
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) \
         /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n{} beginbfchar\n{map}endbfchar\nendcmap\n\
         CMapName currentdict /CMap defineresource pop\nend\nend",
        units.len()
    );
    let stream = |s: &str| format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len());
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        stream(&page),
        "<< /Type /Font /Subtype /Type0 /BaseFont /Arial /Encoding /Identity-H /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>"
            .to_owned(),
        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Arial /CIDSystemInfo << /Registry (Adobe) /Ordering \
         (Identity) /Supplement 0 >> /FontDescriptor 8 0 R /DW 600 >>"
            .to_owned(),
        stream(&cmap),
        "<< /Type /FontDescriptor /FontName /Arial /Flags 32 /FontBBox [0 -200 1000 900] /ItalicAngle 0 /Ascent 900 \
         /Descent -200 /CapHeight 700 /StemV 80 >>"
            .to_owned(),
    ];
    let mut out = "%PDF-1.4\n".to_owned();
    let mut table = String::new();
    for (i, o) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let (start, n) = (out.len(), objects.len() + 1);
    out += &format!("xref\n0 {n}\n0000000000 65535 f \n{table}trailer\n<< /Size {n} /Root 1 0 R >>\n");
    out += &format!("startxref\n{start}\n%%EOF\n");
    out.into_bytes()
}

/// PDF quét: mỗi trang là một ảnh JPEG cỡ `(rộng, cao)`, thêm dòng chữ mà ứng dụng quét hay chèn vào.
pub fn scanned_pdf(jpeg: &[u8], (w, h): (u32, u32), pages: usize) -> Vec<u8> {
    let stream = |head: &str, data: &[u8]| {
        [format!("<< {head} /Length {} >>\nstream\n", data.len()).as_bytes(), data, b"\nendstream"].concat()
    };
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 6 + i)).collect();
    let image = format!(
        "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode"
    );
    let page = "/MediaBox [0 0 595 842] /Resources << /XObject << /I 3 0 R >> /Font << /F 5 0 R >> >> /Contents 4 0 R";
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>").into_bytes(),
        stream(&image, jpeg),
        stream("", b"q 595 0 0 842 0 0 cm /I Do Q BT /F 9 Tf 400 20 Td (Scanned with CamScanner) Tj ET"),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    objects.extend((0..pages).map(|_| format!("<< /Type /Page /Parent 2 0 R {page} >>").into_bytes()));
    let (mut out, mut table) = (b"%PDF-1.4\n".to_vec(), String::new());
    for (i, o) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", out.len());
        out.extend([format!("{} 0 obj\n", i + 1).as_bytes(), o, b"\nendobj\n"].concat());
    }
    let (start, n) = (out.len(), objects.len() + 1);
    out.extend(format!("xref\n0 {n}\n0000000000 65535 f \n{table}trailer\n<< /Size {n} /Root 1 0 R >>\n").bytes());
    out.extend(format!("startxref\n{start}\n%%EOF\n").bytes());
    out
}
