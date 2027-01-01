# Thanh tác vụ QCsearch

Thay taskbar Windows bằng `qcbar.exe`. Các giai đoạn: 0 kê máy, 1 nút cửa sổ và đồng hồ, 2 biểu tượng ứng dụng, 3 loa mạng pin lịch, 4 ẩn taskbar Windows. Từ giai đoạn 5 (bỏ Explorer) chỉ làm sau khi đã dùng thật giai đoạn 4 ít nhất hai tuần.

## Các phần

| Phần | Việc |
|---|---|
| `qc-look` | Hình khối, màu, chữ, hỏi cửa sổ; dùng chung với cửa sổ tìm |
| `qc-bar` | Thanh. `--thay`: thay taskbar. `--dong`: đóng. `--tra-taskbar`: trả taskbar. Không tham số: chạy thử, nằm đè lên taskbar |
| `qc-shell` | `--canh-thanh`: mở thanh, mở lại khi hỏng, trả taskbar khi hỏng 3 lần trong 60 giây |
| `scripts/Tra ve Taskbar.cmd` | Trả taskbar khi cả hai đã hỏng |
| `scripts/ke-may.ps1` | Kê máy, chỉ đọc |
| `scripts/thu-thanh.ps1` | Thử trên máy thật, xong thì trả như cũ |

Phần không gọi Windows (lọc cửa sổ, nhóm nút, chia chỗ, lịch, đọc tin của biểu tượng) có bài thử chạy được ở mọi nơi.

## Cách làm

- **Nút cửa sổ:** `RegisterShellHookWindow` và sự kiện hiện, ẩn. Mỗi lần có tin thì hẹn 40 ms rồi xem lại toàn bộ danh sách, nên sót một tin không làm sai mãi.
- **Biểu tượng ứng dụng:** ứng dụng gửi biểu tượng tới cửa sổ tên `Shell_TrayWnd`. Thanh có một cửa sổ cùng tên đứng trên, nhận tin, ghi lại, rồi chuyển nguyên cho Explorer, nên taskbar Windows vẫn đủ biểu tượng khi được trả lại.
- **Chỗ trên màn hình:** thanh đăng ký làm AppBar ở cạnh dưới, cao bằng taskbar đang dùng. Cửa sổ toàn màn hình thì thanh lùi xuống dưới.
- **Dữ liệu:** `%LOCALAPPDATA%\QCsearch\thanh`: `bieu-tuong.txt` (chỗ các biểu tượng), `taskbar-cu.txt` (trạng thái taskbar, chỉ có khi đang thay), `nhat-ky.txt` (không ghi tên cửa sổ hay tên mạng).

## Giai đoạn 0: kết quả kê máy (01/01/2027, chỉ đọc)

- Windows 10 IoT LTSC 2021 (19044), i3-7020U, 8 GB RAM; một màn hình 1920x1080 phóng 150%; taskbar cỡ nhỏ ở cạnh dưới, không tự ẩn; chế độ tối.
- **Bỏ hẳn Explorer chỉ bớt khoảng 44 MB RAM** (explorer 29, StartMenuExperienceHost 16; hai tiến trình kia vốn không chạy).
- Khác kế hoạch: máy **có** `ShellAppRuntime.exe`. Client-DeviceLockdown, Shell Launcher và Hyper-V đều đang tắt.
- Explorer có liên kết cứng tới WinSxS, cả bản 32-bit.
- Cách đọc biểu tượng cạnh đồng hồ bằng UI Automation không dùng được trên Windows 10.

## Còn hở

- Chưa có ghim ứng dụng, xem trước cửa sổ, danh sách nhảy, số đếm trên nút.
- Cửa sổ chạy bằng quyền quản trị: thanh không đóng được, chỉ đưa lên trước hoặc thu nhỏ.

## Thử trên máy thật

Chưa thử.
