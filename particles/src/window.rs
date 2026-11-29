//! The window, like native's (native/src/window.rs) but simpler: egui on winit
//! and wgpu, a panel on the left and what the eye sees beside it, drawn
//! first and egui over it. The world goes on a step every frame.

use std::sync::Arc;
use std::time::Instant;

use egui_wgpu::wgpu;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::Game;
use crate::render::Renderer;

/** Degrees the view turns a point dragged, as native's. */
const DRAG: f32 = 0.2;
/** Degrees a second the arrows turn it, as native's. */
const TURN: f32 = 90.0;

/** Shows `game` in a window until it is closed. */
pub fn run(game: Game) {
    let event_loop = EventLoop::new().expect("an event loop");
    event_loop.run_app(&mut App { game, open: None }).expect("the event loop");
}

struct App {
    game: Game,
    open: Option<Open>,
}

/** A window open: egui's state for it, the GPU, and what draws on it, the world and egui. */
struct Open {
    window: Arc<Window>,
    egui: egui_winit::State,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    painter: egui_wgpu::Renderer,
}

impl Open {
    fn new(window: Arc<Window>) -> Open {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).expect("a surface");
        let options = wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() };
        let adapter = pollster::block_on(instance.request_adapter(&options)).expect("an adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
        // egui wants a target that is not sRGB, the world one that is: the same texture, seen both ways.
        let format = egui_wgpu::preferred_framebuffer_format(&surface.get_capabilities(&adapter).formats).expect("a surface format");
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            format,
            view_formats: vec![format.add_srgb_suffix()],
            present_mode: wgpu::PresentMode::AutoVsync,
            ..surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("the surface on this adapter")
        };
        surface.configure(&device, &config);
        let renderer = Renderer::new(&device, format);
        let painter = egui_wgpu::Renderer::new(&device, format, Default::default());
        let most = device.limits().max_texture_dimension_2d as usize;
        let egui = egui_winit::State::new(egui::Context::default(), egui::ViewportId::ROOT, &window, None, None, Some(most));
        Open { window, egui, surface, config, device, queue, renderer, painter }
    }
}

/** The panel, and the picture's place beside it: the keys and the pointer there steer `game` a frame on. Where the picture shows. */
fn ui(game: &mut Game, ui: &mut egui::Ui) -> egui::Rect {
    egui::Panel::left("panel").show(ui, |ui| {
        ui.heading("Particles");
        ui.label(&game.told);
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Slider::new(&mut game.fov, 5.0..=120.0).step_by(1.0).text("Field of View (°)"));
            ui.checkbox(&mut game.world.flying, "Fly (F)");
            ui.add_enabled(
                game.world.flying,
                egui::Slider::new(&mut game.speed, 1.0..=1000.0).logarithmic(true).text("Flying Speed (m/s)"),
            );
        });
        let [x, y, z] = game.eye_metres();
        ui.label(format!("eye {x:.1} {y:.1} {z:.1} m  yaw {:.0}  pitch {:.0}", game.yaw, game.pitch));
        ui.label("WASD, Space/Shift, arrows or drag\nWalking: Space jumps\nClick chops, right click pushes");
    });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            let (dt, held, turn, toggle) = ui.input(|i| {
                let key = |k| if i.key_down(k) { 1.0 } else { 0.0 };
                let axis = |plus, minus| key(plus) - key(minus);
                let shift = if i.modifiers.shift { 1.0 } else { 0.0 };
                let held = [axis(egui::Key::W, egui::Key::S), axis(egui::Key::D, egui::Key::A), key(egui::Key::Space) - shift];
                let turn = [axis(egui::Key::ArrowRight, egui::Key::ArrowLeft), axis(egui::Key::ArrowUp, egui::Key::ArrowDown)];
                (i.stable_dt.min(0.1), held, turn, i.key_pressed(egui::Key::F))
            });
            let drag = response.drag_delta();
            game.yaw += drag.x * DRAG + turn[0] * TURN * dt;
            game.pitch = (game.pitch - drag.y * DRAG + turn[1] * TURN * dt).clamp(-89.0, 89.0);
            game.world.flying ^= toggle;
            // A click strikes what is under the pointer.
            if let Some(p) = response.interact_pointer_pos() {
                let eye = game.eye();
                let at = (p - rect.min) / rect.size();
                let ray = eye.ray([at.x, at.y], rect.aspect_ratio());
                if response.clicked() {
                    game.world.chop(eye.at, ray);
                } else if response.secondary_clicked() {
                    game.world.push(eye.at, ray, 4.0);
                }
            }
            game.update(held);
            ui.ctx().request_repaint();
            rect
        })
        .inner
}

impl App {
    fn redraw(&mut self) {
        let Some(open) = &mut self.open else { return };
        let input = open.egui.take_egui_input(&open.window);
        let ctx = open.egui.egui_ctx().clone();
        let (game, mut rect) = (&mut self.game, egui::Rect::NOTHING);
        let mut output = ctx.run_ui(input, |egui| rect = ui(game, egui));
        open.egui.handle_platform_output(&open.window, std::mem::take(&mut output.platform_output));
        let start = Instant::now();
        let texture = match open.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                open.surface.configure(&open.device, &open.config);
                return;
            }
            _ => return,
        };
        let pixels_per_point = output.pixels_per_point;
        let pixels = [open.config.width, open.config.height];
        let viewport = egui::epaint::ViewportInPixels::from_points(&rect, pixels_per_point, pixels);
        if viewport.width_px > 0 && viewport.height_px > 0 {
            let area = [viewport.left_px, viewport.top_px, viewport.width_px, viewport.height_px].map(|v| v as u32);
            let (device, queue, world, eye) = (&open.device, &open.queue, &self.game.world, &self.game.eye());
            open.renderer.draw(device, queue, &texture.texture, area, world, eye);
        }
        let (device, queue) = (&open.device, &open.queue);
        for (id, images) in &output.textures_delta.set {
            for image in images {
                open.painter.update_texture(device, queue, *id, image);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: pixels, pixels_per_point };
        let jobs = ctx.tessellate(output.shapes, pixels_per_point);
        let mut encoder = device.create_command_encoder(&Default::default());
        let commands = open.painter.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        let target = texture.texture.create_view(&Default::default());
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        open.painter.render(&mut pass, &jobs, &screen);
        drop(pass);
        queue.submit(commands.into_iter().chain([encoder.finish()]));
        open.window.pre_present_notify();
        queue.present(texture);
        for id in &output.textures_delta.free {
            open.painter.free_texture(id);
        }
        self.game.stats.draw += start.elapsed().as_secs_f64();
        self.game.report();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.open.is_none() {
            let attributes =
                Window::default_attributes().with_title("Particles").with_inner_size(winit::dpi::LogicalSize::new(1580.0, 800.0));
            self.open = Some(Open::new(Arc::new(event_loop.create_window(attributes).expect("a window"))));
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(open) = &mut self.open else { return };
        let _ = open.egui.on_window_event(&open.window, &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                (open.config.width, open.config.height) = (size.width, size.height);
                open.surface.configure(&open.device, &open.config);
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        if let Some(open) = &self.open {
            open.window.request_redraw();
        }
    }
}
