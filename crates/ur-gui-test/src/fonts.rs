//! Fonts that come with the tests, so that these do not depend on what is installed. They
//! only have the characters of Western European languages.

use ur_gui::text::Fonts;

/// TrueType outlines without hinting instructions, which are left to the automatic hinter.
pub const INTER: &str = "Inter";
/// TrueType outlines with instructions, which only work at whole sizes.
pub const DEJAVU: &str = "DejaVu Sans";
/// PostScript outlines.
pub const HEROS: &str = "TeX Gyre Heros";

/// Makes the test fonts available by name.
///
/// # Panics
///
/// If one of them cannot be read.
pub fn load_fonts(fonts: &mut Fonts) {
    let files: [(&str, &'static [u8]); 3] = [
        (INTER, include_bytes!("../fonts/Inter.ttf")),
        (DEJAVU, include_bytes!("../fonts/DejaVuSans.ttf")),
        (HEROS, include_bytes!("../fonts/TeXGyreHeros.otf")),
    ];
    for (name, data) in files {
        let families = fonts.load(data).expect("the test font is broken");
        assert_eq!(families, [name]);
    }
    // Nothing may depend on the fonts of the system.
    fonts.set(
        ur_gui::text::FontId::DEFAULT,
        ur_gui::text::Font::new([INTER]),
    );
}
