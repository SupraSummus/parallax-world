// voxels.rs: rays through the world's own voxels, rhombic dodecahedra of the
// FCC lattice, from cell to cell across their faces, at a coarser grid the
// farther they go. One ray for every `apart` × `apart` pixels (sample_fragment);
// then each pixel tests its own ray against the voxels its four nearest
// samples met, and takes the nearest it enters (resolve_fragment).
// See-through voxels (a medium: fog, water, a far canopy) add up on the way,
// in the order the ray meets them, each by its path through it; pieces
// held in part (lattice's in_part) show whole or not at all, by a coin of
// their site, as in every host (`whole_or_none`).
// A voxel shows how it looks along the ray (`seen`), times the
// light on it: shaded, by the way its surface faces; lit, the light its tile
// found for it (world.rs), and its own glow, as the eye sees it (eye.rs:
// `shown`, adapted to what the samples meter). A brick no ray asked for yet,
// or, lit, not lit yet, is not on the GPU (voxels.rs), as one of a tile not
// made: rays take the next level, and ask for it (`asked`).
// voxels.rs puts the constants it shares with this file before it.

// The picture's size in pixels, and its sides over the focal length; the
// fog's distance, and what of the sky it hides; whether voxels are lit; the
// multiple of light the eye shows (eye.rs); the sky's light (linear); right,
// up and forward in the world; the light the eye shows white; the pixel
// whose ray to probe (`probe`), negative if none; pixels apart rays are;
// the least corner of the cube whose matter sways (`swayed`), grid 0's
// units, and one over its side, 0 if nothing sways.
struct Globals {
  resolution: vec2f,
  extent: vec2f,
  fog: f32,
  sky_fog: f32,
  lit: u32,
  exposure: f32,
  sky_top: vec4f,
  horizon: vec4f,
  view: mat3x3f,
  white: f32,
  apart: f32,
  pointer: vec2f,
  sway: vec4f,
}

// A grid level's window of WINDOW³ bricks: the site it starts at, in the
// level's units; where its table starts in `bricks`; its corner, in bricks
// of the level; how far from the eye (world units) rays read it; where its
// cells' counts start in `filled`; the box, in its sites, that what rays meet
// of it is in (voxels.rs's bounds). The table is a torus:
// a brick's entry is at its coordinates modulo WINDOW, so the window moves
// without moving the rest.
struct Level {
  min: vec3i,
  offset: u32,
  corner: vec3i,
  reach: f32,
  low: vec3f,
  filled: u32,
  high: vec3f,
}

// The entry of the brick `b` bricks from the window's corner.
fn entry(l: Level, b: vec3i) -> u32 {
  let w = (b + l.corner) & vec3i(WINDOW - 1);
  return l.offset + u32((w.z * WINDOW + w.y) * WINDOW + w.x);
}

