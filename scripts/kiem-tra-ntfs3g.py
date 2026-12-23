#!/usr/bin/env python3
"""Kiểm tra trên Linux: tạo ổ NTFS thật bằng ntfs-3g trong một file ảnh, rồi so chỉ mục với danh sách thật.

Cần root và gói ntfs-3g. Cách dùng: kiem-tra-ntfs3g.py <đường dẫn qcscan> [số file] [cỡ cụm, cách nhau bằng dấu phẩy]
"""
import os
import random
import subprocess
import sys
import tempfile

WORDS = ["Hóa đơn", "báo cáo", "HỢP ĐỒNG", "ảnh", "IMG_2024", "readme", "Đơn hàng", "kho", "invoice", "日本", "a", "Thư mục rất dài " * 6]


def run(*cmd):
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def fill(top, count, rnd):
    dirs, files = [top], []
    for i in range(count):
        name = f"{rnd.choice(WORDS)} {i}{rnd.choice(['.pdf', '.TXT', '.docx', '', '.jpg'])}"
        path = os.path.join(rnd.choice(dirs[-400:]), name)
        if rnd.random() < 0.12:
            if path.count("/") < 14:
                os.mkdir(path)
                dirs.append(path)
            continue
        fd = os.open(path, os.O_CREAT | os.O_WRONLY)
        if i % 3 == 0:
            os.write(fd, b"x" * rnd.choice([1, 300, 900, 5000]))
        if i % 997 == 0:
            os.truncate(fd, rnd.randrange(1 << 36))  # file rỗng ruột nhưng rất lớn
        os.close(fd)
        files.append(path)
    return dirs, files


def special(top):
    """Các trường hợp khó: rất nhiều hard link, file phân mảnh nặng, tên hoa thường khác nhau."""
    base = os.path.join(top, "nhiều liên kết.txt")
    open(base, "wb").write(b"1234567")
    for i in range(300):
        os.link(base, os.path.join(top, f"liên kết số {i} với tên khá dài để tràn bản ghi.txt"))
    with open(os.path.join(top, "phân mảnh.bin"), "wb") as f:
        for i in range(6000):
            f.seek(i * 131072)
            f.write(b"z")


def change(dirs, files, rnd):
    for path in rnd.sample(files, len(files) // 5):
        what = rnd.randrange(3)
        if what == 0:
            os.remove(path)
        elif what == 1:
            os.rename(path, os.path.join(os.path.dirname(path), "Đổi tên " + os.path.basename(path)[-40:]))
        else:
            os.rename(path, os.path.join(dirs[0], "Chuyển " + os.path.basename(path)[-40:]))
    for i, d in enumerate(dirs[1:]):
        if i % 50 == 0 and os.path.isdir(d):
            os.rename(d, d + " mới")


def main():
    tool, count = os.path.abspath(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) > 2 else 20000
    clusters = sys.argv[3].split(",") if len(sys.argv) > 3 else ["4096", "512", "65536"]
    rnd = random.Random(1)
    with tempfile.TemporaryDirectory() as tmp:
        for cluster in clusters:
            img, mnt = os.path.join(tmp, "a.img"), os.path.join(tmp, "m")
            os.makedirs(mnt, exist_ok=True)
            with open(img, "wb") as f:
                f.truncate(max(count * 6000, 1 << 30))
            run("mkntfs", "-Q", "-F", "-c", cluster, img)
            run("ntfs-3g", img, mnt)
            try:
                dirs, files = fill(mnt, count, rnd)
                special(mnt)
                change(dirs, files, rnd)
                run("umount", mnt)
                run("ntfs-3g", "-o", "ro", img, mnt)
                print(f"== cụm {cluster} byte", flush=True)
                subprocess.run([tool, img, "--so", mnt, "--tim", "hoa don ext:pdf"], check=True)
            finally:
                run("umount", mnt)


main()
