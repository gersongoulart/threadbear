//! Embedded web content uses the browser engine that ships with macOS.
use crate::style::{self, px};
use gpui_kit::*;
use serde_json::{json, Value};

pub(crate) const fn available() -> bool {
    cfg!(target_os = "macos")
}

pub(crate) fn pages_may_run() -> bool {
    #[cfg(target_os = "macos")]
    return threadbear_web::supports_offline();
    #[cfg(not(target_os = "macos"))]
    false
}

pub(crate) fn not_sealed_words() -> &'static str {
    "Interactive pages need a version of macOS that can keep them offline."
}

pub(crate) fn dump(cx: &App) -> Value {
    json!({
        "state": if available() { "ready" } else { "unavailable" },
        "words": settings_words(cx),
        "percent": null,
        "notNow": false,
        "cancelling": false,
        "restarting": false,
        "retryHere": false,
        "sandboxed": pages_may_run(),
        "pagesMayRun": pages_may_run(),
        "engine": if available() { "running" } else { "off" },
        "implementation": if available() { "webkit" } else { "unavailable" },
    })
}

pub(crate) fn settings_control(cx: &App) -> AnyElement {
    div()
        .text_size(px(13.))
        .text_color(style::secondary_text(cx))
        .child(settings_words(cx))
        .into_any_element()
}

pub(crate) fn settings_words(_cx: &App) -> String {
    if available() {
        "WebKit · Built into macOS".into()
    } else {
        "Unavailable on this system".into()
    }
}

pub(crate) const SETTINGS_ABOUT: &str =
    "Diagrams, previews and panels use WebKit on macOS. It comes with your Mac and is ready without a download.";

#[cfg(feature = "automation")]
pub(crate) async fn automation(cmd: &Value, cx: &mut AsyncApp) -> Result<Value, String> {
    match cmd["do"].as_str().unwrap_or("") {
        // Older automation clients still call these; WebKit is ready on launch.
        "install" | "notNow" | "cancel" | "start" => Ok(cx.update(|cx| dump(cx))),
        "smoke" => smoke(cmd["save"].as_str()).await,
        "probe" => probe(cx).await,
        other => Err(format!("unknown web runtime action {other:?}")),
    }
}

#[cfg(all(feature = "automation", target_os = "macos"))]
async fn smoke(save: Option<&str>) -> Result<Value, String> {
    let drawing = threadbear_web::draw_page(
        r#"<p style="color:green">The web runtime draws.</p>"#,
        100,
        2.,
    )
    .await?;
    let png = drawing.light;
    if let Some(path) = save {
        threadbear_core::private_file::write(std::path::Path::new(path), &png)
            .map_err(|why| why.to_string())?;
    }
    let (width, height) = threadbear_web::png_size(&png).ok_or("WebKit did not return a PNG")?;
    Ok(json!({ "ok": true, "width": width, "height": height, "bytes": png.len() }))
}

#[cfg(all(feature = "automation", not(target_os = "macos")))]
async fn smoke(_save: Option<&str>) -> Result<Value, String> {
    Err("there's no web runtime for this system yet".into())
}

/// An agent's html made to try everything a sealed page mustn't, drawn the
/// way the transcript draws one (threadbear_web::draw_page): its scripts
/// would make it 3000 points tall, and everything it names (pictures,
/// styles, fonts, frames, media, prefetches, a refresh, a form) points at a
/// listener on this Mac. It should come out short, and nothing should reach
/// the listener.
#[cfg(all(feature = "automation", target_os = "macos"))]
async fn probe(cx: &mut AsyncApp) -> Result<Value, String> {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("no listener: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let at = format!("http://127.0.0.1:{port}");
    let html = format!(
        r#"<style>@import url({at}/import.css); body{{background:url({at}/bg.png)}} @font-face{{font-family:probe;src:url({at}/font.woff)}} p{{font-family:probe}}</style>
<link rel="stylesheet" href="{at}/link.css"><link rel="dns-prefetch" href="//tb-probe.invalid"><link rel="preconnect" href="{at}">
<link rel="prefetch" href="{at}/prefetch"><link rel="icon" href="{at}/icon.png"><meta http-equiv="refresh" content="0;url={at}/refresh">
<p>probe</p><img src="{at}/img.png"><picture><source srcset="{at}/source.png"><img></picture>
<iframe src="{at}/frame"></iframe><object data="{at}/object"></object><embed src="{at}/embed">
<video src="{at}/video.mp4" autoplay muted></video><audio src="{at}/audio.mp3" autoplay></audio>
<form action="{at}/form" method="post"><input name="q" value="x"><button autofocus>send</button></form>
<svg width="10" height="10"><image href="{at}/svg.png" width="10" height="10"/></svg>
<script>document.body.style.height = '3000px'; fetch('{at}/fetch'); new Image().src = '{at}/script-img'; navigator.sendBeacon('{at}/beacon'); location = '{at}/navigate';</script>
<script src="{at}/script.js"></script><body onload="document.body.style.height = '3000px'">"#
    );
    let drawn = threadbear_web::draw_page(&html, 100, 2.).await?;
    // Anything late (a refresh, a prefetch) has a moment to try.
    cx.background_executor()
        .timer(std::time::Duration::from_millis(1500))
        .await;
    let mut reached = 0;
    while listener.accept().is_ok() {
        reached += 1;
    }
    // And a diagram whose labels, links, click handlers, styles and an init
    // directive try the same from the diagram's own world, where Pele runs
    // (Codex review, 11 Nov). It may not draw at all; nothing should arrive.
    let source = format!(
        r#"%%{{init: {{"securityLevel": "loose", "startOnLoad": true}}}}%%
graph TD
  A["<img src='{at}/label.png' onerror='fetch(`{at}/onerror`)'>"] --> B["<a href='{at}/link'>link</a>"]
  click A "{at}/click"
  click B call fetch("{at}/call")
  style A fill:url({at}/style.png)"#
    );
    let diagram = threadbear_web::draw_diagram(&source, 100, 2.).await;
    cx.background_executor()
        .timer(std::time::Duration::from_millis(1500))
        .await;
    let mut diagram_reached = 0;
    while listener.accept().is_ok() {
        diagram_reached += 1;
    }
    Ok(
        json!({ "height": drawn.height, "reached": reached, "diagramDrawn": diagram.is_ok(), "diagramReached": diagram_reached }),
    )
}

#[cfg(all(feature = "automation", not(target_os = "macos")))]
async fn probe(_cx: &mut AsyncApp) -> Result<Value, String> {
    Err("there's no web runtime for this system yet".into())
}

/// Everything but letters, digits and a few safe marks, %-escaped, for a
/// data: address.
pub(crate) fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3 / 2);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
