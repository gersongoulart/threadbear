use super::{text, View};
use crate::panel_rules::{browse, popup, site, Browse, Event, Kind, LeaveGate, Popup};
use crate::preview_rules::{self, PreviewSite};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures::channel::{mpsc, oneshot};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::rc::Rc;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;
use std::time::Instant;

extern "C" {
    fn tb_wk_panel_policy(
        host: *mut c_void,
        policy: extern "C" fn(*mut c_void, *const c_char, bool, bool) -> i32,
        subframes: bool,
    );
    fn tb_wk_user_script(host: *mut c_void, source: *const c_char, isolated: bool, main_only: bool);
    fn tb_wk_keep_request(host: *mut c_void, task: *mut c_void) -> *mut c_void;
    fn tb_wk_finish_request(
        token: *mut c_void,
        mime: *const c_char,
        policy: *const c_char,
        bytes: *const u8,
        size: usize,
    );
    fn tb_wk_property(
        host: *mut c_void,
        property: i32,
        context: *mut c_void,
        result: extern "C" fn(*mut c_void, *const c_char),
    );
    fn tb_wk_can_go_back(host: *mut c_void) -> bool;
    fn tb_wk_loading(host: *mut c_void) -> bool;
    fn tb_wk_go_back(host: *mut c_void);
    fn tb_wk_zoom(host: *mut c_void, factor: f64);
    fn tb_wk_focus(host: *mut c_void);
    fn tb_wk_accepts_scripted_drop(host: *mut c_void) -> bool;
    fn tb_wk_edit(host: *mut c_void, name: *const c_char);
    fn tb_wk_media(host: *mut c_void, hidden: bool);
    fn tb_view_set_parent(view: *mut c_void, parent: *mut c_void);
    fn tb_view_has_keyboard(view: *mut c_void) -> bool;
    fn tb_view_watch_input(view: *mut c_void);
    fn tb_view_watch_focus(
        view: *mut c_void,
        callback: extern "C" fn(*mut c_void),
        context: *mut c_void,
    );
    fn tb_view_unwatch_focus(view: *mut c_void);
    fn tb_view_note_input(view: *mut c_void);
    fn tb_view_input_count(view: *mut c_void) -> u64;
}

const PREVIEW_SCHEME: &str = "tb-preview://";

struct Work {
    token: usize,
    url: String,
}

struct Preview {
    address: String,
    worker: SyncSender<Work>,
}

impl Preview {
    fn new(mut preview: PreviewSite) -> Result<Self, String> {
        let origin = preview.origin.replacen("https://", PREVIEW_SCHEME, 1);
        let address = preview.page_url().replacen("https://", PREVIEW_SCHEME, 1);
        let pictures = format!("{origin}/.threadbear-pictures-{}", crate::pictures::token());
        preview.shelf = crate::pictures::Shelf::at(pictures.clone());
        let policy = CString::new(
            preview_rules::policy(preview.scripts, preview.workers)
                .replace(threadbear_core::data_pictures::ORIGIN, &origin),
        )
        .map_err(|_| "invalid preview policy")?;
        let (worker, queue) = sync_channel::<Work>(32);
        std::thread::spawn(move || {
            for work in queue {
                let answer = if let Some(number) = work
                    .url
                    .strip_prefix(&pictures)
                    .and_then(|path| path.strip_prefix('/'))
                    .and_then(|n| n.parse().ok())
                {
                    preview
                        .shelf
                        .made(number)
                        .ok()
                        .map(|image| ("image/png".to_owned(), image.png.clone()))
                } else if let Some(path) = preview_rules::own_path(&work.url, &origin) {
                    let original = work.url.replacen(PREVIEW_SCHEME, "https://", 1);
                    preview_rules::asked_address(&original, &preview.origin)
                        .and_then(|asked| preview_rules::answer_for(&preview, &asked, &path, false))
                } else {
                    None
                };
                respond(work.token, answer, Some(&policy));
            }
        });
        Ok(Self { address, worker })
    }
}

fn respond(token: usize, answer: Option<(String, Arc<[u8]>)>, policy: Option<&CString>) {
    let mime = answer
        .as_ref()
        .and_then(|(mime, _)| CString::new(mime.as_str()).ok());
    let bytes = answer
        .as_ref()
        .map(|(_, bytes)| bytes.as_ref())
        .unwrap_or_default();
    // SAFETY: token was produced by tb_wk_keep_request and each Work consumes it
    // once. The native helper copies these args and sends the answer on the main thread.
    unsafe {
        tb_wk_finish_request(
            token as *mut c_void,
            mime.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
            policy.map_or(ptr::null(), |s| s.as_ptr()),
            bytes.as_ptr(),
            bytes.len(),
        );
    }
}

