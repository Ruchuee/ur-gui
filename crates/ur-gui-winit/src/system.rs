//! What winit does not tell about the desktop: where the mouse is on it while a button is held, and
//! which part of a monitor is free.
//!
//! winit reports the mouse relative to the window that it was pressed in. When that window follows
//! the mouse, it cannot be known where it was at that moment, and movements that it has kept up with
//! are not reported at all.

use ur_gui::math::Rect;
#[cfg(any(
    windows,
    all(unix, not(target_vendor = "apple"), not(target_os = "android"))
))]
use ur_gui::math::{Vec2, vec2};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;

#[derive(Debug)]
pub(crate) enum System {
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    X11(x11::Connection),
    #[cfg(windows)]
    Windows,
    /// Reports the mouse relative to where the window is at that moment.
    #[cfg(target_os = "macos")]
    MacOs,
}

impl System {
    /// `None` if windows cannot be placed freely.
    pub fn new(event_loop: &ActiveEventLoop) -> Option<Self> {
        // Only X11 needs it.
        let _ = event_loop;
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        {
            use winit::platform::x11::ActiveEventLoopExtX11;
            if event_loop.is_x11() {
                return x11::Connection::new().map(Self::X11);
            }
        }
        #[cfg(windows)]
        return Some(Self::Windows);
        #[cfg(target_os = "macos")]
        return Some(Self::MacOs);
        #[allow(unreachable_code)]
        None
    }

    /// Where the mouse is on the desktop, if that has to be asked for.
    pub fn mouse_pos(&self) -> Option<ur_gui::math::Vec2> {
        match self {
            #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
            Self::X11(connection) => connection.mouse_pos(),
            #[cfg(windows)]
            Self::Windows => windows::mouse_pos(),
            #[cfg(target_os = "macos")]
            Self::MacOs => None,
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    /// Whether the mouse has to be asked for in each frame while a window follows it.
    pub fn asks_for_mouse(&self) -> bool {
        !cfg!(target_os = "macos")
    }

    /// The part of a monitor that the system leaves to applications.
    pub fn work_rect(&self, monitor: &MonitorHandle, rect: Rect) -> Rect {
        let _ = monitor;
        let free: Option<Rect> = match self {
            #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
            Self::X11(connection) => connection.work_area(),
            #[cfg(windows)]
            Self::Windows => windows::work_area(monitor),
            #[cfg(target_os = "macos")]
            Self::MacOs => None,
            #[allow(unreachable_patterns)]
            _ => None,
        };
        let free = free.map(|free| free.intersect(rect));
        free.filter(|free| free.width() > 0.0 && free.height() > 0.0)
            .unwrap_or(rect)
    }
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod x11 {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    use x11rb::rust_connection::RustConnection;

    use super::{Rect, Vec2, vec2};

    /// Besides that of winit, which has none to lend.
    #[derive(Debug)]
    pub struct Connection {
        connection: RustConnection,
        root: u32,
        work_area: u32,
        current_desktop: u32,
    }

    impl Connection {
        pub fn new() -> Option<Self> {
            let (connection, screen) = x11rb::connect(None).ok()?;
            let root = connection.setup().roots.get(screen)?.root;
            let atom = |name: &[u8]| {
                let reply = connection.intern_atom(false, name).ok()?.reply().ok()?;
                Some(reply.atom)
            };
            let work_area = atom(b"_NET_WORKAREA")?;
            let current_desktop = atom(b"_NET_CURRENT_DESKTOP")?;
            Some(Self {
                connection,
                root,
                work_area,
                current_desktop,
            })
        }

        pub fn mouse_pos(&self) -> Option<Vec2> {
            let reply = self
                .connection
                .query_pointer(self.root)
                .ok()?
                .reply()
                .ok()?;
            Some(vec2(f32::from(reply.root_x), f32::from(reply.root_y)))
        }

        fn cardinals(&self, property: u32, start: u32, count: u32) -> Option<Vec<u32>> {
            let kind = AtomEnum::CARDINAL;
            let reply = self
                .connection
                .get_property(false, self.root, property, kind, start, count);
            let reply = reply.ok()?.reply().ok()?;
            Some(reply.value32()?.collect())
        }

        /// Of all monitors together. Window managers say nothing else.
        pub fn work_area(&self) -> Option<Rect> {
            let desktop = self.cardinals(self.current_desktop, 0, 1)?;
            let desktop = desktop.first().copied().unwrap_or(0);
            let area = self.cardinals(self.work_area, desktop.checked_mul(4)?, 4)?;
            let [x, y, width, height] = area.try_into().ok()?;
            let size = vec2(width as f32, height as f32);
            Some(Rect::from_min_size(vec2(x as f32, y as f32), size))
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    use winit::monitor::MonitorHandle;
    use winit::platform::windows::MonitorHandleExtWindows;

    use super::{Rect, Vec2, vec2};

    pub fn mouse_pos() -> Option<Vec2> {
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY: the pointer is to a valid place for the result.
        let is_known = unsafe { GetCursorPos(&mut point) } != 0;
        is_known.then(|| vec2(point.x as f32, point.y as f32))
    }

    pub fn work_area(monitor: &MonitorHandle) -> Option<Rect> {
        let nowhere = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            rcMonitor: nowhere,
            rcWork: nowhere,
            dwFlags: 0,
        };
        // SAFETY: the structure is as large as it says. The function reports an error if the monitor
        // is gone.
        let is_known = unsafe { GetMonitorInfoW(monitor.hmonitor(), &mut info) } != 0;
        let RECT {
            left,
            top,
            right,
            bottom,
        } = info.rcWork;
        is_known.then(|| Rect::new([left as f32, top as f32], [right as f32, bottom as f32]))
    }
}
