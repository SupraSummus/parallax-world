//! A walk in a world of particles (docs/particles.md): the valley or the
//! forest, split around the eye, drawn as boxes; trees and houses to
//! chop and push over.
//!
//! In a window: click to take the mouse, Esc to let it go; W/A/S/D to
//! walk, Shift to run, Space to jump; F to fly (Space and C up and down);
//! the left button chops, the right pushes. Headless (`--shot`): a picture
//! after `--seconds`, a tree felled before if `--fell`.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use clap::Parser;
use particles::{FINEST, World, fixed, forest, metres, moved, valley};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

mod render;
use render::{Eye, Renderer};

#[derive(Parser)]
struct Args {
    /** Which world: valley or forest. */
    #[arg(long, default_value = "valley")]
    world: String,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /** Headless: save a picture here, and quit. */
    #[arg(long)]
    shot: Option<String>,
    #[arg(long, default_value = "1280x720")]
    size: String,
    /** Where the eye is, x,y,z in metres; by default over the walker. */
    #[arg(long, allow_hyphen_values = true)]
    camera: Option<String>,
    /** Which way it looks, yaw,pitch in degrees. */
    #[arg(long, allow_hyphen_values = true, default_value = "0,-10")]
    look: String,
    /** Headless: how long the world runs before the shot. */
    #[arg(long, default_value_t = 0.0)]
    seconds: f32,
    /** Headless: chop the nearest tree through and push it, first. */
    #[arg(long)]
    fell: bool,
    /** Headless: this many shots over the seconds, numbered. */
    #[arg(long, default_value_t = 1)]
    shots: usize,
}

const DT: f32 = 1.0 / 60.0;
const SUBSTEPS: usize = 10;
/** Splits and merges a frame. */
const BUDGET: usize = 6000;
/** How high the eye is over the walker's centre, m. */
const EYE: f64 = 1.3;

fn pair<T: std::str::FromStr>(s: &str) -> Vec<T> {
    s.split([',', 'x']).map(|v| v.trim().parse().ok().expect("numbers")).collect()
}

/** The world and the walker in it. */
struct Game {
    world: World,
    yaw: f32,
    pitch: f32,
    keys: HashSet<KeyCode>,
    /** Where the eye is, if not over the walker. */
    camera: Option<[f64; 3]>,
    /** The forest's, to find its trees by. */
    forest: forest::Forest,
    /** Where the eye was when the world was last split all around it. */
    refined: Option<[f64; 3]>,
    stats: Stats,
}

#[derive(Default)]
struct Stats {
    frames: usize,
    step: f64,
    refine: f64,
    draw: f64,
    since: Option<Instant>,
}

impl Game {
    fn new(args: &Args) -> Game {
        let start = Instant::now();
        let (root, at, forest) = match args.world.as_str() {
            "forest" => {
                let (root, at) = forest::world(args.seed);
                (root, at, forest::forest(args.seed))
            }
            "valley" => valley::world(args.seed),
            w => panic!("no world {w}: valley or forest"),
        };
        eprintln!("planned in {:.1} s", start.elapsed().as_secs_f32());
        let world = World::new(root, at);
        let look = pair::<f32>(&args.look);
        let camera = args.camera.as_ref().map(|c| {
            let c = pair::<f64>(c);
            [c[0], c[1], c[2]]
        });
        let mut game = Game {
            world,
            yaw: look[0].to_radians(),
            pitch: look[1].to_radians(),
            keys: HashSet::new(),
            camera,
            forest,
            refined: None,
            stats: Stats::default(),
        };
        let start = Instant::now();
        while game.world.refine(game.eye_metres(), usize::MAX) > 0 {}
        eprintln!("{} particles in {:.1} s", game.world.count(), start.elapsed().as_secs_f32());
        game
    }

    fn eye_metres(&self) -> [f64; 3] {
        self.camera.unwrap_or_else(|| {
            let p = metres(self.world.particle(self.world.player).pos);
            [p[0], p[1] + EYE, p[2]]
        })
    }

    fn eye(&self) -> Eye {
        Eye { at: fixed(self.eye_metres()), yaw: self.yaw, pitch: self.pitch }
    }

    fn forward(&self) -> [f32; 3] {
        self.eye().basis()[2]
    }

