use crate::Ui;
use crate::widgets::InputText;

/// A search text such as `"red apple, pear -green"`: words that go together, alternatives after a
/// comma, and words that must not be there after a minus. Quotation marks keep words with spaces
/// together. Upper and lower case are the same.
///
/// ```
/// use ur_gui::TextFilter;
///
/// let filter = TextFilter::new("red apple, pear -green");
/// assert!(filter.passes("Apple (red)"));
/// assert!(filter.passes("Pear"));
/// assert!(!filter.passes("Pear (green)"));
/// assert!(!filter.passes("Red cherry"));
/// ```
///
/// Ported from `ImGuiTextFilter`. Upstream only treats ASCII letters of different case as equal.
#[derive(Clone, Debug, Default)]
pub struct TextFilter {
    text: String,
    excluded: Vec<String>,
    /// One of these has to match, with all of its words.
    included: Vec<Vec<String>>,
}

impl TextFilter {
    pub fn new(text: &str) -> Self {
        let mut filter = Self::default();
        filter.set(text);
        filter
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set(&mut self, text: &str) {
        text.clone_into(&mut self.text);
        self.build();
    }

    /// Whether it lets everything through.
    pub fn is_empty(&self) -> bool {
        self.excluded.is_empty() && self.included.is_empty()
    }

    /// Whether a text matches.
    pub fn passes(&self, text: &str) -> bool {
        let has = |word: &String| contains_ignoring_case(text, word);
        if self.excluded.iter().any(has) {
            return false;
        }
        self.included.is_empty() || self.included.iter().any(|words| words.iter().all(has))
    }

    /// A text input for changing the filter. Returns whether that happened.
    pub fn show(&mut self, ui: &mut Ui, label: &str) -> bool {
        self.show_with_hint(ui, label, "incl -excl")
    }

    pub fn show_with_hint(&mut self, ui: &mut Ui, label: &str, hint: &str) -> bool {
        let response = InputText::new(label, &mut self.text).hint(hint).show(ui);
        if response.changed {
            self.build();
        }
        response.changed
    }

    fn build(&mut self) {
        self.excluded.clear();
        self.included.clear();
        let mut rest = self.text.as_str();
        let mut group: Vec<String> = Vec::new();
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix(',') {
                if !group.is_empty() {
                    self.included.push(std::mem::take(&mut group));
                }
                rest = after;
                continue;
            }
            if rest.is_empty() {
                break;
            }
            let is_excluded = rest.starts_with('-');
            rest = rest.strip_prefix('-').unwrap_or(rest);
            let word;
            if let Some(quoted) = rest.strip_prefix('"') {
                let end = quoted.find('"').unwrap_or(quoted.len());
                word = &quoted[..end];
                rest = quoted.get(end + 1..).unwrap_or("");
            } else {
                let end = rest
                    .find(|c: char| c == ',' || c.is_whitespace())
                    .unwrap_or(rest.len());
                word = &rest[..end];
                rest = &rest[end..];
            }
            if word.is_empty() {
                continue;
            }
            let word = word.to_lowercase();
            if is_excluded {
                self.excluded.push(word);
            } else {
                group.push(word);
            }
        }
        if !group.is_empty() {
            self.included.push(group);
        }
    }
}

/// `word` has to be in lower case.
fn contains_ignoring_case(text: &str, word: &str) -> bool {
    text.char_indices().any(|(start, _)| {
        let mut letters = text[start..].chars().flat_map(char::to_lowercase);
        word.chars().all(|c| letters.next() == Some(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_alternatives_and_exclusions() {
        let filter = TextFilter::new("");
        assert!(filter.is_empty() && filter.passes("anything"));
        let filter = TextFilter::new("aaa bbb,ccc -ddd");
        assert!(filter.passes("bbb aaa"));
        assert!(!filter.passes("aaa"));
        assert!(filter.passes("CCC"));
        assert!(!filter.passes("ccc ddd"));
        // Only exclusions let everything else through.
        let filter = TextFilter::new("-tmp");
        assert!(filter.passes("file") && !filter.passes("file.TMP"));
    }

    #[test]
    fn quotes_and_loose_ends() {
        let filter = TextFilter::new("\"red apple\"");
        assert!(filter.passes("a Red Apple") && !filter.passes("apple red"));
        for text in ["-", "\"", ",", ",,a", "- a", "\"abc"] {
            TextFilter::new(text);
        }
        assert!(!TextFilter::new(",,a").passes("b"));
    }

    #[test]
    fn letters_of_all_languages_have_no_case() {
        assert!(TextFilter::new("ÄPFEL").passes("grüne äpfel"));
        assert!(TextFilter::new("жук").passes("ЖУК"));
    }
}
