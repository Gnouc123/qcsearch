# Quyết định kỹ thuật

## Crate bên ngoài

| Crate | Bản | Giấy phép | Lý do |
|---|---|---|---|
| `memchr` | 2.8.4 | Unlicense hoặc MIT | Tìm chuỗi bằng SIMD, SPEC mục 6.4 yêu cầu |
| `unicode-normalization` | 0.1.26 | (MIT hoặc Apache-2.0) và Unicode-3.0 | Đổi giữa dấu dựng sẵn (NFC) và tổ hợp (NFD); tự viết bảng dễ sai |
| `crc32fast` | 1.5.6 | MIT hoặc Apache-2.0 | Checksum của snapshot |
| `windows-sys` | 0.101.0 | MIT hoặc Apache-2.0 | Khai báo hàm Windows, do Microsoft phát hành |
| `miniz_oxide` | 0.9.1 | MIT, Zlib hoặc Apache-2.0 | Giải nén file Office (docx, xlsx, pptx); phần đọc cấu trúc ZIP và XML tự viết |
| `embed-resource` | 3.0.12 | MIT | Chỉ dùng lúc biên dịch: gắn icon, manifest (nét trên mọi DPI) và thông tin tác giả, phiên bản vào file .exe |

`tinyvec` đi kèm `unicode-normalization`, `adler2` đi kèm `miniz_oxide`. Bộ sinh số ngẫu nhiên và bộ đo được tự viết, không cần thêm crate.

## Chỉ mục

- **Tên file:** lưu bản bỏ dấu của mọi tên trong một vùng liền nhau để quét. Tên gốc không lưu lại nguyên bản nếu chỉ khác chữ hoa: chỉ lưu 1 bit mỗi ký tự. Tên có dấu mới lưu thêm nguyên bản. Khác gợi ý ở SPEC 6.3 (lưu thêm bản không dấu) nhưng cùng mục đích và tốn ít RAM hơn.
- **Tìm một ký tự bằng bảng riêng** (`letters` trong `names.rs`): mỗi tên có một số 32 bit cho biết nó chứa những chữ cái nào, nên câu chỉ có một ký tự không phải đọc vùng tên. Tốn 4 byte mỗi file. Chọn cách này vì phím đầu tiên là lúc chậm nhất, và SPEC đặt phản hồi trước RAM. Bảng được dựng lại khi nạp nên định dạng snapshot không đổi. Đã thử quét từng tên bằng phép so 8 byte một lần: chậm hơn cách cũ nên bỏ.
- **Lọc theo nhóm 256 mục** (`keep` trong `names.rs`): mỗi điều kiện chạy một mạch trên cả nhóm và không rẽ nhánh theo từng mục, thay vì thử mọi điều kiện cho từng mục. Tên chỉ được đọc khi điều kiện cần tới.
- **Loại file** (ảnh, video, nhạc, tài liệu) nằm trong 4 bit còn trống của cờ, tính khi thêm hay đổi tên, nên `loai:` không phải đọc tên và không tốn thêm RAM.
- **Byte đầu của tên** có bảng riêng (1 byte mỗi file): khi danh sách đã đủ tên bắt đầu bằng chữ vừa gõ thì các tên khác chỉ được đếm, không phải đọc.
- **Đã thử và bỏ:** ba cách quét riêng cho câu 2 ký tự (đánh dấu bằng bit, so 8 byte, so cửa sổ 32 byte). Có câu nhanh hơn nhưng câu khác chậm đi so với `memmem`.
- **Không có cột đuôi file** (khác gợi ý SPEC 6.2): đọc đuôi từ tên đủ nhanh và bớt 2 MB.
- **Đổi tên:** tên cũ bị xóa tại chỗ, tên mới nằm tạm bên ngoài; sau 8.192 lần thì gộp lại.
- **Mã file đã xóa được dùng lại**, để file tạm sinh ra liên tục không làm RAM phình. Mã thư mục không dùng lại vì mục con có thể còn trỏ tới.
- `unsafe` bị chặn từ cấu hình workspace; chỉ các file gọi Windows được mở riêng.

## Cú pháp (những chỗ SPEC chưa nói rõ)

- `|` tách cả câu: `hoa don | bien ban` là (hoa VÀ don) HOẶC (bien VÀ ban). Bộ lọc chỉ có tác dụng ở bên nó đứng.
- `*` và `?` so với cả tên file: `*.pdf`, `hoa*`. Trong ngoặc kép, chúng là ký tự thường.
- Cụm trong ngoặc kép vẫn tìm không dấu; nếu gõ dấu thì kết quả đúng dấu đứng trước.
- `size:2mb` nghĩa là khoảng 2 MB (từ 1,5 đến dưới 2,5 MB). Thư mục không có dung lượng nên không khớp `size:`.
- `ngay:7ngay` tính từ đúng 7 × 24 giờ trước.
- `path:D:\Kho` khớp mọi thứ bên trong thư mục đó. `path:kho` khớp mọi thư mục cha có chữ "kho".
- Có thêm `loai:nhac` vì là nhóm file thông dụng.
- `hoá` và `hóa` được coi là cùng dấu.

## Gợi ý khi gõ sai

