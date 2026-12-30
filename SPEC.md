# QCsearch: Hướng dẫn chi tiết cho AI lập trình

Ứng dụng tìm kiếm kiểu Spotlight cho Windows, kết hợp tốc độ tìm file kiểu Everything. Dùng cá nhân, repo GitHub private.

**Cách dùng file này:** đặt vào thư mục gốc của repo với tên `SPEC.md`, rồi gửi lần lượt từng câu lệnh ở mục 13. Mỗi phiên chỉ làm một giai đoạn.

---

## 1. Quyết định: engine Rust riêng hay Everything?

| Tiêu chí | Engine Rust riêng + Win32 | Giao diện Win32 + Everything |
|---|---|---|
| Tốc độ tìm tên file | Cùng nhóm nếu làm đúng: cả hai tìm trong RAM | Rất nhanh, đã được kiểm chứng |
| RAM | Một chỉ mục, tự quyết định lưu gì | Khoảng 100 MB cho 1 triệu file (theo diễn đàn voidtools), cộng thêm QCsearch |
| Phần mềm phải cài | Chỉ QCsearch | QCsearch và Everything (bản Lite không dùng được vì không có IPC) |
| Quyền admin | Cần dịch vụ nền | Cũng cần dịch vụ nền hoặc chạy admin |
| Tìm không dấu tiếng Việt | Tự làm đúng ý | Phụ thuộc Everything |
| Công sức, rủi ro lỗi | Cao | Thấp |

**Chốt: engine Rust riêng, giao diện Win32 thuần.** Nhẹ hơn về tổng thể vì chỉ có một chương trình và một chỉ mục. Về tốc độ, không được tuyên bố nhanh hơn Everything khi chưa đo.

**Phương án dự phòng:** engine nằm sau trait `SearchEngine`. Nếu cuối Giai đoạn 2 không đạt chỉ tiêu ở mục 3, dừng lại, báo số đo và hỏi người dùng có chuyển sang Everything (crate `everything-ipc`) không.

---

## 2. Quy tắc cho AI

1. Người dùng không biết lập trình. Trả lời bằng tiếng Việt, ngắn gọn; việc nào họ phải tự làm thì viết từng bước.
2. Ưu tiên theo thứ tự: an toàn dữ liệu, phản hồi tức thì, ít RAM, ít tính năng.
3. Chỉ làm giai đoạn được yêu cầu. Không tự thêm tính năng.
4. Không dùng Tauri, Electron, WebView2, .NET, Qt, egui hay async runtime (tokio).
5. Mỗi crate thêm vào phải có lý do ghi trong `docs/DECISIONS.md`. Kiểm tra phiên bản và API trên docs.rs, không viết theo trí nhớ.
6. Không báo "đã xong" khi chưa build và test. Ghi rõ phần nào chưa kiểm tra được trên Windows thật.
7. Không báo số hiệu năng nếu chưa đo. Ghi kèm cấu hình máy và số file.
8. QCsearch chỉ đọc ổ đĩa. Không có mã nào xóa, sửa, di chuyển file của người dùng.
9. Mọi khối `unsafe` phải có chú thích `// SAFETY:`. Handle phải được đóng tự động (RAII).
10. Không chép mã từ dự án khác khi chưa kiểm tra giấy phép.

---

## 3. Mục tiêu đo được

Môi trường: Windows 10 và 11, 64-bit, ưu tiên máy yếu (4 nhân, 8 GB RAM). Đo bằng bản release, lấy p95 (95% số lần đo không vượt mức này).

| Chỉ số | Mục tiêu |
|---|---|
| Alt+Space đến khi cửa sổ hiện và gõ được | ≤ 50 ms |
| Mỗi phím gõ đến khi có kết quả tên file, 1 triệu file | ≤ 20 ms |
| Riêng truy vấn trong engine, 1 triệu file | ≤ 10 ms |
| RAM dịch vụ, 1 triệu file | ≤ 100 MB, phấn đấu 70 MB |
| RAM giao diện khi ẩn | ≤ 15 MB |
| CPU khi rảnh | xấp xỉ 0%, không có vòng lặp thăm dò |
| File mới, đổi tên, xóa được cập nhật | ≤ 1 giây |
| Khởi động lại từ snapshot | ≤ 2 giây |
| Tổng dung lượng .exe, chưa tính từ điển | ≤ 5 MB |

