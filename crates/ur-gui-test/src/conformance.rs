//! Checks that every renderer backend has to pass. They compare it with [`SoftwareRenderer`],
//! which defines what is right.

use std::sync::LazyLock;

use ur_gui::draw::{DrawData, DrawList, DrawShared, Painter, RendererCapabilities, Subpixels};
use ur_gui::math::Color;
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRect, TextureRequest};

use crate::{Image, Scene, SoftwareRenderer, Tolerance, check_same};

/// GPUs may round positions, texture coordinates and filter weights a little differently.
pub const TOLERANCE: Tolerance = Tolerance {
    channel: 3,
    pixels: 4,
};

/// A renderer backend together with a target to draw into.
pub trait TestRenderer {
    /// Names the backend, the graphics adapter and the options, for messages and files.
    fn name(&self) -> String;

    fn capabilities(&self) -> RendererCapabilities;

    /// Applies texture requests, at the latest when something is drawn.
    fn apply(&mut self, requests: &[TextureRequest]);

    /// Draws onto a target of the size that the data asks for, filled with `background`.
    fn render(&mut self, data: &DrawData, background: [u8; 4]) -> Image;
}

/// What the software renderer makes of it.
pub fn reference(requests: &[TextureRequest], data: &DrawData, background: [u8; 4]) -> Image {
    let mut renderer = SoftwareRenderer::new();
    for request in requests {
        renderer.apply(request);
    }
    let [width, height] = data.target_size();
    let mut image = Image::new(width, height, background);
    renderer.render(data, &mut image);
    image
}

/// Draws something at scale 1.
pub fn draw_data(
    shared: &mut DrawShared,
    size: [f32; 2],
    draw: impl Fn(&mut Painter<'_>),
) -> DrawData {
    let mut list = DrawList::new(shared, 1.0);
    draw(&mut Painter::new(&mut list, shared));
    let mut data = DrawData::default();
    data.begin([0.0, 0.0], size, 1.0);
    data.add_list(&mut list);
    data
}

/// Something to draw, and what it has to look like.
struct Case {
    name: String,
    requests: Vec<TextureRequest>,
    data: DrawData,
    background: [u8; 4],
    expected: Image,
}

impl Case {
    fn new(
        name: impl Into<String>,
        requests: Vec<TextureRequest>,
        data: DrawData,
        background: [u8; 4],
    ) -> Self {
        Self {
            name: name.into(),
            expected: reference(&requests, &data, background),
            requests,
            data,
            background,
        }
    }

    fn check(&self, renderer: &mut dyn TestRenderer) -> Result<(), String> {
        renderer.apply(&self.requests);
        let actual = renderer.render(&self.data, self.background);
        let destroy = |request: &TextureRequest| match request {
            TextureRequest::Create { id, .. } => Some(TextureRequest::Destroy { id: *id }),
            _ => None,
        };
        let destroy: Vec<_> = self.requests.iter().filter_map(destroy).collect();
        renderer.apply(&destroy);
        let name = format!("{} {}", renderer.name(), self.name);
        check_same(&name, &self.expected, &actual, TOLERANCE)
    }
}

/// Every [`Scene`] at every density.
///
/// # Panics
///
/// If one looks different.
pub fn scenes(renderer: &mut dyn TestRenderer) {
    static CASES: LazyLock<Vec<(Case, bool)>> = LazyLock::new(|| {
        let scenes = Scene::ALL
            .iter()
            .flat_map(|scene| Scene::DENSITIES.map(|density| (scene, density)));
        scenes
            .map(|(scene, (suffix, density))| {
                let (requests, data) = scene.build(density);
                let name = format!("{}@{suffix}", scene.name);
                let needs_dual_source = scene.subpixels != Subpixels::Unknown;
                let case = Case::new(name, requests, data, Scene::BACKGROUND);
                (case, needs_dual_source)
            })
            .collect()
    });
    let has_dual_source = renderer.capabilities().dual_source_blending;
    let failures: Vec<_> = CASES
        .iter()
        .filter(|(_, needs_dual_source)| has_dual_source || !needs_dual_source)
        .filter_map(|(case, _)| case.check(renderer).err())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Part of a larger space, at a fractional scale, on a target that is not opaque.
///
/// # Panics
///
/// If it looks different.
pub fn offset_viewport_and_transparent_target(renderer: &mut dyn TestRenderer) {
    static CASE: LazyLock<Case> = LazyLock::new(|| {
        let mut shared = DrawShared::new();
        let mut requests = Vec::new();
        shared.take_texture_requests(&mut requests);
        let mut list = DrawList::new(&shared, 1.25);
        let mut p = Painter::new(&mut list, &mut shared);
        p.circle([330.0, -170.0], 25.0)
            .fill(Color::rgba(1.0, 0.5, 0.2, 0.6));
        p.with_clip_rect(([310.4, -190.0], [350.0, -160.7]), |p| {
            p.rect(([300.0, -200.0], [400.0, -100.0]))
                .fill(Color::rgba(0.2, 0.5, 1.0, 0.5));
        });
        let mut data = DrawData::default();
        data.begin([300.0, -200.0], [61.0, 57.0], 1.25);
        data.add_list(&mut list);
        Case::new("offset", requests, data, [10, 0, 20, 40])
    });
    CASE.check(renderer).unwrap();
}

/// Coverage that differs between the channels, as LCD text has, and updates of a part of a
/// texture that overlap. Does nothing without dual-source blending.
///
/// # Panics
///
/// If it looks different.
pub fn coverage_per_channel_and_updates(renderer: &mut dyn TestRenderer) {
    static CASE: LazyLock<Case> = LazyLock::new(|| {
        let id = TextureId::Managed(40);
        let pixels: Vec<u8> = (0..16 * 16 * 4).map(|i| (i * 37 % 256) as u8).collect();
        let mut shared = DrawShared::new();
        let mut requests = Vec::new();
        shared.take_texture_requests(&mut requests);
        requests.push(TextureRequest::Create {
            id,
            size: [16, 16],
            format: TextureFormat::Rgba8,
            kind: TextureKind::Coverage,
            pixels: pixels.into(),
        });
        // Narrower than the alignment that some APIs need for copies.
        let mut update = |[x, y, width, height]: [u32; 4], texel: [u8; 4]| {
            requests.push(TextureRequest::Update {
                id,
                rect: TextureRect {
                    x,
                    y,
                    width,
                    height,
                },
                pixels: texel.repeat((width * height) as usize).into(),
            });
        };
        update([3, 5, 7, 4], [255, 0, 128, 9]);
        update([8, 6, 5, 5], [0, 200, 60, 90]);
        update([0, 0, 1, 1], [255, 255, 0, 0]);
        let data = draw_data(&mut shared, [48.0, 48.0], |p| {
            p.image(id, ([8.0, 8.0], [40.0, 40.0]))
                .tint(Color::rgba(1.0, 0.8, 0.3, 0.9))
                .draw();
        });
        Case::new("channels", requests, data, Scene::BACKGROUND)
    });
    if renderer.capabilities().dual_source_blending {
        CASE.check(renderer).unwrap();
    }
}