- Chỉ tìm khi câu tìm không có kết quả nào, nên không làm chậm lúc gõ bình thường. Không tự thay chữ: người dùng bấm Enter mới đổi.
- Quét tên file một lượt (`similar.rs`) thay vì giữ bảng từ riêng: không tốn thêm RAM, và gợi ý nào cũng chắc chắn có kết quả với đúng các chữ và bộ lọc còn lại.
- Cho phép 1 lỗi với chữ 3 đến 5 ký tự, 2 lỗi với chữ dài hơn. Đổi chỗ hai chữ cạnh nhau tính là 1 lỗi. Không sửa số vì thường là ngày tháng, mã số.

## Xếp hạng

Thứ tự: đúng dấu đã gõ, khớp hoàn toàn, khớp đầu tên, khớp đầu từ, khớp giữa từ. Mục hay mở được cộng tối đa 1,5 bậc. Mục trong `Windows` (ngay dưới gốc ổ), `WinSxS`, `node_modules`, `$Recycle.Bin`, `Temp`, `Tmp` bị trừ 2,5 bậc. Cùng bậc thì tên ngắn trước, rồi mới sửa trước. Khi chỉ gõ bộ lọc hoặc ký tự đại diện: mới nhất trước.

## Đọc ổ NTFS

- **Tự viết phần đọc bảng file** thay vì dùng `ntfs-reader`: cần đọc theo khối để ít tốn RAM, và cần chạy được trên Linux để thử.
- **Nhật ký USN chỉ cho biết file nào đổi.** Trạng thái thật (tên, thư mục, dung lượng) luôn đọc lại từ bản ghi của file. Nhờ vậy xử lý lặp lại hay sai thứ tự vẫn ra kết quả đúng.
- **Thay đổi chưa xuống đĩa:** sau khi quét, đọc lại mọi file đã đổi trong 5 phút trước lúc quét, vì Windows có thể còn giữ chúng trong bộ nhớ đệm. Khoảng 5 phút là ước lượng dư, chưa đo.
- **Thư mục đọc trúng lúc đang ghi:** đọc lại thư mục trước khi nối cây, vì thiếu một thư mục là mất mọi thứ bên trong. Mọi thư mục được file khác nhắc tới mà lượt quét không thấy đều được hỏi lại Windows. Học từ cách làm của [Anything](https://github.com/prash-p/anything), không chép mã.
- **Mỗi ổ một chỉ mục riêng.** Quét lại một ổ không ảnh hưởng ổ khác, và vẫn tìm được trên chỉ mục cũ.
- **Bật nhật ký USN (32 MB) nếu ổ chưa có.** Đây là thay đổi duy nhất QCsearch làm trên ổ; không đụng tới file của người dùng. Gỡ cài đặt không tắt nhật ký vì phần mềm khác có thể đang dùng.
- File nội bộ của NTFS (`$MFT`, `$Extend`...) không đưa vào chỉ mục.
- **Ngày sửa của thư mục** chỉ đúng lúc quét: Windows không ghi nhật ký cho thư mục khi file bên trong đổi.
- Danh sách ổ chỉ đọc khi dịch vụ khởi động. Ổ gắn thêm sau đó cần khởi động lại dịch vụ.

## Dịch vụ

- Snapshot ghi sau khi quét, khi dừng, và mỗi khi nhật ký đi thêm 16 MB. Không có đồng hồ hẹn giờ.
- Cập nhật được gộp 250 ms một lần.
- Pipe có 4 chỗ kết nối; mỗi kết nối chỉ trả lời truy vấn mới nhất.
- Chỉ giữ hai đặc quyền `SeChangeNotifyPrivilege` và `SeManageVolumePrivilege`. Đã xác nhận là đủ trên Windows thật.
- Phần cài và gỡ cần quyền admin nằm trong `qcsearch-svc.exe`; `qcsearch.exe` hỏi người dùng rồi gọi sang.
- File đang chạy được đổi tên rồi mới hẹn Windows xóa. Nếu hẹn xóa theo tên cũ thì gỡ, cài lại ngay, rồi khởi động lại máy sẽ mất bản mới cài.

## Giao diện

- **Phạm vi v0.3.0** theo kế hoạch đã duyệt: chỉ tìm và mở file. Cửa sổ Cài đặt có từ v0.7.0.
- **Phím tắt** mặc định là Win+Space theo yêu cầu của người dùng (SPEC mục 8 ghi Alt+Space); chọn lại được Alt+Space, Ctrl+Alt+Space, Alt+Q. Lưu ở `HKCU\Software\QCsearch`.
- **Win+Space** bị Windows giữ để đổi bàn phím nên phải nghe bàn phím bằng hook (`WH_KEYBOARD_LL`) trên một luồng riêng. Hook không ghi lại phím nào. Giới hạn của Windows: khi cửa sổ đang dùng chạy quyền admin, hook không nhận được phím, nên Win+Space lúc đó vẫn đổi bàn phím.
- **Phím Win bấm riêng và Win+S** (v1.1.0) dùng chung hook đó, mặc định bật, tắt được trong Cài đặt. Phím Win chỉ tính là bấm riêng nếu từ lúc bấm đến lúc nhả không có phím hay nút chuột nào khác; Win+E, Win+L, Win+Shift+S... vẫn của Windows. Để menu Start không mở, hook giấu lần nhả thật rồi tự gửi một phím vô nghĩa và lần nhả Win. Không sửa registry hay tắt menu Start: thoát QCsearch là mọi phím trở lại như cũ, và Ctrl+Esc luôn mở được Start.
- **Gộp phím:** chỉ gửi truy vấn khi hàng đợi không còn phím nào, không dùng độ trễ cố định.
- **Vẽ một lần mỗi phím:** sau khi gửi truy vấn thì chờ kết quả rồi mới vẽ, tối đa 30 ms. Trước đây vẽ ngay rồi vẽ lại khi có kết quả.
- **Enter khi kết quả chưa về** thì chờ kết quả của đúng chữ vừa gõ, để không mở nhầm file của lần tìm trước.
- **Icon** hỏi theo đuôi file nên không đụng tới file; riêng exe, lnk, ico phải đọc chính file.
- **Luồng nền** chỉ báo "có thư" cho cửa sổ; nội dung nằm trong hàng đợi riêng, vì chương trình khác cũng gửi được tin nhắn cho cửa sổ.
- **Hỏi lại mỗi giây** chỉ khi cửa sổ đang hiện và dịch vụ chưa chạy hoặc còn đang đọc ổ.

## Nền, góc bo, các nút chọn mục (v0.9.0, sửa ở 1.2.2 và 1.8.0)

- **Nền trắng hoặc xám than** theo chế độ sáng tối của Windows, đọc lại mỗi lần cửa sổ hiện. Bản 0.9.0 đến 1.2.1 có nền mờ tự làm: chụp màn hình rồi làm mờ. Đã bỏ theo yêu cầu của người dùng, vì tốc độ mở là quan trọng nhất: trên máy ảo của GitHub, cửa sổ nhận phím sau 12 ms nhưng 66 ms mới lộ ra (p50).
- **Nền tối đổi từ đen sang xám than** (#282C31), theo mẫu "Sáng thoáng" chủ dự án chọn ngày 29/12/2026. Mọi màu là màu đặc, không phủ theo độ đậm. Không dùng bo góc, màu tiêu đề hay Mica của DWM vì cần Windows 11.
- **Dải dưới cùng** tách câu của `view.rs::footer()` lúc vẽ (`format::footer_parts`): phím nằm trong ô bên trái, phần còn lại bên phải và được ưu tiên chỗ. Menu Start giữ chữ thường vì chỗ giữa hai cụm nút hẹp.
- **Bề rộng nút chọn mục đo bằng chữ đậm**, để đổi mục không làm các nút xê dịch.
- **Nhận phím trước rồi mới lộ ra và vẽ:** không mất chữ gõ nhanh, và cửa sổ chưa vẽ không nháy lên.
- **Góc bo** do Windows cắt nên mép cong hơi có răng cưa trên Windows 10. Trước đây mép mịn nhờ ảnh chụp màn hình.
- **Các nút chọn mục** chỉ thêm bộ lọc có sẵn vào câu tìm, nên dịch vụ không phải đổi. Chữ trong ô nhập giữ nguyên.
- **Mục Tất cả tìm luôn trong nội dung** (từ 1.2.0 mặc định tắt vì tốn ổ đĩa; người dùng đã chọn như vậy). Khi bật thì chờ lâu hơn (0,7 giây), dừng ở 20 file, và đứng dưới các file khớp tên để danh sách không nhảy.
- **Biểu tượng cạnh đồng hồ** mặc định tắt theo yêu cầu của người dùng (khác SPEC mục 8).

## Tìm trong nội dung

- **Danh sách file lấy từ dịch vụ**, đã lọc sẵn theo tên, đuôi, ngày, đường dẫn; cửa sổ chỉ việc đọc từng file bằng quyền của người dùng. Tối đa 50.000 file mỗi lượt, bị cắt thì có báo. Đủ 200 file khớp thì dừng.
- **Chưa hỏi chỉ mục Windows Search** (khác SPEC 10.2 bước 1): chỉ mục đó so theo từ và theo luật dấu riêng, nên dù có hỏi vẫn phải đọc lại mọi file để không sót. Nó chỉ giúp vài kết quả hiện sớm hơn.
- **Đã gõ dấu thì dấu phải đúng** (khác tên file, nơi sai dấu chỉ bị xếp sau): trong nội dung, bỏ dấu cho quá nhiều kết quả thừa, ví dụ "số lô" với "so lo". Gõ không dấu thì khớp mọi dấu.
- **`nd:hoa don` là cụm "hoa don"**: các chữ không có ngoặc kép ngay sau `nd:` được gộp lại. Chữ muốn tìm trong tên file thì đặt trước `nd:`.
- Chờ 300 ms sau phím cuối mới bắt đầu, để không đọc ổ đĩa theo từng phím. Tìm tên file không bị chờ.
- Hai luồng đọc chạy ở chế độ nền của Windows (nhường CPU và ổ đĩa).
- File Office: chỉ giải nén tối đa 200 MB mỗi file. Bảng tính: tìm cả số trong ô, theo dạng Excel lưu (ngày tháng là số nên không tìm được theo ngày).
- PDF: dùng bộ lọc mà máy đang đăng ký (có sẵn trong Windows), chỉ nạp khi gặp PDF đầu tiên. Đưa file dưới dạng luồng, vì hàm `LoadIFilter` của Windows không dùng được bộ lọc có sẵn (đã thử, báo lỗi E_NOINTERFACE). PDF không có chữ thì được nhận dạng như ảnh, xem mục sau.
- **Bộ lọc PDF chạy ở tiến trình phụ** (1.2.1), vì nó là mã của bên khác nạp vào tiến trình: nó sập thì QCsearch tắt theo, nó treo thì lượt tìm không bao giờ xong. Tiến trình phụ là chính `qcsearch.exe --read-pdf`, giữ sống để đọc nhiều file. Không dùng `qcsearch-ocr.exe`, vì chương trình đó cần gói nhận dạng tiếng Anh mới chạy được.
  - Mỗi luồng tìm một tiến trình phụ (tối đa 2), chạy khi gặp PDF đầu tiên, tắt khi xong lượt hoặc khi lượt bị hủy. Luồng đọc trước lúc máy rảnh cũng vậy.
  - Chữ được đưa từng đoạn khoảng 64 KB, bên hỏi muốn mới đưa tiếp. Quá 1 giây chưa đủ một đoạn thì đưa phần đang có, nên PDF đọc chậm không bị coi là treo.
  - Hạn 20 giây tính cho mỗi lần chờ, không tính cho cả file. Máy ngủ giữa chừng không bị tính vào hạn.
  - File làm sập hoặc treo được nhớ trong RAM theo đường dẫn, dung lượng, giờ sửa; không ghi ra đĩa.
  - Chỉ câu trả lời "không có chữ nào" mới dẫn tới nhận dạng như bản quét. Sập, treo và không đọc được thì không.
  - Tiến trình phụ nằm trong một Job Object nên chết theo QCsearch, kể cả khi đang treo. `qcsearch-ocr.exe` dùng chung phần chạy tiến trình này.
  - Đo trên máy i3-7020U với 300 PDF một trang tự tạo, 6 lần mỗi bản (25/12/2026): trung bình 2772 ms ở 1.2.0, 2946 ms ở 1.2.1, chậm hơn khoảng 6% nhưng các lần đo lệch nhau nhiều hơn thế. RAM cao nhất của bài đo, tính cả hai tiến trình phụ: 7,1 MB và 9,1 MB. PDF thật dài hơn nên tốn hơn.
- File chữ không rõ bảng mã: UTF-8 nếu hợp lệ, không thì Windows-1258. Chưa hỗ trợ phông cũ VNI, TCVN3 (.VnTime).

## Kho chữ của tài liệu

- **Nhớ chữ của file đã đọc**, để lần tìm sau khỏi mở và giải nén lại. Hai file ở `%LOCALAPPDATA%\QCsearch`: `chu-tai-lieu.dat` (chữ gốc) và `chu-tai-lieu.idx` (chữ đã bỏ dấu, kèm đường dẫn, dung lượng, giờ sửa, mã kiểm tra). Chữ không mã hóa, chỉ tài khoản của người dùng đọc được. Gỡ QCsearch thì chúng bị xóa.
- **Kết quả phải giống hệt cách đọc thẳng.** Kho chỉ dùng để loại file chắc chắn không khớp. File còn lại thì lấy chữ gốc trong kho, đưa qua đúng `Seeker` như trước để xét dấu và cắt đoạn trích. `tests/store.rs` so hai cách trên 260 cụm từ.
- **Vẫn hỏi dung lượng và giờ sửa của từng file ở mỗi lượt tìm.** Khác với lúc nhớ thì đọc lại. Chương trình nào sửa file mà giữ nguyên cả hai thì QCsearch không biết.
- **Chỉ nhớ kết quả chắc chắn:** file bị khóa, không có quyền mở, hay PDF làm sập tiến trình phụ thì lần sau thử lại.
- **File khớp thường chưa đọc hết** (thấy chữ là dừng), nên được đọc nốt sau khi đã báo xong kết quả.
- **Mã kiểm tra được so mỗi lần đọc.** Hỏng chỗ nào thì file đó coi như chưa nhớ. Kho không mở được thì tìm theo cách cũ.
- **Ghi từng khoảng 1 MB, ở mức ưu tiên thường.** Ở chế độ nền, Windows hoãn mỗi lần ghi vài mili giây: đo trên máy GitHub (01/01/2027), ghi kho 180 MB mất 10 giây, làm lần tìm đầu chậm gấp 7. Ghi kiểu này mất chưa tới 0,1 giây. Việc đọc file vẫn ở chế độ nền như trước. Tắt máy đột ngột thì mất tối đa khoảng 1 MB chưa ghi, các file đó được đọc lại.
- Tối đa 4 MB chữ mỗi file và 300 MB cho cả kho; quá thì đọc theo cách cũ.
- **Đọc trước lúc máy rảnh** cùng luồng và cùng điều kiện với ảnh: 60 giây không đụng chuột phím, cắm điện, không toàn màn hình. Chỉ đọc loại `loai:tailieu` ở các thư mục quen thuộc; file mã nguồn, nhật ký chỉ được nhớ khi người dùng tìm trúng chúng.
- **Dọn kho** ở lượt chạy nền đầu tiên và mỗi ngày một lần: bỏ chữ của file đã xóa, của ổ bị tắt và thư mục bị loại trừ; viết lại kho khi phần bỏ đi quá một phần năm.
- **Mặc định bật** "Nhớ sẵn chữ trong tài liệu", vì người dùng đặt tốc độ tìm lên trước (25/12/2026). Tắt là xóa ngay.
- Không đổi file `chu-trong-anh.dat`, để ảnh không phải nhận dạng lại.

## Chữ trong ảnh và PDF quét

- **Bộ nhận dạng có sẵn của Windows** (`Windows.Media.Ocr`, gói tiếng Anh), không phải Tesseract. Người dùng nói chỉ cần chữ không dấu, tương đối, ưu tiên nhẹ và nhanh (24/12/2026). Đã đo cả hai trên cùng ảnh ([lần chạy 51615006526](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51615006526)): Windows nhanh gấp khoảng 2 đến 5 lần, Tesseract đọc đúng dấu nhưng thêm khoảng 4 MB và một bước biên dịch dài. Windows không có gói tiếng Việt.
- **Tìm trong ảnh không xét dấu và cho sai vài chữ cái** (5 chữ cái được sai 1, tối đa 4), vì gói tiếng Anh hay đọc "ư" thành "ur", "tr". Chữ số phải đúng, để tìm lô 42 không ra lô 43. Đổi lại, thỉnh thoảng có kết quả thừa.
- **Chương trình riêng `qcsearch-ocr.exe`**, chạy khi cần rồi tắt: file hỏng chỉ làm sập nó, và bộ nhớ (có lúc gần 100 MB) được trả lại hết. Trang nào quá 180 giây thì bỏ. Nó không ghi file, không dùng mạng.
- **Crate `windows`** chỉ dùng trong chương trình này, vì nhận dạng chữ và đọc trang PDF (`Windows.Data.Pdf`) là API WinRT bất đồng bộ, tự khai bảng hàm như `com.rs` thì dài và dễ sai. Giải mã ảnh bằng WIC của Windows, nên HEIC và WebP đọc được khi máy có bộ giải mã.
- **Mỗi ảnh chỉ nhận dạng một lần.** Chữ được giữ trong `%LOCALAPPDATA%\QCsearch\chu-trong-anh.dat`, kèm dung lượng và giờ sửa của file. File này chứa chữ thường, không mã hóa, chỉ tài khoản của người dùng đọc được. Tắt tính năng hoặc gỡ QCsearch thì nó bị xóa. Chữ của ảnh đã xóa được dọn ở lượt chạy nền đầu tiên sau khi mở máy.
- **Chạy nền chỉ khi máy rảnh:** không đụng chuột phím 60 giây, cắm điện, không có chương trình toàn màn hình. Một luồng, mức ưu tiên thấp nhất. Có người dùng máy là tắt ngay, trang đã xong được giữ. Hết ảnh thì ngủ đến khi Windows báo có file mới.
- **Mục Tất cả** chỉ tìm trong ảnh đã nhận dạng. **Mục Trong file** nhận dạng luôn các ảnh còn lại, sau khi đọc xong file thường, và hiện tiến độ.
- **PDF nào là bản quét:** trung bình dưới 60 chữ mỗi trang. Không dùng mức 0 vì ứng dụng quét hay chèn dòng như "Scanned with CamScanner". PDF lẫn trang chữ và trang ảnh thường vượt mức này nên trang ảnh trong đó không được đọc. Tối đa 50 trang mỗi file.
- Ảnh trên 4 triệu điểm được thu nhỏ, PDF được vẽ ở 150 dpi, để nhanh. Ảnh chụp dọc được xoay theo EXIF. Chưa đọc được chữ viết tay và trang bị quét nằm ngang.
- Thư mục Pictures được thêm vào nơi tìm mặc định, vì ảnh chụp màn hình nằm ở đó.

## Ứng dụng

- **Danh sách** lấy từ thư mục Applications của Windows (`shell:AppsFolder`), thêm shortcut trong Start Menu có tên chưa có. Mở bằng đúng mã đó nên ứng dụng thường và ứng dụng Store dùng chung một cách.
- **Tự cập nhật** bằng cách chờ Windows báo ba thư mục đổi (hai Start Menu và nơi chứa dữ liệu ứng dụng Store), không thăm dò. Có thay đổi thì đọc lại sau 3 giây và thêm một lần sau đó 25 giây, vì ứng dụng Store tạo thư mục trước rồi mới đăng ký.
- **Chỉ khớp từ đầu từ hoặc theo chữ cái đầu**, không khớp giữa từ, và hiện tối đa 4 ứng dụng: người dùng cần tìm file nhiều nhất, nên ứng dụng không được chiếm chỗ khi chỉ khớp tình cờ. Có bộ lọc thì không hiện ứng dụng.
- **Gõ dấu thì dấu phải đúng**, để tên file tiếng Việt không kéo theo ứng dụng tiếng Anh giống chữ.
- Bảng hàm COM tự khai trong `com.rs` vì `windows-sys` không có; không thêm crate.

## Lịch sử

- File chữ tại `%LOCALAPPDATA%\QCsearch\history.txt`, ghi ra file tạm rồi đổi tên. Dòng hỏng thì bỏ riêng dòng đó.
- Phím mũi tên lên hiện cả danh sách thay vì điền lần lượt từng câu, vì cần chỗ để chọn và xóa từng mục.
- **Gợi ý từ lịch sử** (SPEC mục 4) làm bằng cách xếp mục hay mở lên trước, không thêm dòng riêng.
- **Mục mở gần đây khi ô trống** lấy từ chính lịch sử này, không đọc danh sách Recent của Windows: có ngay, không phải mở từng file .lnk nên không làm chậm lúc mở cửa sổ. Delete chỉ xóa sau khi người dùng tự chọn dòng, để giữ Delete xóa chữ không xóa lan sang danh sách.
- Tắt lịch sử thì thôi ghi thêm; phần đã ghi vẫn còn cho đến khi bấm xóa hết.
- **Xếp hạng file** nằm trong dịch vụ, nên mỗi lần cửa sổ hiện, giao diện gửi đường dẫn các mục hay mở (tối đa 500) qua pipe. Dịch vụ chỉ giữ trong RAM của kết nối đó. Tìm lại chỗ của chúng mỗi lần hiện vì Word, Excel khi lưu sẽ thay file cũ bằng file mới.

## Máy tính và đổi đơn vị

- **Đứng trên cùng và có ngay**, không chờ dịch vụ. Vì Enter sẽ chép kết quả thay vì mở file, những chữ trông như tên file không được tính: `2023-2024`, `23/12/2026`, số có số 0 đứng đầu, `can 2`. Thêm dấu cách (`2024 - 2020`) thì tính.
- **`200 + 10%` là 220**, như máy tính bỏ túi. Dòng giải thích ghi rõ "10% của 200".
- **Góc tính theo độ.** Dòng giải thích ghi `sin(30°)`.
- **Hàng nghìn ngăn bằng khoảng trắng** khi hiện, vì dấu chấm và dấu phẩy khi gõ lại có thể là dấu thập phân. Số được chép không có ngăn cách và dùng dấu thập phân đang chọn trong Windows, để dán đúng vào Excel.
- `MB`, `mb`, `Mb` đều là megabyte (10^6 byte); `MiB` là 2^20 byte. Bit phải gõ đủ chữ.
- Gallon và fl oz theo hệ Mỹ. Tháng và năm không có vì độ dài không cố định; sào, công không có vì mỗi vùng một khác.

## Đã bỏ: từ điển và tìm trên web

- 30/12/2026 người dùng yêu cầu bỏ hẳn hai phần này (có từ 0.6.0 đến 1.7.0) cho gọn mã. `g ` và `td ` giờ là chữ thường, kể cả với chương trình khác hỏi qua pipe; trước đó dịch vụ trả về danh sách trống cho các câu này.
- `qcsearch-svc.exe` vẫn nhớ tên `tu-dien.qcd` để xóa file của bản cũ khi nâng cấp hoặc gỡ.

## Cài đặt

- **Hai nơi lưu:** lựa chọn của riêng người dùng nằm ở `HKCU\Software\QCsearch`; ổ được tìm và thư mục loại trừ thuộc về dịch vụ (`scope.qccfg` trong thư mục dữ liệu của dịch vụ), vì mọi người dùng của máy dùng chung một chỉ mục. Dịch vụ chưa chạy thì không cho đổi phần này.
- **Thư mục loại trừ được lọc lúc tìm**, không bỏ khỏi chỉ mục: đổi là có hiệu lực ngay, không phải quét lại ổ. Đổi lại, chỉ mục không nhỏ đi.
- **Tắt một ổ** thì xóa chỉ mục trong RAM và bản lưu của ổ đó.
- Dùng các ô có sẵn của Windows trên một cửa sổ thường, tạo lại khi đổi độ phóng hoặc khi biết danh sách ổ. Không thêm crate.
- Ctrl+Shift+C giữ cửa sổ mở và hiện đường dẫn đã chép, để còn chép tiếp mục khác.

## File thử nút Start (đã xóa khỏi mã nguồn)

- `thu-nut-start` là chương trình riêng để biết có bắt được cú bấm nút Start trên Windows 10 mà không nạp gì vào Explorer. Đã có kết quả, mã chính thức nằm ở `qc-ui` từ 1.5.0, nên xóa ngày 01/01/2027. Các điều học được giữ lại dưới đây.
- **Hai cách, chuyển bằng một nút:** ô gần như trong suốt (độ đậm 1) đè lên nút; hoặc nghe chuột cả máy bằng `WH_MOUSE_LL`. Kết quả thử trên máy của người dùng quyết định cách nào vào bản 1.5.0.
- **Toàn màn hình** nhận ra bằng cách xem cửa sổ đang dùng và các cửa sổ nằm trên taskbar có che hết màn hình không. Chỉ xem lúc đổi cửa sổ thì không đủ, vì video phóng to bằng F11 không đổi cửa sổ; nên nhận thêm tin `ABN_FULLSCREENAPP`.
- **Taskbar tự ẩn** thì ẩn ô: đè lên vạch còn lại ở mép là taskbar không hiện ra được nữa.
- Chỉ thử được trên Wine với taskbar giả. Wine 9 không báo khi taskbar đổi chỗ hay đổi thứ tự nên bài thử tự báo thay; Windows thật có báo hay không phải xem ở máy của người dùng.

## Menu Start (1.5.0)

- **Hai cửa, một cửa sổ.** Win+Space, Win+S mở cửa tìm, giữ nguyên bản 1.4.0. Phím Windows và nút Start mở menu Start: cùng cửa sổ, cùng mã tìm, chỉ khác chỗ đứng, chiều cao cố định và bảng ghim khi chưa gõ.
- **Không đụng Explorer:** không nạp DLL, không đổi file hay registry của Windows. Nút Start được bắt từ bên ngoài, tắt là trở về ngay.
- **Hai cách bắt nút Start đều có sẵn.** Mặc định là nghe chuột. Đổi sang ô đè: đặt `StartButtonWay` = 0 (DWORD) trong `HKCU\Software\QCsearch` rồi mở lại QCsearch. Không đưa vào Cài đặt vì người dùng không cần biết. Chọn theo kết quả thử ngày 29/12/2026 trên Windows 10 LTSC 2021: ô đè có lúc tụt dưới taskbar, tụt hẳn khi menu Start của Windows đang mở, và một lần bắt nhầm cú bấm ngay sau khi có cửa sổ toàn màn hình; nghe chuột không gặp các lỗi đó.
- **Menu Start của Windows đang mở** thì nó giữ quyền nhận phím, menu của QCsearch hiện ra sẽ nằm phía sau. Nên QCsearch gửi Esc, xem mỗi 10 ms (tối đa 0,4 giây) đến khi nó đóng rồi mới hiện. Không đóng được thì thôi, không hiện.
- **Cú bấm bị hàm nghe chuột giữ lại** không được Windows tính là vừa dùng QCsearch, nên phải bấm một phím vô nghĩa để được lên trước.
- **Taskbar đang ở trước và vừa đóng menu Start của Windows** thì phím vô nghĩa không đủ (bản 1.4.0 cũng vậy với Win+Space). Thử 5 cách trên Windows 10 LTSC, chỉ `AttachThreadInput` được 5/5. Chỉ dùng khi mọi cách khác đã không được và cửa sổ ở trước là taskbar không treo; áp dụng cho cả hai cửa.
- **Bắt trên luồng riêng.** Cú bấm chưa được trả lời sau 1 giây thì ẩn ô đè và thả phím Windows.
- **File ghim** có dòng `het` ở cuối (thêm so với kế hoạch) để nhận ra file bị cắt giữa chừng. File hỏng được cất thành `ghim-hong.txt`, không bị ghi đè. Loại `thu-muc` cũng là thêm mới, để thư mục đã ghim có đúng icon.
- **Mục đã ghim không nêu lại** ở phần mở gần đây của menu Start.
- Đã thử trên Windows 10 LTSC 2021 (29/12/2026): nút Start, chuột phải (Win+X), menu của Windows đang mở, toàn màn hình. Chưa thử trên Windows thật: hai màn hình, taskbar tự ẩn, Explorer khởi động lại với cách nghe chuột (cách ô đè thì đạt), ngủ dậy, mở khóa, lúc cửa sổ quyền quản trị đang ở trước.

## Mọi ứng dụng, Ngủ, Khởi động lại, Tắt máy (1.6.0, sửa ở 1.8.0)

- **Hàng nút cao 40 thay cho dòng chữ 28**, nên menu Start cao thêm 12 (510 thành 522 ở 96 DPI). Dòng chữ nhắc phím và báo lỗi vẫn còn, nằm giữa hàng nút. Cửa tìm không đổi.
- **Ba nút nguồn chỉ có ký hiệu** (theo yêu cầu của người dùng), thay cho Khóa, Ngủ và trang Nguồn của 1.6.0. Chuột chỉ vào thì tên hiện ở dòng chữ bên cạnh. Không dùng menu bật lên vì nó đóng ngay sau khi chọn, không có chỗ hỏi lại lần hai.
- **Menu Start rộng 620** (`home::WIDTH`), cửa sổ tìm vẫn 680. Vẫn 7 ô mỗi hàng nên chỗ của các ô ghim không đổi.
- **Hỏi lại lần hai** ngay tại nút, cho Khởi động lại và Tắt máy; nằm ở `View` để thử được trên Linux. Bấm đúp (trong thời gian bấm đúp của Windows) không được tính là lần hai. Chuột rời nút là hủy.
- **Không có cờ buộc tắt nào,** có bài thử quét mã nguồn (`tests/forbidden.rs`). Người khác đang đăng nhập cùng máy thì `InitiateShutdownW` từ chối và QCsearch hiện lời báo của Windows.
- **Tắt máy** kèm `SHUTDOWN_HYBRID` khi `HiberbootEnabled` khác 0 và máy có file ngủ đông; không có cờ này thì Windows luôn tắt hẳn, lần bật sau chậm hơn. Khởi động lại thì không kèm.
- Mục "Ứng dụng" khi chưa gõ vẫn để trống như từ 1.2.0.

## Kéo thả, lấy ghim của Windows (1.7.0)

- **Kéo thả** tính trong `home::drop_at` và `Pins::move_to`, thử được trên Linux. Nửa trái của ô là trước nó, nửa phải là sau nó; thả lên tên nhóm là lên đầu nhóm. File ghim chỉ ghi khi thả và thứ tự có đổi.
- **Bỏ kéo giữa chừng** (Esc, chuột phải, Windows lấy lại chuột) thì lần nhả chuột sau đó không được tính là bấm, nếu không sẽ mở nhầm ứng dụng.
- **Lấy ghim** bằng `Export-StartLayout -UseDesktopApplicationID` chạy trong PowerShell không cửa sổ, một lần, ở luồng nền, tối đa 60 giây; file tạm bị xóa ngay. Tên và đường dẫn lấy từ danh sách ứng dụng của QCsearch nên ô nào không có trong đó thì bỏ qua.
- **Tự đọc XML** thay vì thêm thư viện: chỉ cần tên thẻ và vài thuộc tính. Windows 11 ghi ra JSON, không đọc.
- Đã thử trên Windows 10 LTSC (29/12/2026): lệnh mất 0,42 giây, không nháy cửa sổ; kéo 5 lượt đều đúng chỗ. Các nhóm không tên của Windows được gộp vào nhóm "Đã ghim".
- Lệnh này có thêm trong nút bánh răng (ngoài kế hoạch), vì người đã ghim vài mục thì không còn thấy dòng mời.

## Thanh tác vụ thay taskbar Windows (2.0.0, 01/01/2027)

- **Người dùng yêu cầu thay taskbar.** Việc này vượt phạm vi ban đầu của QCsearch nên thanh là hai chương trình riêng (`qcbar.exe`, `qcshell.exe`), mặc định tắt. Thanh hỏng thì cửa sổ tìm vẫn chạy. Chi tiết: `docs/THANH-TAC-VU.md`.
- **Không đụng vào bên trong Explorer**: không nạp DLL, không sửa file hệ thống. Taskbar được đặt "tự ẩn" bằng `SHAppBarMessage` rồi ẩn cửa sổ. Trạng thái cũ ghi ra đĩa trước khi đổi; không ghi được thì không ẩn.
- **Bốn đường trả lại**: nút trong Cài đặt, menu của thanh, người canh (hỏng 3 lần trong 60 giây), và `Tra ve Taskbar.cmd` (không cần quyền admin, có cách dự phòng khi không còn `qcbar.exe`).
- **Mở menu Start** bằng chính tin `WM_HOTKEY` mà hook phím của QCsearch dùng, nên không thêm đường hỏi mới. Kế hoạch có thêm tin báo thanh đổi trạng thái; không cần, vì QCsearch tìm thanh theo tên lớp cửa sổ mỗi lần dùng.
- **Thư viện `windows`** (đã có trong `qc-ocr`) thêm vào `qc-bar`, chỉ cho âm lượng, trạng thái Internet và mã nhận dạng ứng dụng: các phần này chỉ có giao diện COM, `windows-sys` không có. `windows-core` là phần của nó, macro `implement` gọi thẳng tên. Phần còn lại vẫn dùng `windows-sys`.
- **Chọn loa mặc định** dùng `IPolicyConfig`, giao diện Microsoft không ghi tài liệu nhưng giữ nguyên từ Windows 7. Hỏng thì chỉ mất việc đổi loa từ thanh.
- **Menu tối** dùng hai hàm không có tài liệu của `uxtheme.dll` (số 135, 136), chỉ trong tiến trình của thanh, chỉ từ bản dựng 18362. Không có thì menu sáng.
- **Mật khẩu Wi-Fi** chỉ đưa cho Windows (`WlanSetProfile`, cho riêng tài khoản này), không lưu, không ghi nhật ký; vùng nhớ của bản khai được xóa ngay. Nối không được trong 20 giây thì xóa mạng vừa lưu, nếu không Windows sẽ thử mãi với mật khẩu sai.
- **Mạng công ty (802.1X) và WEP** không tự nối: cần hộp đăng nhập riêng của Windows hoặc không an toàn.
- **Gỡ QCsearch** thì bỏ luôn khai báo `Shell` trỏ tới `qcshell.exe`; để sót là lần đăng nhập sau chỉ thấy màn hình đen. Giao diện do chương trình khác khai thì để yên.
- **`qc-look`** tách phần vẽ từ `qc-ui` để hai bên dùng chung màu và hình; không đổi cách vẽ của cửa sổ tìm.

## Ghim, mức hiệu năng, bảng Wi-Fi trên thanh (2.1.0)

- **Bảng Wi-Fi của thanh thay `ms-availablenetworks:`**: bảng của Windows chỉ đóng khi mất chỗ đứng trước, mà thanh không nhận chỗ đó, nên bấm vào thanh không đóng được nó.
- **Ba mức hiệu năng** dùng `PowerSetActiveOverlayScheme` và `PowerGetActualOverlayScheme` của `powrprof.dll`. Microsoft ghi mã của các mức nhưng không có tài liệu cho hai hàm, nên chỉ nạp khi có; không có thì chỉ còn các gói nguồn, đổi bằng hàm chính thức. Ba mức chỉ có tác dụng trên gói Balanced, nên chọn một mức khi đang dùng gói khác thì chuyển gói trước. Danh sách luôn đủ, không theo gói đang dùng, để lúc nào cũng quay lại được.
- **Lấy ghim từ taskbar Windows** chỉ một lần, khi chưa có `ghim.txt`. Chép lối tắt sang thư mục của thanh, để bỏ ghim bên kia không làm hỏng nút bên này. Thứ tự đọc từ giá trị `Favorites` của `Taskband`: chỉ tìm tên lối tắt trong đó, không phân tích định dạng; không thấy thì xếp theo tên. Ứng dụng Store không có lối tắt, nên tìm mã dạng `Tên_mãhãng!Ứngdụng` trong đó.
- **Ứng dụng cài theo gói** được nhận bằng `GetApplicationUserModelId` của tiến trình và mở theo mã, vì đường dẫn của chúng chứa số phiên bản, đổi sau mỗi lần cập nhật.
- **Nhận ra cửa sổ của ứng dụng ghim**: cả hai có tên gộp nút thì so tên đó, nếu không thì so file chương trình. Nhờ vậy ứng dụng cài từ trình duyệt không bị gộp vào trình duyệt.
- **Bỏ "Trả taskbar Windows" khỏi menu của thanh** theo yêu cầu người dùng, vì dễ bấm nhầm. Còn ba đường trả lại: Cài đặt, người canh, `Tra ve Taskbar.cmd`.
- **Rìa phải** dùng Win+D nên lần bấm thứ hai trả lại đúng các cửa sổ cũ.

## Đường hỏi cho QCfile

- QCfile (từ 1.8.0) hỏi file qua `\\.\pipe\QCsearch`, chỉ dùng gói hỏi loại 1, 2, 5 (byte 0) và gói trả lời loại 1, 2, 3, 5. Không đổi tên pipe, số chỗ nối, quyền nối, `VERSION`, các byte của những gói đó, cú pháp trong ngoặc kép, `path:"..."`, cách bỏ dấu, và nghĩa của `total`. Thêm loại gói mới thì được.
- Bài `the_messages_qcfile_relies_on_keep_every_byte` và các bài `qcfile_...` canh việc này. Bài trượt thì sửa mã, không sửa bài.
