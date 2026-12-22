//! Finds fonts among those of the application and of the system.

use std::collections::HashSet;
use std::sync::Arc;

use fontique::{
    Attributes, Blob, Collection, CollectionOptions, FallbackKey, FamilyId, FontStyle, FontWeight,
    FontWidth, GenericFamily, Language, QueryStatus, SourceCache,
};
use harfrust::Script;

use super::font::{Family, Font, FontError, TextStyle};

const USES_FONTCONFIG: bool = cfg!(not(any(windows, target_vendor = "apple")));

/// Families known for their symbols, which belong to no script that a system could be asked about.
const SYMBOLS: [&str; 5] = [
    "Segoe UI Symbol",
    "Apple Symbols",
    "Noto Sans Symbols",
    "Noto Sans Symbols 2",
    "DejaVu Sans",
];

/// Beginnings of the names of families that have something for nearly every character, but are
/// worse at it than fonts made for a script.
const LAST_RESORT: [&str; 4] = ["Unifont", "FreeSans", "FreeSerif", "FreeMono"];

/// A font of a file, and how to make it look like what was asked for.
pub(super) struct Found {
    pub data: Blob<u8>,
    pub index: u32,
    /// Values for the axes of a variable font.
    pub variations: Vec<([u8; 4], f32)>,
    /// Make it bold, because the family has nothing that is.
    pub embolden: bool,
    /// Make it italic, in degrees.
    pub skew: f32,
}

impl Found {
    fn new(font: &fontique::QueryFont) -> Self {
        let synthesis = font.synthesis;
        let variations = synthesis.variation_settings();
        Self {
            data: font.blob.clone(),
            index: font.index,
            variations: variations
                .map(|(tag, value)| (tag.to_bytes(), value))
                .collect(),
            embolden: synthesis.embolden(),
            skew: synthesis.skew().unwrap_or(0.0),
        }
    }
}

/// What to look for in a family.
pub(super) fn attributes(font: &Font, style: TextStyle) -> Attributes {
    let italic = style.italic.unwrap_or(font.italic);
    Attributes {
        width: FontWidth::from_percentage(font.width),
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        weight: FontWeight::new(style.weight.unwrap_or(font.weight).get().into()),
    }
}

/// The fonts of the application and of the system.
pub(super) struct Library {
    collection: Collection,
    sources: SourceCache,
    /// Looking for the system's fonts takes a while, so that is only done when needed.
    has_system_fonts: bool,
    /// The application may do without.
    pub use_system_fonts: bool,
}

impl Library {
    pub fn new() -> Self {
        Self {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            sources: SourceCache::default(),
            has_system_fonts: false,
            use_system_fonts: true,
        }
    }

