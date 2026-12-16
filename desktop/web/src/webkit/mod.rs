//! System WebKit hosts. Rust owns page data and decides what the native view can serve.
mod panel;
mod rich;

pub use panel::PanelPage;
pub use rich::{draw_diagram, draw_page, Page};

use futures::channel::oneshot;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::rc::Rc;

type ResultSender = oneshot::Sender<Result<Vec<u8>, String>>;
type ResultCallback = extern "C" fn(*mut c_void, *const u8, usize, *const c_char);
type EventCallback = extern "C" fn(*mut c_void, i32, *const c_char);
type RequestCallback = extern "C" fn(*mut c_void, *const c_char, *mut c_void);

extern "C" {
    fn tb_wk_supports_offline() -> bool;
    fn tb_wk_open(
        parent: *mut c_void,
        offline: bool,
        scripts: bool,
        private_data: bool,
        context: *mut c_void,
        event: EventCallback,
        request: RequestCallback,
    ) -> *mut c_void;
    fn tb_wk_load(host: *mut c_void, address: *const c_char, markup: *const c_char);
    fn tb_wk_close(host: *mut c_void);
    fn tb_wk_view(host: *mut c_void) -> *mut c_void;
    fn tb_wk_size(host: *mut c_void, width: f64, height: f64, dark: bool);
    fn tb_wk_eval(
        host: *mut c_void,
        isolated: bool,
        gesture: bool,
        body: *const c_char,
        args: *const c_char,
        expression: *const c_char,
        context: *mut c_void,
        result: ResultCallback,
    );
    fn tb_wk_snapshot(
        host: *mut c_void,
        width: f64,
        height: f64,
        pixels: f64,
        context: *mut c_void,
        result: ResultCallback,
    );
    fn tb_wk_answer(
        host: *mut c_void,
        task: *mut c_void,
        mime: *const c_char,
        policy: *const c_char,
        bytes: *const u8,
        size: usize,
    );
    fn tb_view_set_frame(view: *mut c_void, x: f64, y: f64, width: f64, height: f64);
    fn tb_view_set_hidden(view: *mut c_void, hidden: bool);
}

struct Resource {
    mime: CString,
    picture: std::sync::Arc<crate::pictures::Bounded>,
}

#[derive(Default)]
struct State {
    host: Cell<*mut c_void>,
    panel: RefCell<Option<panel::PanelState>>,
    resources: RefCell<std::collections::HashMap<String, Resource>>,
    loaded: RefCell<Option<oneshot::Sender<Result<(), String>>>>,
}

struct View {
    native: *mut c_void,
    state: Rc<State>,
}

fn text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        String::new()
    } else {
        // SAFETY: native callbacks supply a live, terminated UTF-8 string for the call.
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }
}

extern "C" fn event(context: *mut c_void, event: i32, detail: *const c_char) {
    // SAFETY: View retains the state until tb_wk_close detaches all callbacks.
    let state = unsafe { &*context.cast::<State>() };
    if let Some(panel) = state.panel.borrow().as_ref() {
        panel.event(event);
    }
    if matches!(event, 2 | 3) {
        if let Some(sender) = state.loaded.borrow_mut().take() {
            let _ = sender.send(if event == 2 {
                Ok(())
            } else {
                Err(text(detail))
            });
        }
    }
}

extern "C" fn request(context: *mut c_void, url: *const c_char, task: *mut c_void) {
    // SAFETY: native code calls back on the main thread while View owns the state and task.
    let state = unsafe { &*context.cast::<State>() };
    let url = text(url);
    if state
        .panel
        .borrow()
        .as_ref()
        .is_some_and(|panel| panel.request(state.host.get(), &url, task))
    {
        return;
    }
    let resource = state
        .resources
        .borrow()
        .get(&url)
        .map(|resource| (resource.mime.clone(), resource.picture.png.clone()));
    // SAFETY: the resource and its pointers live through the synchronous native copy.
    unsafe {
        if let Some((mime, bytes)) = resource {
            tb_wk_answer(
                state.host.get(),
                task,
                mime.as_ptr(),
                ptr::null(),
                bytes.as_ptr(),
                bytes.len(),
            );
        } else {
            tb_wk_answer(
                state.host.get(),
                task,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
            );
        }
    }
}

