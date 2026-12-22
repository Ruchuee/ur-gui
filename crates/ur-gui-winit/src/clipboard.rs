//! The clipboard of the system, which winit does not have.

use std::fmt;

use winit::event_loop::ActiveEventLoop;

/// Whether Wayland has to be thought of.
macro_rules! wayland {
    ($($item:item)*) => {$(
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        $item
    )*};
}

wayland! {
    use wayland::WaylandClipboard;

    mod wayland {
        use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
        use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

        /// Wayland only gives the clipboard to those who have a window with the focus, so this has
        /// to use the same connection as the window.
        pub struct WaylandClipboard {
            // Dropped before the connection.
            clipboard: smithay_clipboard::Clipboard,
            _display: OwnedDisplayHandle,
        }

        impl WaylandClipboard {
            /// `None` if this is not Wayland.
            pub fn new(event_loop: &ActiveEventLoop) -> Option<Self> {
                let display = event_loop.owned_display_handle();
                let RawDisplayHandle::Wayland(handle) = display.display_handle().ok()?.as_raw()
                else {
                    return None;
                };
                // SAFETY: the pointer is to the display of winit's connection. That stays open for
                // as long as there is an `OwnedDisplayHandle`, and the one here is dropped after
                // the clipboard.
                #[allow(unsafe_code)]
                let clipboard =
                    unsafe { smithay_clipboard::Clipboard::new(handle.display.as_ptr()) };
                Some(Self {
                    clipboard,
                    _display: display,
                })
            }

            pub fn text(&self) -> Option<String> {
                self.clipboard.load().ok()
            }

            pub fn set_text(&self, text: &str) {
                self.clipboard.store(text);
            }
        }
    }
}

/// The clipboard of the system, for
/// [`Context::set_clipboard`](ur_gui::Context::set_clipboard):
///
/// ```no_run
/// # use ur_gui::Context;
/// # use winit::event_loop::ActiveEventLoop;
/// # fn resumed(event_loop: &ActiveEventLoop, ctx: &mut Context) {
/// ctx.set_clipboard(ur_gui_winit::SystemClipboard::new(event_loop));
/// # }
/// ```
///
/// If the system has none, text can still be copied within the application.
pub struct SystemClipboard {
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    wayland: Option<WaylandClipboard>,
    other: Option<arboard::Clipboard>,
    fallback: Option<String>,
}

impl fmt::Debug for SystemClipboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemClipboard").finish_non_exhaustive()
    }
}

impl SystemClipboard {
    pub fn new(event_loop: &ActiveEventLoop) -> Self {
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        {
            let wayland = WaylandClipboard::new(event_loop);
            // On Wayland, the other one would be that of XWayland.
            let other = match &wayland {
                Some(_) => None,
                None => arboard::Clipboard::new().ok(),
            };
            Self {
                wayland,
                other,
                fallback: None,
            }
        }
        #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
        {
            let _ = event_loop;
            Self {
                other: arboard::Clipboard::new().ok(),
                fallback: None,
            }
        }
    }
}

impl ur_gui::Clipboard for SystemClipboard {
    fn text(&mut self) -> Option<String> {
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        if let Some(wayland) = &self.wayland {
            return wayland.text();
        }
        match &mut self.other {
            Some(clipboard) => clipboard.get_text().ok(),
            None => self.fallback.clone(),
        }
    }

    fn set_text(&mut self, text: &str) {
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        if let Some(wayland) = &self.wayland {
            return wayland.set_text(text);
        }
        // There is nobody to tell if it fails. The user will notice when nothing is pasted.
        let is_set = self
            .other
            .as_mut()
            .is_some_and(|clipboard| clipboard.set_text(text).is_ok());
        if !is_set {
            self.fallback = Some(text.to_owned());
        }
    }
}