Đo private working set. Không gọi `EmptyWorkingSet` để làm đẹp số RAM.

---

## 4. Tính năng

### Có trong bản 1.0

| Nhóm | Yêu cầu |
|---|---|
| Mở ứng dụng | App Win32 và Microsoft Store; hỗ trợ gõ tắt chữ cái đầu |
| Tìm file, thư mục | Theo tên, tức thì, tự cập nhật |
| Bộ lọc | Loại, đuôi file, dung lượng, ngày, đường dẫn |
| Nội dung file | Chỉ khi gõ `nd:` hoặc chọn dòng "Tìm trong nội dung" |
| Máy tính | + - * / ^ % ngoặc, căn, hàm cơ bản |
| Đổi đơn vị | Dài, khối lượng, thể tích, diện tích, nhiệt độ, tốc độ, thời gian, dữ liệu |
| Từ điển | Offline, Anh-Việt; có thêm Việt-Anh nếu bộ dữ liệu có |
| Gợi ý | Từ ứng dụng, lịch sử và web |
| Lịch sử | Lưu trên máy, xóa được, tắt được |

### Không làm

Plugin, AI, lịch sử clipboard, xem trước file, đổi tiền tệ, tìm file trùng, giao diện web, đồng bộ, thu thập dữ liệu.

---

## 5. Kiến trúc

```
qcsearch.exe (quyền thường)              qcsearch-svc.exe (dịch vụ Windows)
- Phím tắt, cửa sổ, vẽ kết quả           - Quét MFT, theo dõi USN
- Ứng dụng, máy tính, đơn vị    <------> - Chỉ mục tên file trong RAM
- Từ điển, lịch sử, web        named pipe - Trả kết quả truy vấn
- Tìm nội dung, mở file
```

**Vì sao tách đôi:** đọc MFT cần quyền cao. Nếu cả app chạy admin, chương trình mở từ QCsearch cũng có thể nhận quyền admin.

```
crates/
  qc-core/     thuần Rust, không gọi Windows API: chỉ mục, truy vấn, xếp hạng,
               bỏ dấu, máy tính, đơn vị, từ điển, giao thức
  qc-ntfs/     đọc MFT và USN Journal
  qc-service/  dịch vụ và pipe server
  qc-ui/       giao diện Win32, app, lịch sử, web, nội dung
  qc-bench/    công cụ đo
docs/DECISIONS.md, docs/BENCHMARK.md
SPEC.md, CHANGELOG.md
```

