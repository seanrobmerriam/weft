//! The desktop client host: window, input, network, storage and capability prompts.
//!
//! [`App`] loads a module and [`Session`] runs it: it mounts the component, styles and
//! lays out each [`Frame`], and turns clicks into messages. The session needs no
//! window, so the test runner, `weft layout` and `weft render` use it too. With the
//! `window` feature (on by default), [`run`] opens it in a desktop window, painted by
//! the software rasterizer.

mod host;
mod scene;
#[cfg(feature = "window")]
mod window;

pub use host::ClientHost;
pub use scene::{App, Frame, Session};
#[cfg(feature = "window")]
pub use window::run;
