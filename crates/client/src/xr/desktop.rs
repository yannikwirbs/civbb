//! The window on the desktop while the viewer is in the headset (ADR 0320): shows what the left eye sees, and closing it ends
//! the session. It lives on a thread of its own, as Windows holds that thread while a window is moved. Windows only so far.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use civbb_render::Window;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::platform::windows::EventLoopBuilderExtWindows as _;
use winit::raw_window_handle::{HasWindowHandle as _, RawDisplayHandle, RawWindowHandle, Win32WindowHandle};
use winit::raw_window_handle::{WindowHandle, WindowsDisplayHandle};
use winit::window::WindowId;

const TITLE: &str = "CIVBB: in the headset. Close this window to quit.";

/// The open window; dropping it closes it.
pub(crate) struct Desktop {
    handle: Win32WindowHandle,
    closed: Arc<AtomicBool>,
    end: EventLoopProxy<()>,
    thread: Option<JoinHandle<()>>,
}

/// The window's own thread.
struct Shown {
    window: Option<winit::window::Window>,
    /// Told the window once it is there.
    opened: Option<Sender<Result<Win32WindowHandle, String>>>,
    closed: Arc<AtomicBool>,
}

impl Shown {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<Win32WindowHandle, String> {
        let attrs = winit::window::Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(PhysicalSize::new(960, 720))
            // The console it was started from, or a game beside it, keeps the keyboard.
            .with_active(false);
        let window = event_loop.create_window(attrs).map_err(|e| e.to_string())?;
        let raw = window.window_handle().map(|h: WindowHandle| h.as_raw());
        let handle = match raw.map_err(|e| e.to_string())? {
            RawWindowHandle::Win32(handle) => handle,
            _ => return Err("not a window of Windows".into()),
        };
        self.window = Some(window);
        Ok(handle)
    }
}

impl ApplicationHandler for Shown {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(opened) = self.opened.take() {
            let window = self.open(event_loop);
            if window.is_err() {
                event_loop.exit();
            }
            _ = opened.send(window);
        }
    }

    /// The headset's session is over.
    fn user_event(&mut self, event_loop: &ActiveEventLoop, (): ()) {
        event_loop.exit();
    }

    /// The window stays until the session, which draws into it, is over.
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if event == WindowEvent::CloseRequested {
            self.closed.store(true, Ordering::Relaxed);
        }
    }
}

impl Desktop {
    /// Opens it.
    pub(crate) fn open() -> Result<Self, String> {
        let closed = Arc::new(AtomicBool::new(false));
        let (opened, window) = channel();
        let (proxied, proxy) = channel();
        let mut shown = Shown {
            window: None,
            opened: Some(opened),
            closed: Arc::clone(&closed),
        };
        let thread = std::thread::Builder::new().name("desktop".into()).spawn(move || {
            let event_loop = match EventLoop::builder().with_any_thread(true).build() {
                Ok(event_loop) => event_loop,
                Err(e) => {
                    _ = shown.opened.take().map(|o| o.send(Err(e.to_string())));
                    return;
                }
            };
            _ = proxied.send(event_loop.create_proxy());
            _ = event_loop.run_app(&mut shown);
        });
        let thread = thread.map_err(|e| e.to_string())?;
        let gone = |_| "its thread ended".to_owned();
        let handle = window.recv().map_err(gone)??;
        Ok(Self {
            handle,
            closed,
            end: proxy.recv().map_err(gone)?,
            thread: Some(thread),
        })
    }

    /// The window to draw to, there as long as this is.
    pub(crate) fn window(&self) -> Window {
        Window {
            display: RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            window: RawWindowHandle::Win32(self.handle),
        }
    }

    /// Whether somebody closed it.
    pub(crate) fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        _ = self.end.send_event(());
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use civbb_render::{Context, External, Graph, Load, Monitor, Pass, Renderer, Use, vk};

    use super::*;

    /// Two layers as a headset's, the first one red, are shown in the open window without a validation error; without a device it
    /// skips. `CIVBB_LOOK` keeps the window open for as many seconds.
    #[test]
    fn the_window_opens_and_takes_pictures() {
        let desktop = match Desktop::open() {
            Ok(desktop) => desktop,
            Err(e) => return eprintln!("skipped: {e}"),
        };
        // SAFETY: the window outlives the context, being declared before it.
        let ctx = match unsafe { Context::new(cfg!(debug_assertions), Some(desktop.window())) } {
            Ok(ctx) => ctx,
            Err(e) => return eprintln!("skipped: {e}"),
        };
        let (format, size) = (
            vk::Format::R8G8B8A8_SRGB,
            vk::Extent2D {
                width: 200,
                height: 220,
            },
        );
        let mut renderer = Renderer::external(ctx, format, size.width, size.height).unwrap();
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(size.into())
            .mip_levels(1)
            .array_layers(2)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC);
        let image = (renderer.context())
            .create_image("eyes", &info, vk::ImageAspectFlags::COLOR)
            .unwrap();
        let picture = External {
            image: image.handle,
            view: image.view,
            layers: 2,
            last: Use::ColorAttachment,
        };
        let mut monitor = Monitor::default();
        let seconds = std::env::var("CIVBB_LOOK")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let (start, mut shown) = (std::time::Instant::now(), 0);
        let on = |shown: u32| shown < 5 && start.elapsed().as_secs() < 20 || start.elapsed().as_secs() < seconds;
        while on(shown) {
            let clear = Load::Clear([1.0, 0.0, 0.0, 1.0]);
            let red = |graph: &mut Graph, target| graph.add(Pass::new("red").color(target, clear));
            renderer.frame_into(picture, red).unwrap();
            // SAFETY: always this context, on this thread; the image was just drawn to.
            shown += u32::from(unsafe { monitor.show(renderer.context(), picture, size) }.unwrap());
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        assert!(shown >= 5, "{shown} pictures");
        assert!(!desktop.closed());
        // SAFETY: after the wait nothing is in use.
        unsafe {
            renderer.context().device().device_wait_idle().unwrap();
            monitor.destroy(renderer.context());
            renderer.context().destroy_image(image);
        }
        assert_eq!(renderer.context().validation_errors(), 0);
    }
}
