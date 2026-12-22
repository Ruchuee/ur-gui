use std::any::Any;
use std::sync::Arc;

use super::data::ListOwner;
use super::splitter::Splitter;
use super::{DrawBuffers, DrawFlags, DrawShared};
use crate::math::round::round;
use crate::math::{Rect, Vec2, vec2};
use crate::text::GlyphQuad;
use crate::texture::TextureId;

/// Vertices one index can tell apart.
pub(super) const MAX_VERTICES_PER_CMD: usize = 1 << 16;

/// A vertex as renderers consume it: 20 bytes, without padding. With the feature `bytemuck` a
/// slice of them can be cast to bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "bytemuck", derive(bytemuck::Pod, bytemuck::Zeroable))]
pub struct Vertex {
    /// In logical pixels.
    pub pos: Vec2,
    /// Where to sample the texture. For textures of ur-gui
    /// ([`TextureId::Managed`]) this is in texels, and negated for text; for those of the
    /// application, `(1, 1)` is the lower-right corner. The shader takes care of both.
    pub uv: Vec2,
    /// Red, green, blue and straight alpha.
    pub color: [u8; 4],
}

/// Something other than triangles, at a point in the drawing order.
#[derive(Clone, Debug)]
pub enum DrawCallback {
    /// Run code of the application. Each renderer defines the type it expects in here,
    /// normally a closure that receives the renderer's own objects, and ignores others.
    Custom(Arc<dyn Any + Send + Sync>),
    /// Set the renderer's own state again, after a callback has changed it.
    ResetRenderState,
}

/// One draw call: a range of indices drawn with one texture and one clip rectangle.
#[derive(Clone, Debug)]
pub struct DrawCmd {
    /// In logical pixels. [`DrawData::scissor`](super::DrawData::scissor) converts it.
    pub clip_rect: Rect,
    pub texture: TextureId,
    /// Added to every index, which lets a list exceed the 65536 vertices that 16-bit indices
    /// can address.
    pub base_vertex: u32,
    pub first_index: u32,
    /// A multiple of 3.
    pub index_count: u32,
    /// When set, there is nothing to draw but this to do.
    pub callback: Option<DrawCallback>,
}

impl DrawCmd {
    pub(super) fn header(&self) -> CmdHeader {
        CmdHeader {
            clip_rect: self.clip_rect,
            texture: self.texture,
            base_vertex: self.base_vertex,
        }
    }

    pub(super) fn set_header(&mut self, header: CmdHeader) {
        self.clip_rect = header.clip_rect;
        self.texture = header.texture;
        self.base_vertex = header.base_vertex;
    }

    /// Whether the geometry of `next` can be added to this command.
    pub(super) fn can_merge(&self, next: CmdHeader) -> bool {
        self.callback.is_none() && self.header() == next
    }
}

/// The state that decides whether geometry can share a command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CmdHeader {
    pub clip_rect: Rect,
    pub texture: TextureId,
    pub base_vertex: u32,
}

/// For what has colors of its own, of which only the opacity can be changed.
pub(super) fn untinted([_, _, _, alpha]: [u8; 4]) -> [u8; 4] {
    [255, 255, 255, alpha]
}

/// Geometry under construction. Draw into it with a [`Painter`](super::Painter), and pass it
/// to [`DrawData::add_list`](super::DrawData::add_list) when it is complete.
///
/// Ported from `ImDrawList`. Upstream's list also has the drawing functions, which reach the
/// shared data through a pointer.
#[derive(Debug)]
pub struct DrawList {
    /// There is always a last command that is not a callback. It covers the indices from its
    /// `first_index` to the end of the buffer; its `index_count` is only written by
    /// [`sync`](Self::sync).
    pub(super) buffers: DrawBuffers,
    /// The state new geometry is drawn with.
    pub(super) header: CmdHeader,
    pub(super) flags: DrawFlags,
    /// Physical pixels per logical pixel.
    pub(super) density: f32,
    /// The size of a physical pixel in logical pixels: the width of antialiased edges.
    pub(super) fringe: f32,
    /// See [`DrawShared::set_subpixels`].
    pub(super) has_stripes: bool,
    /// What is being drawn will be moved off the pixel grid afterwards.
    pub(super) transformed: bool,
    /// What is being drawn will be moved afterwards, so its place does not tell whether it can
    /// be seen.
    pub(super) in_transform: bool,
    pub(super) path: Vec<Vec2>,
    /// Splitters not in use. More than one only when channels are nested.
    pub(super) splitters: Vec<Splitter>,
}

