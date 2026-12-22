//! How the pixels of the screens are made up, as far as the system knows.
//!
//! Users can choose in many systems whether text makes use of the color stripes of pixels, and in
//! which order these are. That goes first. Without a choice, the screens are asked on Wayland and
//! X11. They often do not know either, and text is smoothed without using the stripes then.

use ur_gui::draw::Subpixels;
use winit::monitor::MonitorHandle;
use winit::window::Window;

#[derive(Debug)]
pub(crate) struct ScreenPixels {
    /// For all screens, if there is a choice.
    chosen: Option<Subpixels>,
    /// By the number that winit has for them.
    screens: Vec<(u32, Subpixels)>,
}

impl ScreenPixels {
    pub fn new(window: &Window) -> Self {
        let chosen = system::chosen(window);
        let screens = match chosen {
            Some(_) => Vec::new(),
            None => system::screens(window),
        };
        Self { chosen, screens }
    }

    /// Those of the screen that a window is on.
    pub fn of_window(&mut self, window: &Window) -> Subpixels {
        match (self.chosen, window.current_monitor()) {
            (Some(chosen), _) => chosen,
            (None, Some(monitor)) => self.of_monitor(window, &monitor),
            (None, None) => Subpixels::Unknown,
        }
    }

    pub fn of_monitor(&mut self, window: &Window, monitor: &MonitorHandle) -> Subpixels {
        if let Some(chosen) = self.chosen {
            return chosen;
        }
        let Some(id) = system::id_of(window, monitor) else {
            return Subpixels::Unknown;
        };
        let find = |screens: &[(u32, Subpixels)]| {
            let screen = screens.iter().find(|(screen, _)| *screen == id);
            screen.map(|&(_, subpixels)| subpixels)
        };
        find(&self.screens).unwrap_or_else(|| {
            // It has been plugged in since then.
            self.screens = system::screens(window);
            find(&self.screens).unwrap_or_else(|| {
                self.screens.push((id, Subpixels::Unknown));
                Subpixels::Unknown
            })
        })
    }
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod system {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

    use super::{MonitorHandle, Subpixels, Window};

    fn is_wayland(window: &Window) -> bool {
        let handle = window.display_handle();
        handle.is_ok_and(|handle| matches!(handle.as_raw(), RawDisplayHandle::Wayland(_)))
    }

    pub fn chosen(window: &Window) -> Option<Subpixels> {
        // Desktops on X11 have their own place for it, and other toolkits look there first, too.
        let of_desktop = (!is_wayland(window)).then(super::x11::chosen).flatten();
        of_desktop.or_else(super::fontconfig::chosen)
    }

    pub fn screens(window: &Window) -> Vec<(u32, Subpixels)> {
        let screens = if is_wayland(window) {
            super::wayland::screens(window)
        } else {
            super::x11::screens()
        };
        screens.unwrap_or_default()
    }

    pub fn id_of(window: &Window, monitor: &MonitorHandle) -> Option<u32> {
        Some(if is_wayland(window) {
            winit::platform::wayland::MonitorHandleExtWayland::native_id(monitor)
        } else {
            winit::platform::x11::MonitorHandleExtX11::native_id(monitor)
        })
    }
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod fontconfig {
    use std::ffi::c_int;

    use fontconfig_sys as sys;
    use sys::constants::{
        FC_RGBA, FC_RGBA_BGR, FC_RGBA_NONE, FC_RGBA_RGB, FC_RGBA_VBGR, FC_RGBA_VRGB,
    };
    use sys::statics::LIB_RESULT;

    use super::Subpixels;

    /// What the configuration of fonts says about text in general.
    #[allow(unsafe_code)]
    pub fn chosen() -> Option<Subpixels> {
        // It is no problem if there is no such library.
        let fc = LIB_RESULT.as_ref().ok()?;
        let mut order: c_int = 0;
        // SAFETY: the functions are called in the way that the manual of fontconfig describes. None
        // of the pointers is used after it has been freed, and those that can be null are checked.
        let result = unsafe {
            // The rules, without looking for fonts.
            let config = (fc.FcInitLoadConfig)();
            if config.is_null() {
                return None;
            }
            // Rules apply to what is asked for or to the font that is found for it. There are
            // desktops that use the one, and others that use the other.
            let asked = (fc.FcPatternCreate)();
            (fc.FcConfigSubstitute)(config, asked, sys::FcMatchPattern);
            let found = (fc.FcPatternDuplicate)(asked);
            let kind = sys::FcMatchFont;
            (fc.FcConfigSubstituteWithPat)(config, found, asked, kind);
            let name = FC_RGBA.as_ptr();
            let result = (fc.FcPatternGetInteger)(found, name, 0, &mut order);
            (fc.FcPatternDestroy)(found);
            (fc.FcPatternDestroy)(asked);
            (fc.FcConfigDestroy)(config);
            result
        };
        if result != sys::FcResultMatch {
            return None;
        }
        match order {
            FC_RGBA_RGB => Some(Subpixels::Rgb),
            FC_RGBA_BGR => Some(Subpixels::Bgr),
            // One above the other.
            FC_RGBA_VRGB | FC_RGBA_VBGR | FC_RGBA_NONE => Some(Subpixels::Unknown),
            _ => None,
        }
    }
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod wayland {
    use wayland_client::backend::Backend;
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_output::{self, Subpixel, Transform, WlOutput};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

    use super::{Subpixels, Window};

    struct Screens(Vec<(u32, Subpixels)>);

    impl Dispatch<WlRegistry, GlobalListContents> for Screens {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<WlOutput, u32> for Screens {
        fn event(
            screens: &mut Self,
            _: &WlOutput,
            event: wl_output::Event,
            id: &u32,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_output::Event::Geometry {
                subpixel,
                transform: WEnum::Value(transform),
                ..
            } = event
            {
                let subpixels = match (subpixel, transform) {
                    (WEnum::Value(Subpixel::HorizontalRgb), Transform::Normal) => Subpixels::Rgb,
                    (WEnum::Value(Subpixel::HorizontalBgr), Transform::Normal) => Subpixels::Bgr,
                    // Upside down.
                    (WEnum::Value(Subpixel::HorizontalRgb), Transform::_180) => Subpixels::Bgr,
                    (WEnum::Value(Subpixel::HorizontalBgr), Transform::_180) => Subpixels::Rgb,
                    _ => Subpixels::Unknown,
                };
                screens.0.push((*id, subpixels));
            }
        }
    }

    /// Asks through the connection of the window, whose numbers for the screens are those of winit.
    pub fn screens(window: &Window) -> Option<Vec<(u32, Subpixels)>> {
        let RawDisplayHandle::Wayland(handle) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the pointer is to the display of winit's connection, which stays open for as long
        // as the window is there. Nothing that is made from it leaves this function.
        #[allow(unsafe_code)]
        let backend = unsafe { Backend::from_foreign_display(handle.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<Screens>(&connection).ok()?;
        let handle = queue.handle();
        let mut outputs = Vec::new();
        globals.contents().with_list(|list| {
            for global in list {
                if global.interface == WlOutput::interface().name {
                    let registry = globals.registry();
                    let version = global.version.min(3);
                    let output = registry.bind(global.name, version, &handle, global.name);
                    outputs.push(output);
                }
            }
        });
        let mut screens = Screens(Vec::new());
        queue.roundtrip(&mut screens).ok()?;
        for output in &outputs {
            // This says that nobody listens any more, from its third version on.
            if output.version() >= 3 {
                output.release();
            }
        }
        connection.flush().ok()?;
        Some(screens.0)
    }
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod x11 {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::randr::{ConnectionExt as _, Rotation};
    use x11rb::protocol::render::SubPixel;

    use super::Subpixels;

    /// What the desktop has written down for all programs.
    pub fn chosen() -> Option<Subpixels> {
        let (connection, _) = x11rb::connect(None).ok()?;
        let settings = x11rb::resource_manager::new_from_default(&connection).ok()?;
        parse(settings.get_string("Xft.rgba", "Xft.Rgba")?)
    }

    /// Understands names, and the numbers that fontconfig has for them.
    pub(super) fn parse(value: &str) -> Option<Subpixels> {
        match value.trim().to_ascii_lowercase().as_str() {
            "rgb" | "1" => Some(Subpixels::Rgb),
            "bgr" | "2" => Some(Subpixels::Bgr),
            "none" | "vrgb" | "vbgr" | "3" | "4" | "5" => Some(Subpixels::Unknown),
            _ => None,
        }
    }

    pub fn screens() -> Option<Vec<(u32, Subpixels)>> {
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let resources = connection.randr_get_screen_resources_current(root).ok()?;
        let resources = resources.reply().ok()?;
        let time = resources.config_timestamp;
        let subpixels = |crtc: u32| {
            let info = connection.randr_get_crtc_info(crtc, time).ok()?;
            let info = info.reply().ok()?;
            let output = connection.randr_get_output_info(*info.outputs.first()?, time);
            let order = output.ok()?.reply().ok()?.subpixel_order;
            Some(match order {
                _ if info.rotation != Rotation::ROTATE0 => Subpixels::Unknown,
                SubPixel::HORIZONTAL_RGB => Subpixels::Rgb,
                SubPixel::HORIZONTAL_BGR => Subpixels::Bgr,
                _ => Subpixels::Unknown,
            })
        };
        let screens = resources.crtcs.iter();
        let screens = screens.filter_map(|&crtc| Some((crtc, subpixels(crtc)?)));
        Some(screens.collect())
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FE_FONTSMOOTHINGCLEARTYPE, FE_FONTSMOOTHINGORIENTATIONBGR, SPI_GETFONTSMOOTHING,
        SPI_GETFONTSMOOTHINGORIENTATION, SPI_GETFONTSMOOTHINGTYPE, SystemParametersInfoW,
    };

    use super::{MonitorHandle, Subpixels, Window};

    fn setting(name: u32) -> Option<u32> {
        let mut value = 0u32;
        // SAFETY: all of these settings are numbers of this size, and the pointer is to one.
        #[allow(unsafe_code)]
        let is_known = unsafe { SystemParametersInfoW(name, 0, (&raw mut value).cast(), 0) } != 0;
        is_known.then_some(value)
    }

    /// What was chosen in the settings for ClearType.
    pub fn chosen(_: &Window) -> Option<Subpixels> {
        let is_smooth = setting(SPI_GETFONTSMOOTHING)? != 0;
        let uses_stripes = setting(SPI_GETFONTSMOOTHINGTYPE)? == FE_FONTSMOOTHINGCLEARTYPE;
        if !is_smooth || !uses_stripes {
            return Some(Subpixels::Unknown);
        }
        let order = setting(SPI_GETFONTSMOOTHINGORIENTATION)?;
        Some(if order == FE_FONTSMOOTHINGORIENTATIONBGR {
            Subpixels::Bgr
        } else {
            Subpixels::Rgb
        })
    }

    pub fn screens(_: &Window) -> Vec<(u32, Subpixels)> {
        Vec::new()
    }

    pub fn id_of(_: &Window, _: &MonitorHandle) -> Option<u32> {
        None
    }
}

/// macOS stopped using them.
#[cfg(not(any(
    windows,
    all(unix, not(target_vendor = "apple"), not(target_os = "android"))
)))]
mod system {
    use super::{MonitorHandle, Subpixels, Window};

    pub fn chosen(_: &Window) -> Option<Subpixels> {
        Some(Subpixels::Unknown)
    }

    pub fn screens(_: &Window) -> Vec<(u32, Subpixels)> {
        Vec::new()
    }

    pub fn id_of(_: &Window, _: &MonitorHandle) -> Option<u32> {
        None
    }
}

#[cfg(all(test, unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn settings_of_x11_are_understood() {
        assert_eq!(x11::parse("rgb"), Some(Subpixels::Rgb));
        assert_eq!(x11::parse(" BGR\n"), Some(Subpixels::Bgr));
        assert_eq!(x11::parse("none"), Some(Subpixels::Unknown));
        assert_eq!(x11::parse("0"), None);
    }

    #[test]
    fn fontconfig_answers() {
        // Whatever it is, on this machine.
        let _ = fontconfig::chosen();
    }
}
