# Nhật ký thay đổi

## 2.2.0 (01/01/2027)

- Tìm chữ trong file (`nd:`) nhanh hơn nhiều từ lần thứ hai: QCsearch nhớ chữ của tài liệu đã đọc, lần sau chỉ đọc lại file đã đổi. Kết quả giống hệt như trước. Phần đã nhớ nằm trong `%LOCALAPPDATA%\QCsearch`, tối đa 300 MB, không gửi đi đâu, không mã hóa.
- Khi máy cắm điện và không ai dùng trong 1 phút, QCsearch đọc trước tài liệu trong Desktop, Documents, Downloads, Pictures.
- Cài đặt có thêm "Nhớ sẵn chữ trong tài liệu", mặc định bật. Tắt thì phần đã nhớ bị xóa ngay; gỡ QCsearch cũng vậy.
- Bảng ghim không đọc được lúc mở thì được cất sang `ghim-hong.txt` trước khi ghi bảng mới.
- Gỡ QCsearch không dừng giữa chừng khi thư mục dữ liệu còn file lạ.

## 2.1.0 (01/01/2027)

- Ghim ứng dụng lên thanh: chuột phải vào nút, chọn "Ghim vào thanh" hoặc "Bỏ ghim khỏi thanh"; kéo nút đã ghim để đổi chỗ. Lần chạy đầu, thanh lấy sẵn các ứng dụng đang ghim trên taskbar Windows (chỉ đọc, không đổi gì của Windows).
- Bấm biểu tượng mạng mở bảng Wi-Fi của thanh thay cho bảng của Windows; bấm lại hoặc bấm ra ngoài thì bảng đóng. Muốn ngắt mạng đang nối phải bấm hai lần.
- Bấm biểu tượng pin thì chọn mức hiệu năng ngay tại chỗ: Tiết kiệm pin, Cân bằng, Hiệu năng cao nhất. Các gói nguồn khác của máy (như Ultimate Performance) nằm ngay bên dưới.
- Bấm rìa phải của thanh thì hiện màn hình nền, bấm lại thì trả các cửa sổ.
- Bỏ mục "Trả taskbar Windows" khỏi menu chuột phải của thanh vì dễ bấm nhầm. Vẫn trả được bằng nút trong Cài đặt hoặc `Tra ve Taskbar.cmd`.
- Chưa thử trên Windows thật: nối và ngắt Wi-Fi từ thanh.

## 2.0.0 (01/01/2027)

- Thanh tác vụ của QCsearch thay cho taskbar Windows. Mặc định tắt; bật trong Cài đặt: "Dùng thanh QCsearch thay taskbar Windows".
- Trên thanh: nút Start (mở menu Start của QCsearch; chuột phải có Đăng xuất), nút cho từng ứng dụng đang mở, biểu tượng của các ứng dụng chạy ngầm và ngăn ẩn bớt chúng, loa, mạng, pin, đồng hồ và lịch.
- Trả taskbar Windows: nút trong Cài đặt, chuột phải vào chỗ trống trên thanh, hoặc bấm đúp `Tra ve Taskbar.cmd` trong thư mục cài khi thanh bị hỏng. Gỡ QCsearch thì taskbar tự về như cũ.
- Thanh hỏng thì tự mở lại; hỏng 3 lần trong một phút thì trả taskbar Windows.
- Phần để sau này chạy không cần Explorer (phím Windows, dính mép, ứng dụng tự chạy, bảng Wi-Fi, lời báo, cảnh báo pin) đã có trong mã nhưng chưa bật và chưa thử trên Windows thật.
- Đã thử trên Windows 10 LTSC, một màn hình. Chưa thử: hai màn hình, ngủ dậy, khóa và mở khóa, thanh tự bật sau khi đăng nhập lại.
- Chưa có: ghim ứng dụng lên thanh, xem trước cửa sổ, danh sách thông báo.

## 1.8.0 (30/12/2026)