// Whether cell `k` of scale `j` (voxels.rs's CELLS: a cube of 4^(j + 1)
// bricks of the level, k in such cubes) holds no voxel and no unknown brick.
fn hollow(l: Level, k: vec3i, j: u32) -> bool {
  let side = WINDOW >> (2u * (j + 1u));
  let w = k & vec3i(side - 1);
  return filled[l.filled + j * CELLS + u32((w.z * side + w.y) * side + w.x)] == 0u;
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> levels: array<Level>;
// Per level, its window's bricks' slots in `cells`, EMPTY or UNKNOWN (no tile yet: rays take the next level).
@group(0) @binding(2) var<storage, read> bricks: array<i32>;
// Per slot of the pool, its brick's 256 sites (Grid's order), each its look (lattice's Look), a word each.
@group(0) @binding(3) var<storage, read> cells: array<u32>;
// The eye in the world (grid 0's units).
@group(0) @binding(4) var<uniform> eye: vec4f;
// Per level, per cell of each scale in its window, how many bricks around it have voxels that meet it or are unknown (a torus, as `bricks`).
@group(0) @binding(5) var<storage, read> filled: array<u32>;
// Lit, per slot of the pool, the light on its brick's voxels as `cells` has them, LIGHT_WORDS a site: the light on
// it and what it glows, RGB9E5, 0 if none.
@group(0) @binding(6) var<storage, read> lights: array<u32>;
// Per slot of the pool, the next of its brick's (voxels.rs's Pool), EMPTY if none: a brick whose
// voxels look unlike through some faces has more (face_look), as `cells` has them.
@group(0) @binding(7) var<storage, read> next: array<i32>;
// A bit per entry of the levels' tables (as `bricks`): whether a ray took the next level at its brick, unknown, or read it for what it shows.
@group(0) @binding(11) var<storage, read_write> asked: array<atomic<u32>>;
// What the passes tell back besides (voxels.rs's): lit, the samples by the
// stops of the luminance they meet (eye.rs's BINS); and what the pointer's
// ray meets (`probe`).
struct Told {
  metered: array<atomic<u32>, BINS>,
  probe: Probe,
}
@group(0) @binding(12) var<storage, read_write> told: Told;
// How far out of its rest the matter of each cell of the cube that sways is (sway.rs's Swayed), grid 0's units,
// as it is at the cell's middle: between middles, between them.
@group(0) @binding(13) var swayed: texture_3d<f32>;
@group(0) @binding(14) var between: sampler;

// How far out of its rest the matter at `p` is (grid 0's units), to the first order: as what rests there is.
fn out_at(p: vec3f) -> vec3f {
  if globals.sway.w == 0.0 {
    return vec3f(0.0);
  }
  return textureSampleLevel(swayed, between, (p - globals.sway.xyz) * globals.sway.w, 0.0).xyz;
}

// How far out of its rest the voxel at `site` of the level `scale` grid-0 units a site is: as its middle.
fn out_of(site: vec3i, scale: f32) -> vec3f {
  return out_at((vec3f(site) + 0.5) * scale);
}
// What the pointer's ray meets: the voxel that stops it
// (level NONE if none), how far, the light it is drawn under and its glow;
// the see-through voxels it crosses before: how many, what they let through,
// its path through them all (world units), and the first MEDIA of them.
struct Probe {
  site: vec3i,
  level: u32,
  on: vec3f,
  distance: f32,
  glow: vec3f,
  crossed: u32,
  through: vec3f,
  path: f32,
  media: array<Crossed, MEDIA>,
}
struct Crossed {
  site: vec3i,
  level: u32,
  through: vec3f,
  path: f32,
}

const NONE = 0xffffffffu;
// A ray's steps at a level at most: more than any needs. One that runs out
// is LOST, and shows magenta: a march must not stick, and if one does, it
// must not hide.
const STEPS = 1024;
const LOST = 0xfffffffeu;
// FACES (voxels.rs puts them before this file, lattice's VOXEL_FACES): a voxel
// is where n · (p − site) ≤ 1 for each, its neighbours at n.

// `at` is where in the target, (0, 0) its top left, (1, 1) its bottom right.
struct Screen {
  @builtin(position) position: vec4f,
  @location(0) at: vec2f,
}

@vertex
fn screen_vertex(@builtin(vertex_index) vertex: u32) -> Screen {
  let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u));
  return Screen(vec4f(corner * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), corner);
}

// The ray through pixel `p`, in the world, of length 1.
fn ray_at(p: vec2f) -> vec3f {
  let s = p / globals.resolution - 0.5;
  return normalize(globals.view * vec3f(vec2f(s.x, -s.y) * globals.extent, 1.0));
}

// The sky's light along `ray` (linear).
fn sky_light(ray: vec3f) -> vec3f {
  let elevation = ray.y / length(ray.xz);
  return mix(globals.horizon.rgb, globals.sky_top.rgb, clamp(elevation / 0.625, 0.0, 1.0));
}

// The sky along `ray` as the eye sees it, fogged.
fn sky(ray: vec3f) -> vec3f {
  return mix(shown(sky_light(ray)), horizon(), globals.sky_fog);
}

// The horizon as the eye sees it: what the fog fades to.
fn horizon() -> vec3f {
  return shown(globals.horizon.rgb);
}

// The slot of the brick of `level` holding site `s`, EMPTY or UNKNOWN (also off the window).
fn brick_of(level: u32, s: vec3i) -> i32 {
  let l = levels[level];
  let b = (s - l.min) >> vec3u(BRICK_SHIFT);
  if any(b < vec3i(0)) || any(b >= vec3i(WINDOW)) {
    return UNKNOWN;
  }
  return bricks[entry(l, b)];
}

// Asks for the brick of `level` holding site `s`, if unknown in its window: for its tile, or its light.
fn ask(level: u32, s: vec3i) {
  let l = levels[level];
  let b = (s - l.min) >> vec3u(BRICK_SHIFT);
  if all(b >= vec3i(0)) && all(b < vec3i(WINDOW)) {
    let e = entry(l, b);
    if bricks[e] == UNKNOWN {
      atomicOr(&asked[e >> 5u], 1u << (e & 31u));
    }
  }
}

