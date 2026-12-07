//! The window: egui on winit and wgpu, put together here rather than by
//! eframe, which makes its GPU device once; the content's picture drawn on
//! the device by its engine's painter (gpu.rs), egui over it. A device can
//! be lost (a hang the driver resets, memory running out): then all that
//! lives on it is made again, and the window goes on from where it was,
//! the world and what engines made of it kept. Hangs were seen after minutes
//! of walking on Intel UHD with Mesa, never headless.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use web_time::Instant;

use egui_wgpu::wgpu;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::engine::Picture;
use crate::gpu::{self, Easel};

/** What the window shows. */
pub trait Content {
    /** egui's ui for a frame. */
    fn ui(&mut self, ui: &mut egui::Ui);
    /** What the ui last asked to draw, and where it shows, under egui's. */
    fn picture(&self) -> Option<(&dyn Picture, egui::Rect)>;
    /** What it showed last, for a report. */
    fn describe(&self) -> String;
    /** The frame drawn on `easel`: where its time went. */
    fn drawn(&mut self, times: Times, easel: &mut Easel);
}

/**
 * Where a frame's time went, in ms, on the main thread: the content's ui
 * (Content::ui), the painter's upload and its frame's commands, waiting
 * for the window's next image (the GPU still on frames before), and the
 * rest; and since the frame before began.
 */
#[derive(Clone, Copy, Default)]
pub struct Times {
    pub ui: f64,
    pub upload: f64,
    pub waiting: f64,
    pub rest: f64,
    pub since: f64,
}

/** Shows `content` in a window until it is closed. */
pub fn run(title: &str, size: [f64; 2], content: impl Content + 'static) {
    let event_loop = EventLoop::new().expect("an event loop");
    let instance = gpu::instance();
    let arrived = Default::default();
    let windowed = Windowed { title: title.to_string(), size, content, instance, open: None, arrived, next: None, last: None };
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut windowed = windowed;
        event_loop.run_app(&mut windowed).expect("the event loop");
    }
    // A browser's loop is the page's: it goes on after this returns.
    #[cfg(target_arch = "wasm32")]
    winit::platform::web::EventLoopExtWebSys::spawn_app(event_loop, windowed);
}

struct Windowed<C> {
    title: String,
    /** In points; a browser's page sizes its own. */
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    size: [f64; 2],
    content: C,
    instance: wgpu::Instance,
    open: Option<Open>,
    arrived: Arrived,
    /** When egui wants the next frame. */
    next: Option<Instant>,
    /** When the last frame began. */
    last: Option<Instant>,
}

/** A window's GPU, made: in a browser it comes later, a redraw asked for with it (Windowed::make). */
type Arrived = Rc<RefCell<Option<(Arc<Window>, Gpu)>>>;

/** A window open: it, egui's state for it, and its GPU. */
struct Open {
    window: Arc<Window>,
    egui: egui_winit::State,
    gpu: Gpu,
}

/** What lives on a GPU device: the easel (the device, and the painter on it), the window's surface on it, and egui's renderer. */
struct Gpu {
    easel: Easel,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    /** Set, with what wgpu said, once the device is lost. */
    lost: Arc<(AtomicBool, Mutex<String>)>,
}

/** The device is lost, wgpu says why. */
struct Lost(String);

impl Gpu {
    async fn new(instance: wgpu::Instance, window: Arc<Window>) -> Gpu {
        let surface = instance.create_surface(window.clone()).expect("a surface");
        let options = wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() };
        let adapter = instance.request_adapter(&options).await.expect("an adapter");
        let descriptor = wgpu::DeviceDescriptor {
            required_limits: gpu::limits(&adapter),
            required_features: gpu::features(&adapter),
            ..Default::default()
        };
        let (device, queue) = adapter.request_device(&descriptor).await.expect("a device");
        let lost = Arc::new((AtomicBool::new(false), Mutex::new(String::new())));
        let on_lost = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            if reason != wgpu::DeviceLostReason::Destroyed {
                *on_lost.1.lock().unwrap_or_else(|e| e.into_inner()) = message;
                on_lost.0.store(true, Ordering::SeqCst);
            }
        });
        let format = egui_wgpu::preferred_framebuffer_format(&surface.get_capabilities(&adapter).formats).expect("a surface format");
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            format,
            view_formats: vec![format],
            present_mode: wgpu::PresentMode::AutoNoVsync,
            ..surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("the surface on this adapter")
        };
        surface.configure(&device, &config);
        let renderer = egui_wgpu::Renderer::new(&device, format, Default::default());
        Gpu { easel: Easel::new(device, queue, format), surface, config, renderer, lost }
    }

    fn check(&self) -> Result<(), Lost> {
        match self.lost.0.load(Ordering::SeqCst) {
            true => Err(Lost(self.lost.1.lock().unwrap_or_else(|e| e.into_inner()).clone())),
            false => Ok(()),
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.easel.device, &self.config);
        }
    }

    /** Draws the content's picture, then egui's `output` over it, and shows them: how long the upload and the wait for the window's image took. */
    fn draw(&mut self, window: &Window, content: &impl Content, output: egui::FullOutput, ctx: &egui::Context) -> Result<[f64; 2], Lost> {
        let start = Instant::now();
        let pixels_per_point = output.pixels_per_point;
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [self.config.width, self.config.height], pixels_per_point };
        self.check()?;
        // Where the picture shows, if anywhere: drawn now, shown under egui's.
        let shown = content.picture().and_then(|(picture, rect)| {
            let viewport = egui::epaint::ViewportInPixels::from_points(&rect, pixels_per_point, screen.size_in_pixels);
            let pixels = [viewport.width_px as u32, viewport.height_px as u32];
            (pixels[0] > 0 && pixels[1] > 0).then(|| {
                self.easel.draw(picture, pixels);
                viewport
            })
        });
        let uploaded = Instant::now();
        // A lost device shows when used: here, before egui's renderer uses it (it panics on a lost one).
        self.check()?;
        let Easel { device, queue, .. } = &self.easel;
        for (id, images) in &output.textures_delta.set {
            for image in images {
                self.renderer.update_texture(device, queue, *id, image);
            }
        }
        let jobs = ctx.tessellate(output.shapes, pixels_per_point);
        let mut encoder = device.create_command_encoder(&Default::default());
        let commands = self.renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        let asked = Instant::now();
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Some(texture),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(device, &self.config);
                None
            }
            _ => None,
        };
        let waiting = asked.elapsed();
        if let Some(texture) = &texture {
            let target = texture.texture.create_view(&Default::default());
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            if let Some(v) = &shown {
                pass.set_viewport(v.left_px as f32, v.top_px as f32, v.width_px as f32, v.height_px as f32, 0.0, 1.0);
                self.easel.show(&mut pass);
            }
            self.renderer.render(&mut pass, &jobs, &screen);
        }
        queue.submit(commands.into_iter().chain([encoder.finish()]));
        if let Some(texture) = texture {
            window.pre_present_notify();
            queue.present(texture);
        }
        for id in &output.textures_delta.free {
            self.renderer.free_texture(id);
        }
        self.check()?;
        Ok([(uploaded - start).as_secs_f64() * 1000.0, waiting.as_secs_f64() * 1000.0])
    }
}