Dùng Rust stable, target `x86_64-pc-windows-msvc`, crate `windows` hoặc `windows-sys`. Bản release: `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, liên kết tĩnh CRT (`+crt-static`).

---

## 6. Engine tìm file

### 6.1 Quét lần đầu

- Đọc tuần tự `$MFT` với bộ đệm lớn (1-4 MB), không duyệt từng thư mục.
- Có thể dùng crate `ntfs-reader`, nhưng không dựng đường dẫn đầy đủ cho mọi file vì tốn RAM.
- Áp dụng fixup của bản ghi MFT, bỏ bản ghi không dùng, xử lý `$ATTRIBUTE_LIST` (thuộc tính nằm ở bản ghi mở rộng).
- Bỏ tên 8.3 (DOS). Giữ mọi hard link.
- Lấy dung lượng từ `$DATA`, không lấy từ `$FILE_NAME` vì có thể đã cũ.
- Bản 1.0 chỉ hỗ trợ ổ NTFS cố định. Ổ khác hiện "chưa hỗ trợ", không làm app lỗi.

### 6.2 Cấu trúc chỉ mục

Lưu thành các mảng liền nhau (struct of arrays), không tạo `String` hay `PathBuf` cho từng file:

| Dữ liệu | Kiểu gợi ý |
|---|---|
| Vùng tên file | `Vec<u8>` duy nhất |
| Vị trí tên | `u32` |
| Thư mục cha | `u32` |
| Dung lượng | `u32` kèm bảng phụ cho file lớn |
| Ngày sửa | `u32` (giây) |
| Đuôi file, cờ | `u16` + `u8` |
| Mã file (FRN) sang vị trí | mảng theo số bản ghi, có kiểm tra sequence number |

- Đường dẫn chỉ dựng khi hiển thị, bằng cách đi ngược thư mục cha. Đổi tên thư mục nhờ đó chỉ sửa một bản ghi. Phải chống vòng lặp.
- Tên trên NTFS có thể không phải UTF-16 hợp lệ. Dùng cách mã hóa không mất dữ liệu (WTF-8) để vẫn mở được file.

### 6.3 Tìm không dấu tiếng Việt (bắt buộc)

- Gõ `hoa don` phải thấy `Hóa đơn`, `HOÁ ĐƠN`, `hoa_don`.
- Chuẩn hóa: chữ thường, bỏ dấu, `đ` thành `d`, xử lý cả Unicode dựng sẵn (NFC) và tổ hợp (NFD).
- Gõ có dấu thì ưu tiên kết quả khớp đúng dấu.
- Chỉ lưu bản không dấu riêng khi khác bản chữ thường thông thường, để tiết kiệm RAM.

### 6.4 Truy vấn

- Nhiều từ nghĩa là AND, không cần đúng thứ tự. Dấu ngoặc kép là cụm chính xác, `!` là loại trừ, `|` là hoặc, `*` và `?` là ký tự đại diện.
- Quét vùng tên bằng tìm chuỗi SIMD (`memchr::memmem`), từ dài và hiếm trước.
- Khi truy vấn mới chỉ thu hẹp truy vấn cũ (gõ thêm ký tự, không có `!` hay `|`), chỉ lọc trên tập kết quả cũ.
- Chỉ giữ 50 kết quả tốt nhất, không sắp xếp toàn bộ.
- Mỗi truy vấn có số thứ tự. Có phím mới thì hủy truy vấn cũ; giao diện bỏ qua kết quả cũ.
- Dùng nhiều luồng chỉ khi đo thấy có lợi, tối đa số nhân trừ 1.

**Xếp hạng:** trùng khớp hoàn toàn, khớp đầu tên, khớp đầu từ, khớp giữa từ. Cộng điểm cho mục hay mở và mới mở. Trừ điểm cho `Windows`, `WinSxS`, `node_modules`, `$Recycle.Bin`, thư mục tạm.

### 6.5 Tự cập nhật

- Lấy vị trí USN **trước** khi quét MFT, sau đó phát lại thay đổi từ vị trí này để không sót.
- Đọc `FSCTL_READ_USN_JOURNAL` ở chế độ chờ, không thăm dò theo giờ.
- Xử lý tạo, xóa, đổi tên (cặp tên cũ/tên mới), di chuyển, đổi dung lượng, hard link.
- USN không chứa dung lượng và ngày sửa: đọc lại bản ghi của file đó sau sự kiện đóng file, có gộp sự kiện.
- Nếu journal bị tạo lại, bị tràn hoặc sai ID: quét lại ở nền, vẫn cho tìm trên chỉ mục cũ và báo "đang cập nhật".

### 6.6 Snapshot

- Lưu tại `%ProgramData%\QCsearch\`, chỉ SYSTEM và Administrators được truy cập.
- Có số phiên bản, checksum, serial ổ đĩa, ID journal, vị trí USN. Ghi file tạm rồi đổi tên.
- Snapshot hỏng hoặc khác phiên bản: bỏ đi và quét lại, không được crash.

---

## 7. Dịch vụ và bảo mật

- Dịch vụ chỉ làm: lập chỉ mục, trả lời truy vấn, báo trạng thái. Không mở file, không chạy chương trình, không truy cập mạng.
- Named pipe chỉ cho phép SID của người dùng đã cài và SYSTEM. Bật `PIPE_REJECT_REMOTE_CLIENTS` và `FILE_FLAG_FIRST_PIPE_INSTANCE`.
- Giao thức nhị phân có phiên bản và độ dài. Giới hạn mỗi gói 1 MB, kiểm tra mọi độ dài nhận được, có timeout.
- **File .exe phải nằm trong `C:\Program Files\QCsearch\`.** Không đăng ký dịch vụ từ Desktop, Downloads hay thư mục người dùng ghi được, vì phần mềm khác có thể thay file để chiếm quyền hệ thống.
- Đường dẫn dịch vụ phải có dấu ngoặc kép. Chỉ giữ các đặc quyền cần thiết.
- Cài và gỡ bằng `qcsearch.exe --install` và `--uninstall`, hỏi UAC một lần. Gỡ phải xóa sạch dịch vụ, snapshot, tự khởi động; hỏi trước khi xóa cài đặt và lịch sử.

**Lưu ý cần báo cho người dùng:** ai dùng tài khoản Windows đã cài đều thấy được tên mọi file trên ổ, kể cả file họ không có quyền mở.

---

## 8. Giao diện Win32

- Cửa sổ không viền rộng khoảng 680 px, ở 1/4 phía trên màn hình đang có con trỏ. Tối đa 8 dòng nhìn thấy, có thể cuộn.
- Tạo sẵn khi khởi động rồi ẩn. Alt+Space chỉ hiện, xóa ô nhập và lấy focus.
- Ô nhập là control `EDIT` chuẩn để tương thích bộ gõ tiếng Việt (VNIME, UniKey, EVKey). Danh sách tự vẽ, chỉ vẽ dòng nhìn thấy, có bộ đệm chống nháy.
- Bộ gõ Telex gửi nhiều Backspace liên tiếp: gộp các thay đổi có sẵn trong hàng đợi thành một truy vấn, không thêm độ trễ cố định.
- Luồng giao diện không đọc ổ đĩa, không chờ pipe, không gọi mạng.
- Icon tải ở luồng nền; hiện icon chung trước, cache tối đa 128 icon.
- Theo giao diện sáng/tối của Windows, nét trên mọi DPI (Per-Monitor V2), font Segoe UI.
- Không hiệu ứng động. Một phiên bản chạy duy nhất. Có icon khay: Mở, Cài đặt, Thoát.

| Phím | Tác dụng |
|---|---|
| Alt+Space | Mở hoặc ẩn |
| ↑ ↓ | Chọn; khi ô trống, ↑ gọi lại lịch sử |
| Enter | Mở, hoặc sao chép kết quả máy tính/đơn vị |
| Ctrl+Enter | Mở thư mục chứa file |
| Ctrl+Shift+Enter | Chạy với quyền admin (Windows sẽ hỏi UAC) |
| Ctrl+Shift+C | Sao chép đường dẫn |
| Esc | Xóa chữ; bấm lần nữa để ẩn |

- Không dùng Ctrl+Space vì đây là phím bật/tắt của VNIME.
- Nếu Alt+Space đã bị phần mềm khác chiếm (ví dụ PowerToys), báo rõ và cho đổi phím, không im lặng bỏ qua.

**Cài đặt (một cửa sổ Win32 đơn giản):** phím tắt, tự khởi động, ổ được lập chỉ mục, thư mục loại trừ, gợi ý web, lịch sử, công cụ tìm web. Bấm Lưu không đóng cửa sổ.

---

## 9. Cú pháp tìm kiếm

| Mục đích | Cú pháp | Ví dụ |
|---|---|---|
| Loại | `loai:` / `type:` | `loai:anh`, `loai:video`, `loai:tailieu`, `loai:thumuc` |
| Đuôi file | `ext:` | `ext:pdf;docx` |
| Dung lượng | `size:` | `size:>100mb`, `size:1mb..5mb` |
| Ngày sửa | `ngay:` / `date:` | `ngay:homnay`, `ngay:7ngay`, `ngay:>=01/12/2026` |
| Đường dẫn | `path:` | `path:"D:\Kho"` |
| Nội dung | `nd:` / `content:` | `nd:"số lô" ext:docx path:D:\Kho` |

- Ngày theo dạng ngày/tháng/năm. Dung lượng: 1 MB = 1024 KB, giống File Explorer.
- Chỉ gõ bộ lọc, không có từ khóa, vẫn phải trả kết quả (mới nhất trước).
- Bộ lọc sai cú pháp: báo ngắn ngay trong danh sách, không crash.

---

## 10. Các nguồn kết quả khác

Tên file, ứng dụng, máy tính và đơn vị phải hiện trước. Nội dung và web đến sau thì chèn xuống dưới, không làm nhảy dòng đang chọn.

### 10.1 Ứng dụng
Liệt kê `shell:AppsFolder` để lấy cả app Win32 lẫn Store, thêm shortcut trong Start Menu, loại mục trùng. Cập nhật khi Start Menu thay đổi. Mở bằng `ShellExecuteExW` với quyền thường, truyền đường dẫn trực tiếp, không ghép chuỗi qua `cmd`.

### 10.2 Nội dung file
- Chạy trong giao diện với quyền của người dùng, **không** chạy trong dịch vụ.
- Bước 1: hỏi chỉ mục Windows Search (`SystemIndex`) nếu dịch vụ này đang bật. Escape đúng mọi chuỗi đưa vào câu SQL.
- Bước 2: quét trực tiếp phần chưa được lập chỉ mục, lọc theo tên, đuôi, dung lượng và đường dẫn trước. Không có `path:` thì chỉ quét Desktop, Documents, Downloads.
- Định dạng: txt, md, csv, log, json, xml, mã nguồn (UTF-8, UTF-16, Windows-1258); docx, xlsx, pptx; pdf qua IFilter nếu máy có.
- File Office là file nén: giới hạn dung lượng sau giải nén để tránh file bẫy. Mặc định bỏ file trên 50 MB.
- Bỏ qua file chỉ có trên OneDrive, không tự tải về.
- Tối đa 2 luồng, ưu tiên I/O thấp, hủy ngay khi đổi truy vấn. Hiện tiến độ, đoạn chữ khớp và số file bị bỏ qua.
- Không hứa "tức thì" cho phần này. PDF dạng ảnh quét không tìm được vì không có OCR.

### 10.3 Máy tính
Tự viết bộ phân tích biểu thức, không dùng `eval`. Dấu chấm và dấu phẩy đều hiểu là dấu thập phân khi chỉ có một dấu; lặp lại nhiều lần (`1.000.000`) thì là dấu phân cách hàng nghìn. Luôn hiện lại biểu thức đã hiểu, vì `1.000` có thể gây nhầm. Phép chia cho 0 báo lỗi. Đơn thuần gõ một con số thì không hiện máy tính.

### 10.4 Đổi đơn vị
Nhận `5 ft sang m`, `5 ft to m`, `5ft=m`. Nhiệt độ dùng công thức riêng. Phân biệt MB (10^6) và MiB (2^20) ở phần này và ghi rõ trong kết quả.

> 30/12/2026: người dùng yêu cầu bỏ mục 10.5 và 10.6. Phần dưới chỉ để tra lại.

### 10.5 Từ điển (đã bỏ)
- Offline, chuyển sang file nhị phân đã sắp xếp, đọc bằng memory-map để gần như không tốn RAM.
- Trước khi chọn dữ liệu, tìm bộ Anh-Việt có giấy phép rõ ràng, trình bày nguồn và giấy phép để người dùng duyệt. Không cào dữ liệu từ trang từ điển.
- Dữ liệu là file riêng; thiếu file thì chỉ tính năng này bị ẩn.

### 10.6 Web (đã bỏ)
- Luôn có dòng cuối "Tìm trên web: ...", mở bằng trình duyệt mặc định.
- Gợi ý trực tiếp chỉ chạy khi gõ `g ` hoặc khi người dùng bật trong Cài đặt. Mặc định tắt, vì nếu bật thì mọi chữ đang gõ sẽ bị gửi ra ngoài.
- Dùng WinHTTP qua HTTPS, chờ 200 ms sau phím cuối, timeout 1,5 giây. Mất mạng thì im lặng bỏ qua.
- Các địa chỉ gợi ý miễn phí thường không phải API chính thức và có thể ngừng hoạt động: tách thành module dễ thay.
- Không gửi đường dẫn, tên file, lịch sử hay truy vấn có bộ lọc.

### 10.7 Lịch sử
- Lưu tại `%LOCALAPPDATA%\QCsearch\`, tối đa 200 truy vấn và 500 mục đã mở.
- Chỉ lưu khi người dùng thực sự mở kết quả, không lưu từng phím.
- Có nút xóa từng mục, xóa hết và tắt. File hỏng thì tạo lại.

---

## 11. Kiểm thử

**Tự động, không cần admin:** bỏ dấu tiếng Việt (NFC, NFD, `đ`), cú pháp, xếp hạng, máy tính, đơn vị, giao thức, snapshot hỏng, bản ghi MFT mẫu, dữ liệu ngẫu nhiên không gây crash.

**Đúng đắn của truy vấn:** kết quả bản tối ưu phải trùng bản quét đơn giản trên dữ liệu ngẫu nhiên.

**Trên Windows, cần admin:** tạo ổ ảo VHDX NTFS để thử, không thử trên ổ dữ liệu thật. Tạo, đổi tên, di chuyển, xóa 10.000 file rồi so chỉ mục với danh sách thật. Thử journal bị xóa và dịch vụ bị tắt giữa chừng.

| Kiểm tra bằng tay | Kết quả đúng |
|---|---|
| `hoa don` | Thấy file `Hóa đơn...` |
| Gõ tiếng Việt bằng VNIME và UniKey | Không mất chữ, không lặp chữ |
| `15% * 200` | 30 |
| `5 ft sang m` | 1,524 m |
| `100 F sang C` | 37,78 °C |
| Đổi tên thư mục có 1.000 file | Đường dẫn các file con đúng ngay |
| Rút mạng | Mọi thứ trừ gợi ý web vẫn chạy |
| Tắt dịch vụ | App, máy tính, từ điển vẫn chạy; có nút khởi động lại dịch vụ |
| Mở Notepad từ QCsearch | Notepad không chạy quyền admin |
| Hai màn hình khác DPI | Chữ nét, đúng vị trí |

---

## 12. Quy trình sau mỗi giai đoạn

1. Clone repo nếu chưa có, kiểm tra Git, giữ nguyên thay đổi đang có.
2. Chạy `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, build release, smoke test. Bước nào lỗi thì dừng và báo.
3. Tăng version theo SemVer (sửa lỗi = PATCH, tính năng = MINOR), cập nhật `CHANGELOG.md` bằng tiếng Việt.
4. Cập nhật `.gitignore`, commit, tạo tag `vX.Y.Z`, push. Không force-push, không viết lại lịch sử, không commit file binary.
5. Đưa file .zip lên GitHub Releases bằng `gh`, tải lại và so SHA-256.
6. Chỉ dọn source trên máy sau khi đã xác nhận commit, tag và Release đều có trên GitHub.