impl DrawList {
    /// An empty list. `density` is the number of physical pixels per logical pixel.
    pub fn new(shared: &DrawShared, density: f32) -> Self {
        let mut list = Self {
            buffers: DrawBuffers::default(),
            header: CmdHeader {
                clip_rect: shared.full_clip_rect,
                texture: shared.shape_texture(),
                base_vertex: 0,
            },
            flags: shared.initial_flags,
            density: 1.0,
            fringe: 1.0,
            has_stripes: false,
            transformed: false,
            in_transform: false,
            path: Vec::new(),
            splitters: Vec::new(),
        };
        list.reset(shared, density);
        list
    }

    /// Empties the list for a new frame, keeping its memory.
    ///
    /// # Panics
    ///
    /// Unless `density` is positive.
    pub fn reset(&mut self, shared: &DrawShared, density: f32) {
        assert!(density > 0.0, "the pixel density must be positive");
        self.density = density;
        self.fringe = 1.0 / density;
        self.flags = shared.initial_flags;
        self.has_stripes = shared.has_stripes;
        self.header.clip_rect = shared.full_clip_rect;
        self.header.texture = shared.shape_texture();
        self.transformed = false;
        self.in_transform = false;
        self.path.clear();
        self.clear_buffers();
    }

    pub(super) fn clear_buffers(&mut self) {
        self.buffers.clear();
        self.header.base_vertex = 0;
        self.push_cmd();
    }

    /// Says whose it is. The buffers change, so this has to be repeated after each
    /// [`reset`](Self::reset).
    pub(crate) fn set_owner(&mut self, owner: ListOwner) {
        self.buffers.owner = owner;
    }

    /// Frees all memory that is only kept to be used again.
    pub(crate) fn compact(&mut self) {
        self.buffers = DrawBuffers::default();
        self.path = Vec::new();
        self.splitters = Vec::new();
        self.clear_buffers();
    }

    /// Whether nothing has been drawn.
    pub fn is_empty(&self) -> bool {
        self.buffers.indices.is_empty() && self.buffers.commands.len() <= 1
    }

    /// Starts a new command.
    pub(super) fn push_cmd(&mut self) {
        self.sync();
        self.buffers.commands.push(DrawCmd {
            clip_rect: self.header.clip_rect,
            texture: self.header.texture,
            base_vertex: self.header.base_vertex,
            first_index: self.buffers.indices.len() as u32,
            index_count: 0,
            callback: None,
        });
    }

    /// Writes the last command's `index_count`.
    pub(super) fn sync(&mut self) {
        if let Some(cmd) = self.buffers.commands.last_mut() {
            cmd.index_count = self.buffers.indices.len() as u32 - cmd.first_index;
        }
    }

    /// Makes the last command fit the current header after a change to it.
    ///
    /// Drawing functions never check whether they can use the last command, because there
    /// always is one that fits. The cost of finding out whether it takes a new one is paid
    /// here, which is called far less often.
    pub(super) fn on_changed_header(&mut self) {
        self.sync();
        let header = self.header;
        let Some((last, before)) = self.buffers.commands.split_last_mut() else {
            self.push_cmd();
            return;
        };
        if last.index_count != 0 {
            if last.header() != header {
                self.push_cmd();
            }
        } else if before
            .last()
            .is_some_and(|previous| previous.can_merge(header))
        {
            // Back to what the command before was using, so continue that one.
            self.buffers.commands.pop();
        } else {
            last.set_header(header);
        }
    }

    pub(super) fn add_callback(&mut self, callback: DrawCallback) {
        self.sync();
        if self
            .buffers
            .commands
            .last()
            .is_none_or(|cmd| cmd.index_count != 0)
        {
            self.push_cmd();
        }
        if let Some(cmd) = self.buffers.commands.last_mut() {
            cmd.callback = Some(callback);
        }
        self.push_cmd();
    }

    /// Removes the command that was only kept ready for more geometry.
    pub(super) fn pop_unused_cmd(&mut self) {
        self.sync();
        while self
            .buffers
            .commands
            .last()
            .is_some_and(|cmd| cmd.index_count == 0 && cmd.callback.is_none())
        {
            self.buffers.commands.pop();
        }
    }

