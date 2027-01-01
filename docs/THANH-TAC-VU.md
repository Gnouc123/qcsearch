# Thanh tác vụ QCsearch

Thay taskbar Windows bằng `qcbar.exe`. Các giai đoạn: 0 kê máy, 1 nút cửa sổ và đồng hồ, 2 biểu tượng ứng dụng, 3 loa mạng pin lịch, 4 ẩn taskbar Windows. 5 viết phần Explorer đang lo, 6 thử trong máy ảo (`docs/THU-MAY-AO.md`), 7 máy thật ngừng chạy Explorer, 8 bỏ file. Giai đoạn 7 và 8 chỉ làm khi chủ máy đồng ý riêng từng giai đoạn.

## Các phần

| Phần | Việc |
|---|---|
| `qc-look` | Hình khối, màu, chữ, hỏi cửa sổ; dùng chung với cửa sổ tìm |
| `qc-bar` | Thanh. `--thay`: thay taskbar. `--dong`: đóng. `--tra-taskbar`: trả taskbar. Không tham số: chạy thử, nằm đè lên taskbar. `--mot-minh`: chạy thử với cả bảng Wi-Fi, phím âm lượng, cảnh báo pin |
| `qc-shell` | `--canh-thanh`: mở thanh, mở lại khi hỏng, trả taskbar khi hỏng 3 lần trong 60 giây. Không tham số: làm giao diện thay Explorer; đang có Explorer thì không làm gì |
| `scripts/Tra ve Taskbar.cmd` | Trả taskbar khi cả hai đã hỏng |
| `scripts/Khoi-phuc-Explorer.cmd` | Dùng lại Explorer khi QCsearch làm giao diện mà hỏng |
| `scripts/may-ao` | Tạo máy ảo, đổi giao diện, ghi ai mở Explorer, đo đăng nhập |
| `scripts/ke-may.ps1` | Kê máy, chỉ đọc |
| `scripts/thu-thanh.ps1` | Thử trên máy thật, xong thì trả như cũ |

Phần không gọi Windows (lọc cửa sổ, nhóm nút, chia chỗ, lịch, đọc tin của biểu tượng) có bài thử chạy được ở mọi nơi.

## Cách làm

- **Nút cửa sổ:** `RegisterShellHookWindow` và sự kiện hiện, ẩn. Mỗi lần có tin thì hẹn 40 ms rồi xem lại toàn bộ danh sách, nên sót một tin không làm sai mãi.
- **Biểu tượng ứng dụng:** ứng dụng gửi biểu tượng tới cửa sổ tên `Shell_TrayWnd`. Thanh có một cửa sổ cùng tên đứng trên, nhận tin, ghi lại, rồi chuyển nguyên cho Explorer, nên taskbar Windows vẫn đủ biểu tượng khi được trả lại.
- **Chỗ trên màn hình:** thanh đăng ký làm AppBar ở cạnh dưới, cao bằng taskbar đang dùng. Cửa sổ toàn màn hình thì thanh lùi xuống dưới.
- **Dữ liệu:** `%LOCALAPPDATA%\QCsearch\thanh`: `bieu-tuong.txt` (chỗ các biểu tượng), `taskbar-cu.txt` (trạng thái taskbar, chỉ có khi đang thay), `nhat-ky.txt` (không ghi tên cửa sổ hay tên mạng).

## Giai đoạn 5: khi không có Explorer

Các phần này ngủ khi Explorer đang chạy. Đã viết, **chưa chạy trên Windows không có Explorer**; chỉ xem được một phần trong Wine.

| Việc | Ở đâu | Đã xem |
|---|---|---|
| Phím Win+E, R, D, M, X, I, 1 đến 9, mũi tên; Ctrl+Esc; phím cứu Ctrl+Alt+Shift+E | `qc-shell/shell.rs` | Wine: Win+mũi tên và phím cứu (Explorer mở lại, khai báo `Shell` bị bỏ); các phím khác chưa |
| Dính mép khi kéo và bằng phím | `qc-shell/snap.rs` | Wine: nửa phải, góc trên phải; kéo bằng chuột chưa |
| Ứng dụng tự chạy, mỗi lần đăng nhập một lần | `qc-shell/startup.rs`, `run_apps.rs` | Wine: mở đúng một lần |
| Phím âm lượng, cảnh báo pin 10% và 5% | `qc-bar/app.rs`, `battery.rs` | Mức báo pin có bài thử |
| Lời báo của ứng dụng | `qc-bar/note.rs` | Wine: hiện, xuống dòng, bấm thì ứng dụng nhận được |
| Ghim ứng dụng (`%LOCALAPPDATA%\QCsearch\thanh\ghim.txt`) | `qc-bar/pins.rs`, `old_pins.rs` | Có bài thử; Wine: lấy ghim, mở, kéo, ghim, bỏ ghim |
| Mức hiệu năng | `qc-bar/power.rs`, `panel.rs` | Wine: chỉ xem được bảng |
| Bảng Wi-Fi | `qc-bar/wifi.rs`, `panel.rs` | Wine: bảng trống; chưa thấy mạng thật |
| Cài, gỡ, mở thư mục | `qc-ui/setup.rs`, `open.rs` | Chưa |