    /** The walker goes as the keys say, the world a step on, split anew around the eye. */
    fn update(&mut self) {
        let held = |k| self.keys.contains(&k);
        let axis = |a, b| if held(a) { 1.0 } else { 0.0 } - if held(b) { 1.0 } else { 0.0 };
        let (forward, right) = (axis(KeyCode::KeyW, KeyCode::KeyS), axis(KeyCode::KeyD, KeyCode::KeyA));
        let (sy, cy) = (self.yaw.sin(), self.yaw.cos());
        let flying = self.world.flying;
        let speed = match (flying, held(KeyCode::ShiftLeft)) {
            (true, false) => 15.0,
            (true, true) => 60.0,
            (false, false) => 4.0,
            (false, true) => 9.0,
        };
        let grounded = self.world.grounded;
        let player = self.world.player;
        let p = self.world.particle_mut(player);
        p.vel[0] = (sy * forward + cy * right) * speed;
        p.vel[2] = (cy * forward - sy * right) * speed;
        if flying {
            p.vel[1] = axis(KeyCode::Space, KeyCode::KeyC) * speed;
        } else if grounded && held(KeyCode::Space) {
            p.vel[1] = 5.0;
        }
        let start = Instant::now();
        self.world.step(DT, SUBSTEPS);
        self.world.wake_struck();
        let stepped = Instant::now();
        // Split anew once the eye has gone a finest particle's size, or what was left to do.
        let eye = self.eye_metres();
        let moved = self.refined.is_none_or(|r| (0..3).map(|i| (eye[i] - r[i]).powi(2)).sum::<f64>() > FINEST * FINEST);
        if moved {
            let done = self.world.refine(eye, BUDGET);
            self.refined = (done < BUDGET).then_some(eye);
        }
        self.stats.step += (stepped - start).as_secs_f64();
        self.stats.refine += stepped.elapsed().as_secs_f64();
    }

    fn report(&mut self) -> Option<String> {
        self.stats.frames += 1;
        let since = *self.stats.since.get_or_insert_with(Instant::now);
        let seconds = since.elapsed().as_secs_f64();
        if seconds < 1.0 {
            return None;
        }
        let n = self.stats.frames as f64;
        let per = |t: f64| t / n * 1000.0;
        let s = &self.stats;
        let line = format!(
            "{:.0} fps, step {:.1} ms, detail {:.1} ms, draw {:.1} ms; {} particles, {} awake, {} bonds{}",
            n / seconds,
            per(s.step),
            per(s.refine),
            per(s.draw),
            self.world.count(),
            self.world.awake.len() - 1,
            self.world.bond_count(),
            if self.world.flying { ", flying" } else { "" },
        );
        self.stats = Stats { since: Some(Instant::now()), ..Stats::default() };
        Some(line)
    }

    /**
     * Fells the nearest tree, as a walker would: stands by it, chops a
     * notch through its trunk at a metre's height, and pushes it.
     */
    fn fell(&mut self) {
        let eye = self.eye_metres();
        let tree = self.forest.nearest(eye[0], eye[2]).expect("a tree");
        let [x, y, z] = tree.base;
        let (dx, dz) = (x - eye[0], z - eye[2]);
        let l = dx.hypot(dz);
        let dir = [(dx / l) as f32, 0.0, (dz / l) as f32];
        let side = [-dir[2], 0.0, dir[0]];
        let stand = [x - dx / l * 2.0, y + 1.0, z - dz / l * 2.0];
        while self.world.refine(stand, usize::MAX) > 0 {}
        let mut chops = 0;
        for _ in 0..12 {
            for h in [-0.1f32, 0.1] {
                let mut s = -tree.trunk as f32;
                while s <= tree.trunk as f32 {
                    let from = moved(fixed(stand), [side[0] * s, h, side[2] * s]);
                    chops += self.world.chop(from, dir) as usize;
                    s += FINEST as f32 / 2.0;
                }
            }
        }
        let high = moved(fixed(stand), [0.0, 2.0, 0.0]);
        let up = [dir[0] * 0.8, 0.6, dir[2] * 0.8];
        self.world.push(high, up.map(|u| u / (0.8f32 * 0.8 + 0.6 * 0.6).sqrt()), 3.0);
        eprintln!("felled a tree {:.1} m high, {chops} chops; {} awake", tree.height, self.world.awake.len() - 1);
        // Seen from aside, if from nowhere else.
        if self.camera.is_none() {
            let back = [-side[0] as f64 * 14.0 - dir[0] as f64 * 4.0, 0.0, -side[2] as f64 * 14.0 - dir[2] as f64 * 4.0];
            self.camera = Some([x + back[0], y + 3.0, z + back[2]]);
            self.yaw = (-back[0]).atan2(-back[2]) as f32;
            self.pitch = 0.05;
        }
    }
}

