//! What text does beyond how it looks, which the scenes in `draw.rs` check.

use ur_gui::draw::{DrawData, DrawList, DrawShared, Painter, TextGamma};
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::text::{Font, FontEntry, FontError, FontId, Fonts, Hinting};
use ur_gui::texture::TextureRequest;
use ur_gui_test::fonts::{
    ARABIC, DEJAVU, DEVANAGARI, HEBREW, HEROS, INTER, INTER_VARIABLE, SCRIPTS, load_fonts,
};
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

/// Draws a text and returns the image and the number of glyphs.
fn draw(font: Font, text: &str) -> (Image, usize) {
    let mut ui = Ui::new();
    let font = ui.shared.fonts_mut().add(font);
    let (image, _) = ui.frame(|p| p.text([20.0, 20.0], text).font(font).fill(Color::WHITE));
    (image, ui.data.total_vertices() / 4)
}

fn width(font: Font, text: &str) -> f32 {
    let mut ui = Ui::new();
    let font = ui.shared.fonts_mut().add(font);
    let mut p = Painter::new(&mut ui.list, &mut ui.shared);
    p.text([0.0, 0.0], text).font(font).size(100.0).measure().x
}

#[test]
fn letters_are_kerned() {
    let font = || Font::new([INTER]);
    let apart = width(font(), "A") + width(font(), "V");
    assert!(width(font(), "AV") < apart - 3.0);
    let unkerned = width(font().feature(b"kern", 0), "AV");
    assert!((unkerned - apart).abs() <= 2.0);
}

#[test]
fn letters_join_and_combine() {
    // The vowel sign goes before the consonants, which make up one glyph.
    let font = || Font::new([DEVANAGARI]);
    assert_eq!(draw(font(), "क्षि").1, 2);
    // A letter looks different when another one follows, or would if it was in this font.
    let font = || Font::new([ARABIC]).or(INTER);
    let alone = width(font(), "س");
    assert!(width(font(), "سس") < 1.8 * alone);
    assert!(width(font(), "س\u{200d}") < 0.8 * alone);
}

#[test]
fn right_to_left_text_is_reordered() {
    // Without kerning, which depends on the direction.
    let font = || Font::new([HEBREW]).or(INTER).feature(b"kern", 0);
    // An override makes letters go from left to right.
    let (expected, _) = draw(font(), "\u{202d}םולש abc");
    assert!(draw(font(), "\u{202a}שלום abc").0 == expected);
    // Without, the text is Hebrew as a whole, as is where it ends.
    let (expected, _) = draw(font(), "\u{202d}!abc,םולש");
    assert!(draw(font(), "שלום,abc!").0 == expected);
}

#[test]
fn right_to_left_lines_end_at_the_same_place() {
    let mut ui = Ui::new();
    let font = ui.shared.fonts_mut().add(Font::new([HEBREW]));
    // The first line is shorter, by one letter.
    let text = "לום שלום";
    let line = |p: &mut Painter<'_>, x: f32, text: &str| {
        p.text([x, 20.0], text).font(font).fill(Color::WHITE);
    };
    let measure = |p: &mut Painter<'_>, text| p.text([0.0; 2], text).font(font).measure();
    let mut widths = [0.0; 2];
    let (wrapped, _) = ui.frame(|p| {
        widths = ["לום", "שלום"].map(|text| measure(p, text).x);
        let text = p.text([20.0, 20.0], text).font(font);
        text.wrap_width(widths[1]).fill(Color::WHITE);
    });
    let (expected, _) = ui.frame(|p| {
        line(p, 20.0 + widths[1] - widths[0], "לום");
        let height = measure(p, "לום").y;
        p.text([20.0, 20.0 + height], "שלום")
            .font(font)
            .fill(Color::WHITE);
    });
    assert!(wrapped == expected);
}

#[test]
fn styles() {
    for family in [INTER, DEJAVU, HEROS, INTER_VARIABLE] {
        let font = || Font::new([family]);
        let normal = width(font(), "nnnn");
        assert!(width(font().weight(700), "nnnn") > normal + 4.0, "{family}");
        assert!(draw(font().italic(), "nn").0 != draw(font(), "nn").0);

        // Lines do not move when something in them is bold.
        let mut ui = Ui::new();
        let id = ui.shared.fonts_mut().add(font());
        let mut p = Painter::new(&mut ui.list, &mut ui.shared);
        let height = p.text([0.0; 2], "x").font(id).measure().y;
        let bold = p.text([0.0; 2], "x").font(id).weight(700).italic(true);
        assert_eq!(bold.measure().y, height);
        // One that is bold already can be made normal.
        let heavy = p.fonts().add(font().weight(700));
        let light = p.text([0.0; 2], "nnnn").font(heavy).weight(400).size(100.0);
        assert_eq!(light.measure().x, normal, "{family}");
    }
}