    pub(crate) fn set_clip_rect(&mut self, rect: Rect) {
        self.header.clip_rect = rect;
        self.on_changed_header();
    }

    /// The same, if the current channel is changed right after it. That adjusts the last command,
    /// which this does not.
    #[inline]
    pub(crate) fn set_clip_rect_before_channel(&mut self, rect: Rect) {
        self.header.clip_rect = rect;
    }

    pub(super) fn set_texture(&mut self, texture: TextureId) {
        self.header.texture = texture;
        self.on_changed_header();
    }

    /// Makes room for a primitive and returns the index of its first vertex. Must be called
    /// before each primitive: this is where a command is ended when it runs out of indices.
    /// The counts are upper bounds.
    #[inline]
    pub(super) fn reserve(&mut self, indices: usize, vertices: usize) -> u32 {
        let next = self.buffers.vertices.len();
        if next - self.header.base_vertex as usize + vertices > MAX_VERTICES_PER_CMD {
            debug_assert!(
                vertices <= MAX_VERTICES_PER_CMD,
                "a single shape needs {vertices} vertices, more than {MAX_VERTICES_PER_CMD}; \
                 split it up"
            );
            self.start_base_vertex();
        }
        self.buffers.indices.reserve(indices);
        self.buffers.vertices.reserve(vertices);
        self.next_index()
    }

    /// Counts indices from the next vertex on.
    pub(super) fn start_base_vertex(&mut self) {
        self.header.base_vertex = self.buffers.vertices.len() as u32;
        self.on_changed_header();
    }

    /// The index the next vertex will have.
    #[inline]
    pub(super) fn next_index(&self) -> u32 {
        self.buffers.vertices.len() as u32 - self.header.base_vertex
    }

    /// The vertex with the given index in the current command.
    #[inline]
    pub(super) fn vertex_mut(&mut self, index: u32) -> &mut Vertex {
        &mut self.buffers.vertices[(self.header.base_vertex + index) as usize]
    }

    #[inline]
    pub(super) fn vertex(&mut self, pos: Vec2, uv: Vec2, color: [u8; 4]) {
        self.buffers.vertices.push(Vertex { pos, uv, color });
    }

