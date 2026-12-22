//! Textures as the core sees them: identifiers, pixels it owns, and the requests that keep a
//! renderer's copy up to date.
//!
//! Ported from `imgui_draw.cpp`, "ImTextureData". Upstream shares one mutable struct with
//! the backend, which writes its status and handle back into it. Here the core only emits
//! requests, so they can cross threads and nothing has to be reported back.

use std::sync::Arc;

/// Identifies a texture in draw commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureId {
    /// A texture the core owns and describes through [`TextureRequest`]s.
    Managed(u32),
    /// A texture the application registered with the renderer, which chose the number.
    User(u64),
}

/// How the texels are stored. Both are linear 8-bit formats without sRGB conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    /// One byte per texel, read as equal red, green and blue.
    R8,
    /// Four bytes per texel: red, green, blue, alpha.
    Rgba8,
}

impl TextureFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::R8 => 1,
            Self::Rgba8 => 4,
        }
    }
}

/// What the texels mean, which decides how they are blended (`docs/rendering.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureKind {
    /// How much of each pixel, and with LCD text each color channel, is covered.
    Coverage,
    /// Premultiplied color.
    Color,
}

/// A rectangle of texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Something a renderer has to do before it draws the frame.
///
/// The order matters: a texture that changes its size is destroyed and created again with the
/// same ID.
#[derive(Clone, Debug)]
pub enum TextureRequest {
    /// Create a texture. `pixels` holds tightly packed rows, top to bottom.
    Create {
        id: TextureId,
        size: [u32; 2],
        format: TextureFormat,
        kind: TextureKind,
        pixels: Arc<[u8]>,
    },
    /// Replace a rectangle of an existing texture, in the format it was created with.
    Update {
        id: TextureId,
        rect: TextureRect,
        pixels: Arc<[u8]>,
    },
    /// Free a texture. No command of this frame uses it, unless it is created again.
    Destroy { id: TextureId },
}

impl TextureRequest {
    /// How much has to be sent to the graphics card.
    pub(crate) fn byte_count(&self) -> usize {
        match self {
            Self::Create { pixels, .. } | Self::Update { pixels, .. } => pixels.len(),
            Self::Destroy { .. } => 0,
        }
    }
}

/// A texture whose pixels the core owns.
#[derive(Clone, Debug)]
pub struct TextureData {
    id: TextureId,
    size: [u32; 2],
    format: TextureFormat,
    kind: TextureKind,
    pixels: Vec<u8>,
    status: Status,
    updates: Vec<TextureRect>,
}

/// What the renderer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Nothing,
    /// A texture with this ID that has to be replaced.
    Outdated,
    /// This texture, except for the queued updates.
    Created,
}

impl TextureData {
    /// A texture filled with zeros.
    pub fn new(id: TextureId, size: [u32; 2], format: TextureFormat, kind: TextureKind) -> Self {
        let len = size[0] as usize * size[1] as usize * format.bytes_per_pixel();
        Self {
            id,
            size,
            format,
            kind,
            pixels: vec![0; len],
            status: Status::Nothing,
            updates: Vec::new(),
        }
    }