- Giao diện mới "Sáng thoáng" cho cửa sổ tìm và menu Start: mục đang mở là viên tròn xanh đậm, dòng đang chọn có nền xanh nhạt, chế độ tối dùng nền xám than thay cho đen.
- Dải dưới cùng có màu riêng, tên phím nằm trong ô nhỏ, số kết quả ở bên phải.
- Menu Start hẹp hơn: rộng 620 thay cho 680. Cửa sổ tìm giữ nguyên.
- Hàng dưới cùng của menu Start còn 3 nút chỉ có ký hiệu: Ngủ, Khởi động lại, Tắt máy; chỉ chuột vào thì hiện tên. Khởi động lại và Tắt máy: bấm một lần thì nút sáng lên và hỏi lại, bấm lần nữa tại chỗ thì làm. Đưa chuột đi chỗ khác, gõ phím hoặc Esc là hủy; bấm đúp chỉ tính là một lần.
- Ba nút nguồn có ký hiệu nét mảnh, một màu. QCsearch tự vẽ nên máy nào cũng như nhau.
- Bỏ nút Khóa và trang Nguồn (Đăng xuất, Hộp tắt máy của Windows). Khóa máy: Win+L. Đăng xuất: Ctrl+Alt+Delete. Muốn cập nhật rồi tắt máy: dùng menu Start của Windows (Ctrl+Esc).
- Bỏ từ điển (`td `) và tìm trên web (`g `, dòng "Tìm trên web", gợi ý web, hai mục trong Cài đặt). QCsearch không còn gửi gì ra mạng. Bộ cài nhỏ đi vì không còn file từ điển khoảng 19 MB; cài bản mới sẽ xóa file cũ trong máy.
- Phím tắt không đổi.
- Đã thử trên Windows 10 LTSC, một màn hình; tốc độ mở ngang 1.7.0. Chưa bấm thử thật ba nút nguồn. Bấm nút Start khi menu của Windows đang mở (Ctrl+Esc) có 1 trên 25 lần QCsearch không hiện.

## 1.7.0 (29/12/2026)

- Kéo ô ghim bằng chuột để đổi chỗ hoặc sang nhóm khác; vạch màu cho thấy ô sẽ nằm ở đâu. Esc để bỏ, lăn chuột để cuộn khi đang kéo.
- Lấy các app đang ghim ở menu Start của Windows: chọn dòng này khi bảng ghim còn trống, hoặc trong nút bánh răng của menu Start. Giữ tên nhóm và thứ tự; app đã ghim thì không đổi chỗ. Trang web và app không còn trong máy bị bỏ qua. Chỉ đọc, không đổi menu của Windows.
- Đã thử kéo thả và lấy ghim trên Windows 10 LTSC. Windows 11 lưu ghim theo kiểu khác nên chưa lấy được.

## 1.6.0 (29/12/2026)

- Menu Start có thêm hàng nút dưới cùng: Mọi ứng dụng, Khóa, Ngủ, Nguồn. Win+Space và Win+S không đổi.
- Mọi ứng dụng: danh sách từ A đến Z ngay trong menu. Esc hoặc bấm lại nút để về bảng ghim.
- Nguồn: Tắt máy, Khởi động lại, Đăng xuất phải bấm hai lần; bấm đúp chỉ tính là một, đi chỗ khác thì hủy. Ứng dụng còn việc chưa lưu thì Windows hỏi trước, QCsearch không bao giờ buộc đóng.
- Muốn cập nhật rồi tắt máy: chọn "Hộp tắt máy của Windows".
- Chưa thử trên Windows thật: Khóa, Ngủ, Tắt máy, Khởi động lại, Đăng xuất, Hộp tắt máy của Windows. Nếu có mục không đúng, dùng menu Start của Windows (Ctrl+Esc).

## 1.5.0 (29/12/2026)