---

## 13. Các giai đoạn và câu lệnh gửi cho AI

Gửi từng câu, xong và kiểm tra đạt mới gửi câu tiếp.

**Giai đoạn 1: Lõi tìm kiếm**
> Đọc SPEC.md. Làm Giai đoạn 1: tạo workspace, viết `qc-core` gồm chỉ mục, bỏ dấu tiếng Việt, cú pháp, truy vấn, xếp hạng và `qc-bench` với 1 triệu tên file giả lập. Chưa làm giao diện. Hoàn thành khi test đạt và có số đo tốc độ, RAM trong docs/BENCHMARK.md.

**Giai đoạn 2: Đọc ổ NTFS**
> Đọc SPEC.md mục 3, 6, 11. Làm Giai đoạn 2: viết `qc-ntfs` quét MFT, theo dõi USN, snapshot; kèm công cụ dòng lệnh để thử. Hoàn thành khi chỉ mục khớp danh sách file thật trên ổ VHDX. Nếu không đạt chỉ tiêu, báo số đo và hỏi tôi có chuyển sang Everything không.

**Giai đoạn 3: Dịch vụ nền**
> Đọc SPEC.md mục 5, 7. Làm Giai đoạn 3: dịch vụ Windows, named pipe, cài và gỡ. Hoàn thành khi client quyền thường truy vấn được, tài khoản khác bị từ chối và gỡ cài đặt sạch.

