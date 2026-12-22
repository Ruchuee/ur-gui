use super::Repaint;
use crate::draw::DrawData;
use crate::math::{Rect, Vec2};
use crate::texture::TextureRequest;

/// The result of a frame: what to draw, and what the backends have to do.
#[derive(Clone, Debug)]
pub struct FrameOutput {
    /// For the renderer, after the texture requests.
    pub draw_data: DrawData,
    /// For the renderer, to be applied in order.
    pub texture_requests: Vec<TextureRequest>,
    /// What the mouse should look like.
    pub cursor: MouseCursor,
    /// The mouse is over a window or used by a widget. An application with content of its own
    /// behind the windows should ignore the mouse then.
    pub wants_mouse: bool,
    /// A widget is using the keyboard. An application with shortcuts of its own should ignore
    /// the keyboard then.
    pub wants_keyboard: bool,
    /// Text is being typed, and this is where. Platform backends turn on input methods and
    /// on-screen keyboards for it.
    pub text_input: Option<TextInputArea>,
    /// The mouse should be put here. Only with
    /// [`Config::navigation_moves_mouse`](super::Config::navigation_moves_mouse).
    pub set_mouse_pos: Option<Vec2>,
    /// The user has clicked a link to this address, which should be opened.
    pub open_url: Option<String>,
    /// When the next frame is needed.
    pub repaint: Repaint,
    /// The user has moved windows or changed other settings, and it is time to store what
    /// [`Context::save_settings`](super::Context::save_settings) returns. True once for each
    /// change.
    pub save_settings: bool,
}

impl Default for FrameOutput {
    fn default() -> Self {
        Self {
            draw_data: DrawData::default(),
            texture_requests: Vec::new(),
            cursor: MouseCursor::Arrow,
            wants_mouse: false,
            wants_keyboard: false,
            text_input: None,
            set_mouse_pos: None,
            open_url: None,
            repaint: Repaint::Now,
            save_settings: false,
        }
    }
}

/// Where text is being typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputArea {
    /// The cursor, in logical pixels. The window of an input method goes next to it.
    pub cursor: Rect,
}

/// The shape of the mouse cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MouseCursor {
    #[default]
    Arrow,
    /// Not visible at all.
    Hidden,
    /// Over text that can be edited.
    TextInput,
    ResizeAll,
    ResizeVertical,
    ResizeHorizontal,
    /// Between the upper right and the lower left.
    ResizeNesw,
    /// Between the upper left and the lower right.
    ResizeNwse,
    /// Over links.
    Hand,
    /// The application is busy.
    Wait,
    /// The application is busy, but can be used.
    Progress,
    NotAllowed,
}