- Menu Start mới: bấm phím Windows hoặc nút Start thì QCsearch hiện sát nút Start, có bảng ghim xếp theo nhóm, bên dưới là các mục mở gần đây. Gõ là tìm ngay; xóa hết chữ thì bảng ghim trở lại.
- Ghim: bấm chuột phải vào một kết quả, chọn "Ghim vào menu Start". Bấm chuột phải vào ô ghim để chuyển nhóm, đổi thứ tự, bỏ ghim; bấm chuột phải vào tên nhóm để đổi tên hoặc xóa.
- Win+Space và Win+S vẫn mở cửa sổ tìm như bản 1.4.0.
- Menu Start của Windows đang mở mà bấm nút Start hoặc phím Windows thì nó đóng lại, menu của QCsearch mở ra.
- Menu Start của Windows: bấm Ctrl+Esc, hoặc bấm nút bánh răng rồi chọn "Mở menu Start của Windows". Tắt riêng được phím Windows và nút Start trong Cài đặt.
- Khi QCsearch treo quá 1 giây, phím Windows và nút Start tự trở về của Windows. Phím mở được nghe lại sau khi máy ngủ dậy hoặc mở khóa.
- Sửa lỗi cửa sổ hiện ra mà chưa gõ được khi taskbar đang được chọn và menu Start của Windows vừa đóng.
- Đã thử trên Windows 10 LTSC, một màn hình. Chưa thử với hai màn hình, taskbar tự ẩn, sau khi máy ngủ dậy hoặc mở khóa. Nếu bấm nút Start mà không đúng, tắt "Nút Start mở menu Start của QCsearch" trong Cài đặt.

## 1.4.0 (27/12/2026)

- Chưa gõ gì thì hiện tối đa 8 file, thư mục, ứng dụng mở gần đây nhất từ QCsearch; ở mục Ứng dụng thì chỉ hiện ứng dụng. Chọn một dòng rồi bấm Delete để xóa dòng đó. Tắt được trong Cài đặt, và cũng không hiện khi tắt "Ghi lịch sử". File mở từ nơi khác (File Explorer, Word...) không có trong danh sách này.
- Khi đang chọn dòng đầu tiên, mũi tên lên vẫn mở toàn bộ lịch sử như trước.

## 1.3.0 (27/12/2026)

- Bấm chuột phải vào một kết quả để chọn cách mở: Mở, Mở bằng quyền admin, Mở thư mục chứa, Chép đường dẫn. "Mở bằng quyền admin" chỉ có ở ứng dụng và file chạy được (exe, bat, cmd, lnk, msc, cpl); Windows vẫn hỏi xác nhận. Phím Ctrl+Shift+Enter vẫn dùng được như trước.
- Khi đang chọn ứng dụng hoặc file chạy được, dòng chữ dưới cùng nhắc phím Ctrl+Shift+Enter.
- Menu Cài đặt, Gỡ, Thoát vẫn hiện khi bấm chuột phải vào chỗ khác trong cửa sổ, hoặc bấm nút bánh răng.

## 1.2.2 (25/12/2026)

- Bỏ nền mờ. Cửa sổ có nền trắng hoặc đen theo chế độ sáng hay tối của Windows, và hiện ngay sau khi bấm phím mở vì không còn phải chụp màn hình trước.
- Mỗi lần mở không tạo lại phông chữ nữa, trừ khi đổi màn hình hoặc đổi chế độ sáng tối.

## 1.2.1 (25/12/2026)

- File PDF hỏng không còn làm QCsearch tắt hay tìm mãi không xong. Chữ trong PDF được đọc ở một tiến trình phụ (cũng tên qcsearch.exe trong Task Manager), chỉ chạy lúc đang đọc PDF. PDF làm nó sập, hoặc 20 giây không ra thêm chữ, thì bị bỏ qua và tính vào số file không đọc được; các file sau vẫn được tìm. File đó không được thử lại cho đến khi nó thay đổi hoặc QCsearch được mở lại.

## 1.2.0 (24/12/2026)