impl<C: Content> Windowed<C> {
    /** Has the window's GPU made anew, to open the window with once made (`opened`): here, or in a browser, later. */
    fn make(&self, window: Arc<Window>) {
        let (gpu, arrived) = (Gpu::new(self.instance.clone(), window.clone()), self.arrived.clone());
        #[cfg(not(target_arch = "wasm32"))]
        arrived.replace(Some((window, pollster::block_on(gpu))));
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let gpu = gpu.await;
            window.request_redraw();
            arrived.replace(Some((window, gpu)));
        });
    }

    /** Opens the window whose GPU was made, if one was (with egui's state anew, so that it uploads its textures again). */
    fn opened(&mut self) {
        let Some((window, gpu)) = self.arrived.take() else { return };

        let most = gpu.easel.device.limits().max_texture_dimension_2d as usize;
        let egui = egui_winit::State::new(egui::Context::default(), egui::ViewportId::ROOT, &window, None, None, Some(most));
        self.open = Some(Open { window, egui, gpu });
        self.next = Some(Instant::now());
    }

    fn redraw(&mut self) {
        let Some(open) = &mut self.open else { return };
        let start = Instant::now();
        let since = self.last.replace(start).map_or(0.0, |last| (start - last).as_secs_f64() * 1000.0);
        let input = open.egui.take_egui_input(&open.window);
        let ctx = open.egui.egui_ctx().clone();
        let content = &mut self.content;
        let mut output = ctx.run_ui(input, |ui| content.ui(ui));
        open.egui.handle_platform_output(&open.window, std::mem::take(&mut output.platform_output));
        self.next = output.viewport_output.get(&egui::ViewportId::ROOT).and_then(|v| Instant::now().checked_add(v.repaint_delay));
        let ui = start.elapsed().as_secs_f64() * 1000.0;
        match open.gpu.draw(&open.window, &self.content, output, &ctx) {
            Ok([upload, waiting]) => {
                let rest = start.elapsed().as_secs_f64() * 1000.0 - ui - upload - waiting;
                self.content.drawn(Times { ui, upload, waiting, rest, since }, &mut open.gpu.easel);
                // A painter that left work for later frames gets them, even if nothing moves.
                if !open.gpu.easel.settled() {
                    self.next = Some(Instant::now());
                }
            }
            Err(Lost(message)) => {
                eprintln!("\nThe GPU device was lost: {message}");
                eprintln!("The driver may say why: journalctl -k (on Intel, a GPU HANG and its state in /sys/class/drm/card*/error).");
                eprintln!("The last frame:\n{}\nMaking the device again.\n", self.content.describe());
                let window = open.window.clone();
                // The old surface goes before the new one is made for the same window.
                self.open = None;
                self.make(window);
                self.opened();
            }
        }
    }
}

impl<C: Content> ApplicationHandler for Windowed<C> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.open.is_none() {
            let attributes = Window::default_attributes().with_title(&self.title);
            #[cfg(not(target_arch = "wasm32"))]
            let attributes = attributes.with_inner_size(winit::dpi::LogicalSize::new(self.size[0], self.size[1]));
            // In a browser the window is a canvas, put in the page, which sizes it.
            #[cfg(target_arch = "wasm32")]
            let attributes = winit::platform::web::WindowAttributesExtWebSys::with_append(attributes, true);
            let window = Arc::new(event_loop.create_window(attributes).expect("a window"));
            self.make(window);
            self.opened();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.opened();
        let Some(open) = &mut self.open else { return };
        let response = open.egui.on_window_event(&open.window, &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => open.gpu.resize(size.width, size.height),
            // egui asks for a repaint after one too: when, it says in its output (redraw).
            WindowEvent::RedrawRequested => return self.redraw(),
            _ => {}
        }
        if response.repaint {
            self.next = Some(Instant::now());
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        match self.next {
            Some(next) if next <= Instant::now() => {
                if let Some(open) = &self.open {
                    open.window.request_redraw();
                }
                self.next = None;
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            Some(next) => event_loop.set_control_flow(ControlFlow::WaitUntil(next)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}
