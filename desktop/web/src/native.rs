//! AppKit input and menu helpers for the native web views.
use std::ffi::{c_char, c_void, CStr, CString};
unsafe extern "C" {
    // Who has a window's keyboard, and giving it back to GPUI's view.
    fn tb_view_keyboard_holder(view: *mut c_void) -> i32;
    fn tb_view_take_keyboard(view: *mut c_void) -> bool;
    fn tb_view_send_keys(view: *mut c_void, text: *const c_char);
    fn tb_view_send_shortcut(view: *mut c_void, code: u16, text: *const c_char, modifiers: u32);
    fn tb_view_send_click(view: *mut c_void, x: f64, y: f64) -> *mut c_char;
    fn free(ptr: *mut c_void);
    fn tb_popup_menu(
        view: *mut c_void,
        x: f64,
        y: f64,
        titles: *const *const c_char,
        symbols: *const *const c_char,
        tips: *const *const c_char,
        checked: *const bool,
        count: i32,
    ) -> i32;
}

/// One item of a native menu: an empty title is a separator.
#[derive(Clone, Debug, Default)]
pub struct MenuItem {
    pub title: String,
    /// An SF Symbol's name, beside the title.
    pub symbol: String,
    pub tip: String,
    pub checked: bool,
}

/// A native menu at (x, y) in a window's view (GPUI's coordinates), for a
/// menu over a web page's view, which GPUI's own would draw under. Blocks
/// while it's open, so call it from a task, outside any update (as the app's
/// alerts are); returns the index of the item chosen.
///
/// # Safety
///
/// `view` must be null or an `NSView` that stays alive through the call (a
/// window's content view, as `native_view` gives it), and this must run on
/// the main thread, as AppKit needs.
pub unsafe fn popup_menu(view: *mut c_void, x: f32, y: f32, items: &[MenuItem]) -> Option<usize> {
    if view.is_null() || items.is_empty() {
        return None;
    }
    let text = |s: &str| CString::new(s.replace('\0', "")).unwrap_or_default();
    let titles: Vec<CString> = items.iter().map(|i| text(&i.title)).collect();
    let symbols: Vec<CString> = items.iter().map(|i| text(&i.symbol)).collect();
    let tips: Vec<CString> = items.iter().map(|i| text(&i.tip)).collect();
    let pointers = |v: &[CString]| v.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
    let (t, s, p) = (pointers(&titles), pointers(&symbols), pointers(&tips));
    let checked: Vec<bool> = items.iter().map(|i| i.checked).collect();
    // SAFETY: the caller guarantees `view` is a live NSView (null returned
    // above) and that we're on the main thread. Each of the four arrays has
    // items.len() entries, every string pointer comes from a CString held in
    // titles/symbols/tips, and all of them outlive this blocking call.
    let chosen = unsafe {
        tb_popup_menu(
            view,
            f64::from(x),
            f64::from(y),
            t.as_ptr(),
            s.as_ptr(),
            p.as_ptr(),
            checked.as_ptr(),
            items.len() as i32,
        )
    };
    usize::try_from(chosen).ok().filter(|i| *i < items.len())
}

/// Who has the keyboard in the window GPUI's view `view` fills.
///
/// # Safety
///
/// `view` must be null or an `NSView` that stays alive through the call (a
/// window's content view, as `native_view` gives it), and this must run on
/// the main thread, as AppKit needs.
pub unsafe fn keyboard_holder(view: *mut c_void) -> crate::KeyboardHolder {
    use crate::KeyboardHolder;
    if view.is_null() {
        return KeyboardHolder::Window;
    }
    // SAFETY: the caller guarantees `view` is a live NSView (null returned
    // above) and that we're on the main thread.
    match unsafe { tb_view_keyboard_holder(view) } {
        0 => KeyboardHolder::App,
        1 => KeyboardHolder::Page,
        2 => KeyboardHolder::Window,
        3 => KeyboardHolder::HiddenPage,
        _ => KeyboardHolder::Other,
    }
}

/// Gives GPUI's view `view` its window's keyboard; true if it moved.
///
/// # Safety
///
/// `view` must be null or an `NSView` that stays alive through the call (a
/// window's content view, as `native_view` gives it), and this must run on
/// the main thread, as AppKit needs.
pub unsafe fn take_keyboard(view: *mut c_void) -> bool {
    // SAFETY: only reached when `view` isn't null, and the caller guarantees
    // it's then a live NSView and that we're on the main thread.
    !view.is_null() && unsafe { tb_view_take_keyboard(view) }
}

/// A scripted app's typing: `text`'s keys handed to the window GPUI's view
/// `view` is in, which gives them to whoever has its keyboard.
///
/// # Safety
///
/// `view` must be null or an `NSView` that stays alive through the call (a
/// window's content view, as `native_view` gives it), and this must run on
/// the main thread, as AppKit needs.
pub unsafe fn send_keys(view: *mut c_void, text: &str) {
    let Ok(text) = CString::new(text) else { return };
    if !view.is_null() {
        // SAFETY: the caller guarantees the non-null `view` is a live NSView
        // and that we're on the main thread; `text` is a NUL-terminated
        // CString that outlives the call.
        unsafe { tb_view_send_keys(view, text.as_ptr()) };
    }
}

/// Sends a shortcut through AppKit. Modifier bits: command=1, control=2,
/// shift=4, option=8; `code` is its Mac virtual key code.
///
/// # Safety
/// `view` must be null or a live NSView for this call, on the main thread.
pub unsafe fn send_shortcut(view: *mut c_void, code: u16, text: &str, modifiers: u32) {
    let Ok(text) = CString::new(text) else { return };
    if !view.is_null() {
        // SAFETY: the caller guarantees a live main-thread view, and text
        // remains a valid NUL-terminated CString through the native call.
        unsafe { tb_view_send_shortcut(view, code, text.as_ptr(), modifiers) };
    }
}

/// A scripted app's click at (`x`, `y`) in the window GPUI's view `view`
/// fills (GPUI's coordinates), through AppKit as a person's click goes, so a
/// page's view under it gets it the way it gets a real one.
/// Says what AppKit hit there and where each page view is in the window.
///
/// # Safety
///
/// `view` must be null or an `NSView` that stays alive through the call (a
/// window's content view, as `native_view` gives it), and this must run on
/// the main thread, as AppKit needs.
pub unsafe fn send_click(view: *mut c_void, x: f32, y: f32) -> String {
    if view.is_null() {
        return String::new();
    }
    // SAFETY: the caller guarantees `view` is a live NSView (null returned
    // above) and that we're on the main thread. The shim returns null or a
    // strdup'd C string, which is read once and then freed exactly once.
    unsafe {
        let said = tb_view_send_click(view, f64::from(x), f64::from(y));
        if said.is_null() {
            return String::new();
        }
        let text = CStr::from_ptr(said).to_string_lossy().into_owned();
        free(said.cast());
        text
    }
}
