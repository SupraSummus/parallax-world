// Particles drawn as their boxes, along the world's axes: of each only the
// three faces towards the eye, so none hides another of its own, and the
// GPU keeps its early depth test. Each face shaded flat, by the sun and
// the sky. Places are relative to the eye; depth reversed, the far plane
// at infinity.

struct View {
    right: vec4f,
    up: vec4f,
    forward: vec4f,
    // Towards the sun, in the world.
    sun: vec4f,
    // The focal length over the aspect, the focal length, the near plane, the fog's density.
    lens: vec4f,
    sky: vec4f,
}

@group(0) @binding(0) var<uniform> view: View;

struct Particle {
    @location(0) at: vec3f,
    @location(1) half: vec3f,
    @location(2) color: u32,
}

struct Face {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) color: vec3f,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, particle: Particle) -> Face {
    let p = particle.at;
    // Face i / 6 is across axis `a`, on the side the eye is; corner i % 6 of its two triangles.
    let a = i / 6u;
    let k = i % 6u;
    let u = select(-1.0, 1.0, k == 1u || k == 4u || k == 5u);
    let v = select(-1.0, 1.0, k == 2u || k == 3u || k == 5u);
    var n = vec3f(0.0);
    n[a] = select(1.0, -1.0, p[a] > 0.0);
    var corner = n;
    corner[(a + 1u) % 3u] = u;
    corner[(a + 2u) % 3u] = v;
    let at = p + corner * particle.half;
    let c = vec3f(dot(at, view.right.xyz), dot(at, view.up.xyz), dot(at, view.forward.xyz));
    var out: Face;
    out.clip = vec4f(c.x * view.lens.x, c.y * view.lens.y, view.lens.z, c.z);
    let sun = max(dot(n, view.sun.xyz), 0.0);
    let sky = 0.5 + 0.5 * n.y;
    let color = pow(unpack4x8unorm(particle.color).rgb, vec3f(2.2));
    let lit = color * (sun * vec3f(1.0, 0.95, 0.85) * 0.9 + sky * vec3f(0.30, 0.36, 0.45));
    out.color = mix(lit, view.sky.rgb, 1.0 - exp(-length(p) * view.lens.w));
    return out;
}

@fragment
fn fragment(in: Face) -> @location(0) vec4f {
    return vec4f(in.color, 1.0);
}
