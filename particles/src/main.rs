//! A walk in a world of particles (docs/particles.md): the valley or the
//! forest, split around the eye, drawn as boxes; trees and houses to
//! chop and push over. In a window like native's (window.rs, its panel
//! lists the keys), or headless (`--shot`): a picture after `--seconds`,
//! a tree felled before if `--fell`.

use std::time::Instant;

use clap::Parser;
use particles::{FINEST, World, fixed, forest, metres, moved, valley};

mod render;
mod window;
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
    /** The field of view, in degrees: what the picture's longer side spans. */
    #[arg(long, default_value_t = 90.0)]
    fov: f32,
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
/** Metres a second the walker walks at. */
const WALK: f32 = 4.0;
/** How high the eye is over the walker's centre, m. */
const EYE: f64 = 1.3;

fn pair<T: std::str::FromStr>(s: &str) -> Vec<T> {
    s.split([',', 'x']).map(|v| v.trim().parse().ok().expect("numbers")).collect()
}

/** The world and the walker in it. */
struct Game {
    world: World,
    /** Degrees, as the options and the panel say them; Eye's are radians. */
    yaw: f32,
    pitch: f32,
    fov: f32,
    /** Metres a second the walker flies at. */
    speed: f32,
    /** Where the eye is, if not over the walker. */
    camera: Option<[f64; 3]>,
    /** The forest's, to find its trees by. */
    forest: forest::Forest,
    /** Where the eye was when the world was last split all around it. */
    refined: Option<[f64; 3]>,
    stats: Stats,
    /** What the stats said last. */
    told: String,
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
            yaw: look[0],
            pitch: look[1],
            fov: args.fov,
            speed: 15.0,
            camera,
            forest,
            refined: None,
            stats: Stats::default(),
            told: String::new(),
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
        let [yaw, pitch, fov] = [self.yaw, self.pitch, self.fov].map(f32::to_radians);
        Eye { at: fixed(self.eye_metres()), yaw, pitch, fov }
    }

    /**
     * The walker goes as keys held say, each -1 to 1: forward, right, up
     * (walking, up jumps); the world a step on, split anew around the eye.
     */
    fn update(&mut self, [forward, right, up]: [f32; 3]) {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let flying = self.world.flying;
        let speed = if flying { self.speed } else { WALK };
        let grounded = self.world.grounded;
        let player = self.world.player;
        let p = self.world.particle_mut(player);
        p.vel[0] = (sy * forward + cy * right) * speed;
        p.vel[2] = (cy * forward - sy * right) * speed;
        if flying {
            p.vel[1] = up * speed;
        } else if grounded && up > 0.0 {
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

    /** The stats over the last second, once it is over. */
    fn report(&mut self) -> Option<&str> {
        self.stats.frames += 1;
        let since = *self.stats.since.get_or_insert_with(Instant::now);
        let seconds = since.elapsed().as_secs_f64();
        if seconds < 1.0 {
            return None;
        }
        let n = self.stats.frames as f64;
        let per = |t: f64| t / n * 1000.0;
        let s = &self.stats;
        self.told = format!(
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
        Some(&self.told)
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
            self.yaw = (-back[0]).atan2(-back[2]).to_degrees() as f32;
            self.pitch = 3.0;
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
    let frames = (args.seconds / DT).round() as usize;
    let shots = args.shots.max(1);
    let mut frame = 0;
    for shot in 0..shots {
        let until = if shots == 1 { frames } else { frames * shot / (shots - 1) };
        while frame < until {
            game.update([0.0; 3]);
            frame += 1;
            if let Some(line) = game.report() {
                eprintln!("{line}");
            }
        }
        renderer.draw(&device, &queue, &texture, [0, 0, pixels[0], pixels[1]], &game.world, &game.eye());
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

fn main() {
    let args = Args::parse();
    if let Some(path) = &args.shot {
        return headless(&args, path);
    }
    window::run(Game::new(&args));
}