    /// Adds the application's own fonts and returns the names of their families.
    pub fn load(
        &mut self,
        data: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Result<Vec<String>, FontError> {
        let families = self
            .collection
            .register_fonts(Blob::new(Arc::new(data)), None);
        let names: Vec<String> = families
            .iter()
            .filter_map(|&(id, _)| self.collection.family_name(id).map(str::to_owned))
            .collect();
        if names.is_empty() {
            return Err(FontError::NoFont);
        }
        Ok(names)
    }

    /// Finds the font of a family that comes closest to what is asked for. Large fonts can be
    /// split into several, with different characters each.
    pub fn find(&mut self, family: &Family, attributes: Attributes) -> Vec<Found> {
        let generic = match family {
            Family::Named(name) => {
                if self.collection.family_id(name).is_none() {
                    self.load_system_fonts();
                }
                let id = self.collection.family_id(name);
                return id.map_or_else(Vec::new, |id| self.fonts_of(id, attributes));
            }
            Family::SystemUi => system_ui(),
            Family::Monospace => GenericFamily::Monospace,
            Family::Emoji => GenericFamily::Emoji,
        };
        self.load_system_fonts();
        // There can be a hundred candidates, best first.
        let families: Vec<_> = self.collection.generic_families(generic).collect();
        families
            .into_iter()
            .map(|id| self.fonts_of(id, attributes))
            .find(|fonts| !fonts.is_empty())
            .unwrap_or_default()
    }

    fn fonts_of(&mut self, family: FamilyId, attributes: Attributes) -> Vec<Found> {
        let mut found = Vec::new();
        let mut query = self.collection.query(&mut self.sources);
        query.set_families([family]);
        query.set_attributes(attributes);
        query.matches_with(|font| {
            found.push(Found::new(font));
            QueryStatus::Continue
        });
        found
    }

    /// Finds a font of the system for a character. `accept` has the last word about it.
    ///
    /// `language` decides between fonts for the same script.
    pub fn find_fallback(
        &mut self,
        c: char,
        script: Script,
        language: Option<&str>,
        attributes: Attributes,
        mut accept: impl FnMut(Found) -> bool,
    ) {
        if !self.use_system_fonts {
            return;
        }
        self.load_system_fonts();

        // What the system recommends for the script.
        let for_script: Vec<_> = if script == Script::COMMON || script == Script::INHERITED {
            Vec::new()
        } else {
            let key = fallback_key(script, language);
            self.collection.fallback_families(key).collect()
        };
        let symbols = SYMBOLS.map(|name| self.collection.family_id(name));
        let symbols = symbols.into_iter().flatten();
        let mut generic = Vec::new();
        for family in [system_ui(), GenericFamily::Serif, GenericFamily::Emoji] {
            generic.extend(self.collection.generic_families(family));
        }
        let mut families: Vec<_> = if USES_FONTCONFIG && script != Script::HAN {
            // fontconfig takes any font that has all characters of a script, down to the rarest,
            // even if it is one of last resort. But it also knows which fonts the user prefers in
            // general, and that list goes on until there is a font for everything.
            generic.into_iter().chain(for_script).collect()
        } else {
            for_script
                .into_iter()
                .chain(symbols)
                .chain(generic)
                .collect()
        };
        let mut seen = HashSet::new();
        families.retain(|&id| seen.insert(id));
        // Stable, so that the order stays the same apart from that.
        families.sort_by_key(|&id| {
            let name = self.collection.family_name(id).unwrap_or_default();
            LAST_RESORT.iter().any(|start| name.starts_with(start))
        });

        let mut query = self.collection.query(&mut self.sources);
        query.set_attributes(attributes);
        for family in families {
            // One at a time, because each of them has to be read.
            query.set_families([family]);
            let mut accepted = false;
            query.matches_with(|font| {
                let has_character = font.charmap().is_some_and(|map| map.map(c).is_some());
                if has_character && accept(Found::new(font)) {
                    accepted = true;
                    return QueryStatus::Stop;
                }
                QueryStatus::Continue
            });
            if accepted {
                return;
            }
        }
    }

    /// Goes through the fonts for emoji that are installed, until one is accepted.
    pub fn find_emoji(&mut self, mut accept: impl FnMut(Found) -> bool) {
        if !self.use_system_fonts {
            return;
        }
        self.load_system_fonts();
        let families: Vec<_> = self
            .collection
            .generic_families(GenericFamily::Emoji)
            .collect();
        let mut query = self.collection.query(&mut self.sources);
        query.set_families(families);
        // They come in one style, and are not made bold or italic.
        query.set_attributes(Attributes::default());
        query.matches_with(|font| {
            if accept(Found::new(font)) {
                QueryStatus::Stop
            } else {
                QueryStatus::Continue
            }
        });
    }

    fn load_system_fonts(&mut self) {
        if self.use_system_fonts && !self.has_system_fonts {
            self.collection.load_system_fonts();
            self.has_system_fonts = true;
        }
    }
}

/// fontconfig knows a "system-ui" too, but not many systems configure it, and then it can be a font
/// for any script. The font that users choose is "sans-serif".
fn system_ui() -> GenericFamily {
    if USES_FONTCONFIG {
        GenericFamily::SansSerif
    } else {
        GenericFamily::SystemUi
    }
}

fn fallback_key(script: Script, language: Option<&str>) -> FallbackKey {
    let script = fontique::Script::from_bytes(script.tag().to_be_bytes());
    let language = language.and_then(|language| Language::parse(language).ok());
    let key = FallbackKey::new(script, language.as_ref());
    // The language has nothing to do with this script.
    if key.is_tracked() {
        key
    } else {
        FallbackKey::new(script, None)
    }
}
