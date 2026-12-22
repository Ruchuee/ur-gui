/// Text that is copied from one application to another.
///
/// Platform backends implement it, and hand it over with
/// [`Context::set_clipboard`](crate::Context::set_clipboard). Without that, text can only be
/// copied within the application.
pub trait Clipboard: Send {
    /// The text that was copied last, if it is text.
    fn text(&mut self) -> Option<String>;

    fn set_text(&mut self, text: &str);
}

/// Only for this application.
#[derive(Debug, Default)]
struct LocalClipboard(Option<String>);

impl Clipboard for LocalClipboard {
    fn text(&mut self) -> Option<String> {
        self.0.clone()
    }

    fn set_text(&mut self, text: &str) {
        self.0 = Some(text.to_owned());
    }
}

pub(crate) struct AnyClipboard(pub Box<dyn Clipboard>);

impl Default for AnyClipboard {
    fn default() -> Self {
        Self(Box::<LocalClipboard>::default())
    }
}

impl std::fmt::Debug for AnyClipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clipboard")
    }
}

impl AnyClipboard {
    pub fn text(&mut self) -> Option<String> {
        self.0.text()
    }

    pub fn set_text(&mut self, text: &str) {
        self.0.set_text(text);
    }
}
