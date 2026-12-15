//! Offscreen snapshots and full-size sealed pages using the system engine.
use super::{Resource, View};
use crate::Drawn;
use futures::channel::oneshot;
use serde_json::json;
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use threadbear_core::rich_block as rich;

const PELE: &str = include_str!("../../../../shared/rich/pele.js");
const PICTURE_ORIGIN: &str = "tb-preview://pictures";
const PAGE_WIDTH: f64 = 720.;
const PAGE_MAX_WIDTH: f64 = 1160.;
const PAGE_MAX_HEIGHT: f64 = 1600.;
const PAGE_MAX_PIXELS: f64 = PAGE_WIDTH * PAGE_MAX_HEIGHT * 4.;

async fn ready(view: &View, html: &str) -> Result<(), String> {
    view.load(html)?
        .await
        .map_err(|_| "WebKit closed the page")?
}

pub async fn draw_diagram(source: &str, zoom: u32, scale: f32) -> Result<Drawn, String> {
    let view = View::sealed(std::ptr::null_mut());
    ready(&view, &rich::diagram_page()).await?;
    let body = format!("{PELE}\nreturn (function (source, dark, fontSize, maxSide, maxArea) {{{}}})(source, dark, fontSize, maxSide, maxArea);", rich::DRAW_SCRIPT);
    let mut looks = Vec::new();
    for dark in [true, false] {
        view.size(1200., 900., dark);
        let rendered = view
            .eval(
                &body,
                json!({
                    "source": source, "dark": dark, "fontSize": 14. * f64::from(zoom) / 100.,
                    "maxSide": rich::DIAGRAM_MAX_SIDE, "maxArea": rich::DIAGRAM_MAX_AREA,
                }),
            )
            .await?;
        if let Some(error) = rendered["error"].as_str() {
            return Err(error.into());
        }
        let width = rendered["width"]
            .as_f64()
            .filter(|w| *w > 0.)
            .ok_or("empty diagram width")?;
        let height = rendered["height"]
            .as_f64()
            .filter(|h| *h > 0.)
            .ok_or("empty diagram height")?;
        let svg = rendered["svg"].as_str().ok_or("empty diagram")?.to_owned();
        view.size(width, height, dark);
        let pixels = f64::from(scale) * (1_000_000. / (width * height)).sqrt().min(1.);
        let png = view.snapshot(width, height, pixels).await?;
        looks.push((width, height, svg, png));
    }
    let light = looks.pop().ok_or("missing light diagram")?;
    let dark = looks.pop().ok_or("missing dark diagram")?;
    Ok(Drawn {
        width: dark.0 as f32,
        height: dark.1 as f32,
        clipped: false,
        window_page: rich::diagram_pane_page(&dark.2, &light.2, "Diagram"),
        dark: dark.3,
        light: light.3,
    })
}

async fn prepare(html: String) -> Result<(String, HashMap<String, Resource>), String> {
    let (send, receive) = oneshot::channel();
    std::thread::spawn(move || {
        let shelf = crate::pictures::Shelf::at(PICTURE_ORIGIN.into());
        // Change only the first occurrence, in Threadbear's own CSP.
        let html = html.replacen(threadbear_core::data_pictures::ORIGIN, PICTURE_ORIGIN, 1);
        let rewritten = shelf.take_from(&html);
        let mut resources = HashMap::new();
        for index in 0..crate::pictures::MAX_PICTURES {
            let address = shelf.address(index);
            if let Ok(picture) = shelf.made(index) {
                resources.insert(
                    address,
                    Resource {
                        mime: CString::from(c"image/png"),
                        picture,
                    },
                );
            }
        }
        let _ = send.send((rewritten, resources));
    });
    receive
        .await
        .map_err(|_| "the page's images could not be prepared".into())
}

pub async fn draw_page(source: &str, zoom: u32, scale: f32) -> Result<Drawn, String> {
    let page = rich::html_page(source);
    let (html, resources) = prepare(page.clone()).await?;
    let view = View::sealed(std::ptr::null_mut());
    *view.state.resources.borrow_mut() = resources;
    ready(&view, &html).await?;
    let zoom = f64::from(zoom.max(10)) / 100.;
    let mut looks = Vec::new();
    for dark in [true, false] {
        let base_width = (PAGE_WIDTH / zoom).ceil();
        let max_width = (PAGE_MAX_WIDTH / zoom).floor();
        view.size(base_width, 1., dark);
        let content = view
            .eval("return document.documentElement.scrollWidth;", json!({}))
            .await?;
        let content_width = content.as_f64().unwrap_or(base_width).max(base_width);
        let width = content_width.min(max_width);
        view.size(width, 1., dark);
        let content = view
            .eval("return document.documentElement.scrollHeight;", json!({}))
            .await?;
        let content_height = content.as_f64().unwrap_or(1.).max(1.);
        let height = content_height.min((PAGE_MAX_HEIGHT / zoom).floor());
        view.size(width, height, dark);
        let area = (width * zoom) * (height * zoom);
        let pixels = (PAGE_MAX_PIXELS / area).sqrt().min(f64::from(scale) * 1.5) * zoom;
        let png = view.snapshot(width, height, pixels).await?;
        looks.push((
            width * zoom,
            height * zoom,
            content_width > max_width || content_height > height,
            png,
        ));
    }
    let light = looks.pop().ok_or("missing light page")?;
    let dark = looks.pop().ok_or("missing dark page")?;
    Ok(Drawn {
        width: dark.0.max(light.0) as f32,
        height: dark.1.max(light.1) as f32,
        clipped: dark.2 || light.2,
        window_page: page,
        dark: dark.3,
        light: light.3,
    })
}

pub struct Page(View);

impl Page {
    /// # Safety
    /// The parent must be a live AppKit view, accessed on the main thread.
    pub unsafe fn sealed(parent: *mut c_void) -> Result<Self, String> {
        if parent.is_null() {
            return Err("the window has no view to put the page in".into());
        }
        Ok(Self(View::sealed(parent)))
    }

    pub async fn load(&self, html: String) -> Result<(), String> {
        let (html, resources) = prepare(html).await?;
        *self.0.state.resources.borrow_mut() = resources;
        ready(&self.0, &html).await
    }

    pub fn set_bounds(&self, x: f32, y: f32, width: f32, height: f32) {
        // SAFETY: the view's WKWebView is retained by Page and accessed on the main thread.
        unsafe {
            super::tb_view_set_frame(
                self.0.native_view(),
                x.into(),
                y.into(),
                width.into(),
                height.into(),
            )
        };
    }

    pub fn set_hidden(&self, hidden: bool) {
        // SAFETY: the view's WKWebView is retained by Page and accessed on the main thread.
        unsafe { super::tb_view_set_hidden(self.0.native_view(), hidden) };
    }
}
