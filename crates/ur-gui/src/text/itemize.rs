//! Splits text into pieces that can be shaped in one go: each has one font, one script and one
//! direction.

use std::ops::Range;

use harfrust::{Script, unicode};
use unicode_bidi::{Level, ParagraphBidiInfo};
use unicode_properties::{EmojiStatus, UnicodeEmoji};
use unicode_segmentation::UnicodeSegmentation;

use super::face::Face;
use super::font::TextStyle;
use super::library::attributes;
use super::table::Table;
use super::{FastMap, FontId, Fonts};

/// Which of the languages that share the Chinese characters decides what they look like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Cjk {
    /// The one that has been set, which is one of them.
    Chosen,
    #[default]
    Chinese,
    Japanese,
    Korean,
}

/// A face that a font uses.
#[derive(Clone, Copy, Debug)]
pub(super) struct Candidate {
    pub face: u32,
    /// The entry in the [`Font`](super::Font) it is from, or `None` if it is a fallback.
    pub entry: Option<usize>,
}

/// The faces for a font in one style.
#[derive(Default)]
pub(super) struct Stack {
    pub style: TextStyle,
    /// First those of the entries of the font, best first. Fallbacks are added as they are
    /// found, so positions stay the same.
    pub candidates: Vec<Candidate>,
    /// How many of them are not fallbacks.
    own_count: usize,
    /// By character, which of the candidates that belong to the font has it, if any.
    own: Table<Option<u32>>,
    /// Characters that the font does not have, and which candidate does, if any.
    others: FastMap<(char, Cjk), Option<u32>>,
    /// By the first character of an emoji, which candidate has it in color, if any.
    emoji: FastMap<char, Option<u32>>,
    /// The last fallback for each script. It probably has the other characters too.
    last_of_script: FastMap<(u32, Cjk), u32>,
}

/// Text to be shaped in one go.
#[derive(Clone, Debug)]
pub(super) struct Item {
    /// In bytes.
    pub range: Range<usize>,
    /// Which of [`Stack::candidates`] to use.
    pub candidate: u32,
    /// `None` if none of the characters says.
    pub script: Option<Script>,
    pub cjk: Cjk,
    /// How deeply directions are nested. Odd is right to left.
    pub level: u8,
    /// It is a tab, and only takes up space.
    pub is_tab: bool,
}

