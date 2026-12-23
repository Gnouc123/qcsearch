# Nhật ký thay đổi

## 0.2.0 (chưa phát hành, chờ thử trên Windows thật)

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
