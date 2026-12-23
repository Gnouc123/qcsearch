//! Ghi và đọc các mảng của chỉ mục, có độ dài và checksum để phát hiện file hỏng.

use std::io::{self, Read, Write};

use crc32fast::Hasher;

const CHUNK: usize = 64 * 1024;

pub fn corrupt(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// Kiểu số ghi được, luôn theo thứ tự byte thấp trước.
pub trait Plain: Copy {
    const SIZE: usize;
    fn put(self, out: &mut [u8]);
    fn get(from: &[u8]) -> Self;
}

macro_rules! plain {
    ($($t:ty),*) => {$(
        impl Plain for $t {
            const SIZE: usize = size_of::<$t>();
            fn put(self, out: &mut [u8]) {
                out.copy_from_slice(&self.to_le_bytes());
            }
            fn get(from: &[u8]) -> Self {
                let mut b = [0; size_of::<$t>()];
                b.copy_from_slice(from);
                Self::from_le_bytes(b)
            }
        }
    )*};
}
plain!(u8, u16, u32, u64, i64);

pub struct Saver<W> {
    out: W,
    crc: Hasher,
}

impl<W: Write> Saver<W> {
    pub fn new(out: W) -> Self {
        Self { out, crc: Hasher::new() }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.crc.update(bytes);
        self.out.write_all(bytes)
    }

    pub fn value<T: Plain>(&mut self, v: T) -> io::Result<()> {
        let mut b = [0; 8];
        v.put(&mut b[..T::SIZE]);
        self.write(&b[..T::SIZE])
    }

    /// Ghi độ dài rồi các phần tử.
    pub fn array<T: Plain>(&mut self, items: &[T]) -> io::Result<()> {
        self.value(items.len() as u64)?;
        let mut buf = vec![0; CHUNK.min(items.len() * T::SIZE)];
        for part in items.chunks(CHUNK / T::SIZE) {
            let bytes = &mut buf[..part.len() * T::SIZE];
            for (slot, v) in bytes.chunks_exact_mut(T::SIZE).zip(part) {
                v.put(slot);
            }
            self.write(bytes)?;
        }
        Ok(())
    }

    /// Ghi checksum ở cuối và trả lại nơi ghi.
    pub fn finish(mut self) -> io::Result<W> {
        let sum = self.crc.finalize();
        self.out.write_all(&sum.to_le_bytes())?;
        self.out.flush()?;
        Ok(self.out)
    }
}

pub struct Loader<R> {
    from: R,
    /// Số byte còn lại của file; độ dài mảng vượt mức này là file hỏng.
    left: u64,
    crc: Hasher,
}

impl<R: Read> Loader<R> {
    pub fn new(from: R, len: u64) -> Self {
        Self { from, left: len, crc: Hasher::new() }
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        self.left = self.left.checked_sub(bytes.len() as u64).ok_or_else(|| corrupt("file bị cụt"))?;
        self.from.read_exact(bytes)?;
        self.crc.update(bytes);
        Ok(())
    }

    pub fn value<T: Plain>(&mut self) -> io::Result<T> {
        let mut b = [0; 8];
        self.read(&mut b[..T::SIZE])?;
        Ok(T::get(&b[..T::SIZE]))
    }

    pub fn array<T: Plain>(&mut self) -> io::Result<Vec<T>> {
        let len: u64 = self.value()?;
        if len > self.left / T::SIZE as u64 {
            return Err(corrupt("độ dài mảng sai"));
        }
        let len = len as usize;
        let mut out = Vec::with_capacity(len);
        let mut buf = vec![0; CHUNK.min(len * T::SIZE)];
        while out.len() < len {
            let n = (len - out.len()).min(CHUNK / T::SIZE);
            let bytes = &mut buf[..n * T::SIZE];
            self.read(bytes)?;
            out.extend(bytes.chunks_exact(T::SIZE).map(T::get));
        }
        Ok(out)
    }

    /// So checksum. Chỉ được dùng dữ liệu đã đọc sau khi hàm này trả về `Ok`.
    pub fn finish(mut self) -> io::Result<()> {
        let sum = self.crc.clone().finalize();
        if self.left != 4 || self.value::<u32>()? != sum {
            return Err(corrupt("checksum sai"));
        }
        Ok(())
    }
}