- Sửa lỗi sót file: khi quét ổ, nếu đọc trúng lúc Windows đang ghi thông tin của một thư mục thì mọi thứ trong thư mục đó không được đưa vào danh sách. Lần chạy đầu sau khi cập nhật, QCsearch tự quét lại các ổ từ đầu.
- Gõ sai mà không có kết quả thì dòng đầu tiên gợi ý chữ gần giống, ví dụ "hoa dno" ra "hoa don". Bấm Enter để tìm chữ đó. Nhận ra cả chữ gõ dính ("hoadon"). Không gợi ý cho số, chữ dưới 3 ký tự và chữ trong ngoặc kép.
- Chưa gõ gì thì không liệt kê file hay ứng dụng ở bất kỳ mục nào. Lịch sử (phím mũi tên lên) và bộ lọc tự chọn vẫn như cũ.
- Tìm được chữ trong ảnh (png, jpg, bmp, tif, webp, heic) và PDF quét. Gõ có dấu hay không dấu đều ra; kết quả tương đối, có thể sót hoặc thừa. Ảnh được đọc trước lúc máy rảnh; tắt được trong Cài đặt. Mọi việc làm trên máy, không gửi ảnh đi đâu.
- Tìm trong nội dung file có thêm thư mục Pictures.
- Mục Tất cả mặc định chỉ tìm theo tên, không tự mở file để đọc chữ bên trong nữa, cho nhẹ máy. Muốn tìm chữ bên trong thì chọn mục Trong file hoặc dòng "Tìm ... trong nội dung file"; bật lại được trong Cài đặt. Ai đã bật ở bản cũ cũng cần bật lại.
- Nhẹ và nhanh hơn, kết quả và thứ tự không đổi: gõ một chữ cái, chọn mục Tài liệu, Ảnh, Video, Nhạc, lọc theo dung lượng hay ngày, và gợi ý khi gõ sai đều tính nhanh hơn. Mỗi phím gõ thường chỉ còn vẽ cửa sổ một lần thay vì hai. Đổi lại, dịch vụ dùng thêm khoảng 1 MB RAM cho mỗi 1 triệu file.

## 1.1.0 (24/12/2026)

- Phím Windows (bấm riêng) và Win+S mở QCsearch thay cho menu Start và ô tìm kiếm của Windows. Tắt từng phím được trong Cài đặt. Menu Start mở bằng Ctrl+Esc hoặc bấm nút Start. Các tổ hợp khác như Win+E, Win+L, Win+Shift+S không đổi.
- Khi cửa sổ đang dùng chạy quyền admin, các phím này vẫn mở menu Start và ô tìm kiếm của Windows.

## 1.0.0 (23/12/2026)

Bản chính thức đầu tiên. Gộp mọi tính năng từ 0.1.0 đến 0.9.0, không đổi cách dùng so với 0.9.0.

Chưa thử trên máy thật: gõ bằng UniKey và VNIME, hai màn hình khác độ phóng, rút mạng, tốc độ trên máy yếu. Mục tiêu 20 ms cho phím đầu tiên chưa đạt chắc chắn trên máy 2 nhân, xem docs/BENCHMARK.md.

## 0.9.0 (23/12/2026)

Giao diện mới, và không còn phải nhớ từ khóa.

- Nền mờ giữ màu tươi của hình phía sau, ánh sáng nhạt dần từ trên xuống, viền sáng mảnh. Bốn góc bo tròn, dòng đang chọn và các nút cũng bo tròn. Chạy trên cả Windows 10 và 11. Tắt được nền mờ trong Cài đặt.
- Gõ một lần, tìm mọi thứ: tên file, ứng dụng, chữ bên trong file, nghĩa của từ và web cùng nằm trong một danh sách. Phần bên trong file bắt đầu khi ngừng gõ 0,7 giây, cần ít nhất 3 chữ, tìm ở Desktop, Documents, Downloads và nêu tối đa 20 file.
- Hàng nút dưới ô nhập: Tất cả, Ứng dụng, Tài liệu, Ảnh, Video, Nhạc, Thư mục, Trong file, Từ điển, Web. Bấm chuột, hoặc Tab và Shift+Tab. Chưa gõ gì mà chọn Ảnh thì hiện các ảnh mới nhất; chọn Ứng dụng thì hiện mọi ứng dụng.
- Nút lọc bên phải ô nhập: theo ngày, dung lượng, kiểu file, thư mục. Các từ khóa cũ (`ext:pdf`, `td `, `g `...) vẫn dùng được.
- Không còn biểu tượng cạnh đồng hồ. Cài đặt, Gỡ và Thoát nằm ở nút bánh răng trong cửa sổ tìm (hoặc bấm chuột phải vào cửa sổ, hoặc Ctrl+dấu phẩy). Muốn hiện lại biểu tượng thì chọn trong Cài đặt. Nếu phím mở bị phần mềm khác chiếm, biểu tượng tự hiện để còn đường vào.
- Chữ gợi ý trong ô nhập đọc rõ hơn trên nền tối.

