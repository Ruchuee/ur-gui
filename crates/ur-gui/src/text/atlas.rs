//! The textures that glyphs, prerendered lines and reserved rectangles share.
//!
//! Ported from `imgui_draw.cpp`, "ImFontAtlas, ImFontAtlasBuilder", around one change.
//! Upstream moves everything when the texture grows, and keeps the old texture for a frame
//! because geometry refers to it. Here texture coordinates are counted in texels and nothing
//! moves while a frame is built, so growing leaves existing geometry valid. The same goes for
//! switching to a format with a value for each color channel, which happens when the first glyph
//! needs it. Unused space is reclaimed between frames, by [`Atlas::repack`].

use super::skyline::Skyline;
use crate::math::{Rect, vec2};
use crate::texture::{
    TextureData, TextureFormat, TextureId, TextureKind, TextureRect, TextureRequest,
};

/// Pages start out with this width and height.
const MIN_SIZE: u32 = 512;
/// Pages do not get larger than this, even if the renderer allows it.
const MAX_SIZE: u32 = 8192;
/// Texels kept empty between rectangles, so that filtering does not reach the next one.
const PADDING: u32 = 1;

/// A rectangle in an [`Atlas`]. Where it is can change between frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AtlasId {
    index: u32,
    /// Tells a rectangle from an earlier one with the same index.
    generation: u32,
}

/// Where a rectangle currently is. Only valid until the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasRect {
    pub texture: TextureId,
    /// In texels.
    pub rect: TextureRect,
}

