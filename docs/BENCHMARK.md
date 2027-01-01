# Số đo hiệu năng

## Tìm chữ trong file khi có kho chữ (2.2.0)

Máy Windows của GitHub, 3.000 file Word, Excel, chữ; số giữa của 5 lần, commit 2e915f4.

| Cách tìm | Thời gian (ms) |
|---|---:|
| Đọc thẳng như 2.1.0 | 2.248 |
| Kho trống (lần đầu) | 2.493 |
| Kho đầy, vừa mở app | 64 |
| Kho đầy, ít file khớp | 54 đến 64 |
| Kho đầy, 200 file khớp | 123 |
| Kho đầy, 50 file vừa sửa | 88 |

Ở commit 61081d8 (máy chạy chậm hơn): đọc thẳng 2.932, kho trống 3.152 (+7,5%), kho đầy 76 đến 90.

Riêng hỏi giờ sửa của 3.000 file: 50 ms. Cỡ kho: 95 MB chữ gốc và 76 MB chữ bỏ dấu.

Đo lại: `cargo test -p qc-ui --release --test store -- --ignored --nocapture`

## Bản 1.8.0 trên máy của người dùng (30/12/2026)

i3-7020U, RAM 8 GB, Windows 10 LTSC. Bản dựng MSVC. p50, hai lượt xen kẽ hai bản với bài `speed`:

| | 1.7.0 | 1.8.0 |
|---|---:|---:|
| Cửa tìm (ms) | 14,0 và 13,9 | 13,8 và 14,3 |
| Menu Start (ms) | 18,8 và 19,1 | 18,7 và 19,0 |
| Win+Space, bản đã cài (ms) | 51,0 | 50,5 và 53,4 |
| Phím Windows, bản đã cài (ms) | 49,5 | 46,5 và 48,6 |
| RAM riêng trong cùng một bài đo (MB) | 2,4 | 2,1 |
| RAM riêng lúc ẩn, bản đã cài (MB) | 3,3 | 4,4 đến 5,1 |

Dòng cuối không cùng điều kiện: 1.8.0 vừa mở lại hoặc vừa chạy nhiều lượt tìm. CPU lúc ẩn: 0 ms trong 30 giây.

## Mở cửa sổ ở bản 1.5.0 (29/12/2026)

Trong Wine trên máy ảo Linux, **chưa đo trên Windows thật**. Từ lúc cửa sổ nhận lệnh mở đến lúc vẽ xong, 200 lần, hai lượt xen kẽ hai bản. Đo lại: `cargo test --release -p qc-ui --test speed -- --ignored --nocapture`.

| | p50 lượt 1 (ms) | p50 lượt 2 (ms) |
|---|---:|---:|
| 1.4.0, cửa tìm | 10,1 | 10,2 |
| 1.5.0, cửa tìm | 10,1 | 10,9 |
| 1.5.0, menu Start có 21 mục ghim | 12,2 | 13,0 |

## Rà lại lõi tìm kiếm (1.2.0)

**Chưa đo trên Windows và trên máy của người dùng.** Máy ảo Linux 4 nhân, `qc-bench`, 1 triệu mục giả lập, p50 tính bằng ms, trước và sau khi sửa trên cùng một máy. Mỗi lần đo lệch nhau khoảng 10 đến 20%, nên chênh lệch nhỏ hơn thế không có ý nghĩa.

| Câu | 1 luồng, trước | sau | 3 luồng, trước | sau |
|---|---:|---:|---:|---:|
| `a` | 8,7 | 6,3 | 3,8 | 2,5 |
| `e` | 8,9 | 3,9 | 3,8 | 1,7 |
| `1` | 5,4 | 2,6 | 2,6 | 1,2 |
| `in` | 11,8 | 11,0 | 4,8 | 3,7 |
| `loai:tailieu` | 23,8 | 3,1 | 8,8 | 1,8 |
| `size:>1gb` | 7,6 | 3,6 | 2,9 | 1,5 |
| `loai:anh ngay:30ngay` | 5,4 | 2,1 | 2,1 | 1,0 |
| Gõ sai `invocie` | 113,9 | khoảng 78 | 41,3 | khoảng 27 |

Không nhanh hơn rõ rệt: câu từ hai chữ trở lên (vốn đã nhanh), `path:`, và việc tìm chỗ 500 mục hay mở (17 còn 16 ms). Chậm đi: nạp bản lưu từ 54 lên 84 ms, chỉ lúc dịch vụ khởi động. RAM chỉ mục từ 49,6 lên 50,5 MB.