extern "C" fn result(context: *mut c_void, bytes: *const u8, len: usize, error: *const c_char) {
    // SAFETY: each native completion is invoked once for the boxed sender.
    let sender = unsafe { Box::from_raw(context.cast::<ResultSender>()) };
    let answer = if !error.is_null() {
        Err(text(error))
    } else if bytes.is_null() {
        Err("WebKit returned no data".into())
    } else {
        // SAFETY: native code retains the result through the callback.
        Ok(unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec())
    };
    let _ = sender.send(answer);
}

impl View {
    fn sealed(parent: *mut c_void) -> Self {
        Self::open(parent, true, false, true)
    }

    fn open(parent: *mut c_void, offline: bool, scripts: bool, private_data: bool) -> Self {
        let state = Rc::new(State::default());
        // SAFETY: called on the main thread; parent is null or a live NSView.
        let native = unsafe {
            tb_wk_open(
                parent,
                offline,
                scripts,
                private_data,
                Rc::as_ptr(&state).cast_mut().cast(),
                event,
                request,
            )
        };
        state.host.set(native);
        Self { native, state }
    }

    fn load(&self, html: &str) -> Result<oneshot::Receiver<Result<(), String>>, String> {
        let markup = CString::new(html).map_err(|_| "the page contains a null character")?;
        let (sender, receiver) = oneshot::channel();
        *self.state.loaded.borrow_mut() = Some(sender);
        // SAFETY: native code copies markup before returning.
        unsafe { tb_wk_load(self.native, ptr::null(), markup.as_ptr()) };
        Ok(receiver)
    }

    async fn eval(&self, body: &str, args: Value) -> Result<Value, String> {
        self.eval_in(true, false, body, args, None).await
    }

    async fn eval_in(
        &self,
        isolated: bool,
        gesture: bool,
        body: &str,
        args: Value,
        expression: Option<&str>,
    ) -> Result<Value, String> {
        let expression = expression
            .map(CString::new)
            .transpose()
            .map_err(|_| "invalid script expression")?;
        let body = CString::new(body).map_err(|_| "the script contains a null character")?;
        let args = CString::new(args.to_string()).map_err(|_| "invalid script arguments")?;
        let (send, receive) = oneshot::channel::<Result<Vec<u8>, String>>();
        // SAFETY: native code copies the strings and returns the sender through result.
        unsafe {
            tb_wk_eval(
                self.native,
                isolated,
                gesture,
                body.as_ptr(),
                args.as_ptr(),
                expression
                    .as_ref()
                    .map_or(ptr::null(), |value| value.as_ptr()),
                Box::into_raw(Box::new(send)).cast(),
                result,
            )
        };
        let bytes = receive.await.map_err(|_| "WebKit closed the page")??;
        serde_json::from_slice(&bytes).map_err(|why| why.to_string())
    }

    fn size(&self, width: f64, height: f64, dark: bool) {
        // SAFETY: this owned native host is accessed on the main thread.
        unsafe { tb_wk_size(self.native, width, height, dark) };
    }

    async fn snapshot(&self, width: f64, height: f64, scale: f64) -> Result<Vec<u8>, String> {
        let (send, receive) = oneshot::channel::<Result<Vec<u8>, String>>();
        // SAFETY: the native snapshot completion returns this sender once.
        unsafe {
            tb_wk_snapshot(
                self.native,
                width,
                height,
                (width * scale).ceil(),
                Box::into_raw(Box::new(send)).cast(),
                result,
            )
        };
        receive.await.map_err(|_| "WebKit closed the page")?
    }

    fn native_view(&self) -> *mut c_void {
        // SAFETY: this owned host and its WKWebView remain live until Drop.
        unsafe { tb_wk_view(self.native) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: the host was retained by tb_wk_open and closes on the main thread.
        // This detaches callbacks before Rust releases the state.
        unsafe { tb_wk_close(self.native) };
    }
}

pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let width = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(png[20..24].try_into().ok()?);
    Some((width, height))
}

pub fn supports_offline() -> bool {
    // SAFETY: only called from the app's main thread. The shim reads OS capabilities.
    unsafe { tb_wk_supports_offline() }
}