    #[inline]
    pub(super) fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.buffers
            .indices
            .extend_from_slice(&[a as u16, b as u16, c as u16]);
    }

    /// The two triangles of a quad whose corners are given in order.
    #[inline]
    pub(super) fn quad_indices(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.buffers
            .indices
            .extend_from_slice(&[a, b, c, a, c, d].map(|i| i as u16));
    }

    /// An axis-aligned rectangle with one texture coordinate.
    pub(super) fn prim_rect(&mut self, rect: Rect, uv: Vec2, color: [u8; 4]) {
        self.prim_quad(rect.corners(), [uv; 4], color);
    }

    #[inline]
    pub(super) fn prim_rect_uv(&mut self, rect: Rect, uv: Rect, color: [u8; 4]) {
        self.prim_quad(rect.corners(), uv.corners(), color);
    }

    #[inline]
    pub(super) fn prim_quad(&mut self, points: [Vec2; 4], uvs: [Vec2; 4], color: [u8; 4]) {
        let base = self.reserve(6, 4);
        self.quad_indices(base, base + 1, base + 2, base + 3);
        for (i, vertex) in self.new_vertices(4).iter_mut().enumerate() {
            *vertex = Vertex {
                pos: points[i],
                uv: uvs[i],
                color,
            };
        }
    }

    /// Adds as many vertices, to be written right after. Adding them one by one checks for each
    /// whether there is room, and an array of them would have to be copied from the stack, which the
    /// processor can only do once everything has been written there.
    #[inline]
    pub(super) fn new_vertices(&mut self, count: usize) -> &mut [Vertex] {
        let start = self.buffers.vertices.len();
        self.buffers
            .vertices
            .resize(start + count, Vertex::default());
        &mut self.buffers.vertices[start..]
    }

    /// The same for the indices of quads, which are two triangles each.
    #[inline]
    pub(super) fn new_quad_indices(&mut self, count: usize) -> &mut [[u16; 6]] {
        let start = self.buffers.indices.len();
        self.buffers.indices.resize(start + count * 6, 0);
        self.buffers.indices[start..].as_chunks_mut().0
    }

    /// Text from the current texture, with four vertices for each glyph. There are no more of them than
    /// one command can have. `offset` is in logical pixels, as the vertices are.
    #[inline]
    pub(super) fn prim_simple_text(&mut self, vertices: &[Vertex], offset: Vec2, color: [u8; 4]) {
        let count = vertices.len() / 4;
        let base = self.reserve(count * 6, count * 4);
        for (i, place) in self.new_quad_indices(count).iter_mut().enumerate() {
            let base = (base as usize + i * 4) as u16;
            *place = [base, base + 1, base + 2, base, base + 2, base + 3];
        }
        let vertices = vertices.iter().map(|vertex| Vertex {
            pos: vertex.pos + offset,
            uv: vertex.uv,
            color,
        });
        self.buffers.vertices.extend(vertices);
    }

    /// Glyphs, with four vertices for each of them. `offset` is in logical pixels, as the vertices are.
    pub(super) fn prim_glyphs(
        &mut self,
        quads: &[GlyphQuad],
        vertices: &[Vertex],
        offset: Vec2,
        color: [u8; 4],
    ) {
        let mut vertices = vertices;
        for quads in quads.chunk_by(|a, b| a.texture == b.texture) {
            if quads[0].texture != self.header.texture {
                self.set_texture(quads[0].texture);
            }
            let color = if quads[0].is_color {
                untinted(color)
            } else {
                color
            };
            let own;
            (own, vertices) = vertices.split_at(quads.len() * 4);
            // All at once, because most of what is drawn is text.
            for vertices in own.chunks(MAX_VERTICES_PER_CMD) {
                self.prim_simple_text(vertices, offset, color);
            }
        }
    }

    /// Makes everything smaller around a point, and more transparent.
    pub(crate) fn scale_and_fade(&mut self, origin: Vec2, scale: f32, alpha: f32) {
        let move_point = |p: Vec2| origin + (p - origin) * scale;
        for vertex in &mut self.buffers.vertices {
            vertex.pos = move_point(vertex.pos);
            vertex.color[3] = (f32::from(vertex.color[3]) * alpha + 0.5) as u8;
        }
        for cmd in &mut self.buffers.commands {
            cmd.clip_rect = Rect {
                min: move_point(cmd.clip_rect.min),
                max: move_point(cmd.clip_rect.max),
            };
        }
    }

    /// Whether coordinates or lengths are whole numbers of physical pixels.
    ///
    /// Upstream compares logical pixels and only for whole-number scales. Checking the
    /// physical value keeps the cheap and sharp code paths available at any scale. The
    /// tolerance covers the rounding error of coordinates that were snapped to the grid.
    #[inline]
    pub(super) fn is_aligned<const N: usize>(&self, values: [f32; N]) -> bool {
        // All of them, as nearly always all are. Giving up at the first would take a branch for each.
        let is_aligned = values.map(|v| {
            let physical = v * self.density;
            (physical - round(physical)).abs() < 1.0 / 256.0
        });
        !self.transformed && !is_aligned.contains(&false)
    }

    /// A rectangle's position in physical pixels is all whole numbers.
    #[inline]
    pub(super) fn is_rect_aligned(&self, rect: Rect) -> bool {
        self.is_aligned([rect.min.x, rect.min.y, rect.max.x, rect.max.y])
    }

    /// Whether a radius is large enough to make a difference.
    #[inline]
    pub(super) fn has_rounding(&self, radius: f32) -> bool {
        radius >= 0.25 * self.fringe
    }

    /// Moves the UVs of the vertices in `range` so that `rect` shows the part `uv` of the
    /// texture.
    ///
    /// Ported from `ShadeVertsLinearUV`.
    pub(super) fn shade_uv(&mut self, range: std::ops::Range<usize>, rect: Rect, uv: Rect) {
        let (size, uv_size) = (rect.size(), uv.size());
        let scale = vec2(
            if size.x != 0.0 {
                uv_size.x / size.x
            } else {
                0.0
            },
            if size.y != 0.0 {
                uv_size.y / size.y
            } else {
                0.0
            },
        );
        // Not simply `uv`: flipped images have them swapped.
        let (min, max) = (uv.min.min(uv.max), uv.min.max(uv.max));
        for vertex in &mut self.buffers.vertices[range] {
            vertex.uv = (uv.min + (vertex.pos - rect.min) * scale).clamp(min, max);
        }
    }
}