## Gợi ý khi gõ sai (1.2.0)

Máy ảo Linux 4 nhân (3 luồng tìm), `qc-bench`, 1 triệu mục giả lập. **Chưa đo trên máy của người dùng.** Chỉ chạy khi câu tìm không có kết quả.

| Gõ sai | Gợi ý | p50 (ms) | p95 (ms) |
|---|---|---:|---:|
| `hoa dno` | hoa don | 35,2 | 46,0 |
| `invocie` | invoice | 44,0 | 50,4 |
| `hoadon` | hoa don | 58,1 | 72,4 |
| `windosw updaet` | windows update | 64,9 | 75,2 |
| `khongcofilenaonhuthe` | (không có) | 3,1 | 4,0 |

## Tìm chữ đầu tiên (0.8.0)

**Chưa có số đo trên máy của người dùng.** Hai nơi đo: máy ảo Linux 4 nhân (3 luồng tìm) và máy ảo Windows của GitHub Actions (2 nhân, 1 luồng tìm).

**Linux, cùng một máy, trước và sau khi sửa** (`qc-bench`, 1 triệu mục giả lập, ms):

| Câu | p50 trước | p50 sau | p95 trước | p95 sau |
|---|---:|---:|---:|---:|
| `a` | 6,6 | 4,3 | 7,4 | 5,4 |
| `e` | 6,7 | 4,1 | 7,6 | 5,1 |
| `*1*` | 5,5 | 2,3 | 6,0 | 2,7 |
| `loai:tailieu` | 10,5 | 8,8 | 11,6 | 9,9 |
| Gõ từng chữ, mọi câu | 1,2 | 1,1 | 6,4 | 3,8 |

Trên máy này mọi câu trong bộ đo đều dưới 10 ms (p95). Đổi lại, chỉ mục tăng từ 45,8 lên 49,6 MB, nạp bản lưu từ 33 lên 54 ms.

**Windows, dịch vụ thật, 1,46 triệu mục.** Máy GitHub cấp mỗi lần nhanh chậm khác nhau nên không so trực tiếp được giữa các lần chạy; ghi cả hai:

| p95 (ms), mục tiêu 20 | [Lần 1](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51272942744) | [Lần 2](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51299398693) |
|---|---:|---:|
| Gõ `a` đến khi danh sách hiện | 36,3 | 18,1 |
| Gõ `h` | 27,8 | 15,6 |
| Gõ `e` | 36,6 | 22,9 |
| Gõ `1` | 27,9 | 16,9 |

Chỉ tiêu 20 ms vì vậy **chưa đạt chắc chắn trên máy 2 nhân**. Truy vấn trong lõi khi gõ từng chữ ở lần 1 có p95 10,0 ms (mục tiêu 10); `loai:tailieu` vẫn chậm nhất, p95 27,0 ms. RAM dịch vụ 78 đến 79 MB (trước là 73 MB, mục tiêu 100).

Dịch vụ bị tắt ngang: Windows tự chạy lại và sẵn sàng tìm sau 5,2 đến 5,3 giây.

## Ứng dụng và lịch sử (0.5.0)

**Đo ở đâu:** máy ảo Windows của GitHub Actions (2 nhân ảo), bản release, [lần chạy 51257513079](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51257513079). Chưa đo trên máy của người dùng.

| Việc | Kết quả |
|---|---|
| Đọc danh sách 175 ứng dụng, chạy nền, đo một lần | 99 ms |
| Tìm chỗ 500 mục hay mở trong 1 triệu file, mỗi lần cửa sổ hiện | p50 15,4 ms, p95 21,7 ms |
| RAM giao diện khi ẩn, đã đọc danh sách ứng dụng (private working set) | 3,5 MB |
| CPU giao diện khi ẩn | 0 ms trong 5 giây |
| RAM dịch vụ (private working set) | 72,9 MB |
| Tổng dung lượng hai file .exe | 1,9 MB |

Phím đầu tiên đến khi danh sách file hiện, p95: `h` 31,4; `1` 33,5; `a` 48,9; `e` 57,9 ms (mỗi chữ 40 lần). Vẫn **chưa đạt** mức 20 ms trên máy 2 nhân. Cùng lần chạy, riêng phần lõi của câu `a` mất 19,6 ms (p50). Danh sách ứng dụng hiện ngay khi gõ, không chờ dịch vụ.

## Tìm trong nội dung (0.4.0)