## 0.8.0 (23/12/2026)

Nhanh hơn khi gõ chữ đầu tiên, và có hướng dẫn cài đặt.

- Gõ một chữ cái hoặc chữ số thì danh sách hiện sớm hơn. Kết quả và thứ tự không đổi. Đổi lại, dịch vụ dùng thêm khoảng 4 MB RAM cho mỗi 1 triệu file.
- Khi đã có lịch sử mở file, việc xếp hạng cũng nhẹ hơn.
- Sửa lỗi: bấm "Khởi động dịch vụ tìm file" ngay lúc dịch vụ vừa bị tắt ngang thì phải chờ đến 1 phút dịch vụ mới chạy lại.
- Thêm HUONG-DAN.txt trong file zip: cách cài, dùng, cập nhật, gỡ và xử lý trục trặc.
- Thêm bài thử tự động khi dịch vụ bị tắt ngang: lúc đang chạy, lúc đang quét, và khi bản lưu bị hỏng.

## 0.7.0 (23/12/2026)

Cửa sổ Cài đặt và chép đường dẫn.

- Bấm chuột phải vào biểu tượng cạnh đồng hồ, chọn "Cài đặt...": đổi phím mở, tự chạy khi mở máy, chọn ổ được tìm, thư mục loại trừ, công cụ tìm web (Google, Bing, DuckDuckGo), gợi ý web, lịch sử. Bấm Lưu là dùng ngay, cửa sổ vẫn mở.
- Bỏ chọn một ổ thì QCsearch xóa chỉ mục của ổ đó; chọn lại thì quét lại từ đầu. File trên ổ không bị đụng tới.
- Gợi ý web khi gõ chữ thường (không cần `g `) mặc định tắt. Nếu bật, chữ bạn gõ được gửi tới công cụ tìm web.
- Ctrl+Shift+C chép đường dẫn của dòng đang chọn.
- Menu cạnh đồng hồ gọn lại; phím tắt, lịch sử và tự chạy chuyển vào Cài đặt.

## 0.6.0 (23/12/2026)

Máy tính, đổi đơn vị, từ điển và tìm trên web.

- Gõ phép tính là có kết quả, ví dụ `15% * 200`, `200 + 10%`, `căn(16)`, `sin(30)` (tính theo độ). Dòng nhỏ bên dưới cho biết QCsearch đã hiểu thế nào. Enter để chép kết quả.
- Đổi đơn vị: `5 ft sang m`, `100 F sang C`, `2 tạ sang kg`, `1 GiB sang MB`. Có độ dài, khối lượng, thể tích, diện tích, nhiệt độ, tốc độ, thời gian, dữ liệu.
- Từ điển không cần mạng: `td warehouse` hoặc `td hoa don`. Khoảng 106.000 mục Anh-Việt và 42.000 mục Việt-Anh. Enter để chép nghĩa.
- Tìm trên web: gõ `g thời tiết`, hoặc chọn dòng cuối danh sách. Mở bằng trình duyệt mặc định.
- Gợi ý từ Google chỉ được hỏi khi gõ `g `. Mọi chữ khác không rời khỏi máy.
- Dữ liệu từ điển của Free Vietnamese Dictionary Project (Hồ Ngọc Đức và cộng sự) và Open Vietnamese Dictionary Project, giấy phép GPL; xem GIAY-PHEP.txt.

## 0.5.0 (23/12/2026)

Mở ứng dụng và lịch sử.

- Gõ tên là thấy ứng dụng, đứng trên file: ứng dụng thường, ứng dụng Microsoft Store và shortcut trong Start Menu. Gõ tắt chữ cái đầu được, ví dụ `vsc` ra Visual Studio Code.
- Ctrl+Shift+Enter mở bằng quyền admin (Windows sẽ hỏi).
- Cài hoặc gỡ ứng dụng thì danh sách tự cập nhật.
- Dịch vụ tìm file chưa chạy thì vẫn mở được ứng dụng.
- Lịch sử: khi ô trống, bấm mũi tên lên để xem lại các câu đã tìm và mục đã mở. Enter để mở hoặc tìm lại, Delete để xóa một mục.
- File và ứng dụng hay mở, mới mở được xếp lên trước.
- Chỉ ghi lịch sử khi thật sự mở được kết quả, và chỉ lưu trên máy. Tắt hoặc xóa hết ở biểu tượng cạnh đồng hồ, mục "Lịch sử".
- Khi gỡ QCsearch có hỏi trước khi xóa lịch sử.