impl AtlasRect {
    /// Texture coordinates of the whole rectangle.
    pub fn uv(&self) -> Rect {
        let TextureRect {
            x,
            y,
            width,
            height,
        } = self.rect;
        Rect {
            min: vec2(x as f32, y as f32),
            max: vec2((x + width) as f32, (y + height) as f32),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    generation: u32,
    live: bool,
    page: usize,
    rect: TextureRect,
}

impl Cell {
    fn area(&self) -> u64 {
        u64::from(self.rect.width + PADDING) * u64::from(self.rect.height + PADDING)
    }
}

#[derive(Clone, Debug)]
struct Page {
    texture: TextureData,
    skyline: Skyline,
}

impl Page {
    fn new(index: usize, kind: TextureKind, format: TextureFormat, size: [u32; 2]) -> Self {
        let id = TextureId::Managed(index as u32);
        Self {
            texture: TextureData::new(id, size, format, kind),
            skyline: Skyline::new(size),
        }
    }
}

/// Textures filled with rectangles on demand. Some hold coverage, others color.
///
/// There is always a first page, which also has everything that shapes are drawn with. A page
/// grows until it reaches the largest texture size, then another one is added. Pages for color
/// only exist if there is something in color.
#[derive(Clone, Debug)]
pub struct Atlas {
    pages: Vec<Page>,
    cells: Vec<Cell>,
    free: Vec<u32>,
    /// Of the pages for coverage.
    coverage_format: TextureFormat,
    /// A row of coverage before it is written to several channels.
    row: Vec<u8>,
    max_size: u32,
    /// The area of removed rectangles, which can only be used again after repacking.
    dead_area: u64,
    /// Requests for pages that no longer exist.
    retired: Vec<TextureRequest>,
}

impl Atlas {
    pub(crate) fn new() -> Self {
        let mut atlas = Self {
            pages: Vec::new(),
            cells: Vec::new(),
            free: Vec::new(),
            coverage_format: TextureFormat::R8,
            row: Vec::new(),
            max_size: 4096,
            dead_area: 0,
            retired: Vec::new(),
        };
        atlas.add_page(TextureKind::Coverage, [MIN_SIZE; 2]);
        atlas
    }

    /// What a renderer can handle. Pages that are larger already stay as they are until they
    /// are repacked.
    pub(crate) fn set_max_texture_size(&mut self, size: u32) {
        // The largest power of two, because that is what pages grow by.
        let size = size.clamp(MIN_SIZE, MAX_SIZE);
        self.max_size = 1 << size.ilog2();
    }

    /// The number of textures in use.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The texture of a page.
    ///
    /// # Panics
    ///
    /// If there is no such page.
    pub fn page(&self, index: usize) -> &TextureData {
        &self.pages[index].texture
    }

    /// Whether a texture holds colors, and not only how much of each texel is covered.
    pub(crate) fn is_color(&self, id: TextureId) -> bool {
        let page = self.pages.iter().find(|page| page.texture.id() == id);
        page.is_some_and(|page| page.texture.kind() == TextureKind::Color)
    }

    /// How many texels of a page are in use, or were and cannot be used again yet.
    pub(super) fn page_area(&self, index: usize) -> u64 {
        self.pages[index].skyline.used_area()
    }

    pub(crate) fn page_mut(&mut self, index: usize) -> &mut TextureData {
        &mut self.pages[index].texture
    }

    /// The size of a texture, if it is one of this atlas.
    pub(crate) fn texture_size(&self, id: TextureId) -> Option<[u32; 2]> {
        self.pages
            .iter()
            .find(|page| page.texture.id() == id)
            .map(|page| page.texture.size())
    }

    /// Reserves a rectangle, for example for an icon. It is empty until
    /// [`write_rows`](Self::write_rows) fills it, and stays until it is
    /// [removed](Self::remove).
    ///
    /// Returns `None` if the size is zero or larger than a texture can be.
    pub fn insert(&mut self, width: u32, height: u32) -> Option<AtlasId> {
        self.insert_kind(TextureKind::Coverage, width, height)
    }

    /// The same for something that has colors of its own. It is in another texture than shapes and
    /// text, so drawing it takes a draw call.
    pub fn insert_color(&mut self, width: u32, height: u32) -> Option<AtlasId> {
        self.insert_kind(TextureKind::Color, width, height)
    }

    fn insert_kind(&mut self, kind: TextureKind, width: u32, height: u32) -> Option<AtlasId> {
        if width == 0 || height == 0 {
            return None;
        }
        let (page, rect) = self.place(kind, width, height)?;
        let cell = Cell {
            generation: 0,
            live: true,
            page,
            rect,
        };
        let index = match self.free.pop() {
            Some(index) => {
                let slot = &mut self.cells[index as usize];
                let generation = slot.generation + 1;
                *slot = Cell { generation, ..cell };
                index
            }
            None => {
                self.cells.push(cell);
                self.cells.len() as u32 - 1
            }
        };
        let generation = self.cells[index as usize].generation;
        Some(AtlasId { index, generation })
    }

    /// Fills a rectangle row by row. `write` receives the number of the row and its texels:
    /// one byte of coverage each, or premultiplied red, green, blue and alpha if it was
    /// [reserved for color](Self::insert_color).
    ///
    /// # Panics
    ///
    /// If the rectangle has been removed.
    pub fn write_rows(&mut self, id: AtlasId, mut write: impl FnMut(u32, &mut [u8])) {
        let cell = *self.cell(id);
        let texture = &mut self.pages[cell.page].texture;
        if texture.kind() == TextureKind::Color || texture.format() == TextureFormat::R8 {
            texture.write_rows(cell.rect, write);
            return;
        }
        let coverage = &mut self.row;
        coverage.clear();
        coverage.resize(cell.rect.width as usize, 0);
        texture.write_rows(cell.rect, |row, texels| {
            write(row, coverage);
            for (texel, value) in texels.as_chunks_mut::<4>().0.iter_mut().zip(&*coverage) {
                *texel = [*value; 4];
            }
        });
    }

    /// Fills a rectangle with coverage that differs between the color channels. The texels have a
    /// fourth byte that nobody looks at.
    pub(super) fn write_rows_per_channel(
        &mut self,
        id: AtlasId,
        write: impl FnMut(u32, &mut [u8]),
    ) {
        if self.coverage_format == TextureFormat::R8 {
            self.coverage_format = TextureFormat::Rgba8;
            let coverage = |page: &&mut Page| page.texture.kind() == TextureKind::Coverage;
            for page in self.pages.iter_mut().filter(coverage) {
                page.texture.expand_to_rgba();
            }
        }
        let cell = *self.cell(id);
        self.pages[cell.page].texture.write_rows(cell.rect, write);
    }

    /// Where a rectangle is in this frame.
    ///
    /// # Panics
    ///
    /// If the rectangle has been removed.
    pub fn rect(&self, id: AtlasId) -> AtlasRect {
        let cell = self.cell(id);
        AtlasRect {
            texture: self.pages[cell.page].texture.id(),
            rect: cell.rect,
        }
    }

    /// Gives a rectangle up. What has been drawn with it in this frame stays valid.
    ///
    /// # Panics
    ///
    /// If the rectangle has been removed already.
    pub fn remove(&mut self, id: AtlasId) {
        let area = self.cell(id).area();
        self.cells[id.index as usize].live = false;
        self.free.push(id.index);
        self.dead_area += area;
    }

    fn cell(&self, id: AtlasId) -> &Cell {
        self.cells
            .get(id.index as usize)
            .filter(|cell| cell.live && cell.generation == id.generation)
            .expect("the atlas rectangle has been removed")
    }

    /// The area a rectangle takes up.
    pub(super) fn area(&self, id: AtlasId) -> u64 {
        self.cell(id).area()
    }

    /// Whether space is getting scarce, so that it is worth looking for some to reclaim.
    pub(super) fn is_tight(&self) -> bool {
        [TextureKind::Coverage, TextureKind::Color]
            .into_iter()
            .any(|kind| {
                let (mut used, mut total) = (0, 0);
                for page in self.pages.iter().filter(|page| page.texture.kind() == kind) {
                    used += page.skyline.used_area();
                    total += area_of(page.texture.size());
                }
                used * 4 > total * 3
            })
    }

    /// Whether repacking pays off once `unused` more texels are given up.
    pub(super) fn would_shrink(&self, unused: u64) -> bool {
        (self.dead_area + unused) * 5 > self.used_area()
    }

    fn used_area(&self) -> u64 {
        self.pages.iter().map(|page| page.skyline.used_area()).sum()
    }

    /// Makes room for a rectangle, growing or adding a page as needed.
    fn place(
        &mut self,
        kind: TextureKind,
        width: u32,
        height: u32,
    ) -> Option<(usize, TextureRect)> {
        let padded = [width + PADDING, height + PADDING];
        if padded.iter().any(|&side| side > self.max_size) {
            return None;
        }
        let is_kind = |page: &Page| page.texture.kind() == kind;
        for (i, page) in self.pages.iter_mut().enumerate() {
            if is_kind(page)
                && let Some([x, y]) = page.skyline.insert(padded)
            {
                let rect = TextureRect {
                    x,
                    y,
                    width,
                    height,
                };
                return Some((i, rect));
            }
        }
        let max = self.max_size;
        match self.pages.iter_mut().rfind(|page| is_kind(page)) {
            Some(last) if last.texture.size().iter().any(|&side| side < max) => {
                let size = next_size(last.texture.size(), max);
                last.texture.grow(size);
                last.skyline.grow(size);
            }
            _ => self.add_page(kind, [MIN_SIZE; 2]),
        }
        self.place(kind, width, height)
    }

    fn add_page(&mut self, kind: TextureKind, size: [u32; 2]) {
        let format = match kind {
            TextureKind::Coverage => self.coverage_format,
            TextureKind::Color => TextureFormat::Rgba8,
        };
        self.pages
            .push(Page::new(self.pages.len(), kind, format, size));
    }

    /// Moves all rectangles together, into textures no larger than needed. Geometry that was
    /// drawn before must not be used with the new textures.
    pub(super) fn repack(&mut self) {
        let old = std::mem::take(&mut self.pages);
        let mut order: Vec<usize> = (0..self.cells.len())
            .filter(|&i| self.cells[i].live)
            .collect();
        // High ones first packs best. The very first stays in the corner, where the
        // coordinates for shapes expect it.
        order.sort_by_key(|&i| (i != 0, std::cmp::Reverse(self.cells[i].rect.height), i));

        let kind_of = |cell: &Cell| old[cell.page].texture.kind();
        for kind in [TextureKind::Coverage, TextureKind::Color] {
            let cells = self.cells.iter().filter(|c| c.live && kind_of(c) == kind);
            let live: u64 = cells.map(Cell::area).sum();
            if live == 0 {
                continue;
            }
            let mut size = [MIN_SIZE; 2];
            // A third more than needed, for what packing wastes.
            while area_of(size) < live + live / 3 && size != [self.max_size; 2] {
                size = next_size(size, self.max_size);
            }
            self.add_page(kind, size);
        }

        for i in order {
            let from = self.cells[i];
            // Something may be larger than a renderer allows that was set later.
            let place = self.place(kind_of(&from), from.rect.width, from.rect.height);
            let (page, rect) = place.expect("the maximum texture size has become too small");
            let source = &old[from.page].texture;
            self.pages[page].texture.write_rows(rect, |row, texels| {
                texels.copy_from_slice(source.row(from.rect, row))
            });
            self.cells[i].page = page;
            self.cells[i].rect = rect;
        }
        self.dead_area = 0;

        let mut old = old.into_iter();
        for (page, old) in self.pages.iter_mut().zip(&mut old) {
            page.texture.take_place_of(&old.texture);
        }
        for page in old {
            if page.texture.is_created() {
                let id = page.texture.id();
                self.retired.push(TextureRequest::Destroy { id });
            }
        }
    }

    /// Appends what the renderer has to do to catch up with the atlas.
    pub(crate) fn take_requests(&mut self, out: &mut Vec<TextureRequest>) {
        out.append(&mut self.retired);
        for page in &mut self.pages {
            page.texture.take_requests(out);
        }
    }
}

fn area_of([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

/// Twice the size, staying roughly square. Height comes first: more width takes the packer
/// longer to search.
fn next_size([width, height]: [u32; 2], max: u32) -> [u32; 2] {
    if (height <= width && height < max) || width >= max {
        [width, height * 2]
    } else {
        [width * 2, height]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(atlas: &mut Atlas, size: [u32; 2], value: u8) -> AtlasId {
        let id = atlas.insert(size[0], size[1]).unwrap();
        atlas.write_rows(id, |_, row| row.fill(value));
        id
    }

    fn check(atlas: &Atlas, id: AtlasId, value: u8) {
        let AtlasRect { texture, rect } = atlas.rect(id);
        let page = atlas.pages.iter().find(|p| p.texture.id() == texture);
        let texture = &page.unwrap().texture;
        for row in 0..rect.height {
            assert!(texture.row(rect, row).iter().all(|&texel| texel == value));
        }
    }

    #[test]
    fn growing_moves_nothing() {
        let mut atlas = Atlas::new();
        let first = insert(&mut atlas, [500, 300], 1);
        let mut requests = Vec::new();
        atlas.take_requests(&mut requests);
        assert!(matches!(requests[..], [TextureRequest::Create { .. }]));

        let before = atlas.rect(first);
        let second = insert(&mut atlas, [400, 400], 2);
        assert_eq!(atlas.page(0).size(), [512, 1024]);
        assert_eq!(atlas.rect(first), before);
        check(&atlas, first, 1);
        check(&atlas, second, 2);

        requests.clear();
        atlas.take_requests(&mut requests);
        assert!(matches!(
            requests[..],
            [
                TextureRequest::Destroy { id: a },
                TextureRequest::Create { id: b, size: [512, 1024], .. }
            ] if a == b
        ));
        requests.clear();
        atlas.take_requests(&mut requests);
        assert!(requests.is_empty());
    }

    #[test]
    fn pages_are_added_at_the_limit_and_dropped_when_repacked() {
        let mut atlas = Atlas::new();
        atlas.set_max_texture_size(1500);
        assert_eq!(atlas.insert(1024, 10), None);
        assert_eq!(atlas.insert(0, 10), None);
        let ids: Vec<_> = (0..12)
            .map(|i| insert(&mut atlas, [400, 390 - i], i as u8 + 1))
            .collect();
        assert_eq!(atlas.page_count(), 3);
        for (i, &id) in ids.iter().enumerate() {
            check(&atlas, id, i as u8 + 1);
        }
        let mut requests = Vec::new();
        atlas.take_requests(&mut requests);

        assert!(!atlas.would_shrink(0));
        for &id in &ids[2..] {
            atlas.remove(id);
        }
        assert!(atlas.would_shrink(0));
        atlas.repack();
        assert_eq!(atlas.page_count(), 1);
        assert_eq!(
            (atlas.rect(ids[0]).rect.x, atlas.rect(ids[0]).rect.y),
            (0, 0)
        );
        check(&atlas, ids[0], 1);
        check(&atlas, ids[1], 2);

        requests.clear();
        atlas.take_requests(&mut requests);
        let destroyed = |id| {
            requests
                .iter()
                .any(|r| matches!(r, TextureRequest::Destroy { id: i } if *i == id))
        };
        assert!((0..3).all(|i| destroyed(TextureId::Managed(i))));
        assert_eq!(requests.len(), 4);
    }

    #[test]
    fn color_has_textures_of_its_own() {
        let mut atlas = Atlas::new();
        let coverage = insert(&mut atlas, [100, 100], 3);
        let color = atlas.insert_color(100, 100).unwrap();
        atlas.write_rows(color, |_, row| {
            assert_eq!(row.len(), 400);
            row.fill(7);
        });
        // Switching the format changes nothing about what is there.
        let lcd = atlas.insert(2, 1).unwrap();
        atlas.write_rows_per_channel(lcd, |_, row| row.copy_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]));
        for _ in 0..2 {
            assert_eq!(atlas.page_count(), 2);
            assert_eq!(atlas.page(0).format(), TextureFormat::Rgba8);
            assert_eq!(atlas.page(1).kind(), TextureKind::Color);
            check(&atlas, coverage, 3);
            check(&atlas, color, 7);
            let rect = atlas.rect(lcd).rect;
            assert_eq!(atlas.page(0).row(rect, 0), [1, 2, 3, 0, 4, 5, 6, 0]);
            atlas.repack();
        }
        // Coverage is still written as such.
        let coverage = insert(&mut atlas, [5, 5], 9);
        check(&atlas, coverage, 9);
        // Without anything in color, there is no page for it.
        atlas.remove(color);
        atlas.repack();
        assert_eq!(atlas.page_count(), 1);
    }

    #[test]
    #[should_panic(expected = "has been removed")]
    fn stale_ids_are_noticed() {
        let mut atlas = Atlas::new();
        let id = insert(&mut atlas, [4, 4], 1);
        atlas.remove(id);
        insert(&mut atlas, [4, 4], 1);
        atlas.rect(id);
    }
}