**Đo ở đâu:** máy ảo Windows của GitHub Actions (2 nhân ảo), bản release, dịch vụ thật, [lần chạy 51252603393](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51252603393). Chưa đo trên máy của người dùng. File thử do bài thử tạo ra, nhỏ và giống nhau nên file thật (nhất là PDF dài) sẽ chậm hơn.

| Việc | Kết quả |
|---|---|
| 201 file txt (mỗi file khoảng 24 KB), từ lúc gõ đến khi thấy | 510 ms |
| 201 file docx | 496 ms |
| 201 file pdf một trang | 583 ms |
| Gõ `h` tìm tên file ngay sau khi đang đọc nội dung cả ổ C | p50 28,7 ms, p95 45,4 ms (20 lần) |
| Gõ `h` khi không đọc gì, cùng lần chạy | p50 31,4 ms, p95 35,9 ms (40 lần) |
| Tổng dung lượng hai file .exe | 1,8 MB |

Ba số đầu gồm 300 ms chờ ngừng gõ. Mỗi số chỉ đo một lần, và là lúc thấy file khớp đầu tiên, không phải lúc đọc xong mọi file.

Máy của lần chạy này chậm hơn các lần trước: riêng phần lõi, vốn không đổi, câu `a` mất 34 ms (p50) so với 15 đến 16 ms ở ba lần chạy trước. Vì vậy không so trực tiếp số ở đây với bảng của 0.3.0.

Trên Linux 4 nhân, một file chữ tiếng Việt 42 MB đọc hết trong khoảng 1 giây, file nhật ký không dấu 45 MB trong 0,2 giây.

## Cửa sổ tìm file (v0.3.0, 23/12/2026)

**Đo ở đâu:** máy ảo Windows của GitHub Actions (2 nhân ảo), bản release, dịch vụ thật giữ mọi ổ của máy đó, [lần chạy 51232696148](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51232696148). Chưa đo trên máy của người dùng.

| Chỉ tiêu (SPEC mục 3) | Mục tiêu | Đo được | Đạt? |
|---|---|---|---|
| Alt+Space đến khi cửa sổ hiện và gõ được, p95 | ≤ 50 ms | 17,0 ms (160 lần) | Đạt |
| Phím đầu tiên đến khi danh sách hiện, p95 | ≤ 20 ms | `h` 19,3; `1` 20,8; `e` 31,7; `a` 31,9 ms (mỗi chữ 40 lần) | **Chưa đạt trên máy 2 nhân** |
| RAM giao diện khi ẩn (private working set) | ≤ 15 MB | 1,4 MB | Đạt |
| CPU giao diện khi ẩn | xấp xỉ 0% | 0 ms trong 5 giây | Đạt |
| Tổng dung lượng .exe | ≤ 5 MB | 1,6 MB | Đạt |

Đây là trường hợp nặng nhất: một chữ cái khớp rất nhiều file (`a` khớp 898.774), và máy 2 nhân chỉ được dùng 1 luồng tìm. Các câu từ hai từ trở lên mất dưới 5 ms trong dịch vụ. Thời điểm "danh sách hiện" là lúc cửa sổ đổi chiều cao, chưa tính lúc vẽ xong. RAM đo khi cửa sổ chưa được mở lần nào.

## Giai đoạn 2 và 3: đọc ổ và dịch vụ (v0.2.0, 23/12/2026)

### Trên Windows thật