pub(super) struct PanelState {
    own: RefCell<String>,
    home: RefCell<String>,
    sender: mpsc::UnboundedSender<Event>,
    loads: Cell<u32>,
    convex: bool,
    preview: Option<Preview>,
    gate: RefCell<LeaveGate>,
}

impl PanelState {
    pub(super) fn event(&self, event: i32) {
        if event == 2 {
            self.loads.set(self.loads.get().saturating_add(1));
        }
        let _ = self.sender.unbounded_send(Event::Changed);
    }

    pub(super) fn request(&self, host: *mut c_void, url: &str, task: *mut c_void) -> bool {
        let Some(preview) = &self.preview else {
            return false;
        };
        // SAFETY: native passes a live scheme task and host on the main thread.
        let token = unsafe { tb_wk_keep_request(host, task) } as usize;
        if preview
            .worker
            .try_send(Work {
                token,
                url: url.into(),
            })
            .is_err()
        {
            respond(token, None, None);
        }
        true
    }
}

extern "C" fn focused(context: *mut c_void) {
    // SAFETY: the panel retains the state until Drop removes the native observer.
    let state = unsafe { &*context.cast::<super::State>() };
    if let Some(panel) = state.panel.borrow().as_ref() {
        let _ = panel.sender.unbounded_send(Event::Focused);
    }
}

extern "C" fn navigation(
    context: *mut c_void,
    url: *const c_char,
    gesture: bool,
    new_window: bool,
) -> i32 {
    // SAFETY: the retained View owns this state and receives navigation on the main thread.
    let state = unsafe { &*context.cast::<super::State>() };
    let panel = state.panel.borrow();
    let Some(panel) = panel.as_ref() else {
        return 0;
    };
    let url = text(url);
    let decision = if new_window {
        match popup(&url, &panel.home.borrow(), panel.convex, gesture) {
            Popup::LoadHere => Browse::Stay,
            Popup::Leave => Browse::Leave,
            Popup::Drop => Browse::Drop,
        }
    } else {
        browse(
            &url,
            &panel.home.borrow(),
            &panel.own.borrow(),
            panel.convex,
            gesture,
            false,
        )
    };
    match decision {
        Browse::Stay => 1,
        Browse::Leave => {
            // SAFETY: the native view remains attached to the live host through this callback.
            let input = unsafe { tb_view_input_count(super::tb_wk_view(state.host.get())) };
            if input > 0 && panel.gate.borrow_mut().allow(Instant::now(), input) {
                let _ = panel.sender.unbounded_send(Event::Leave(url));
            }
            0
        }
        Browse::Drop => 0,
    }
}

pub struct PanelPage {
    view: Rc<View>,
    parent: Cell<*mut c_void>,
    bounds: Cell<(f32, f32, f32, f32)>,
    hidden: Cell<bool>,
    local_convex: bool,
    blocks_copy: bool,
}

impl PanelPage {
    pub fn open(
        parent: *mut c_void,
        url: &str,
        kind: Kind,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), String> {
        if parent.is_null() {
            return Err("the window has no view to hold the panel".into());
        }
        let (sender, receiver) = mpsc::unbounded();
        let (offline, scripts) = match &kind {
            Kind::Preview(preview) => (true, preview.scripts),
            _ => (false, true),
        };
        let convex = matches!(kind, Kind::Convex { .. });
        let local_convex = matches!(kind, Kind::Convex { local: true, .. });
        let view = Rc::new(View::open(parent, offline, scripts, convex));
        let mut initial = url.to_owned();
        let preview = if let Kind::Preview(preview) = &kind {
            let preview = Preview::new(preview.clone())?;
            initial = preview.address.clone();
            Some(preview)
        } else {
            None
        };
        *view.state.panel.borrow_mut() = Some(PanelState {
            own: RefCell::new(initial.clone()),
            home: RefCell::new(site(url).unwrap_or_default()),
            sender,
            loads: Cell::new(0),
            convex,
            preview,
            gate: RefCell::new(LeaveGate::default()),
        });
        // SAFETY: the host and native view are alive on the main thread.
        unsafe {
            tb_wk_panel_policy(view.native, navigation, offline);
            tb_view_watch_input(view.native_view());
        }
        if offline && scripts {
            script(&view, preview_rules::CLIPBOARD_GUARD, false, false)?;
            script(&view, preview_rules::COPY_GUARD, true, false)?;
        }
        if let Kind::Convex {
            credentials_script, ..
        } = kind
        {
            script(&view, &credentials_script, false, true)?;
        }
        load(&view, &initial)?;
        // SAFETY: the view retains the state and PanelPage::drop unregisters.
        unsafe {
            tb_view_watch_focus(
                view.native_view(),
                focused,
                Rc::as_ptr(&view.state).cast_mut().cast(),
            );
        }
        Ok((
            Self {
                view,
                parent: Cell::new(parent),
                bounds: Cell::default(),
                hidden: Cell::new(true),
                local_convex,
                blocks_copy: offline && scripts,
            },
            receiver,
        ))
    }