/** The headless run: shots of the world as it goes on. */
fn headless(args: &Args, path: &str) {
    let mut game = Game::new(args);
    game.world.flying = game.camera.is_some();
    if args.fell {
        game.fell();
    }
    let size = pair::<u32>(&args.size);
    let pixels = [size[0], size[1]];
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("an adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&device, format);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shot"),
        size: wgpu::Extent3d { width: pixels[0], height: pixels[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let frames = (args.seconds / DT).round() as usize;
    let shots = args.shots.max(1);
    let mut frame = 0;
    for shot in 0..shots {
        let until = if shots == 1 { frames } else { frames * shot / (shots - 1) };
        while frame < until {
            game.update();
            frame += 1;
            if let Some(line) = game.report() {
                eprintln!("{line}");
            }
        }
        renderer.draw(&device, &queue, &view, pixels, &game.world, &game.eye());
        let row = (pixels[0] * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * pixels[1]) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
        encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, texture.size());
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let mapped = buffer.slice(..).get_mapped_range().expect("mapped").to_vec();
        let rgba: Vec<u8> = mapped.chunks(row as usize).flat_map(|r| &r[..(pixels[0] * 4) as usize]).copied().collect();
        let name = if shots == 1 { path.to_string() } else { path.replace(".png", &format!("-{shot}.png")) };
        std::fs::write(&name, worldgen::png::encode(pixels[0] as usize, pixels[1] as usize, 4, &rgba)).expect("the shot");
        eprintln!("{name}: {} particles drawn, {} awake, at {:.2} s", renderer.drawn, game.world.awake.len() - 1, frame as f32 * DT);
    }
}

/** A window's GPU. */
struct Gpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

struct App {
    game: Game,
    gpu: Option<Gpu>,
    grabbed: bool,
}

impl App {
    fn grab(&mut self, grab: bool) {
        let Some(gpu) = &self.gpu else { return };
        if grab {
            let locked = gpu.window.set_cursor_grab(CursorGrabMode::Locked);
            if locked.is_err() {
                let _ = gpu.window.set_cursor_grab(CursorGrabMode::Confined);
            }
        } else {
            let _ = gpu.window.set_cursor_grab(CursorGrabMode::None);
        }
        gpu.window.set_cursor_visible(!grab);
        self.grabbed = grab;
    }

    fn redraw(&mut self) {
        self.game.update();
        let Some(gpu) = &mut self.gpu else { return };
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
            _ => return,
        };
        let start = Instant::now();
        let view = texture.texture.create_view(&Default::default());
        let pixels = [gpu.config.width, gpu.config.height];
        gpu.renderer.draw(&gpu.device, &gpu.queue, &view, pixels, &self.game.world, &self.game.eye());
        gpu.window.pre_present_notify();
        gpu.queue.present(texture);
        self.game.stats.draw += start.elapsed().as_secs_f64();
        if let Some(line) = self.game.report() {
            gpu.window.set_title(&format!("Particles: {line}"));
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("Particles").with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attributes).expect("a window"));
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).expect("a surface");
        let options = wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() };
        let adapter = pollster::block_on(instance.request_adapter(&options)).expect("an adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            format,
            present_mode: wgpu::PresentMode::AutoVsync,
            ..surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("a surface config")
        };
        surface.configure(&device, &config);
        let renderer = Renderer::new(&device, format);
        self.gpu = Some(Gpu { window, surface, config, device, queue, renderer });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu
                    && size.width > 0
                    && size.height > 0
                {
                    (gpu.config.width, gpu.config.height) = (size.width, size.height);
                    gpu.surface.configure(&gpu.device, &gpu.config);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Focused(false) => {
                self.game.keys.clear();
                self.grab(false);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                if event.state == ElementState::Pressed {
                    match code {
                        KeyCode::Escape => self.grab(false),
                        KeyCode::KeyF if !event.repeat => self.game.world.flying ^= true,
                        _ => {}
                    }
                    self.game.keys.insert(code);
                } else {
                    self.game.keys.remove(&code);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
                if !self.grabbed {
                    return self.grab(true);
                }
                let (eye, dir) = (self.game.eye().at, self.game.forward());
                match button {
                    MouseButton::Left => _ = self.game.world.chop(eye, dir),
                    MouseButton::Right => _ = self.game.world.push(eye, dir, 4.0),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.grabbed
        {
            self.game.yaw += delta.0 as f32 * 0.0025;
            self.game.pitch = (self.game.pitch - delta.1 as f32 * 0.0025).clamp(-1.55, 1.55);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        if let Some(gpu) = &self.gpu {
            gpu.window.request_redraw();
        }
    }
}

fn main() {
    let args = Args::parse();
    if let Some(path) = &args.shot {
        return headless(&args, path);
    }
    let game = Game::new(&args);
    let event_loop = EventLoop::new().expect("an event loop");
    event_loop.run_app(&mut App { game, gpu: None, grabbed: false }).expect("the event loop");
}