    pub fn id(&self) -> TextureId {
        self.id
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn format(&self) -> TextureFormat {
        self.format
    }

    pub fn kind(&self) -> TextureKind {
        self.kind
    }

    /// All texels as tightly packed rows, top to bottom.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Fills a rectangle row by row and queues it for upload. `write` receives the row's
    /// number within the rectangle and its bytes.
    ///
    /// # Panics
    ///
    /// If the rectangle does not fit into the texture.
    pub fn write_rows(&mut self, rect: TextureRect, mut write: impl FnMut(u32, &mut [u8])) {
        assert!(
            rect.x + rect.width <= self.size[0] && rect.y + rect.height <= self.size[1],
            "{rect:?} is outside a texture of size {:?}",
            self.size
        );
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        for row in 0..rect.height {
            let range = self.row_range(rect, row);
            write(row, &mut self.pixels[range]);
        }
        // Before creation there is nothing to update: `Create` carries every pixel.
        if self.status == Status::Created {
            self.updates.push(rect);
        }
    }

    /// One row of a rectangle.
    pub(crate) fn row(&self, rect: TextureRect, row: u32) -> &[u8] {
        &self.pixels[self.row_range(rect, row)]
    }

    /// Adds empty space on the right and at the bottom.
    pub(crate) fn grow(&mut self, size: [u32; 2]) {
        debug_assert!(size[0] >= self.size[0] && size[1] >= self.size[1]);
        let bpp = self.format.bytes_per_pixel();
        let (old_len, new_len) = (self.size[0] as usize * bpp, size[0] as usize * bpp);
        if old_len == new_len {
            self.pixels.resize(new_len * size[1] as usize, 0);
        } else {
            let mut pixels = vec![0; new_len * size[1] as usize];
            let rows = pixels.chunks_exact_mut(new_len);
            for (new, old) in rows.zip(self.pixels.chunks_exact(old_len)) {
                new[..old_len].copy_from_slice(old);
            }
            self.pixels = pixels;
        }
        self.size = size;
        self.outdate();
    }

    /// Makes room for coverage that differs between the color channels. What is there stays the
    /// same.
    pub(crate) fn expand_to_rgba(&mut self) {
        debug_assert_eq!(self.format, TextureFormat::R8);
        self.format = TextureFormat::Rgba8;
        self.pixels = self.pixels.iter().flat_map(|&texel| [texel; 4]).collect();
        self.outdate();
    }

    /// Whether the renderer has a texture with this ID.
    pub(crate) fn is_created(&self) -> bool {
        self.status != Status::Nothing
    }

    /// Replaces a texture with the same ID that the renderer may have.
    pub(crate) fn take_place_of(&mut self, old: &Self) {
        debug_assert_eq!(self.id, old.id);
        self.status = old.status;
        self.outdate();
    }

    fn outdate(&mut self) {
        self.updates.clear();
        if self.status == Status::Created {
            self.status = Status::Outdated;
        }
    }

    /// Appends what the renderer has to do to catch up with this texture.
    pub fn take_requests(&mut self, out: &mut Vec<TextureRequest>) {
        if self.status != Status::Created {
            if self.status == Status::Outdated {
                out.push(TextureRequest::Destroy { id: self.id });
            }
            self.status = Status::Created;
            out.push(TextureRequest::Create {
                id: self.id,
                size: self.size,
                format: self.format,
                kind: self.kind,
                pixels: self.pixels.as_slice().into(),
            });
            return;
        }
        let mut updates = std::mem::take(&mut self.updates);
        for rect in updates.drain(..) {
            let len = rect.width as usize * self.format.bytes_per_pixel() * rect.height as usize;
            let mut pixels = Vec::with_capacity(len);
            for row in 0..rect.height {
                pixels.extend_from_slice(self.row(rect, row));
            }
            out.push(TextureRequest::Update {
                id: self.id,
                rect,
                pixels: pixels.into(),
            });
        }
        self.updates = updates;
    }

    fn row_range(&self, rect: TextureRect, row: u32) -> std::ops::Range<usize> {
        let bpp = self.format.bytes_per_pixel();
        let start = ((rect.y + row) as usize * self.size[0] as usize + rect.x as usize) * bpp;
        start..start + rect.width as usize * bpp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_create_once_then_update() {
        let id = TextureId::Managed(3);
        let mut texture = TextureData::new(id, [4, 3], TextureFormat::R8, TextureKind::Coverage);
        let mut requests = Vec::new();

        // Writes before creation travel with the texture.
        let rect = TextureRect {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        };
        texture.write_rows(rect, |row, bytes| bytes.fill(row as u8 + 1));
        texture.take_requests(&mut requests);
        assert!(
            matches!(&requests[..], [TextureRequest::Create { pixels, .. }]
            if **pixels == [0, 0, 0, 0, 0, 1, 1, 0, 0, 2, 2, 0])
        );

        requests.clear();
        texture.take_requests(&mut requests);
        assert!(requests.is_empty());

        texture.write_rows(rect, |row, bytes| bytes.copy_from_slice(&[row as u8, 9]));
        texture.take_requests(&mut requests);
        assert!(
            matches!(&requests[..], [TextureRequest::Update { rect: r, pixels, .. }]
            if *r == rect && **pixels == [0, 9, 1, 9])
        );
    }
}