// The look of the voxel at site `s` of `level` as it shows, 0 if none, or not known yet: asked for then, as what shows is shaded by it.
fn voxel(level: u32, s: vec3i) -> u32 {
  ask(level, s);
  let slot = brick_of(level, s);
  if slot < 0 {
    return 0u;
  }
  return whole_or_none(site_in(slot, (s - levels[level].min) & vec3i(BRICK - 1)), s);
}

// How look `v` at site `s` shows, as lattice's whole_or_none: of pieces held in part (alpha under 255, red odd), whole where
// its alpha is over a coin of the site, else nothing; so every look shows empty, whole or a medium.
fn whole_or_none(v: u32, s: vec3i) -> u32 {
  let alpha = v >> 24u;
  if (v & 1u) == 0u || alpha == 0u || alpha == 255u {
    return v;
  }
  let h = bitcast<vec3u>(s) * vec3u(0x9e3779b1u, 0x85ebca77u, 0xc2b2ae3du);
  var x = h.x ^ h.y ^ h.z;
  x = (x ^ (x >> 15u)) * 0x2c1b3c6du;
  return select(0u, v | 0xff000000u, alpha > (x ^ (x >> 12u)) >> 24u);
}

// Where site `r` of a brick is among its sites (Grid's order: z, y, then x).
fn site_index(r: vec3i) -> u32 {
  return u32((r.z * BRICK + r.y) * BRICK + r.x);
}

// The look of the voxel at `r` in the brick at `slot`.
fn site_in(slot: i32, r: vec3i) -> u32 {
  return cells[u32(slot) * BRICK_SITES + site_index(r)];
}

// The light on a voxel, and what it glows (linear): it sends out its colour times the one, and the other.
struct Light {
  on: vec3f,
  glow: vec3f,
}

// Lit, the light of the voxel at `r` in the brick at `slot` (voxels.rs's `light`), words 0 if none.
fn light_in(slot: i32, r: vec3i) -> vec2u {
  let i = (u32(slot) * BRICK_SITES + site_index(r)) * LIGHT_WORDS;
  return vec2u(lights[i], lights[i + 1u]);
}

// Lit, the light of the voxel at site `s` of `level`, words 0 if none, or not known yet: asked for then.
fn light_at(level: u32, s: vec3i) -> vec2u {
  let slot = brick_of(level, s);
  if slot < 0 {
    ask(level, s);
    return vec2u(0u);
  }
  return light_in(slot, (s - levels[level].min) & vec3i(BRICK - 1));
}

fn light_of(words: vec2u) -> Light {
  return Light(rgb9e5(words.x), rgb9e5(words.y));
}

// The colour of the see-through voxel of look `v` at `r` in the brick at `slot`: under the light on it, shaded as its faces are on average.
fn medium_colour(slot: i32, r: vec3i, v: u32) -> vec3f {
  if globals.lit != 0u {
    return coloured(unpack4x8unorm(v).rgb, light_of(light_in(slot, r)));
  }
  return coloured(unpack4x8unorm(v).rgb, Light(vec3f(MEDIUM_SHADE), vec3f(0.0)));
}

// The site whose voxel, the cube [s, s + 1), holds `p`.
fn site_at(p: vec3f) -> vec3i {
  return vec3i(floor(p));
}

// A ray along `d`: the inverse of how fast it crosses each axis (1e30 along one).
struct Ray {
  inverse: vec3f,
}

fn ray_of(d: vec3f) -> Ray {
  return Ray(select(1.0 / d, vec3f(1e30), abs(d) < vec3f(1e-9)));
}

// Where `ray`, from `q` off the least corner of a cube `r` a side (a voxel
// if 1), crosses the planes of its faces, per axis: in, and out.
struct Crossings {
  enter: vec3f,
  leave: vec3f,
}

fn crossings(ray: Ray, q: vec3f, r: f32) -> Crossings {
  let a = -q * ray.inverse;
  let b = (vec3f(r) - q) * ray.inverse;
  return Crossings(min(a, b), max(a, b));
}

// Where the ray enters the cube, and where it leaves it.
fn entering(c: Crossings) -> f32 {
  return max(c.enter.x, max(c.enter.y, c.enter.z));
}

fn leaving(c: Crossings) -> f32 {
  return min(c.leave.x, min(c.leave.y, c.leave.z));
}

