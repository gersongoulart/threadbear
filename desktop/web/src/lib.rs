//! Embedded web views for the desktop app. macOS uses system WebKit.
#[cfg(target_os = "macos")]
mod native;
pub mod panel_rules;
pub mod pictures;
pub mod preview_rules;
#[cfg(target_os = "macos")]
mod webkit;
// Only for its test: this app has no Chromium to make room for, so it never calls it.
#[cfg(target_os = "macos")]
#[path = "mac/early_zone.rs"]
mod early_zone;
#[cfg(target_os = "macos")]
pub use early_zone::reserve_malloc_zone;

#[cfg(target_os = "macos")]
pub use native::{
    keyboard_holder, popup_menu, send_click, send_keys, send_shortcut, take_keyboard, MenuItem,
};
#[cfg(target_os = "macos")]
pub use webkit::png_size;
#[cfg(target_os = "macos")]
pub use webkit::{draw_diagram, draw_page, supports_offline, Page, PanelPage};

pub struct Drawn {
    pub width: f32,
    pub height: f32,
    pub clipped: bool,
    pub dark: Vec<u8>,
    pub light: Vec<u8>,
    pub window_page: String,
}
pub use panel_rules::{site, Event as PanelEvent, Kind as PanelKind};
pub use preview_rules::PreviewSite;

/// Who has the keyboard in the window GPUI's view fills (AppKit's first
/// responder), for the dump and for giving it back (web_panels.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardHolder {
    /// GPUI's own view: what GPUI has focused gets the keys.
    App,
    /// A page's view that's showing, after a click in it.
    Page,
    /// A page's view that's hidden.
    HiddenPage,
    /// Nobody, or the window itself: a page's view that had it went.
    Window,
    Other,
}

impl KeyboardHolder {
    pub fn name(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Page => "page",
            Self::HiddenPage => "hidden page",
            Self::Window => "window",
            Self::Other => "other",
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod elsewhere {
    use std::path::PathBuf;

    use super::Drawn;

    pub async fn draw_diagram(_source: &str, _zoom: u32, _scale: f32) -> Result<Drawn, String> {
        Err("there's no web runtime for this system yet".into())
    }

    pub async fn draw_page(_html: &str, _zoom: u32, _scale: f32) -> Result<Drawn, String> {
        Err("there's no web runtime for this system yet".into())
    }

    /// One item of a native menu (mac/host.rs has the real one).
    #[derive(Clone, Debug, Default)]
    pub struct MenuItem {
        pub title: String,
        pub symbol: String,
        pub tip: String,
        pub checked: bool,
    }

    /// # Safety
    ///
    /// As mac/host.rs's: nothing here reads `view`.
    pub unsafe fn popup_menu(
        _view: *mut std::ffi::c_void,
        _x: f32,
        _y: f32,
        _items: &[MenuItem],
    ) -> Option<usize> {
        None
    }

    /// No pages here to take the keyboard from GPUI's view.
    /// # Safety
    ///
    /// As mac/host.rs's: nothing here reads `view`.
    pub unsafe fn keyboard_holder(_view: *mut std::ffi::c_void) -> crate::KeyboardHolder {
        crate::KeyboardHolder::App
    }

    /// # Safety
    ///
    /// As mac/host.rs's: nothing here reads `view`.
    pub unsafe fn take_keyboard(_view: *mut std::ffi::c_void) -> bool {
        false
    }

    /// # Safety
    ///
    /// As mac/host.rs's: nothing here reads `view`.
    pub unsafe fn send_keys(_view: *mut std::ffi::c_void, _text: &str) {}
    /// # Safety
    /// As mac/host.rs's: nothing here reads `view`.
    pub unsafe fn send_shortcut(
        _view: *mut std::ffi::c_void,
        _code: u16,
        _text: &str,
        _modifiers: u32,
    ) {
    }
    /// # Safety
    ///
    /// As mac/host.rs's: nothing here reads `view`.
    pub unsafe fn send_click(_view: *mut std::ffi::c_void, _x: f32, _y: f32) -> String {
        String::new()
    }

    /// A web panel's page (mac/panel.rs has the real one). There's no
    /// runtime here to make one, so none is ever made.
    pub struct PanelPage(());

    impl PanelPage {
        pub fn open(
            _parent: *mut std::ffi::c_void,
            _url: &str,
            _kind: crate::PanelKind,
        ) -> Result<
            (
                PanelPage,
                futures::channel::mpsc::UnboundedReceiver<crate::PanelEvent>,
            ),
            String,
        > {
            Err("there's no web runtime for this system yet".into())
        }
        pub fn devtools(
            &self,
            _method: &str,
            _params: serde_json::Value,
        ) -> futures::channel::oneshot::Receiver<Result<serde_json::Value, String>> {
            let (tx, rx) = futures::channel::oneshot::channel();
            let _ = tx.send(Err("there's no web runtime for this system yet".into()));
            rx
        }
        pub fn load(&self, _url: &str) {}
        pub fn visit(&self, _url: &str) {}
        pub fn reload(&self) {}
        pub fn can_go_back(&self) -> bool {
            false
        }
        pub fn loading(&self) -> bool {
            false
        }
        pub fn loads(&self) -> u32 {
            0
        }
        pub fn reaches_this_mac(&self) -> bool {
            false
        }
        pub fn title(&self) -> String {
            String::new()
        }
        pub fn address(&self) -> String {
            String::new()
        }
        pub fn go_back(&self) {}
        /// # Safety
        ///
        /// As mac/panel.rs's: nothing here reads `parent`.
        pub unsafe fn move_to(&self, _parent: *mut std::ffi::c_void) {}
        pub fn set_bounds(&self, _x: f32, _y: f32, _width: f32, _height: f32, _parent_height: f32) {
        }
        pub fn set_zoom_factor(&self, _factor: f64) {}
        pub fn bounds(&self) -> (f32, f32, f32, f32) {
            (0., 0., 0., 0.)
        }
        pub fn set_hidden(&self, _hidden: bool) {}
        pub fn hidden(&self) -> bool {
            true
        }
        pub fn muted(&self) -> bool {
            false
        }
        pub fn edit(&self, _command: &str) {}
        pub fn picture_size(&self) -> Option<(f64, f64)> {
            None
        }
        pub fn has_keyboard(&self) -> bool {
            false
        }
        pub fn input_count(&self) -> u64 {
            0
        }
        pub fn focus(&self) {}
        pub fn note_input(&self) {}
    }
}
#[cfg(not(target_os = "macos"))]
pub use elsewhere::*;