**Giai đoạn 4: Giao diện, ứng dụng và lịch sử**
> Đọc SPEC.md mục 8, 9, 10.1, 10.7. Làm Giai đoạn 4: cửa sổ Win32, phím tắt, tìm file, mở ứng dụng, lịch sử, icon khay, Cài đặt. Hoàn thành khi đạt chỉ tiêu phản hồi và gõ tiếng Việt không lỗi. Phát hành v0.4.0 để tôi dùng thử.

**Giai đoạn 5: Máy tính, đơn vị, từ điển, web**
> Đọc SPEC.md mục 10.3 đến 10.6. Làm Giai đoạn 5. Trước khi làm từ điển, đưa tôi chọn nguồn dữ liệu kèm giấy phép.

**Giai đoạn 6: Nội dung file**
> Đọc SPEC.md mục 10.2. Làm Giai đoạn 6. Hoàn thành khi tìm được chữ trong txt, docx, xlsx, pdf và việc quét không làm chậm tìm tên file.

**Giai đoạn 7: Hoàn thiện**
> Đọc SPEC.md mục 3, 11, 12. Làm Giai đoạn 7: chạy toàn bộ kiểm thử, đo lại mọi chỉ tiêu, sửa lỗi, viết hướng dẫn cài đặt cho người không biết lập trình, phát hành v1.0.0. Liệt kê rõ chỉ tiêu nào chưa đạt.