Chỗ mã còn gọi `explorer.exe`: `rescue.rs` (trả Explorer) và `setup.rs` (mở bản vừa cài bằng quyền thường, chỉ khi Explorer đang là giao diện).

Mất khi không có Explorer, chưa có cách thay:

- **Thông báo kiểu mới của Windows** (góc phải, Trung tâm thông báo). Đọc chúng cần ứng dụng có gói cài của Store và được cấp quyền, QCsearch không có.
- **"Cập nhật rồi tắt máy"**: chưa tìm được cách có tài liệu. Vào Cài đặt > Windows Update.
- **Chọn sẵn file khi mở thư mục**: chờ QCfile nhận việc này.

## Giai đoạn 0: kết quả kê máy (01/01/2027, chỉ đọc)

- Windows 10 IoT LTSC 2021 (19044), i3-7020U, 8 GB RAM; một màn hình 1920x1080 phóng 150%; taskbar cỡ nhỏ ở cạnh dưới, không tự ẩn; chế độ tối.
- **Bỏ hẳn Explorer chỉ bớt khoảng 44 MB RAM** (explorer 29, StartMenuExperienceHost 16; hai tiến trình kia vốn không chạy).
- Khác kế hoạch: máy **có** `ShellAppRuntime.exe`. Client-DeviceLockdown, Shell Launcher và Hyper-V đều đang tắt.
- Explorer có liên kết cứng tới WinSxS, cả bản 32-bit.
- Cách đọc biểu tượng cạnh đồng hồ bằng UI Automation không dùng được trên Windows 10.

## Còn hở

- Ứng dụng từ Microsoft Store ghim ở taskbar Windows có thể không lấy sang được, phải ghim lại.
- 2.1.0 mới thử trong Wine: chưa thấy Wi-Fi thật, chưa đổi mức hiệu năng thật, chưa đọc ghim của taskbar Windows thật.
- Chưa có xem trước cửa sổ, danh sách nhảy, số đếm trên nút.
- Cửa sổ chạy bằng quyền quản trị: thanh không đóng được, chỉ đưa lên trước hoặc thu nhỏ.

## Thử trên máy thật

01/01/2027, bản 17eb1f7 dựng tại chỗ, chưa cài. Một màn hình 150%, chế độ tối.

| Mục | Kết quả |
|---|---|
| Mở thanh, ẩn taskbar | 345 ms |
| Đóng ngang `qcbar` 20 lần | 20/20 thanh hoặc taskbar về trong 192 ms trở xuống |
| `Tra ve Taskbar.cmd`, có và không có `qcbar.exe` | Đạt |
| Tắt ngay khi vừa mở, 10 lần | Đạt (bản đầu hỏng 8/8) |
| Cửa sổ phóng to dừng trên thanh, 10 lần | Đạt (bản đầu sai 8/14) |
| Biểu tượng ứng dụng, menu của chúng, kéo thả, nhớ chỗ | Đạt |
| Cửa sổ toàn màn hình | Thanh lùi xuống rồi trở lại |
| Để yên 60 giây | CPU 0 ms; RAM riêng `qcbar` 1,9 MB, `qcshell` 0,6 MB |

Bài học:

- Windows 10 gửi gói biểu tượng dài 1484 byte, không phải 960.
- Cửa sổ giả mời mọi ứng dụng đăng ký lại bằng tin `TaskbarCreated`; chính thanh cũng nhận tin đó, đừng dựng lại thanh vì nó.
- Ứng dụng tự chạy mở đúng lúc thanh đang dựng thì bị sót nút (Wine, khoảng 1/3 lần; bản f831ef0 cũng vậy). Xem lại danh sách sau khi đã đăng ký nhận tin thì hết, 5/5 lần.
- Lệnh ẩn không chờ (`ShowWindowAsync`) có thể tới sau lệnh hiện. Khi trả taskbar phải chờ đến khi nó hiện ổn định.

01/01/2027, bản 5e07081 cài đè lên 1.8.0: tìm file và ba câu hỏi qua pipe giống 1.8.0; Win+Space, phím Windows, nút Start, menu Start nằm trên thanh đều đạt; lịch sử và bảng ghim còn nguyên; thanh khoảng 3 MB RAM.

Chưa thử trên máy thật: hai màn hình, đổi độ phân giải và mức phóng, ngủ dậy, khóa và mở khóa, Explorer khởi động lại, chạy 8 giờ, game toàn màn hình, thanh tự bật sau khi đăng nhập lại, gỡ.