## 0.4.1 (23/12/2026)

- Phím mở QCsearch mặc định là Win+Space thay cho Alt+Space. Khi QCsearch đang chạy, Win+Space không đổi bàn phím của Windows nữa; Win+Shift+Space vẫn đổi được.
- Vẫn chọn lại được Alt+Space, Ctrl+Alt+Space, Alt+Q ở menu cạnh đồng hồ.

## 0.4.0 (23/12/2026)

Tìm chữ trong nội dung file.

- Gõ `nd:số lô 42`, hoặc gõ chữ như bình thường rồi chọn dòng cuối "Tìm ... trong nội dung file".
- Đọc được txt, csv, mã nguồn và các file chữ khác, docx, xlsx, pptx, và pdf có chữ. Không đọc được PDF ảnh quét, file có mật khẩu, và doc, xls, ppt đời cũ.
- Không gõ `path:` thì tìm ở Desktop, Documents, Downloads. Thêm `path:D:\Kho` để tìm chỗ khác; dùng được cùng các bộ lọc khác.
- Mỗi kết quả kèm đoạn chữ khớp; dòng dưới cùng cho biết tiến độ và số file bị bỏ qua.
- Bỏ qua file trên 50 MB và file chỉ có trên OneDrive (không tự tải về).
- Đóng cửa sổ hoặc gõ tiếp thì việc đọc dừng ngay.

## 0.3.0 (23/12/2026)

Bản dùng thử đầu tiên có cửa sổ tìm file.

- Alt+Space mở hoặc ẩn cửa sổ; gõ là thấy kết quả, không cần gõ dấu.
- Bộ lọc `loai:`, `ext:`, `size:`, `ngay:`, `path:`; gõ sai thì có dòng giải thích.
- Enter mở file, Ctrl+Enter mở thư mục chứa file; dùng chuột cũng được.
- Biểu tượng cạnh đồng hồ: đổi phím tắt, bật/tắt tự chạy khi mở máy, gỡ, thoát.
- Cài bằng cách mở `qcsearch.exe`; cài đè được khi bản cũ đang chạy.
- Ghi tên tác giả Trương Quốc Cường ở hộp thoại cài, menu cạnh đồng hồ và thuộc tính của file .exe.
- Chưa có: tìm trong nội dung file, mở ứng dụng, lịch sử, máy tính, đổi đơn vị, từ điển, web.

## 0.2.0 (23/12/2026)

Giai đoạn 2 và 3: đọc ổ NTFS, dịch vụ nền. Chưa có giao diện.

- Quét bảng file NTFS, tự cập nhật theo nhật ký thay đổi của Windows, lưu và nạp lại chỉ mục.
- Dịch vụ `qcsearch-svc.exe`: cài, gỡ, trả lời truy vấn qua named pipe cho đúng tài khoản đã cài.
- Công cụ `qcscan` để thử đọc ổ và so với danh sách file thật.
- Bài kiểm tra trên ổ NTFS tạo bằng ntfs-3g (Linux) và trên ổ ảo VHDX (Windows).

## 0.1.0 (23/12/2026)

Giai đoạn 1: lõi tìm kiếm. Chưa có giao diện, chưa đọc ổ đĩa thật.

- Chỉ mục tên file trong RAM, dựng đường dẫn khi cần, cập nhật từng mục.
- Tìm tiếng Việt không dấu; gõ có dấu thì ưu tiên kết quả đúng dấu.
- Cú pháp: nhiều từ, cụm `"..."`, `!`, `|`, `*`, `?`, bộ lọc `loai:`, `ext:`, `size:`, `ngay:`, `path:`. Đã nhận diện `nd:`, `g `, `td ` nhưng chưa xử lý.
- Xếp hạng, giữ 50 kết quả tốt nhất, hủy truy vấn cũ khi có phím mới.
- Công cụ đo `qc-bench` với 1 triệu tên file giả lập.