/// Neither drawn nor missed when a font does not have them, such as what joins or splits letters.
fn is_ignorable(c: char) -> bool {
    matches!(
        c,
        '\0'..='\u{1f}'
            | '\u{7f}'..='\u{9f}'
            | '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Whether a character can make text run from right to left.
fn affects_direction(c: char) -> bool {
    matches!(
        c,
        '\u{590}'..='\u{8ff}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{fb1d}'..='\u{fdff}'
            | '\u{fe70}'..='\u{fefe}'
            | '\u{10800}'..='\u{10fff}'
            | '\u{1e800}'..='\u{1efff}'
    )
}

/// Whether a cluster should be shown as an emoji in color, if there is one. Some characters are both
/// a symbol and an emoji, and another one after them can tell which of them is meant.
fn is_emoji(cluster: &str) -> bool {
    const AS_TEXT: char = '\u{fe0e}';
    const AS_EMOJI: char = '\u{fe0f}';
    // Before this, there are none that are emoji by themselves.
    const FIRST: char = '\u{231a}';
    let mut chars = cluster.chars();
    let Some(base) = chars.next() else {
        return false;
    };
    let mut is_marked = false;
    for c in chars {
        match c {
            AS_TEXT => return false,
            AS_EMOJI => is_marked = true,
            _ => {}
        }
    }
    if is_marked {
        return base.is_emoji_char();
    }
    base >= FIRST
        && matches!(
            base.emoji_status(),
            EmojiStatus::EmojiPresentation
                | EmojiStatus::EmojiPresentationAndModifierBase
                | EmojiStatus::EmojiPresentationAndEmojiComponent
                | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
        )
}

/// `None` for what is used with several scripts.
pub(super) fn script_of(c: char) -> Option<Script> {
    if c.is_ascii() {
        return c.is_ascii_alphabetic().then_some(Script::LATIN);
    }
    Some(unicode::script(c.into()))
        .filter(|script| ![Script::COMMON, Script::INHERITED, Script::UNKNOWN].contains(script))
}

/// Whether what is used in a language to write a script is the same as in Chinese, but may look
/// different.
fn is_cjk(script: Script) -> bool {
    [
        Script::HAN,
        Script::HIRAGANA,
        Script::KATAKANA,
        Script::BOPOMOFO,
    ]
    .contains(&script)
}

impl Fonts {
    /// The candidates for a font in a style, by their position in the slot.
    pub(super) fn stack(&mut self, font: FontId, style: TextStyle) -> usize {
        let slot = &mut self.slots[font.0 as usize];
        if let Some(index) = slot.stacks.iter().position(|stack| stack.style == style) {
            return index;
        }
        let attributes = attributes(&slot.font, style);
        let mut candidates: Vec<Candidate> = Vec::new();
        for (entry, description) in slot.font.entries.iter().enumerate() {
            for found in self.library.find(&description.family, attributes) {
                if let Some(face) = Face::new(found, &slot.font.axes) {
                    let face = intern(&mut self.faces, face);
                    let entry = Some(entry);
                    if !candidates
                        .iter()
                        .any(|c| (c.face, c.entry) == (face, entry))
                    {
                        candidates.push(Candidate { face, entry });
                    }
                }
            }
        }
        if candidates.is_empty() {
            // Text in the wrong font is better than none.
            let found = self.library.find(&super::Family::SystemUi, attributes);
            let faces = found.into_iter().filter_map(|f| Face::new(f, &[]));
            candidates.extend(faces.map(|face| Candidate {
                face: intern(&mut self.faces, face),
                entry: None,
            }));
        }
        slot.stacks.push(Stack {
            style,
            own_count: candidates.len(),
            candidates,
            ..Stack::default()
        });
        slot.stacks.len() - 1
    }

    /// Which candidate has a character. `None` if there is none.
    pub(super) fn find_candidate(
        &mut self,
        font: FontId,
        stack: usize,
        c: char,
        script: Option<Script>,
        cjk: Cjk,
    ) -> Option<u32> {
        let slot = &mut self.slots[font.0 as usize];
        let own = slot.stacks[stack].own.get(c.into()).unwrap_or_else(|| {
            let (stack, entries) = (&mut slot.stacks[stack], &slot.font.entries);
            let own = &stack.candidates[..stack.own_count];
            let found = own.iter().position(|candidate| {
                candidate.entry.is_none_or(|entry| entries[entry].has(c))
                    && self.faces[candidate.face as usize].has(c)
            });
            let found = found.map(|index| index as u32);
            stack.own.insert(c.into(), found);
            found
        });
        if own.is_some() || is_ignorable(c) {
            return own;
        }
        let script = script.unwrap_or(Script::COMMON);
        // It only makes a difference for these.
        let cjk = if is_cjk(script) { cjk } else { Cjk::default() };
        match slot.stacks[stack].others.get(&(c, cjk)) {
            Some(&found) => found,
            None => self.find_fallback(font, stack, c, script, cjk),
        }
    }

    #[cold]
    fn find_fallback(
        &mut self,
        font: FontId,
        stack: usize,
        c: char,
        script: Script,
        cjk: Cjk,
    ) -> Option<u32> {
        let key = (u32::from_be_bytes(script.tag().to_be_bytes()), cjk);
        let slot = &self.slots[font.0 as usize];
        let attributes = attributes(&slot.font, slot.stacks[stack].style);
        let last = slot.stacks[stack].last_of_script.get(&key).copied();
        let mut found = last.filter(|&index| {
            let candidate = slot.stacks[stack].candidates[index as usize];
            self.faces[candidate.face as usize].has(c)
        });
        if found.is_none() {
            // Fonts for Chinese characters also have what else is needed to write with them.
            let (script, language) = if is_cjk(script) {
                (Script::HAN, Some(self.cjk_language(cjk).to_owned()))
            } else {
                (script, self.language().map(str::to_owned))
            };
            let faces = &mut self.faces;
            let mut face = None;
            // This is about text, for which color is better than nothing, but not wanted.
            let mut in_color = None;
            let accept = |found| {
                let Some(found) = Face::new(found, &[]).filter(|face| face.has(c)) else {
                    return false;
                };
                if found.is_only_in_color(c) {
                    in_color.get_or_insert(found);
                    return false;
                }
                face = Some(intern(faces, found));
                true
            };
            self.library
                .find_fallback(c, script, language.as_deref(), attributes, accept);
            let face = face.or_else(|| in_color.map(|face| intern(&mut self.faces, face)));
            found = face.map(|face| self.add_fallback(font, stack, face));
        }
        let stack = &mut self.slots[font.0 as usize].stacks[stack];
        stack.others.insert((c, cjk), found);
        if let Some(found) = found {
            stack.last_of_script.insert(key, found);
        }
        found
    }

    fn add_fallback(&mut self, font: FontId, stack: usize, face: u32) -> u32 {
        let candidates = &mut self.slots[font.0 as usize].stacks[stack].candidates;
        let mut known = candidates.iter();
        let known = known.position(|c| c.face == face && c.entry.is_none());
        known.unwrap_or_else(|| {
            candidates.push(Candidate { face, entry: None });
            candidates.len() - 1
        }) as u32
    }

    /// The candidate that has an emoji in color.
    fn find_emoji(&mut self, font: FontId, stack: usize, emoji: char) -> Option<u32> {
        let slot = &self.slots[font.0 as usize];
        if let Some(&found) = slot.stacks[stack].emoji.get(&emoji) {
            return found;
        }
        let candidates = &slot.stacks[stack].candidates;
        let own = candidates.iter().position(|candidate| {
            let entry = candidate.entry.map(|entry| &slot.font.entries[entry]);
            entry.is_none_or(|entry| entry.has(emoji))
                && self.faces[candidate.face as usize].has_in_color(emoji)
        });
        let found = own.map(|index| index as u32).or_else(|| {
            let faces = &mut self.faces;
            let mut face = None;
            self.library.find_emoji(|found| {
                face = Face::new(found, &[])
                    .filter(|face| face.has_in_color(emoji))
                    .map(|face| intern(faces, face));
                face.is_some()
            });
            face.map(|face| self.add_fallback(font, stack, face))
        });
        let stack = &mut self.slots[font.0 as usize].stacks[stack];
        stack.emoji.insert(emoji, found);
        found
    }

    /// The candidate for all that makes up one character on the screen, or for as much of it as
    /// possible.
    fn find_for_cluster(
        &mut self,
        font: FontId,
        stack: usize,
        cluster: &str,
        script: Option<Script>,
        cjk: Cjk,
    ) -> Option<u32> {
        let mut chars = cluster.chars().filter(|&c| !is_ignorable(c));
        let base = chars.next()?;
        if is_emoji(cluster)
            && let Some(found) = self.find_emoji(font, stack, base)
        {
            return Some(found);
        }
        let first = self.find_candidate(font, stack, base, script, cjk)?;
        if chars.clone().next().is_none() {
            return Some(first);
        }
        // Accents may be part of a letter in one font and separate in another.
        let composed = chars.clone().try_fold(base, |c, mark| {
            char::from_u32(unicode::compose(c.into(), mark.into())?)
        });
        let has_all = |fonts: &Self, candidate: u32| {
            let candidate =
                fonts.slots[font.0 as usize].stacks[stack].candidates[candidate as usize];
            let face = &fonts.faces[candidate.face as usize];
            composed.is_some_and(|c| face.has(c))
                || (face.has(base) && chars.clone().all(|c| face.has(c)))
        };
        if has_all(self, first) {
            return Some(first);
        }
        // What the first character is found in lacks another one. Maybe the font for that has all.
        for c in chars.clone() {
            if let Some(other) = self.find_candidate(font, stack, c, script, cjk)
                && has_all(self, other)
            {
                return Some(other);
            }
        }
        Some(first)
    }

    /// Splits a paragraph. Returns whether it runs from right to left as a whole, which can also be
    /// decided for it.
    pub(super) fn itemize(
        &mut self,
        font: FontId,
        stack: usize,
        text: &str,
        is_rtl: Option<bool>,
        items: &mut Vec<Item>,
    ) -> bool {
        items.clear();
        let is_ascii = text.is_ascii();
        let is_mixed = !is_ascii && text.chars().any(affects_direction);
        let bidi = (is_mixed || is_rtl == Some(true)).then(|| {
            let level = is_rtl.map(|is_rtl| if is_rtl { Level::rtl() } else { Level::ltr() });
            ParagraphBidiInfo::new(text, level)
        });
        let level_at = |at: usize| bidi.as_ref().map_or(0, |bidi| bidi.levels[at].number());
        let cjk = if is_ascii {
            Cjk::default()
        } else {
            self.find_cjk(text)
        };

        let mut script = None;
        let mut is_after_emoji = false;
        let mut add = |fonts: &mut Self, start: usize, cluster: &str| {
            let first = cluster.as_bytes()[0];
            let end = start + cluster.len();
            let level = level_at(start);
            if first == b'\t' {
                items.push(Item {
                    range: start..end,
                    candidate: 0,
                    script: None,
                    cjk,
                    level,
                    is_tab: true,
                });
                return;
            }
            // What is used with several scripts belongs to the one before it.
            let own_script = cluster.chars().find_map(script_of);
            script = own_script.or(script);
            let last = items.last_mut().filter(|item| !item.is_tab);
            let current = last.as_ref().map(|item| item.candidate);
            // A space does not need to interrupt a run, if there is one in its font. In fonts for
            // emoji, it can be as wide as those.
            let stays = first == b' ' && !is_after_emoji;
            is_after_emoji = cluster.len() > 1 && is_emoji(cluster);
            let candidate = match current {
                Some(current) if stays && fonts.may_use(font, stack, current, ' ') => Some(current),
                _ if cluster.len() == 1 => {
                    fonts.find_candidate(font, stack, first.into(), script, cjk)
                }
                _ => fonts.find_for_cluster(font, stack, cluster, script, cjk),
            };
            // Without a font for it, a placeholder is drawn. Nothing is, for what is invisible.
            let is_missing = candidate.is_none() && cluster.chars().any(|c| !is_ignorable(c));
            let candidate = match candidate {
                Some(candidate) => candidate,
                None if is_missing => 0,
                None => current.unwrap_or(0),
            };
            if let Some(item) = last
                && item.candidate == candidate
                && item.level == level
                && (item.script.is_none() || own_script.is_none() || item.script == own_script)
            {
                item.range.end = end;
                item.script = item.script.or(own_script);
                return;
            }
            items.push(Item {
                range: start..end,
                candidate,
                script,
                cjk,
                level,
                is_tab: false,
            });
        };
        if is_ascii {
            for i in 0..text.len() {
                add(self, i, &text[i..i + 1]);
            }
        } else {
            for (i, cluster) in text.grapheme_indices(true) {
                add(self, i, cluster);
            }
        }
        bidi.is_some_and(|bidi| bidi.paragraph_level.is_rtl())
    }

    /// Whether a candidate has a character and is meant for it.
    fn may_use(&self, font: FontId, stack: usize, candidate: u32, c: char) -> bool {
        let slot = &self.slots[font.0 as usize];
        if slot.stacks[stack].own.get(c.into()) == Some(Some(candidate)) {
            return true;
        }
        // There is none if there is no font at all.
        let candidate = slot.stacks[stack].candidates.get(candidate as usize);
        candidate.is_some_and(|candidate| {
            let entry = candidate.entry.map(|entry| &slot.font.entries[entry]);
            entry.is_none_or(|entry| entry.has(c)) && self.faces[candidate.face as usize].has(c)
        })
    }

    /// Decides how Chinese characters look: as in the language that was set, or else as in the one
    /// that the characters around them are from.
    fn find_cjk(&mut self, text: &str) -> Cjk {
        let mut cjk = Cjk::Chinese;
        let mut is_needed = false;
        for c in text.chars().filter(|&c| c >= '\u{1100}') {
            let script = script_of(c);
            is_needed |= script.is_some_and(is_cjk);
            if script == Some(Script::HIRAGANA) || script == Some(Script::KATAKANA) {
                cjk = Cjk::Japanese;
                break;
            } else if script == Some(Script::HANGUL) {
                cjk = Cjk::Korean;
            }
        }
        let is_set = |language: &str| {
            ["zh", "ja", "ko"].contains(&language.split('-').next().unwrap_or_default())
        };
        if is_needed && self.language().is_some_and(is_set) {
            cjk = Cjk::Chosen;
        }
        cjk
    }

    pub(super) fn cjk_language(&self, cjk: Cjk) -> &str {
        match cjk {
            Cjk::Chosen => self
                .language
                .as_ref()
                .and_then(|l| l.as_deref())
                .unwrap_or("zh"),
            Cjk::Chinese => "zh",
            Cjk::Japanese => "ja",
            Cjk::Korean => "ko",
        }
    }
}

/// Adds a face, unless it is there already.
pub(super) fn intern(faces: &mut Vec<Face>, face: Face) -> u32 {
    let known = faces.iter().position(|other| other.is_same(&face));
    known.unwrap_or_else(|| {
        faces.push(face);
        faces.len() - 1
    }) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_tell_the_language_of_chinese_characters() {
        let mut fonts = Fonts::new();
        fonts.set_language("en");
        assert_eq!(fonts.find_cjk("汉字"), Cjk::Chinese);
        assert_eq!(fonts.find_cjk("漢字とカナ"), Cjk::Japanese);
        assert_eq!(fonts.find_cjk("한국어 漢字"), Cjk::Korean);
        assert_eq!(fonts.cjk_language(Cjk::Korean), "ko");
        // One that has been set goes first.
        fonts.set_language("zh-TW");
        assert_eq!(fonts.find_cjk("漢字とカナ"), Cjk::Chosen);
        assert_eq!(fonts.cjk_language(Cjk::Chosen), "zh-TW");
    }

    #[test]
    fn only_text_that_needs_it_is_checked_for_its_direction() {
        for c in ['a', 'é', 'я', '日', '…', '\u{200d}', '😀'] {
            assert!(!affects_direction(c), "{c}");
        }
        for c in [
            'ש',
            'س',
            'ދ',
            '\u{200f}',
            '\u{202e}',
            '\u{10a00}',
            '\u{1e900}',
        ] {
            assert!(affects_direction(c), "{c}");
        }
    }

    #[test]
    fn emoji_are_told_from_symbols() {
        for text in [
            "😀",
            "👍🏽",
            "👩\u{200d}🚀",
            "🇩🇪",
            "❤\u{fe0f}",
            "1\u{fe0f}\u{20e3}",
            "⌚",
        ] {
            assert!(is_emoji(text), "{text}");
        }
        for text in [
            "",
            "a",
            "1",
            "é",
            "日",
            "❤",
            "😀\u{fe0e}",
            "a\u{fe0f}",
            "✓",
            "©",
        ] {
            assert!(!is_emoji(text), "{text}");
        }
    }

    #[test]
    fn a_fallback_is_not_used_for_other_characters() {
        let mut fonts = Fonts::new();
        fonts.use_system_fonts(false);
        for data in [
            &include_bytes!("../../../ur-gui-test/fonts/Inter.ttf")[..],
            include_bytes!("../../../ur-gui-test/fonts/DejaVuSans.ttf"),
        ] {
            fonts.load(data).unwrap();
        }
        let other = fonts.add(crate::text::Font::new(["DejaVu Sans"]));
        let other = fonts.stack(other, TextStyle::default());
        let face = fonts.slots[1].stacks[other].candidates[0].face;
        let font = fonts.add(crate::text::Font::new(["Inter"]));
        let stack = fonts.stack(font, TextStyle::default());
        // As if it had been found for some character. For the next one, there may be a better one.
        let candidates = &mut fonts.slots[font.0 as usize].stacks[stack].candidates;
        candidates.push(Candidate { face, entry: None });
        let mut find = |c| fonts.find_candidate(font, stack, c, None, Cjk::default());
        assert_eq!(find('a'), Some(0));
        assert_eq!(find('\u{2713}'), None);
    }
}