#[test]
fn large_and_small_text_can_have_different_shapes() {
    let mut ui = Ui::new();
    let fonts = ui.shared.fonts_mut();
    let auto = fonts.add(Font::new([INTER_VARIABLE]));
    let small = fonts.add(Font::new([INTER_VARIABLE]).axis(b"opsz", 14.0));
    let mut p = Painter::new(&mut ui.list, &mut ui.shared);
    let mut width = |font, size| {
        let text = p.text([0.0; 2], "Large and small letters").font(font);
        text.size(size).measure().x
    };
    assert_eq!(width(auto, 14.0), width(small, 14.0));
    assert!(width(auto, 32.0) < width(small, 32.0));
}

#[test]
fn options_of_a_family() {
    let entry = || FontEntry::new(DEJAVU);
    let normal = width(Font::new([entry()]), "ii");
    let spaced = width(Font::new([entry().letter_spacing(0.1)]), "ii");
    assert_eq!(spaced, normal + 20.0);
    assert_eq!(width(Font::new([entry().min_advance(1.0)]), "ii"), 200.0);
    assert_eq!(width(Font::new([entry().max_advance(0.5)]), "MM"), 100.0);
    let double = width(Font::new([entry().scale(2.0)]), "ii");
    assert!((double - 2.0 * normal).abs() <= 1.0);
    // Only the letter in the range is from the first family.
    let mixed = Font::new([entry().range('i'..='i')]).or(INTER);
    let expected = width(Font::new([entry()]), "i") + width(Font::new([INTER]), "M");
    assert!((width(mixed, "iM") - expected).abs() <= 2.0);
}

#[test]
fn a_character_is_from_one_font_with_its_accents() {
    // Whether it is written as one or as two.
    let font = || Font::new([INTER]).or(DEJAVU);
    assert!(draw(font(), "e\u{301}").0 == draw(font(), "\u{e9}").0);
}

#[test]
fn only_fonts_of_the_application() {
    let mut fonts = Fonts::new();
    load_fonts(&mut fonts);
    for (family, text) in SCRIPTS {
        let without = fonts.add(Font::new([INTER]));
        let with = fonts.add(Font::new([INTER]).or(family));
        for c in text.chars().filter(|c| *c != ' ') {
            assert!(!fonts.has_glyph(without, c));
            assert!(fonts.has_glyph(with, c), "{c} in {family}");
        }
    }
}

/// What can be found depends on what is installed, so this only checks what has to be the case
/// anywhere.
#[test]
fn fonts_of_the_system() {
    let mut fonts = Fonts::new();
    load_fonts(&mut fonts);
    let font = fonts.add(Font::new([DEVANAGARI]));
    assert!(!fonts.has_glyph(font, 'a'));
    fonts.use_system_fonts(true);
    let has_fonts = Fonts::new().has_glyph(FontId::DEFAULT, 'a');
    assert_eq!(fonts.has_glyph(font, 'a'), has_fonts);
    // Not a character, so nothing has it.
    assert!(!fonts.has_glyph(font, '\u{10fffe}'));
    fonts.use_system_fonts(false);
    assert!(!fonts.has_glyph(font, 'a'));
}

#[test]
fn broken_and_unusual_text() {
    let mut ui = Ui::new();
    let fonts = ui.shared.fonts_mut();
    let families = SCRIPTS.map(|(family, _)| family);
    let font = fonts.add(Font::new(families).or(INTER));
    let nothing = fonts.add(Font::new(["There is no such font"]));
    for text in [
        "\u{301}",
        "\u{200d}\u{fe0f}",
        "\u{202e}",
        "\u{202e}\u{2066}abc\u{202c}",
        "\t\t",
        "\r",
        "a\0b\u{7}",
        "ि",
        "سل\tشל\t日",
        "\u{feff}x",
        "\u{e000}\u{10ffff}",
        "🏳\u{fe0f}\u{200d}🌈",
        "   ",
        "שלום   ",
        "\n\n",
    ] {
        for font in [font, nothing] {
            for width in [0.0, 1.0, 30.0, 1000.0] {
                ui.frame(|p| {
                    let text = p.text([200.0, 20.0], text).font(font);
                    text.wrap_width(width).fill(Color::WHITE);
                });
            }
            ui.frame(|p| p.text([200.0, 20.0], text).font(font).fill(Color::WHITE));
        }
    }
}
