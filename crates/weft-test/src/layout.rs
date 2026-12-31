//! Layout-tree and pixel snapshots of whole modules, through the client's headless
//! session on the test host.

use weft_client::{App, Session};

use crate::TestHost;

/// Lays out a module at `width` pixels and returns its layout tree as text.
///
/// `target` names the component to mount with its default props. Without one, the
/// module's document is laid out, or its only component.
pub fn layout_module(src: &str, target: Option<&str>, width: f32) -> Result<String, String> {
    let app = App::load(src, target)?;
    let frame = Session::new(&app, TestHost::default())?.frame(width)?;
    Ok(frame.snapshot())
}

/// Renders a module like [`layout_module`] lays it out, and returns a PNG file.
pub fn render_module(src: &str, target: Option<&str>, width: f32) -> Result<Vec<u8>, String> {
    let app = App::load(src, target)?;
    let frame = Session::new(&app, TestHost::default())?.frame(width)?;
    Ok(weft_render::encode_png(&weft_render::render(frame.boxes())))
}