    pub fn load(&self, url: &str) {
        {
            let panel = self.view.state.panel.borrow();
            let Some(panel) = panel.as_ref() else { return };
            if panel.preview.is_some() {
                let _ = load(&self.view, &panel.own.borrow());
                return;
            }
            *panel.own.borrow_mut() = url.into();
            *panel.home.borrow_mut() = site(url).unwrap_or_default();
        }
        let _ = load(&self.view, url);
    }

    pub fn visit(&self, url: &str) {
        let same = self
            .view
            .state
            .panel
            .borrow()
            .as_ref()
            .is_some_and(|panel| site(url).is_some_and(|target| target == *panel.home.borrow()));
        if same {
            let _ = load(&self.view, url);
        }
    }

    pub fn reload(&self) {
        let url = self
            .view
            .state
            .panel
            .borrow()
            .as_ref()
            .map(|panel| panel.own.borrow().clone());
        if let Some(url) = url {
            self.load(&url);
        }
    }

    pub fn can_go_back(&self) -> bool {
        // SAFETY: the native host is alive and this runs on the main thread.
        unsafe { tb_wk_can_go_back(self.view.native) }
    }
    pub fn loading(&self) -> bool {
        // SAFETY: the native host is alive and this runs on the main thread.
        unsafe { tb_wk_loading(self.view.native) }
    }
    pub fn loads(&self) -> u32 {
        self.view
            .state
            .panel
            .borrow()
            .as_ref()
            .map_or(0, |panel| panel.loads.get())
    }
    pub fn reaches_this_mac(&self) -> bool {
        self.local_convex
    }
    pub fn title(&self) -> String {
        property(&self.view, 0)
    }
    pub fn address(&self) -> String {
        property(&self.view, 1)
    }
    pub fn go_back(&self) {
        // SAFETY: the native host is alive and this runs on the main thread.
        unsafe { tb_wk_go_back(self.view.native) }
    }