**Đo ở đâu:** máy ảo Windows của GitHub Actions (`windows-latest`, bản 10.0.26100, 2 nhân ảo), bản release, [lần chạy 51225738235](https://github.com/quoccuong9969ag-oss/qcsearch/actions/runs/51225738235). Dịch vụ giữ 1.461.901 mục của ba ổ (C, D và ổ ảo). Máy này yếu hơn mức SPEC đặt ra (4 nhân), và chưa phải máy của người dùng.

| Chỉ tiêu (SPEC mục 3) | Mục tiêu | Đo được | Đạt? |
|---|---|---|---|
| RAM dịch vụ (private working set), 1 triệu file | ≤ 100 MB | 72,4 MB với 1,46 triệu mục | Đạt |
| CPU khi rảnh | xấp xỉ 0% | 0,16% của một nhân, đo 10 giây | Đạt |
| File mới xuất hiện | ≤ 1 giây | chậm nhất 264 ms trong 20 lần, trên ổ ảo | Đạt |
| Khởi động lại từ snapshot | ≤ 2 giây | 576 ms, gồm cả dừng và lưu | Đạt |
| Truy vấn trong engine khi gõ, p95, 1 triệu mục giả lập | ≤ 10 ms | 13,7 ms (chỉ 1 luồng tìm vì máy có 2 nhân) | **Chưa đạt trên máy này**; máy Linux 4 nhân đạt |
| Hỏi qua dịch vụ, dữ liệu thật | ≤ 20 ms (tính cả giao diện) | 0,3 đến 16,1 ms, 5 truy vấn × 5 lần | Trong mức, chưa tính giao diện |

- Quét lần đầu: khoảng 10 giây cho 1,46 triệu mục, tính cả ba ổ.
- Chỉ mục khớp hoàn toàn với ổ ảo sau khi tạo, đổi tên, chuyển, xóa 10.000 file, sau khi nạp snapshot, và sau khi nhật ký bị xóa.
- Tài khoản khác không nối được vào dịch vụ; gỡ cài đặt sạch.

### Trên Linux

Cùng máy ảo như Giai đoạn 1 (4 nhân ảo, 15 GB RAM), bản release.

| Việc | Kết quả | Ghi chú |
|---|---|---|
| Đọc bảng file 883.708 bản ghi, dựng chỉ mục 824.254 mục | 0,93 giây | Ổ NTFS do ntfs-3g tạo; dữ liệu đã nằm sẵn trong bộ nhớ đệm nên ổ thật sẽ chậm hơn |
| So với danh sách file thật | Khớp 824.253/824.253, không thừa, không sai | Tên, đường dẫn, dung lượng, ngày sửa file; không tính gốc ổ |
| RAM chỉ mục và bảng mã file, tự tính | 59,3 MB | Tên file trong bộ thử dài hơn bình thường |
| Snapshot 1 triệu mục giả lập (45,6 MB) | ghi 48 ms, nạp 30 ms | Chưa tính bảng mã file và thời gian ổ cứng |

Chưa đo: máy của người dùng, và thời gian chạy lâu dài (nhiều ngày).

## Giai đoạn 1: lõi tìm kiếm (v0.1.0, 23/12/2026)

**Đo ở đâu:** máy ảo **Linux**, Intel Xeon 2,30 GHz, 4 nhân ảo, 15 GB RAM, rustc 1.97.0, bản release.
**Dữ liệu:** 1.000.000 mục giả lập (`qc-bench`, hạt giống 2026), khoảng 12% là thư mục, gồm tên hệ thống, mã nguồn, tài liệu tiếng Việt, ảnh, file tạm.

**Chưa đo trên Windows thật.** Mã chỉ mới qua bước kiểm tra biên dịch cho `x86_64-pc-windows-msvc`. Tên file thật có thể dài ngắn khác dữ liệu giả lập, nên số RAM trên máy thật sẽ khác.

| Chỉ tiêu (SPEC mục 3) | Mục tiêu | Đo được | Đạt? |
|---|---|---|---|
| Truy vấn trong engine, gõ từng chữ, p95 | ≤ 10 ms | 7,56 ms | Đạt |
| Truy vấn nguội từng câu, p95 | ≤ 10 ms | 0,7 đến 11,6 ms | 16/18 câu đạt; `á` 10,5 ms và `loai:tailieu` 11,6 ms vượt nhẹ |
| RAM, riêng phần chỉ mục | ≤ 100 MB (cả dịch vụ) | 46 MB lúc nạp xong, 49 MB sau khi đo | Mới là một phần của dịch vụ |

Các chỉ tiêu còn lại (thời gian hiện cửa sổ, RAM giao diện, CPU khi rảnh, tự cập nhật, snapshot) thuộc giai đoạn sau.

**Chưa tính vào RAM:** bảng đổi mã file NTFS sang vị trí (ước tính 6 MB cho 1 triệu file, chưa đo), dịch vụ và pipe.

**Khoảng dừng đã biết:** cứ khoảng 8.000 lần đổi tên hoặc dùng lại mã thì chỉ mục gộp lại một lần, mất khoảng 40 ms và cần thêm tạm thời khoảng 30 MB.

"Nguội" là bỏ hết kết quả đã nhớ trước mỗi lần đo. Mỗi câu đo 100 lần; mỗi chuỗi gõ từng chữ đo 20 lượt. Thời gian gồm cả dựng đường dẫn cho 50 dòng kết quả.

Số luồng (p95 khi gõ từng chữ): 1 luồng 19,4 ms; 2 luồng 11,2 ms; 3 luồng 7 đến 7,6 ms; 4 luồng 6,0 ms. Vì vậy dùng nhiều luồng, tối đa số nhân trừ 1.

### Đầu ra đầy đủ

Số mục: 1000000; nhân CPU: 4; luồng tìm: 3
Sinh dữ liệu và dựng chỉ mục: 301 ms
RAM chỉ mục (tự tính): 45.8 MB
RAM tiến trình tăng thêm (hệ điều hành báo): 46.4 MB

| Truy vấn | Loại | Kết quả | p50 (ms) | p95 (ms) | Chậm nhất (ms) |
|---|---|---:|---:|---:|---:|
| `a` | 1 ký tự, khớp rất nhiều | 604801 | 8.57 | 9.36 | 14.56 |
| `e` | 1 ký tự, khớp rất nhiều | 776588 | 8.75 | 9.95 | 11.43 |
| `in` | 2 ký tự, khớp nhiều | 231520 | 5.61 | 6.21 | 6.42 |
| `hoa don` | tiếng Việt không dấu | 8859 | 1.97 | 2.34 | 2.58 |
| `hóa đơn` | tiếng Việt có dấu | 8859 | 2.28 | 2.52 | 2.63 |
| `hoà` | có dấu, không file nào đúng dấu | 11669 | 5.22 | 6.21 | 6.59 |
| `á` | 1 ký tự có dấu | 604801 | 9.42 | 10.48 | 11.18 |
| `invoice budget 12` | 3 từ | 3 | 0.82 | 1.12 | 1.87 |
| `khongcofilenaonhuthe` | không có kết quả | 0 | 0.56 | 0.73 | 1.21 |
| `windows \| hoa don` | hoặc | 121550 | 5.05 | 5.75 | 9.17 |
| `bao cao !pdf` | loại trừ | 4514 | 1.41 | 2.11 | 3.37 |
| `img*2024*.jpg` | ký tự đại diện | 1472 | 2.24 | 3.13 | 5.48 |
| `*1*` | ký tự đại diện, khớp nhiều | 428895 | 6.19 | 6.88 | 8.91 |
| `ext:pdf` | chỉ bộ lọc đuôi file | 24854 | 2.44 | 2.75 | 3.00 |
| `loai:tailieu` | chỉ bộ lọc loại | 123727 | 10.64 | 11.56 | 12.39 |
| `size:>1gb` | chỉ bộ lọc dung lượng | 48 | 3.16 | 3.75 | 3.83 |
| `path:"D:\Công việc" hoa don` | đường dẫn + chữ | 8300 | 6.71 | 7.52 | 8.51 |
| `loai:anh ngay:30ngay` | loại + ngày | 229 | 2.42 | 2.85 | 6.51 |

| Gõ từng chữ | p50 (ms) | p95 (ms) | Chậm nhất (ms) |
|---|---:|---:|---:|
| `hoa don thang 12` | 0.77 | 5.99 | 7.23 |
| `hóa đơn công ty` | 1.29 | 6.11 | 8.52 |
| `bao cao quy ext:pdf` | 0.88 | 5.93 | 8.12 |
| `invoice` | 0.76 | 7.77 | 8.53 |
| `img_2024` | 2.05 | 7.94 | 9.06 |
| `readme` | 3.02 | 8.11 | 8.67 |
| `windows update` | 4.24 | 5.87 | 8.59 |
| `package.json` | 1.97 | 7.30 | 8.06 |
| `a b c` | 8.14 | 11.98 | 12.64 |
| `report final !draft` | 0.98 | 6.06 | 8.92 |
| **Tất cả** | 1.63 | 7.56 | 12.64 |

| Đổi tên 8859 file, mỗi file | 0.00 | 0.00 | 40.36 |

RAM tiến trình sau khi đo xong: 49.4 MB

## Mở cửa sổ trên máy đích (29/12/2026)

i3-7020U, 8 GB RAM, Windows 10 LTSC 2021. Từ lúc gửi phím hoặc cú bấm đến khi cửa sổ hiện và trả lời, 40 lần mỗi loại, đổi bản sau mỗi 20 lần. 1.4.0 là bản đã cài, 1.5.0 dựng bằng MSVC trên máy đó.

| | 1.4.0 p50 / p95 (ms) | 1.5.0 p50 / p95 (ms) |
|---|---:|---:|
| Win+Space | 48.8 / 52.8 | 47.3 / 51.6 |
| Phím Windows | 48.3 / 50.6 | 46.0 / 47.9 |
| Nút Start | - | 52.9 / 56.0 |

Đo lại: `cargo run --release -p qc-bench -- [số mục] [số luồng]`