// The face (of FACES) a ray along `d` enters a cube by, its crossings `c`: of the axis it enters across last.
fn entered(c: Crossings, d: vec3f) -> u32 {
  let e = c.enter;
  let axis = select(select(2u, 1u, e.y >= e.z), 0u, e.x >= e.y && e.x >= e.z);
  return 2u * axis + select(1u, 0u, d[axis] > 0.0);
}

// What a ray met first: its level, site and voxel, how far (world units).
struct Hit {
  level: u32,
  site: vec3i,
  voxel: u32,
  t: f32,
}

// The mean of a voxel's faces' shades (face_shade): a medium's.
const MEDIUM_SHADE = 0.7666667;
// Less let through than this, and nothing behind shows.
const OPAQUE = 1.0 / 256.0;
// What the see-through voxels in front of the ray's hit gave, their colours
// times what each let through of them; and what they let through, each channel.
var<private> gathered = vec3f(0.0);
var<private> through = vec3f(1.0);
// What the see-through voxel of look `v` at `r` in the brick at `slot` stops of each channel of a ray crossing it:
// its alpha, unless the brick holds its voxels' own, in the slot after it (voxels.rs's STOPS).
fn medium_stops(slot: i32, r: vec3i, v: u32) -> vec3f {
  let more = next[slot];
  if more >= 0 && (more & STOPS) != 0 {
    return unpack4x8unorm(site_in(more & ~STOPS, r)).rgb;
  }
  return vec3f(f32(v >> 24u) / 255.0);
}
// What a see-through voxel that stops `stops` of a ray crossing it lets through along `path` of its grid's units, each channel.
fn lets_through(stops: vec3f, path: f32) -> vec3f {
  return pow(1.0 - stops, vec3f(path));
}
// Where the ray from `o` leaves the cell of scale `j` (voxels.rs's CELLS)
// it is in at `mid`, if no voxel meets that cell: it meets none till then.
// Else 0, and till then, `held`: no need to look again.
fn across(l: Level, j: u32, ray: Ray, o: vec3f, d: vec3f, mid: f32, held: ptr<function, f32>) -> f32 {
  if mid <= *held {
    return 0.0;
  }
  let size = BRICK << (2u * (j + 1u));
  let cell = site_at((o + d * mid - vec3f(l.min)) / f32(size) + vec3f(l.corner) * (f32(BRICK) / f32(size)));
  let out = leaving(crossings(ray, o - vec3f(l.min + cell * size - l.corner * BRICK), f32(size)));
  if !hollow(l, cell, j) {
    *held = out;
    return 0.0;
  }
  return out;
}

// Where the ray from `o` along `d` enters level `l`'s box (Level's) and leaves it.
fn within(l: Level, o: vec3f, d: vec3f) -> vec2f {
  var span = vec2f(0.0, 1e30);
  for (var k = 0; k < 3; k++) {
    if d[k] != 0.0 {
      let a = (l.low[k] - o[k]) / d[k];
      let b = (l.high[k] - o[k]) / d[k];
      span = vec2f(max(span.x, min(a, b)), min(span.y, max(a, b)));
    } else if o[k] < l.low[k] || o[k] > l.high[k] {
      span.y = -1.0;
    }
  }
  return span;
}

