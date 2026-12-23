//! Bộ nhớ đệm nhỏ, đầy thì bỏ mục lâu chưa dùng nhất.

pub struct Lru<K, V> {
    limit: usize,
    /// Mới dùng nhất ở cuối.
    items: Vec<(K, V)>,
}

impl<K: PartialEq, V> Lru<K, V> {
    pub fn new(limit: usize) -> Self {
        Self { limit, items: Vec::new() }
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        let i = self.items.iter().position(|(k, _)| k == key)?;
        self.items[i..].rotate_left(1);
        self.items.last().map(|(_, v)| v)
    }

    pub fn put(&mut self, key: K, value: V) {
        self.items.retain(|(k, _)| *k != key);
        if self.items.len() >= self.limit {
            self.items.remove(0);
        }
        self.items.push((key, value));
    }
}
