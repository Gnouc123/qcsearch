# Thử bỏ Explorer trong máy ảo (giai đoạn 6)

Chưa chạy bài nào. Điều kiện vào: chủ máy đồng ý bật Hyper-V hoặc có máy khác, và có bộ cài Windows cùng bản. Các kịch bản trong `scripts/may-ao` mới viết, chưa chạy trên máy nào; kịch bản đổi giao diện tự dừng nếu không ở trong máy ảo.

## Trình tự

1. Máy thật: `tao-may-ao.ps1 -Iso ... -Folder ...`, cài Windows, chụp checkpoint `sach`.
2. Máy ảo: cài QCsearch, QCfile, QCTaskManager và vài ứng dụng hay dùng; chụp `da-cai`.
3. Thử năm lớp cứu **trước** mọi bài khác.
4. `doi-giao-dien.ps1 -Cach S1`, làm hết bảng. Về `da-cai`, làm lại với `-Cach S2`.
5. Máy thật: `thu-dang-nhap.ps1` bốn đợt, mỗi đợt 5 lần, mỗi cách.
6. Một cách đạt mọi bài, trừ bài chủ máy đã đọc và chấp nhận mất, thì mới được hỏi chuyện giai đoạn 7. Cứu hộ, đăng nhập, ứng dụng tự chạy không được trượt. Hỏng thì dừng ở thanh tác vụ.

## Hai cách

| | S1: Shell Launcher | S2: `Shell` trong HKCU |
|---|---|---|
| Ứng dụng tự chạy | Theo tài liệu, Windows chạy Run và RunOnce trước khi mở giao diện | `qcshell` tự chạy |
| Ghi vào đâu | `MDM_AssignedAccess.ShellLauncher`, chỉ SYSTEM đổi được | `HKCU\...\Winlogon\Shell` |
| Có hiệu lực | Lần đăng nhập sau | Lần đăng nhập sau |

`qcshell` phân biệt hai cách bằng giá trị `Shell` trong HKCU: có tên nó thì là S2 và tự chạy các ứng dụng. Phải thử xem với S1 thư mục Startup có được Windows chạy không.

Tài liệu Microsoft cảnh báo: giao diện tự thoát thì Shell Launcher mở lại mãi. Vì vậy `qcshell` không thoát, kể cả sau khi đã trả Explorer.

## Bảng bài thử

Mỗi ô ghi Đạt, Hỏng hoặc Không áp dụng.

| Bài | S1 | S2 |
|---|---|---|
| Đăng nhập 20 lần: thanh lên đủ, không màn hình đen; số giây | | |
| Không có `explorer.exe` trong 30 phút dùng thường (`ghi-explorer.ps1`) | | |
| Mở Cài đặt, Windows Security, máy tính, một ứng dụng Store | | |
| Mở file `.exe` không chữ ký vừa tải bằng trình duyệt | | |
| Mọi ứng dụng tự chạy mở đúng một lần, cả trong thư mục Startup; bộ gõ hoạt động | | |
| Cài và gỡ một ứng dụng: danh sách của QCsearch cập nhật | | |
| Hộp mở và lưu file, kéo thả, in, chép USB, rút USB an toàn | | |
| Control Panel, `ncpa.cpl`, `appwiz.cpl`, file ZIP | | |
| "Hiện trong thư mục" của trình duyệt và Zalo | | |
| Ngủ, dậy, khóa, mở khóa, đổi tài khoản, đăng xuất, tắt máy | | |
| Giết `qcbar`; giết `qcshell`; làm hỏng file `qcshell.exe` | | |
| Safe Mode, Safe Mode with Command Prompt | | |
| Win+E, R, D, M, X, I, 1 đến 9, mũi tên; Ctrl+Esc; dính mép khi kéo | | |
| Phím âm lượng đổi đúng một nấc mỗi lần bấm | | |
| Wi-Fi: nối mạng đã lưu, nối mạng mới, nhập sai mật khẩu, ngắt | | |
| Lời báo của ứng dụng hiện và bấm được; cảnh báo pin (máy ảo không có pin, thử trên laptop) | | |
| Cài bản cập nhật Windows tháng mới nhất | | |
| Gỡ QCsearch: trở về Explorer như ban đầu | | |

## Năm lớp cứu

| Lớp | Cách | S1 | S2 |
|---|---|---|---|
| 1 | Ctrl+Alt+Shift+E | | |
| 2 | Thanh hỏng 3 lần trong 60 giây; có file `C:\ProgramData\QCsearch\ve-explorer.txt` | | |
| 3 | Ctrl+Shift+Esc > File > Run new task (QCTaskManager: Tệp > Chạy tác vụ mới) > `C:\Program Files\QCsearch\Khoi-phuc-Explorer.cmd` | | |
| 4 | Môi trường cứu hộ, Dấu nhắc lệnh (bên dưới) | | |
| 5 | Khởi động bằng USB cài Windows, rồi làm như lớp 4 | | |

Lớp 4. Ctrl+Alt+Del > nút nguồn > giữ Shift, bấm Khởi động lại > Khắc phục sự cố > Tùy chọn nâng cao > Dấu nhắc lệnh. Gõ `dir C:\Windows` và `dir D:\Windows` để biết ổ nào là Windows, rồi thay `D:` cho đúng:

```bat
if not exist D:\ProgramData\QCsearch mkdir D:\ProgramData\QCsearch
type nul > D:\ProgramData\QCsearch\ve-explorer.txt
```

Vẫn đen với S2:

```bat
reg load HKU\CUU "D:\Users\TEN-TAI-KHOAN\NTUSER.DAT"
reg delete "HKU\CUU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon" /v Shell /f
reg unload HKU\CUU
```