fn march(d: vec3f) -> Hit {
  let ray = ray_of(d);
  var t = 0.0;
  let count = arrayLength(&levels);
  for (var level = 0u; level < count; level++) {
    let l = levels[level];
    if t >= l.reach {
      continue;
    }
    let scale = exp2(f32(level));
    // Where the ray is from, as the matter it is in rests: matter is out of its rest (out_at), the ray, as far
    // the other way. The same across a brick, as the ray enters it: matter strains little in a brick's length.
    var o = (eye.xyz - out_at(eye.xyz + d * t)) / scale;
    let end = l.reach / scale;
    // Only in the level's box: out of it, the ray meets nothing of the level.
    let span = within(l, o, d);
    let stop = min(end, span.y);
    var at = min(max(t / scale, span.x), stop);
    var s = site_at(o + d * at);
    var brick = vec3i(-1 << 30);
    var slot = UNKNOWN;
    var medium = vec3f(0.0);
    var tint = vec3f(0.0);
    // Of the cells of the two scales, fine and coarse, till where the ray is in one some voxel meets.
    var fine = -1.0;
    var coarse = -1.0;
    var steps = 0;
    for (; steps < STEPS && at < stop; steps++) {
      var b = (s - l.min) >> vec3u(BRICK_SHIFT);
      if any(b != brick) {
        // Only where it is from elsewhere than it was: landed on a face, `s` may be the voxel behind, and the
        // next step, into this brick again, must find it where it stepped to.
        let rests = (eye.xyz - out_at(eye.xyz + d * (at * scale))) / scale;
        if any(rests != o) {
          o = rests;
          s = site_at(o + d * at);
          b = (s - l.min) >> vec3u(BRICK_SHIFT);
        }
        brick = b;
        slot = brick_of(level, s);
      }
      // No tile here yet, not lit yet, or off the window: the next coarser level from here on, asking for it.
      if slot == UNKNOWN {
        ask(level, s);
        break;
      }
      if slot >= 0 {
        let r = (s - l.min) & vec3i(BRICK - 1);
        let v = whole_or_none(site_in(slot, r), s);
        let alpha = v >> 24u;
        // Whole, unless the eye is in it; or a medium.
        if alpha == 255u && (steps > 0 || at > 0.0) {
          return Hit(level, s, v, at * scale);
        }
        if alpha != 0u && alpha != 255u {
          medium = medium_stops(slot, r, v);
          tint = medium_colour(slot, r, v);
        }
      }
      // An empty brick: across it at once, as across a voxel, into the brick past the face it leaves by.
      if slot == EMPTY {
        let corner = l.min + brick * BRICK;
        let c = crossings(ray, o - vec3f(corner), f32(BRICK));
        let out = leaving(c);
        if out > at {
          at = min(out, stop);
          let k = select(select(2, 1, c.leave.y <= c.leave.z), 0, c.leave.x <= c.leave.y && c.leave.x <= c.leave.z);
          s = site_at(o + d * at);
          s[k] = select(corner[k] - 1, corner[k] + BRICK, d[k] > 0.0);
          continue;
        }
      }
      // Out across the nearest face it leaves by, into the neighbour there.
      let c = crossings(ray, o - vec3f(s), 1.0);
      let leave = leaving(c);
      let k = select(select(2, 1, c.leave.y <= c.leave.z), 0, c.leave.x <= c.leave.y && c.leave.x <= c.leave.z);
      var step = vec3i(0);
      step[k] = i32(sign(d[k]));
      if any(medium != vec3f(0.0)) {
        // Its path through the voxel: from where it entered (or the eye) to where it leaves.
        let stops = 1.0 - lets_through(medium, leave - at);
        if recording {
          record(level, s, 1.0 - stops, (leave - at) * scale);
        }
        let fog = 1.0 - exp(-(at + leave) * 0.5 * scale / globals.fog);
        gathered += through * stops * mix(tint, horizon(), fog);
        through *= 1.0 - stops;
        medium = vec3f(0.0);
        if all(through < vec3f(OPAQUE)) {
          return Hit(NONE, vec3i(0), 0u, 0.0);
        }
      } else {
        // The cells around the middle of the ray's way through this empty voxel, coarse first:
        // if no voxel meets one, the ray meets none till it leaves it, so on across it, as across a voxel.
        // Landed on a face, `s` may be the voxel behind, left already: then on into the next.
        if leave > at {
          let mid = (at + leave) * 0.5;
          var out = across(l, 1u, ray, o, d, mid, &coarse);
          if out <= leave {
            out = across(l, 0u, ray, o, d, mid, &fine);
          }
          if out > leave {
            // No farther than the level is read: a cell at its window's edge reaches past it (voxels.rs's CELLS).
            at = min(out, end);
            s = site_at(o + d * at);
            continue;
          }
        }
      }
      at = max(at, leave);
      s += step;
    }
    if steps == STEPS {
      return Hit(LOST, vec3i(0), 0u, 0.0);
    }
    // Out of the box, on to the next level from where it would have taken it.
    if at >= stop {
      at = max(at, end);
    }
    t = max(t, at * scale);
  }
  return Hit(NONE, vec3i(0), 0u, 0.0);
}

// The shade of a face by its outward normal in the world (tables.rs's face_shade).
fn face_shade(n: vec3f) -> f32 {
  let sides = select(vec3f(0.8, 1.0, 0.65), vec3f(0.7, 0.55, 0.9), n < vec3f(0.0));
  return dot(n * n, sides) / dot(n, n);
}

