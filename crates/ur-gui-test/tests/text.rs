//! What text does beyond how it looks, which the scenes in `draw.rs` check.

use ur_gui::draw::{DrawData, DrawList, DrawShared, Painter, TextGamma};
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::text::{Font, FontError, FontId, Fonts, Hinting};
use ur_gui::texture::TextureRequest;
use ur_gui_test::fonts::{DEJAVU, HEROS, INTER, load_fonts};
use ur_gui_test::{Image, SoftwareRenderer};

const SIZE: [f32; 2] = [400.0, 300.0];

struct Ui {
    shared: DrawShared,
    list: DrawList,
    data: DrawData,
    renderer: SoftwareRenderer,
}

impl Ui {
    fn new() -> Self {
        let mut shared = DrawShared::new();
        load_fonts(shared.fonts_mut());
        shared.set_full_clip_rect(Rect::from_min_size([0.0, 0.0], SIZE));
        Self {
            list: DrawList::new(&shared, 1.0),
            shared,
            data: DrawData::default(),
            renderer: SoftwareRenderer::new(),
        }
    }

    /// Returns the image and what had to be done to the textures.
    fn frame(&mut self, draw: impl FnOnce(&mut Painter<'_>)) -> (Image, Vec<TextureRequest>) {
        self.shared.begin_frame();
        self.list.reset(&self.shared, 1.0);
        draw(&mut Painter::new(&mut self.list, &mut self.shared));
        self.data.begin([0.0, 0.0], SIZE, 1.0);
        self.data.add_list(&mut self.list);
        let mut requests = Vec::new();
        self.shared.take_texture_requests(&mut requests);
        requests.iter().for_each(|r| self.renderer.apply(r));
        let mut image = Image::new(SIZE[0] as u32, SIZE[1] as u32, [0, 0, 0, 255]);
        self.renderer.render(&self.data, &mut image);
        (image, requests)
    }

    fn measure(&mut self, text: &str, wrap_width: f32) -> Vec2 {
        Painter::new(&mut self.list, &mut self.shared)
            .text([0.0, 0.0], text)
            .wrap_width(wrap_width)
            .measure()
    }
}

/// Text in enough sizes for the atlas to grow several times, with shapes in between.
fn many_sizes(p: &mut Painter<'_>) {
    for i in 0..24 {
        let y = i as f32 * 12.0;
        p.rect(([0.0, y], [390.0, y + 8.0]))
            .rounding(3.0)
            .fill(Color::hex(0x204060));
        p.text([4.0, y], "Sphinx of black quartz, judge my vow")
            .size(10.0 + i as f32 * 2.5)
            .fill(Color::WHITE);
    }
}

#[test]
fn drawing_is_not_disturbed_by_a_growing_atlas() {
    let mut ui = Ui::new();
    let before = ui.shared.atlas().page(0).size();
    let (first, _) = ui.frame(many_sizes);
    assert_ne!(ui.shared.atlas().page(0).size(), before);
    // It is large enough now, and everything is there.
    let (second, requests) = ui.frame(many_sizes);
    assert!(first == second);
    assert!(requests.is_empty(), "{} requests", requests.len());
}

#[test]
fn sizes_no_longer_in_use_make_room() {
    let title = |p: &mut Painter<'_>| p.text([4.0, 4.0], "Title").fill(Color::WHITE);
    let (expected, _) = Ui::new().frame(title);
    let mut ui = Ui::new();
    let mut largest = 0;
    let mut repacked = false;
    for i in 0..300 {
        let (_, requests) = ui.frame(|p| {
            title(p);
            p.text([4.0, 100.0], "Growing all the time")
                .size(12.0 + i as f32 * 0.1)
                .fill(Color::WHITE);
        });
        let destroyed = requests
            .iter()
            .any(|r| matches!(r, TextureRequest::Destroy { .. }));
        repacked |= destroyed && i > 0;
        let [width, height] = ui.shared.atlas().page(0).size();
        largest = largest.max(width * height);
    }
    assert!(repacked);
    assert_eq!(ui.shared.atlas().page_count(), 1);
    assert!(largest <= 1024 * 512, "the atlas grew to {largest} texels");
    // What was in use all along may have moved, but looks the same.
    assert!(ui.frame(title).0 == expected);
}

#[test]
fn new_glyphs_are_uploaded_one_by_one() {
    let mut ui = Ui::new();
    ui.frame(|p| p.text([4.0, 4.0], "ab").fill(Color::WHITE));
    let (_, requests) = ui.frame(|p| p.text([4.0, 4.0], "abc").fill(Color::WHITE));
    match &requests[..] {
        [TextureRequest::Update { rect, .. }] => assert!(rect.width < 12 && rect.height < 12),
        _ => panic!("{requests:?}"),
    }
}

#[test]
fn text_out_of_sight_costs_nothing() {
    let mut ui = Ui::new();
    let text = "A line of a log\n".repeat(10_000);
    let (_, _) = ui.frame(|p| p.text([4.0, -80_000.0], &text).fill(Color::WHITE));
    let vertices = ui.data.total_vertices();
    // 11 letters of 4 vertices on the lines that fit, and one or two more at each end.
    assert!((700..1000).contains(&vertices), "{vertices} vertices");
    ui.frame(|p| p.text([4.0, 400.0], &text).fill(Color::WHITE));
    assert_eq!(ui.data.total_vertices(), 0);
}

#[test]
fn sizes_and_metrics() {
    let mut ui = Ui::new();
    let fonts = ui.shared.fonts_mut();
    // 0.96875 and 0.2412 em.
    let metrics = fonts.metrics(FontId::DEFAULT, 14.0, 1.0);
    assert_eq!((metrics.ascent, metrics.descent), (14.0, 3.0));
    assert_eq!(metrics.line_height, 17.0);
    // Whole physical pixels, whatever the density.
    let metrics = fonts.metrics(FontId::DEFAULT, 14.0, 1.5);
    assert_eq!(metrics.line_height * 1.5, 25.0);

    let line = ui.measure("Text", f32::MAX);
    assert_eq!(line.y, 17.0);
    assert_eq!(ui.measure("", f32::MAX), vec2(0.0, 17.0));
    assert_eq!(ui.measure("Text\n", f32::MAX), line);
    assert_eq!(ui.measure("Text\nText", f32::MAX), vec2(line.x, 34.0));
    assert_eq!(ui.measure("Text\n\n\nText", f32::MAX).y, 4.0 * 17.0);
    assert_eq!(
        ui.measure("\tText", f32::MAX),
        ui.measure("    Text", f32::MAX)
    );
    // Broken after the first word; the blanks do not count.
    let wrapped = ui.measure("Text  Text   ", line.x + 1.0);
    assert_eq!(wrapped, vec2(line.x, 34.0));
}

#[test]
fn advances() {
    let mut fonts = [
        Font::new([DEJAVU]),
        Font::new([DEJAVU]).round_advances(true),
        Font::new([DEJAVU]).hinting(Hinting::Full),
    ]
    .into_iter();
    let mut ui = Ui::new();
    let mut width = |font| {
        let mut p = Painter::new(&mut ui.list, &mut ui.shared);
        let id = p.fonts().add(font);
        // 0.6338 em each, or 8 15/64 pixels.
        let text = "n".repeat(100);
        p.text([0.0, 0.0], &text).font(id).size(13.0).measure().x
    };
    assert_eq!(fonts.next().map(&mut width), Some(824.0));
    assert_eq!(fonts.next().map(&mut width), Some(800.0));
    let hinted = fonts.next().map(&mut width);
    assert!(hinted == Some(800.0) || hinted == Some(900.0), "{hinted:?}");
}

#[test]
fn families_are_tried_in_order() {
    let mut fonts = Fonts::new();
    load_fonts(&mut fonts);
    let inter = fonts.add(Font::new([INTER]));
    let both = fonts.add(Font::new([INTER]).or(DEJAVU));
    assert!(fonts.has_glyph(inter, 'a'));
    assert!(!fonts.has_glyph(inter, '\u{2713}'));
    assert!(fonts.has_glyph(both, '\u{2713}'));
    assert!(!fonts.has_glyph(both, '\u{4e00}'));
    // The other way around the metrics are different.
    let reversed = fonts.add(Font::new([DEJAVU, INTER]));
    assert_ne!(
        fonts.metrics(both, 40.0, 1.0),
        fonts.metrics(reversed, 40.0, 1.0)
    );
}

#[test]
fn fonts_can_be_loaded_after_they_are_used() {
    let mut fonts = Fonts::new();
    let data = include_bytes!("../fonts/Inter.ttf");
    fonts.load(data).unwrap();
    let font = fonts.add(Font::new([INTER, DEJAVU]));
    assert!(fonts.has_glyph(font, 'a'));
    load_fonts(&mut fonts);
    assert!(fonts.has_glyph(font, 'a'));
}

#[test]
fn unusable_data_is_reported() {
    let mut fonts = Fonts::new();
    assert!(matches!(fonts.load(b"not a font"), Err(FontError::NoFont)));
    assert!(matches!(fonts.load(Vec::new()), Err(FontError::NoFont)));
    let error = fonts.load_file("does/not/exist.ttf").unwrap_err();
    assert!(matches!(error, FontError::Io(_)));
    // A file that ends too early.
    let data = include_bytes!("../fonts/DejaVuSans.ttf");
    if let Ok(families) = fonts.load(&data[..data.len() / 2]) {
        let font = fonts.add(Font::new(families));
        fonts.has_glyph(font, 'a');
        fonts.metrics(font, 14.0, 1.0);
    }
}

#[test]
fn rectangles_of_the_application() {
    let mut ui = Ui::new();
    let icon = ui.shared.atlas_mut().insert(8, 8).unwrap();
    ui.shared.atlas_mut().write_rows(icon, |row, texels| {
        texels.fill(if row < 4 { 255 } else { 0 })
    });
    let (image, _) = ui.frame(|p| {
        p.atlas_image(icon, ([10.0, 10.0], [18.0, 18.0]))
            .tint(Color::rgb(1.0, 0.0, 0.0))
            .draw();
    });
    assert_eq!(image.get(12, 12), [255, 0, 0, 255]);
    assert_eq!(image.get(12, 15), [0, 0, 0, 255]);
    assert_eq!(ui.data.lists()[0].commands.len(), 1);
}

#[test]
fn everything_can_be_sent_to_another_thread() {
    fn check<T: Send>(_: &T) {}
    let ui = Ui::new();
    check(&ui.shared);
    check(&ui.list);
    check(&ui.data);
}

/// The same glyph at each position within a pixel is the same shape, only moved: it has all of
/// its ink, further to the right by that much.
#[test]
fn glyphs_are_whole_at_every_subpixel_position() {
    for family in [INTER, DEJAVU, HEROS] {
        for size in [9.0, 11.0, 14.0, 21.5] {
            for letter in ["k", "p", "l", "o", "W", "j"] {
                let mut ui = Ui::new();
                let font = ui.shared.fonts_mut().add(Font::new([family]));
                // The total coverage and its center, without gamma correction.
                ui.data.text_gamma = TextGamma::OFF;
                let mut ink = |x: f32| {
                    let (image, _) = ui.frame(|p| {
                        p.text([x, 10.0], letter)
                            .font(font)
                            .size(size)
                            .fill(Color::WHITE);
                    });
                    let (mut total, mut moment) = (0.0, 0.0);
                    for y in 0..image.height {
                        for x in 0..image.width {
                            let coverage = f64::from(image.get(x, y)[0]) / 255.0;
                            total += coverage;
                            moment += coverage * (f64::from(x) + 0.5);
                        }
                    }
                    (total, moment / total)
                };
                let (whole, center) = ink(20.0);
                for bin in 1..4 {
                    let offset = f64::from(bin) * 0.25;
                    let (total, moved) = ink(20.0 + offset as f32);
                    let name = format!("{letter} of {family} at {size} px, moved by {offset}");
                    assert!(
                        (total / whole - 1.0).abs() < 0.02,
                        "{name}: {total:.2} instead of {whole:.2} pixels of ink"
                    );
                    // Pixels do not tell where in them something thin is, so this is not exact.
                    assert!(
                        (moved - center - offset).abs() < 0.15,
                        "{name}: went {:.2}",
                        moved - center
                    );
                }
            }
        }
    }
}

#[test]
fn another_font_changes_the_size_of_a_text() {
    let mut ui = Ui::new();
    let text = "The same text";
    let before = ui.measure(text, 1000.0);
    // The layout of the last text is remembered, but must not outlive the font.
    assert_eq!(ui.measure(text, 1000.0), before);
    let fonts = ui.shared.fonts_mut();
    fonts.set(FontId::DEFAULT, Font::new([DEJAVU]));
    assert_ne!(ui.measure(text, 1000.0), before);
    // Nor another width.
    assert!(ui.measure(text, 40.0).y > before.y);
}