**Khi có lỗi**
> Lỗi: [mô tả]. Tôi đã làm: [các bước]. Tôi mong đợi: [kết quả]. Hãy tìm nguyên nhân gốc, viết test tái hiện lỗi, sửa tối thiểu, rồi làm theo SPEC.md mục 12.

---

## 14. Tài liệu tham khảo

| Nguồn | Dùng để |
|---|---|
| [find-my-files](https://p4suta.github.io/find-my-files/en/) (Apache-2.0) | Tham khảo cách tách dịch vụ và giao diện; họ công bố khoảng 100 MB RAM cho 1 triệu file |
| [ntfs-reader](https://docs.rs/ntfs-reader) (MIT/Apache-2.0) | Thư viện đọc MFT và USN; API có thể đổi giữa các bản |
| [UFFS](https://github.com/skyllc-ai/ultrafastfilesearch) (MPL-2.0) | Tham khảo cách đo hiệu năng |
| [Flow Launcher](https://github.com/Flow-Launcher/Flow.Launcher) (MIT) | Tham khảo trải nghiệm dùng |
| [everything-ipc](https://docs.rs/everything-ipc) | Phương án dự phòng |
| [Windows Search SQL](https://learn.microsoft.com/en-us/windows/win32/search/-search-sql-windowssearch-entry) | Truy vấn nội dung file |