fn rgb9e5(w: u32) -> vec3f {
  return vec3f(vec3u(w, w >> 9u, w >> 18u) & vec3u(511u)) * exp2(f32(w >> 27u) - 24.0);
}

fn to_linear(c: vec3f) -> vec3f {
  return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn to_srgb(c: vec3f) -> vec3f {
  return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

// Colour `rgb` (sRGB) under `light`: shaded, times a shade, as bake paints a relief; lit, the light it sends
// as the eye sees it.
fn coloured(rgb: vec3f, light: Light) -> vec3f {
  if globals.lit == 0u {
    return rgb * light.on;
  }
  return shown(sent(rgb, light));
}

// The light colour `rgb` (sRGB) sends under `light` (linear): times the light on it, and its glow, as light's
// Light::relight has it.
fn sent(rgb: vec3f, light: Light) -> vec3f {
  return to_linear(rgb) * light.on + light.glow;
}

const LUMINANCE = vec3f(0.2126, 0.7152, 0.0722);

// Light `c` (linear) as the eye sees it (eye.rs), sRGB: each channel times the exposure, x, as Reinhard's curve
// takes it, x (1 + x / w²) / (1 + x), w white: about x where dark, 1 at w, past it white; w 1, the light as it is.
fn shown(c: vec3f) -> vec3f {
  let x = c * globals.exposure;
  return to_srgb(min(x * (1.0 + x / (globals.white * globals.white)) / (1.0 + x), vec3f(1.0)));
}

// Lit, counts light `c` (linear) in the meter's bin of the stops of its luminance (eye.rs).
fn meter(c: vec3f) {
  if globals.lit != 0u {
    let stops = (log2(max(dot(c, LUMINANCE), 1e-30)) - LOWEST) * f32(BINS) / SPAN;
    atomicAdd(&told.metered[u32(clamp(stops, 0.0, f32(BINS - 1u)))], 1u);
  }
}

// The look through face `k` (of FACES) of the voxel hit: its own, unless its brick's next slots hold what its
// voxels' faces see (voxels.rs's `sights`): which sight each face sees, two bits a face (0: its own), then the
// sights, one a slot.
fn face_look(hit: Hit, k: u32) -> u32 {
  var sights = next[brick_of(hit.level, hit.site)];
  // Past what its see-through voxels stop, if it holds that.
  if sights >= 0 && (sights & STOPS) != 0 {
    sights = next[sights & ~STOPS];
  }
  if sights < 0 {
    return hit.voxel;
  }
  let r = (hit.site - levels[hit.level].min) & vec3i(BRICK - 1);
  let which = (site_in(sights, r) >> (2u * k)) & 3u;
  if which == 0u {
    return hit.voxel;
  }
  for (var j = 0u; j < which; j++) {
    sights = next[sights];
  }
  return site_in(sights, r);
}

// What the voxel hit looks like along `d` (sRGB): the mean (linear) of its looks through the faces turned
// most against `d`, alike (lattice's `facing`), wherever the ray enters it.
fn seen(hit: Hit, d: vec3f) -> vec3f {
  var least = 1e30;
  for (var k = 0u; k < 6u; k++) {
    least = min(least, dot(FACES[k], d));
  }
  var sum = vec3f(0.0);
  var faces = 0.0;
  for (var k = 0u; k < 6u; k++) {
    if dot(FACES[k], d) <= least + 1e-6 {
      sum += to_linear(unpack4x8unorm(face_look(hit, k)).rgb);
      faces += 1.0;
    }
  }
  return to_srgb(sum / faces);
}

// The light on the voxel hit: shaded, the mean of its open faces' shades; lit, its tile's (lit).
fn light_on(hit: Hit) -> Light {
  if globals.lit != 0u {
    return lit(hit);
  }
  var shade = 0.0;
  var open = 0.0;
  for (var k = 0; k < 6; k++) {
    if (voxel(hit.level, hit.site + vec3i(FACES[k])) >> 24u) < 255u {
      shade += face_shade(FACES[k]);
      open += 1.0;
    }
  }
  return Light(vec3f(select(1.0, shade / open, open > 0.0)), vec3f(0.0));
}

// Lit, the light on the voxel hit; one with none (met where levels meet, inside what is solid) takes the mean of its neighbours' that have, if any.
fn lit(hit: Hit) -> Light {
  let own = light_at(hit.level, hit.site);
  if any(own != vec2u(0u)) {
    return light_of(own);
  }
  var sum = Light(vec3f(0.0), vec3f(0.0));
  var count = 0.0;
  for (var k = 0; k < 6; k++) {
    let light = light_at(hit.level, hit.site + vec3i(FACES[k]));
    if any(light != vec2u(0u)) {
      sum.on += rgb9e5(light.x);
      sum.glow += rgb9e5(light.y);
      count += 1.0;
    }
  }
  return Light(sum.on / max(count, 1.0), sum.glow / max(count, 1.0));
}

// What each sample met: its site, and level | voxel << 8 (NONE if
// nothing); and the voxel's colour, and what the see-through voxels in front gave, and what they let through.
@group(0) @binding(8) var sample_hits: texture_2d<u32>;
@group(0) @binding(9) var sample_colours: texture_2d<u32>;

struct Sample {
  @location(0) hit: vec4u,
  @location(1) colour: vec4u,
}

@fragment
fn sample_fragment(in: Screen) -> Sample {
  let p = (floor(in.position.xy) + 0.5) * globals.apart;
  let d = ray_at(p);
  let hit = march(d);
  let medium = vec2u(pack4x8unorm(vec4f(gathered, 1.0)), pack4x8unorm(vec4f(through, 1.0)));
  if hit.level >= LOST {
    meter(sky_light(d));
    return Sample(vec4u(0u, 0u, 0u, hit.level), vec4u(0u, medium, 0u));
  }
  // As the face it enters by looks, shaded by the way that face faces; lit, by its voxel's light.
  let scale = exp2(f32(hit.level));
  let k = entered(crossings(ray_of(d), (eye.xyz - out_of(hit.site, scale)) / scale - vec3f(hit.site), 1.0), d);
  let look = unpack4x8unorm(face_look(hit, k)).rgb;
  var light = Light(vec3f(face_shade(FACES[k])), vec3f(0.0));
  if globals.lit != 0u {
    light = lit(hit);
  }
  meter(sent(look, light));
  let colour = coloured(look, light);
  return Sample(vec4u(bitcast<vec3u>(hit.site), hit.level), vec4u(pack4x8unorm(vec4f(colour, 1.0)), medium, 0u));
}

// Each pixel: the nearest voxel its own ray enters of those its four nearest
// samples met (else the sky they saw, else its nearest sample's voxel), behind
// the medium in front of it; the medium between those samples' that saw the
// same, as each sample's medium is what lies in front of what it saw.
// The four samples are taken once each, unrolled: indexing them costs more.

// The nearest voxel a pixel's ray enters so far: which sample met it, how far; and whether any saw nothing.
struct Choice {
  best: i32,
  nearest: f32,
  sky_seen: bool,
}

// A sample's hit, for a pixel whose ray enters its voxel, where it is.
fn consider(c: Choice, hit: vec4u, k: i32, ray: Ray) -> Choice {
  var out = c;
  if hit.w == NONE {
    out.sky_seen = true;
    return out;
  }
  let level = hit.w & 255u;
  let site = bitcast<vec3i>(hit.xyz);
  let scale = exp2(f32(level));
  let crossed = crossings(ray, (eye.xyz - out_of(site, scale)) / scale - vec3f(site), 1.0);
  let enter = entering(crossed);
  let leave = leaving(crossed);
  let t = enter * scale;
  if enter < leave && leave > 0.0 && t < c.nearest {
    out = Choice(k, t, c.sky_seen);
  }
  return out;
}

// Sample `k`'s weight `w` if it agrees with the pixel (saw `seen`, or is the `only` one), else 0.
fn agreeing(hit: vec4u, k: i32, w: f32, seen: vec4u, only: i32) -> f32 {
  return select(0.0, max(w, 1e-4), select(all(hit == seen), k == only, only >= 0));
}

@fragment
fn resolve_fragment(in: Screen) -> @location(0) vec4f {
  let position = in.position.xy;
  let d = ray_at(position);
  let ray = ray_of(d);
  let last = vec2i(textureDimensions(sample_hits)) - 1;
  let at = position / globals.apart - 0.5;
  let base = vec2i(floor(at));
  let f = at - floor(at);
  let p0 = clamp(base, vec2i(0), last);
  let p1 = clamp(base + vec2i(1, 0), vec2i(0), last);
  let p2 = clamp(base + vec2i(0, 1), vec2i(0), last);
  let p3 = clamp(base + vec2i(1, 1), vec2i(0), last);
  let h0 = textureLoad(sample_hits, p0, 0);
  let h1 = textureLoad(sample_hits, p1, 0);
  let h2 = textureLoad(sample_hits, p2, 0);
  let h3 = textureLoad(sample_hits, p3, 0);
  if any(vec4u(h0.w, h1.w, h2.w, h3.w) == vec4u(LOST)) {
    return vec4f(1.0, 0.0, 1.0, 1.0);
  }
  var c = Choice(-1, 1e30, false);
  c = consider(c, h0, 0, ray);
  c = consider(c, h1, 1, ray);
  c = consider(c, h2, 2, ray);
  c = consider(c, h3, 3, ray);
  // What the samples agreeing with the pixel saw (w NONE: nothing), or the only one.
  var seen = vec4u(0u, 0u, 0u, NONE);
  var only = -1;
  var best = c.best;
  if best < 0 && !c.sky_seen {
    // None covers it: its nearest sample's voxel, where its ray would enter it.
    let near = vec2i(floor(position / globals.apart)) - base;
    only = near.x | (near.y << 1u);
    best = only;
  }
  let p = clamp(base + vec2i(best & 1, best >> 1), vec2i(0), last);
  let colours = textureLoad(sample_colours, p, 0).x;
  var behind: vec3f;
  if best < 0 {
    behind = sky(d);
  } else {
    seen = select(select(h0, h1, best == 1), select(h2, h3, best == 3), best >= 2);
    var nearest = c.nearest;
    if only >= 0 {
      let scale = exp2(f32(seen.w & 255u));
      let site = bitcast<vec3i>(seen.xyz);
      nearest = max(entering(crossings(ray, (eye.xyz - out_of(site, scale)) / scale - vec3f(site), 1.0)), 0.0) * scale;
    }
    behind = mix(unpack4x8unorm(colours).rgb, horizon(), 1.0 - exp(-nearest / globals.fog));
  }
  let g = vec2f(1.0) - f;
  let w = vec4f(
    agreeing(h0, 0, g.x * g.y, seen, only),
    agreeing(h1, 1, f.x * g.y, seen, only),
    agreeing(h2, 2, g.x * f.y, seen, only),
    agreeing(h3, 3, f.x * f.y, seen, only),
  );
  let m0 = textureLoad(sample_colours, p0, 0).yz;
  let m1 = textureLoad(sample_colours, p1, 0).yz;
  let m2 = textureLoad(sample_colours, p2, 0).yz;
  let m3 = textureLoad(sample_colours, p3, 0).yz;
  let gave = w.x * unpack4x8unorm(m0.x) + w.y * unpack4x8unorm(m1.x) + w.z * unpack4x8unorm(m2.x) + w.w * unpack4x8unorm(m3.x);
  let let_through = w.x * unpack4x8unorm(m0.y) + w.y * unpack4x8unorm(m1.y) + w.z * unpack4x8unorm(m2.y) + w.w * unpack4x8unorm(m3.y);
  return vec4f((gave.rgb + let_through.rgb * behind) / dot(w, vec4f(1.0)), 1.0);
}

// Whether a march writes down what it meets, as `probe`'s does.
var<private> recording = false;

// Writes down a see-through voxel crossed: of `level` at site `s`, letting `through` through along `path`.
fn record(level: u32, s: vec3i, through: vec3f, path: f32) {
  if told.probe.crossed < MEDIA {
    told.probe.media[told.probe.crossed] = Crossed(s, level, through, path);
  }
  told.probe.crossed += 1u;
  told.probe.path += path;
}

// Writes down what the ray through the pointer's pixel meets (Told's), marched as the samples' rays are:
// a pass of its own, so that the resolving one holds no march.
@compute @workgroup_size(1)
fn probe() {
  let d = ray_at(globals.pointer + 0.5);
  told.probe = Probe();
  recording = true;
  let hit = march(d);
  recording = false;
  told.probe.site = hit.site;
  told.probe.level = hit.level;
  told.probe.distance = hit.t;
  told.probe.through = through;
  if hit.level < LOST {
    let light = light_on(hit);
    told.probe.on = light.on;
    told.probe.glow = light.glow;
  }
}

// The picture, shown where egui's pass puts it.
@group(0) @binding(10) var picture: texture_2d<f32>;

@fragment
fn show_fragment(in: Screen) -> @location(0) vec4f {
  let size = vec2f(textureDimensions(picture));
  return textureLoad(picture, vec2i(min(in.at * size, size - 1.0)), 0);
}
