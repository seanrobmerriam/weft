//! The desktop window: winit for the window and input, softbuffer to show the software
//! rasterizer's pixels.

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;

use softbuffer::{Context, Surface};
use weft_script::Value;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::{App, ClientHost, Frame, Session};

/// Opens `app` in a window and runs it until the window closes.
///
/// Each redraw lays the view out at the window's width in layout pixels and paints it
/// at the window's scale. A left click runs the `on:click` under the pointer, and
/// timers fire on the real clock. Commands the client can't run yet are reported on
/// standard error, once each.
pub fn run(app: &App) -> Result<(), String> {
    let session = Session::new(app, ClientHost::default())?;
    let event_loop = EventLoop::new().map_err(|e| format!("can't open a window: {e}"))?;
    let mut state = State {
        title: app.title().to_string(),
        session,
        view: None,
        frame: None,
        cursor: PhysicalPosition::new(0.0, 0.0),
        error: None,
        reported: 0,
    };
    event_loop
        .run_app(&mut state)
        .map_err(|e| format!("the window closed with an error: {e}"))?;
    match state.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct View {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct State<'a> {
    title: String,
    session: Session<'a, ClientHost>,
    view: Option<View>,
    frame: Option<Frame>,
    cursor: PhysicalPosition<f64>,
    error: Option<String>,
    reported: usize,
}

impl State<'_> {
    fn fail(&mut self, el: &ActiveEventLoop, message: String) {
        self.error = Some(message);
        el.exit();
    }

    fn redraw(&mut self, el: &ActiveEventLoop) {
        let Some(view) = &mut self.view else {
            return;
        };
        let size = view.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        let scale = view.window.scale_factor() as f32;
        let frame = match self.session.frame(size.width as f32 / scale) {
            Ok(f) => f,
            Err(e) if self.frame.is_none() => return self.fail(el, e),
            Err(e) => {
                eprintln!("weft: {e}");
                return;
            }
        };
        let canvas = frame.paint(size.width as usize, size.height as usize, scale);
        if let Err(e) = present(&mut view.surface, w, h, &canvas) {
            return self.fail(el, e);
        }
        self.frame = Some(frame);
    }

    fn request_redraw(&self) {
        if let Some(view) = &self.view {
            view.window.request_redraw();
        }
    }
}

fn present(
    surface: &mut Surface<Rc<Window>, Rc<Window>>,
    w: NonZeroU32,
    h: NonZeroU32,
    canvas: &weft_render::Canvas,
) -> Result<(), String> {
    surface
        .resize(w, h)
        .map_err(|e| format!("can't size the window's surface: {e}"))?;
    let mut buffer = surface
        .buffer_mut()
        .map_err(|e| format!("can't draw to the window: {e}"))?;
    let width = canvas.width;
    for (i, px) in buffer.iter_mut().enumerate() {
        let [r, g, b, _] = canvas.pixel(i % width, i / width).0;
        *px = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
    }
    buffer
        .present()
        .map_err(|e| format!("can't show the frame: {e}"))
}

impl ApplicationHandler for State<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(800.0, 600.0));
        let window = match el.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => return self.fail(el, format!("can't open a window: {e}")),
        };
        let context = match Context::new(window.clone()) {
            Ok(c) => c,
            Err(e) => return self.fail(el, format!("can't reach the display: {e}")),
        };
        let surface = match Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(e) => return self.fail(el, format!("can't make the window's surface: {e}")),
        };
        self.view = Some(View { window, surface });
        self.request_redraw();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.request_redraw()
            }
            WindowEvent::RedrawRequested => self.redraw(el),
            WindowEvent::CursorMoved { position, .. } => self.cursor = position,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (Some(view), Some(frame)) = (&self.view, &self.frame) else {
                    return;
                };
                let scale = view.window.scale_factor();
                let (x, y) = (self.cursor.x / scale, self.cursor.y / scale);
                match self.session.click(frame, x as f32, y as f32) {
                    Ok(true) => self.request_redraw(),
                    Ok(false) => {}
                    Err(e) => eprintln!("weft: {e}"),
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let due = self.session.host_mut().due(Instant::now());
        let fired = !due.is_empty();
        for handle in due {
            if let Err(e) = self.session.complete(handle, Value::Unit) {
                eprintln!("weft: {e}");
            }
        }
        if fired {
            self.request_redraw();
        }
        let host = self.session.host_mut();
        for name in &host.unsupported()[self.reported..] {
            eprintln!("weft: `{name}` isn't supported by the client yet, so it never finishes");
        }
        self.reported = host.unsupported().len();
        el.set_control_flow(match host.next_deadline() {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}