    /// # Safety
    /// The parent is a live AppKit view. Call on the main thread.
    pub unsafe fn move_to(&self, parent: *mut c_void) {
        if !parent.is_null() && self.parent.get() != parent {
            // SAFETY: the caller supplies the live parent; Page owns its own native view.
            unsafe { tb_view_set_parent(self.view.native_view(), parent) };
            self.parent.set(parent);
        }
    }
    pub fn parent(&self) -> *mut c_void {
        self.parent.get()
    }
    pub fn set_bounds(&self, x: f32, y: f32, w: f32, h: f32, _parent_height: f32) {
        self.bounds.set((x, y, w, h));
        // SAFETY: the native view is alive and this runs on the main thread.
        unsafe {
            super::tb_view_set_frame(
                self.view.native_view(),
                x.into(),
                y.into(),
                w.into(),
                h.into(),
            )
        };
    }
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        self.bounds.get()
    }
    pub fn picture_size(&self) -> Option<(f64, f64)> {
        let (_, _, w, h) = self.bounds.get();
        (w > 0. && h > 0.).then_some((w.into(), h.into()))
    }
    pub fn set_zoom_factor(&self, factor: f64) {
        if preview_rules::zoom_level(factor).is_some() {
            // SAFETY: the native host is alive and this runs on the main thread.
            unsafe { tb_wk_zoom(self.view.native, factor) };
        }
    }
    pub fn hidden(&self) -> bool {
        self.hidden.get()
    }
    pub fn muted(&self) -> bool {
        self.hidden()
    }
    pub fn set_hidden(&self, hidden: bool) {
        if hidden != self.hidden.replace(hidden) {
            // SAFETY: the native host is alive and this runs on the main thread.
            unsafe {
                super::tb_view_set_hidden(self.view.native_view(), hidden);
                tb_wk_media(self.view.native, hidden);
            }
        }
    }
    pub fn has_keyboard(&self) -> bool {
        // SAFETY: the native view is alive and this runs on the main thread.
        unsafe { tb_view_has_keyboard(self.view.native_view()) }
    }
    pub fn input_count(&self) -> u64 {
        // SAFETY: the native view is alive and this runs on the main thread.
        unsafe { tb_view_input_count(self.view.native_view()) }
    }
    pub fn note_input(&self) {
        // SAFETY: the native view is alive and this runs on the main thread.
        unsafe { tb_view_note_input(self.view.native_view()) }
    }
    pub fn focus(&self) {
        // SAFETY: the native host is alive and this runs on the main thread.
        unsafe { tb_wk_focus(self.view.native) };
    }
    pub fn edit(&self, command: &str) {
        if self.blocks_copy && matches!(command, "copy" | "cut") {
            return;
        }
        if let Ok(name) = CString::new(command) {
            // SAFETY: the native host and name are alive, and this runs on the main thread.
            unsafe { tb_wk_edit(self.view.native, name.as_ptr()) };
        }
    }

    /// Keep the app's existing snapshot and script response shapes while the implementation
    /// uses WebKit rather than a remote debugging port.
    pub async fn devtools(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, String>, oneshot::Canceled> {
        let result = match method {
            "Runtime.evaluate" => {
                let expression = params["expression"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .trim_end_matches(';');
                // This expression is supplied by GPUI's pin script or by explicit automation.
                let task = format!("return await ({expression}\n);");
                self.view
                    .eval_in(
                        false,
                        params["userGesture"].as_bool().unwrap_or(false),
                        &task,
                        json!({}),
                        Some(expression),
                    )
                    .await
                    .map(|value| json!({"result":{"value":value}}))
            }
            "Page.captureScreenshot" => {
                let (_, _, width, height) = self.bounds();
                if width > 0. && height > 0. {
                    self.view
                        .snapshot(width.into(), height.into(), 2.)
                        .await
                        .map(|png| json!({"data":STANDARD.encode(&png)}))
                } else {
                    Err("the panel has no visible bounds".into())
                }
            }
            "Emulation.setFocusEmulationEnabled" => Ok(json!({})),
            "Input.dispatchDragEvent" => {
                // SAFETY: the native host is alive and this runs on the main thread.
                if unsafe { tb_wk_accepts_scripted_drop(self.view.native) } {
                    Err("the web panel accepted a file drop".into())
                } else {
                    Ok(json!({}))
                }
            }
            _ => Err(format!("WebKit does not expose {method}")),
        };
        Ok(result)
    }
}

impl Drop for PanelPage {
    fn drop(&mut self) {
        // SAFETY: the view and its callback context are live on the main thread.
        unsafe { tb_view_unwatch_focus(self.view.native_view()) };
    }
}

fn load(view: &View, url: &str) -> Result<(), String> {
    let url = CString::new(url).map_err(|_| "invalid page address")?;
    // SAFETY: the native host is alive, and the framework copies the address.
    unsafe { super::tb_wk_load(view.native, url.as_ptr(), ptr::null()) };
    Ok(())
}

fn script(view: &View, code: &str, isolated: bool, main_only: bool) -> Result<(), String> {
    let code = CString::new(code).map_err(|_| "invalid page script")?;
    // SAFETY: the native host is alive, and the framework copies the script.
    unsafe { tb_wk_user_script(view.native, code.as_ptr(), isolated, main_only) };
    Ok(())
}

fn property(view: &View, prop: i32) -> String {
    extern "C" fn copy(context: *mut c_void, value: *const c_char) {
        // SAFETY: the function receives the pointer to the caller's temporary String.
        unsafe { *context.cast::<String>() = text(value) };
    }
    let mut value = String::new();
    // SAFETY: the host and out parameter stay alive through this synchronous call.
    unsafe { tb_wk_property(view.native, prop, (&mut value as *mut String).cast(), copy) };
    value
}
