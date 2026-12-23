# Nhật ký thay đổi

## 0.1.0 (23/12/2026)

Giai đoạn 1: lõi tìm kiếm. Chưa có giao diện, chưa đọc ổ đĩa thật.

- Chỉ mục tên file trong RAM, dựng đường dẫn khi cần, cập nhật từng mục.
- Tìm tiếng Việt không dấu; gõ có dấu thì ưu tiên kết quả đúng dấu.
- Cú pháp: nhiều từ, cụm `"..."`, `!`, `|`, `*`, `?`, bộ lọc `loai:`, `ext:`, `size:`, `ngay:`, `path:`. Đã nhận diện `nd:`, `g `, `td ` nhưng chưa xử lý.
- Xếp hạng, giữ 50 kết quả tốt nhất, hủy truy vấn cũ khi có phím mới.
- Công cụ đo `qc-bench` với 1 triệu tên file giả lập.
