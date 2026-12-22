/// Entries per page.
const PAGE: usize = 64;

type Page<T> = Box<[Option<T>; PAGE]>;

/// A map from glyph IDs or other numbers that come in clusters. Looking something up takes two
/// memory accesses and no hashing, which counts when it is done for every glyph on the screen.
#[derive(Clone, Debug)]
pub(super) struct Table<T> {
    pages: Vec<Option<Page<T>>>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self { pages: Vec::new() }
    }
}

impl<T: Copy> Table<T> {
    #[inline]
    pub fn get(&self, index: u32) -> Option<T> {
        let index = index as usize;
        self.pages.get(index / PAGE)?.as_ref()?[index % PAGE]
    }

    pub fn insert(&mut self, index: u32, value: T) {
        let index = index as usize;
        if self.pages.len() <= index / PAGE {
            self.pages.resize_with(index / PAGE + 1, || None);
        }
        let page = self.pages[index / PAGE].get_or_insert_with(|| Box::new([None; PAGE]));
        page[index % PAGE] = Some(value);
    }

    /// Everything that was put in, in order.
    pub fn entries(&self) -> impl Iterator<Item = (u32, T)> {
        let pages = self.pages.iter().enumerate();
        let pages = pages.filter_map(|(i, page)| Some((i, page.as_ref()?)));
        pages.flat_map(|(i, page)| {
            let entries = page.iter().enumerate();
            entries.filter_map(move |(j, value)| Some(((i * PAGE + j) as u32, (*value)?)))
        })
    }

    #[cfg(test)]
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.pages
            .iter()
            .flatten()
            .flat_map(|page| page.iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::Table;

    #[test]
    fn finds_what_was_put_in() {
        let mut table = Table::default();
        assert_eq!(table.get(5), None);
        for index in [5, 63, 64, 100_000] {
            table.insert(index, index * 2);
        }
        for index in [5, 63, 64, 100_000] {
            assert_eq!(table.get(index), Some(index * 2));
        }
        assert_eq!(
            [table.get(6), table.get(99_999), table.get(u32::MAX)],
            [None; 3]
        );
        assert_eq!(table.values().count(), 4);
        let entries: Vec<_> = table.entries().map(|(index, _)| index).collect();
        assert_eq!(entries, [5, 63, 64, 100_000]);
    }
}
