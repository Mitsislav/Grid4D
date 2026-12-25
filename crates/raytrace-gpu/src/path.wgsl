// Grid4D's path tracer on the graphics card.
//
// The same paths as `grid4d-raytrace` follows on the processor, step by step
// and with the same random numbers, so a pixel comes out the same but for
// rounding (see docs/reference/render-gpu.md). A change to one is a change to
// both. The tables are packed by `grid4d_raytrace::pack`.

// How many boxes may wait while a ray crosses the hierarchy: set to what the
// scene needs before the shader is built.
const STACK: u32 = 64u;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;
// As far as a ray goes.
const FAR: f32 = 1e30;
const NONE: u32 = 0xffffffffu;
// Set where a box leads to triangles rather than to a pair of boxes: 3 bits
// for how many (less one) and 28 for the first follow.
const LEAF: u32 = 0x80000000u;
const TINY: f32 = 1.17549435e-38;

// Light picked up after a bounce is capped at this.
const BOUNCE_CAP: f32 = 2.0;
// The most cut-out surfaces a ray passes through.
const MAX_CUT_OUTS: u32 = 64u;
const EDGE_TOLERANCE: f32 = 1e-5;
const SOFT_LIGHT_RADIUS: f32 = 2.5;
const SOFT_SUN_ANGLE: f32 = 0.0043633;
const COAT_F0: f32 = 0.04;

const SOLID: u32 = 1u;
const OPAQUE: u32 = 2u;
const CLAMP: u32 = 1u;

struct Globals {
    eye: vec3<f32>,
    width: u32,
    right: vec3<f32>,
    height: u32,
    up: vec3<f32>,
    seed: u32,
    forward: vec3<f32>,
    bounces: u32,
    // Half the height the camera sees: at distance 1, or in all if parallel.
    reach: f32,
    parallel: u32,
    flags: u32,
    lights: u32,
    areas: u32,
    entries: u32,
    triangles: u32,
    unused: u32,
    // This dispatch: the pixels of the list from `first` on, how many, and
    // the first and the number of their samples.
    first: u32,
    count: u32,
    first_sample: u32,
    samples: u32,
    // Where the parts of `pixels` start (NONE: not asked for).
    halves: u32,
    firsts: u32,
    list: u32,
    unused2: u32,
}

// Two boxes of the hierarchy and where they lead.
struct Pair {
    a_min: vec3<f32>,
    a_to: u32,
    a_max: vec3<f32>,
    unused: u32,
    b_min: vec3<f32>,
    b_to: u32,
    b_max: vec3<f32>,
    unused2: u32,
}

struct Triangle {
    a: vec3<f32>,
    // Its number in the scene: of two at the same distance the lower counts.
    face: u32,
    b: vec3<f32>,
    object: u32,
    c: vec3<f32>,
    flags: u32,
}

struct Normals {
    a: vec3<f32>,
    // The chance that the triangle is chosen as a light.
    chance: f32,
    b: vec3<f32>,
    unused: u32,
    c: vec3<f32>,
    unused2: u32,
}

struct Object {
    color: vec3<f32>,
    roughness: f32,
    emission: vec3<f32>,
    metallic: f32,
    specular: f32,
    transmission: f32,
    ior: f32,
    clearcoat: f32,
    clearcoat_roughness: f32,
    flags: u32,
    // The linked lights that do not light it, a bit each.
    unlit: vec2<u32>,
}

struct Light {
    position: vec3<f32>,
    // 0 Omni, 1 Spot, 2 Infinite.
    kind: u32,
    direction: vec3<f32>,
    // 0 none, 1 hard, 2 soft.
    shadow: u32,
    color: vec3<f32>,
    link: u32,
    cos_outer: f32,
    cos_inner: f32,
    radius: f32,
    // 0 none, 1 linear, 2 inverse square.
    falloff: u32,
}

struct Area {
    centre: vec3<f32>,
    // 0 Rectangle, 1 Disc, 2 Sphere, 3 Tube.
    shape: u32,
    half_x: vec3<f32>,
    two_sided: u32,
    half_y: vec3<f32>,
    is_visible: u32,
    facing: vec3<f32>,
    casts: u32,
    radiance: vec3<f32>,
    link: u32,
    radius: f32,
    area: f32,
    chance: f32,
    unused: u32,
}

struct Entry {
    cumulative: f32,
    // 0 a triangle, 1 an area light.
    kind: u32,
    index: u32,
    unused: u32,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> nodes: array<Pair>;
@group(0) @binding(2) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(3) var<storage, read> normals: array<Normals>;
@group(0) @binding(4) var<storage, read> objects: array<Object>;
@group(0) @binding(5) var<storage, read> lights: array<Light>;
@group(0) @binding(6) var<storage, read> areas: array<Area>;
@group(0) @binding(7) var<storage, read> entries: array<Entry>;
// Per pixel, one part after the other: the sum of its samples' colours, and
// how many met a surface; the same of its odd-numbered samples (`halves`);
// what its samples met first, two rows each (`firsts`: depth and normal,
// colour and how many). Then the numbers of the pixels to sample (`list`).
@group(0) @binding(8) var<storage, read_write> pixels: array<vec4<u32>>;

// ── Small things ────────────────────────────────────────────────────────────

fn largest(v: vec3<f32>) -> f32 {
    return max(v.x, max(v.y, v.z));
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn normalize_or(v: vec3<f32>, other: vec3<f32>) -> vec3<f32> {
    let length = length(v);
    if length > 1e-30 && length < 1e30 {
        return v / length;
    }
    return other;
}

fn fifth(x: f32) -> f32 {
    let x2 = x * x;
    return x2 * x2 * x;
}

// How far to lift a ray off a surface at `p`.
fn offset_at(p: vec3<f32>) -> f32 {
    return 0.01 + largest(abs(p)) * 1e-5;
}

fn power_heuristic(own: f32, other: f32) -> f32 {
    let a = own * own;
    let b = other * other;
    let sum = a + b;
    if !(sum > 0.0 && sum < 1e38) {
        return select(0.0, 1.0, own > 0.0);
    }
    return a / sum;
}

// ── Random numbers: `sample.rs`'s PCG, its 64-bit state in two halves ───────

var<private> rng_low: u32;
var<private> rng_high: u32;

fn hash(value: u32) -> u32 {
    let state = value * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// The high 32 bits of a product.
fn multiply_high(a: u32, b: u32) -> u32 {
    let a0 = a & 0xffffu;
    let a1 = a >> 16u;
    let b0 = b & 0xffffu;
    let b1 = b >> 16u;
    let low = a0 * b0;
    let middle = a1 * b0 + (low >> 16u);
    let other = a0 * b1 + (middle & 0xffffu);
    return a1 * b1 + (middle >> 16u) + (other >> 16u);
}

fn next_u32() -> u32 {
    let low = rng_low;
    let high = rng_high;
    // state × 6364136223846793005 + 1442695040888963407, modulo 2⁶⁴.
    let product = low * 0x4c957f2du;
    let sum = product + 0xf767814fu;
    rng_low = sum;
    rng_high = multiply_high(low, 0x4c957f2du) + low * 0x5851f42du + high * 0x4c957f2du
        + 0x14057b7eu + select(0u, 1u, sum < product);
    // XSH RR: the top bits, xor-shifted and rotated.
    let x_low = ((low >> 18u) | (high << 14u)) ^ low;
    let x_high = (high >> 18u) ^ high;
    let shifted = (x_low >> 27u) | (x_high << 5u);
    let turn = high >> 27u;
    return (shifted >> turn) | (shifted << ((32u - turn) & 31u));
}

fn seed_random(x: u32, y: u32, index: u32) {
    let mixed = hash(x ^ hash(y ^ hash(index ^ hash(g.seed))));
    rng_high = mixed;
    rng_low = hash(mixed);
    _ = next_u32();
}

// A number in [0, 1).
fn random() -> f32 {
    return bitcast<f32>(0x3f800000u | (next_u32() >> 9u)) - 1.0;
}

// ── Directions ──────────────────────────────────────────────────────────────

struct Frame {
    t: vec3<f32>,
    b: vec3<f32>,
}

// Two unit vectors completing `n` to an orthonormal frame.
fn frame(n: vec3<f32>) -> Frame {
    let side = select(1.0, -1.0, (bitcast<u32>(n.z) >> 31u) == 1u);
    let a = -1.0 / (side + n.z);
    let b = n.x * n.y * a;
    let t = vec3<f32>(b, side + n.y * n.y * a, -n.y);
    return Frame(t, cross(n, t));
}

fn cosine_hemisphere(n: vec3<f32>, u: f32, v: f32) -> vec3<f32> {
    let r = sqrt(u);
    let phi = TAU * v;
    let f = frame(n);
    return normalize_or(f.t * (r * cos(phi)) + f.b * (r * sin(phi)) + n * sqrt(max(1.0 - u, 0.0)), n);
}

// A point in the unit ball.
fn in_ball() -> vec3<f32> {
    for (var i = 0u; i < 64u; i++) {
        let x = random();
        let y = random();
        let z = random();
        let p = vec3<f32>(x, y, z) * 2.0 - 1.0;
        if dot(p, p) <= 1.0 {
            return p;
        }
    }
    return vec3<f32>(0.0);
}

fn in_cone(axis: vec3<f32>, angle: f32, u: f32, v: f32) -> vec3<f32> {
    let cos_theta = 1.0 - u * (1.0 - cos(angle));
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let phi = TAU * v;
    let f = frame(axis);
    return normalize_or(f.t * (sin_theta * cos(phi)) + f.b * (sin_theta * sin(phi)) + axis * cos_theta, axis);
}

// ── Rays ────────────────────────────────────────────────────────────────────

struct Found {
    // FAR: nothing.
    t: f32,
    triangle: u32,
    face: u32,
}

// One over the direction, never infinite: 0 · ∞ is not a number.
fn inverse_of(dir: vec3<f32>) -> vec3<f32> {
    let small = select(vec3<f32>(1e-20), vec3<f32>(-1e-20), dir < vec3<f32>(0.0));
    return 1.0 / select(dir, small, abs(dir) < vec3<f32>(1e-20));
}

// Where the ray enters the box (0 from inside), or -1 if it does not before
// `limit`.
fn box_entry(low: vec3<f32>, high: vec3<f32>, origin: vec3<f32>, inverse: vec3<f32>, limit: f32) -> f32 {
    let t0 = (low - origin) * inverse;
    let t1 = (high - origin) * inverse;
    let enters = min(t0, t1);
    let leaves = max(t0, t1);
    let near = max(largest(enters), 0.0);
    let far = min(min(leaves.x, min(leaves.y, leaves.z)), limit);
    return select(-1.0, near, near <= far + abs(far) * 1e-5 + 1e-12);
}

// Möller–Trumbore, two-sided: how far along the ray, or -1.
fn ray_triangle(origin: vec3<f32>, dir: vec3<f32>, a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> f32 {
    let e1 = b - a;
    let e2 = c - a;
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if abs(det) < TINY {
        return -1.0;
    }
    let inverse = 1.0 / det;
    let s = origin - a;
    let u = dot(s, p) * inverse;
    if u < -EDGE_TOLERANCE || u > 1.0 + EDGE_TOLERANCE {
        return -1.0;
    }
    let q = cross(s, e1);
    let v = dot(dir, q) * inverse;
    if v < -EDGE_TOLERANCE || u + v > 1.0 + EDGE_TOLERANCE {
        return -1.0;
    }
    return dot(e2, q) * inverse;
}

// A little past `t`: where a ray enters a box is rounded too.
fn past(t: f32) -> f32 {
    return t * (1.0 + 1e-5) + 1e-12;
}

// The boxes waiting while a ray crosses the hierarchy, and where it enters
// them. One for the whole shader: a local one would be cleared for every ray.
var<private> waiting: array<u32, STACK>;
var<private> entered: array<f32, STACK>;

// The nearest triangle the ray meets. Boxes are crossed until a leaf is
// reached, then its triangles tested: neighbouring rays do the same kind of
// work at the same time (Aila and Laine, 2009).
fn closest(origin: vec3<f32>, dir: vec3<f32>) -> Found {
    var best = Found(FAR, NONE, NONE);
    if g.triangles == 0u {
        return best;
    }
    let inverse = inverse_of(dir);
    var length = 0u;
    var at = 0u;
    loop {
        while at < LEAF {
            let pair = nodes[at];
            let limit = past(best.t);
            let ea = box_entry(pair.a_min, pair.a_max, origin, inverse, limit);
            let eb = box_entry(pair.b_min, pair.b_max, origin, inverse, limit);
            let a = pair.a_to;
            let b = pair.b_to;
            if ea >= 0.0 && eb >= 0.0 {
                // The nearer child first, so hits found early cut the rest
                // short.
                let swap = eb < ea;
                at = select(a, b, swap);
                if length < STACK {
                    waiting[length] = select(b, a, swap);
                    entered[length] = select(eb, ea, swap);
                    length++;
                }
            } else if ea >= 0.0 {
                at = a;
            } else if eb >= 0.0 {
                at = b;
            } else {
                at = NONE;
                while at == NONE && length > 0u {
                    length--;
                    if entered[length] <= limit {
                        at = waiting[length];
                    }
                }
            }
        }
        if at == NONE {
            break;
        }
        let first = at & 0x0fffffffu;
        let last = first + ((at >> 28u) & 7u);
        for (var i = first; i <= last; i++) {
            let t = ray_triangle(origin, dir, triangles[i].a, triangles[i].b, triangles[i].c);
            if t >= 0.0 && t <= best.t {
                let face = triangles[i].face;
                // Equal distances go to the lower number, whatever the order
                // the boxes were visited in.
                if t < best.t || face < best.face {
                    best = Found(t, i, face);
                }
            }
        }
        at = NONE;
        let limit = past(best.t);
        while at == NONE && length > 0u {
            length--;
            if entered[length] <= limit {
                at = waiting[length];
            }
        }
        if at == NONE {
            break;
        }
    }
    return best;
}

// Whether the light with `link` lights `object`.
fn lit_by(object: u32, link: u32) -> bool {
    if link == NONE {
        return true;
    }
    let mask = objects[object].unlit;
    return ((select(mask.x, mask.y, link >= 32u) >> (link & 31u)) & 1u) == 0u;
}

const CLEAR: u32 = 0u;
const BLOCKED: u32 = 1u;
const TINTED: u32 = 2u;

// What is in the way before `reach`: nothing, something that stops the light
// (looked for in any order, so most shadow rays end early), or only surfaces
// that let some of it through.
fn in_the_way(origin: vec3<f32>, dir: vec3<f32>, reach: f32, stops: u32, link: u32) -> u32 {
    var found = CLEAR;
    if g.triangles == 0u {
        return found;
    }
    let inverse = inverse_of(dir);
    var length = 0u;
    var at = 0u;
    loop {
        while at < LEAF {
            let pair = nodes[at];
            let ea = box_entry(pair.a_min, pair.a_max, origin, inverse, reach);
            let eb = box_entry(pair.b_min, pair.b_max, origin, inverse, reach);
            let a = pair.a_to;
            let b = pair.b_to;
            if ea >= 0.0 && eb >= 0.0 {
                let swap = eb < ea;
                at = select(a, b, swap);
                if length < STACK {
                    waiting[length] = select(b, a, swap);
                    length++;
                }
            } else if ea >= 0.0 {
                at = a;
            } else if eb >= 0.0 {
                at = b;
            } else if length > 0u {
                length--;
                at = waiting[length];
            } else {
                at = NONE;
            }
        }
        if at == NONE {
            break;
        }
        let first = at & 0x0fffffffu;
        let last = first + ((at >> 28u) & 7u);
        for (var i = first; i <= last; i++) {
            let t = ray_triangle(origin, dir, triangles[i].a, triangles[i].b, triangles[i].c);
            if t < 0.0 || t >= reach {
                continue;
            }
            let flags = triangles[i].flags;
            if flags == 0u || !lit_by(triangles[i].object, link) {
                continue;
            }
            if (flags & stops) != 0u {
                return BLOCKED;
            }
            found = TINTED;
        }
        if length == 0u {
            break;
        }
        length--;
        at = waiting[length];
    }
    return found;
}

// How much light passes along the ray before `reach`: none through an opaque
// surface, tinted through glass if `through_glass`.
fn transmittance(origin: vec3<f32>, dir: vec3<f32>, reach: f32, through_glass: bool, link: u32) -> vec3<f32> {
    let way = in_the_way(origin, dir, reach, select(SOLID, OPAQUE, through_glass), link);
    // One question at a time: folded into `way != TINTED` with a `select`,
    // AMD's 2022 Vulkan driver takes tinted for clear.
    if way == BLOCKED {
        return vec3<f32>(0.0);
    }
    if way == CLEAR {
        return vec3<f32>(1.0);
    }
    var start = origin;
    var left = reach;
    var passed = vec3<f32>(1.0);
    for (var i = 0u; i < MAX_CUT_OUTS; i++) {
        let hit = closest(start, dir);
        if hit.triangle == NONE || hit.t >= left {
            return passed;
        }
        let position = start + dir * hit.t;
        let object = triangles[hit.triangle].object;
        if triangles[hit.triangle].flags != 0u && lit_by(object, link) {
            let through = transmitted(objects[object]);
            if through <= 0.0 {
                return vec3<f32>(0.0);
            }
            passed *= objects[object].color * through;
            if largest(passed) <= 1e-4 {
                return vec3<f32>(0.0);
            }
        }
        let step = offset_at(position);
        start = position + dir * step;
        left -= hit.t + step;
    }
    return vec3<f32>(0.0);
}

struct Hit {
    // NONE: nothing met.
    triangle: u32,
    object: u32,
    position: vec3<f32>,
    // The triangle's own normal and the smoothed one there.
    geometric: vec3<f32>,
    shading: vec3<f32>,
}

// The nearest surface the ray meets, passing where surfaces are cut out.
fn intersect(origin: vec3<f32>, dir: vec3<f32>) -> Hit {
    var hit: Hit;
    hit.triangle = NONE;
    var start = origin;
    for (var i = 0u; i < MAX_CUT_OUTS; i++) {
        let found = closest(start, dir);
        if found.triangle == NONE {
            return hit;
        }
        let position = start + dir * found.t;
        let triangle = triangles[found.triangle];
        if triangle.flags == 0u {
            start = position + dir * offset_at(position);
            continue;
        }
        let e1 = triangle.b - triangle.a;
        let e2 = triangle.c - triangle.a;
        let p = position - triangle.a;
        let d00 = dot(e1, e1);
        let d01 = dot(e1, e2);
        let d11 = dot(e2, e2);
        let d20 = dot(p, e1);
        let d21 = dot(p, e2);
        let denominator = d00 * d11 - d01 * d01;
        var wb = 0.0;
        var wc = 0.0;
        if abs(denominator) > TINY {
            wb = (d11 * d20 - d01 * d21) / denominator;
            wc = (d00 * d21 - d01 * d20) / denominator;
        }
        let corner = normals[found.triangle];
        hit.triangle = found.triangle;
        hit.object = triangle.object;
        hit.position = position;
        hit.geometric = normalize_or(cross(e1, e2), vec3<f32>(0.0, 1.0, 0.0));
        hit.shading = normalize_or(corner.a * (1.0 - wb - wc) + corner.b * wb + corner.c * wc, hit.geometric);
        return hit;
    }
    return hit;
}

// ── Surfaces: `shade.rs` ────────────────────────────────────────────────────

struct Material {
    diffuse: vec3<f32>,
    alpha: f32,
    f0: vec3<f32>,
    glass: f32,
    tint: vec3<f32>,
    ior: f32,
    coat: f32,
    coat_alpha: f32,
}

fn transmitted(s: Object) -> f32 {
    return saturate(s.transmission) * (1.0 - saturate(s.metallic));
}

fn material_of(s: Object) -> Material {
    let metallic = saturate(s.metallic);
    let roughness = clamp(s.roughness, 0.05, 1.0);
    let glass = transmitted(s);
    let opaque = 1.0 - glass;
    // Of the opaque part, the share that is a matte dielectric.
    let dielectric = (1.0 - metallic) * (1.0 - saturate(s.transmission));
    let matte = select(0.0, dielectric / max(opaque, 1e-6), opaque > 1e-6);
    let coat_roughness = clamp(s.clearcoat_roughness, 0.05, 1.0);
    var m: Material;
    m.diffuse = s.color * matte;
    m.f0 = mix(vec3<f32>(0.08 * saturate(s.specular)), s.color, metallic);
    m.alpha = roughness * roughness;
    m.glass = glass;
    m.tint = s.color;
    m.ior = clamp(s.ior, 1.0, 3.0);
    m.coat = saturate(s.clearcoat);
    m.coat_alpha = coat_roughness * coat_roughness;
    return m;
}

fn ggx(n_h: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let d = n_h * n_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-8);
}

fn smith(n_l: f32, n_v: f32, alpha: f32) -> f32 {
    let k = alpha * 0.5;
    return (n_l / (n_l * (1.0 - k) + k)) * (n_v / (n_v * (1.0 - k) + k));
}

fn schlick(f0: vec3<f32>, cosine: f32) -> vec3<f32> {
    return f0 + (1.0 - f0) * fifth(saturate(1.0 - cosine));
}

fn schlick1(f0: f32, cosine: f32) -> f32 {
    return f0 + (1.0 - f0) * fifth(saturate(1.0 - cosine));
}

fn fresnel_dielectric(cosine: f32, eta: f32) -> f32 {
    let cos_i = saturate(cosine);
    let sin_t2 = eta * eta * (1.0 - cos_i * cos_i);
    if sin_t2 >= 1.0 {
        return 1.0;
    }
    let cos_t = sqrt(1.0 - sin_t2);
    let s = (eta * cos_i - cos_t) / (eta * cos_i + cos_t);
    let p = (cos_i - eta * cos_t) / (cos_i + eta * cos_t);
    return 0.5 * (s * s + p * p);
}

// What light of unit strength from `l` reflects towards `v`: the reflectance
// times π and n · l.
fn reflected_light(m: Material, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>) -> vec3<f32> {
    let n_l = dot(n, l);
    if n_l <= 0.0 {
        return vec3<f32>(0.0);
    }
    let n_v = max(dot(n, v), 1e-4);
    let h = normalize_or(l + v, n);
    let n_h = max(dot(n, h), 0.0);
    let v_h = max(dot(v, h), 0.0);
    let dg = ggx(n_h, m.alpha) * smith(n_l, n_v, m.alpha) / (4.0 * n_l * n_v);
    var out = (m.diffuse + schlick(m.f0, v_h) * (dg * PI)) * n_l;
    if m.glass > 0.0 {
        let glass = fresnel_dielectric(v_h, 1.0 / m.ior) * dg * PI * n_l;
        out = out * (1.0 - m.glass) + glass * m.glass;
    }
    if m.coat > 0.0 {
        let coat = m.coat * schlick1(COAT_F0, v_h) * ggx(n_h, m.coat_alpha) * smith(n_l, n_v, m.coat_alpha)
            / (4.0 * n_l * n_v) * PI * n_l;
        out = out * (1.0 - m.coat * schlick1(COAT_F0, n_v)) + coat;
    }
    return out;
}

// The density with which `bounce` sends a path seen from `v` back along `l`.
fn bounce_density(m: Material, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, entering: bool) -> f32 {
    let n_l = dot(n, l);
    if n_l <= 0.0 {
        return 0.0;
    }
    let n_v = max(dot(n, v), 1e-4);
    let h = normalize_or(l + v, n);
    let n_h = max(dot(n, h), 0.0);
    let v_h = dot(v, h);
    if v_h <= 0.0 {
        return 0.0;
    }
    let lobe = ggx(n_h, m.alpha) * n_h / (4.0 * v_h);
    var rest = 1.0;
    var density = 0.0;
    if m.coat > 0.0 {
        let p_coat = clamp(m.coat * schlick1(COAT_F0, n_v), 0.0, 0.95);
        density += p_coat * ggx(n_h, m.coat_alpha) * n_h / (4.0 * v_h);
        rest = 1.0 - p_coat;
    }
    if m.glass > 0.0 {
        let eta = select(m.ior, 1.0 / m.ior, entering);
        density += rest * m.glass * fresnel_dielectric(v_h, eta) * lobe;
        rest *= 1.0 - m.glass;
    }
    let specular = luminance(schlick(m.f0, n_v));
    let diffuse = luminance(m.diffuse);
    if specular + diffuse > 0.0 {
        let p_specular = clamp(specular / (specular + diffuse), 0.05, 0.95);
        density += rest * (p_specular * lobe + (1.0 - p_specular) * n_l / PI);
    }
    return density;
}

struct Bounce {
    direction: vec3<f32>,
    // Through the surface (refracted) rather than back from it.
    through: bool,
    // The path's throughput weight.
    weight: vec3<f32>,
    // Whether the path goes on.
    goes_on: bool,
}

const ENDS: Bounce = Bounce(vec3<f32>(0.0), false, vec3<f32>(0.0), false);

// A GGX microfacet normal around `n`, drawn with density D(h)·(n·h).
fn microfacet(n: vec3<f32>, alpha: f32) -> vec3<f32> {
    let u1 = random();
    let u2 = random();
    let a2 = alpha * alpha;
    let cos_theta = sqrt(max((1.0 - u1) / (1.0 + (a2 - 1.0) * u1), 0.0));
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let phi = 2.0 * PI * u2;
    let f = frame(n);
    return normalize_or(f.t * (sin_theta * cos(phi)) + f.b * (sin_theta * sin(phi)) + n * cos_theta, n);
}

// A reflection about a microfacet normal: the direction, and with it v · h
// and the weight without Fresnel (0: none).
struct Mirror {
    l: vec3<f32>,
    weight: f32,
    v_h: f32,
}

fn mirror(n: vec3<f32>, v: vec3<f32>, alpha: f32) -> Mirror {
    let h = microfacet(n, alpha);
    let v_h = dot(v, h);
    let l = h * (2.0 * v_h) - v;
    let n_l = dot(n, l);
    if v_h <= 0.0 || n_l <= 0.0 {
        return Mirror(l, 0.0, 0.0);
    }
    let n_v = max(dot(n, v), 1e-4);
    let n_h = max(dot(n, h), 1e-4);
    return Mirror(l, smith(n_l, n_v, alpha) * v_h / (n_v * n_h), v_h);
}

fn glass_bounce(m: Material, n: vec3<f32>, v: vec3<f32>, entering: bool, scale: f32) -> Bounce {
    let h = microfacet(n, m.alpha);
    let v_h = dot(v, h);
    if v_h <= 0.0 {
        return ENDS;
    }
    let n_v = max(dot(n, v), 1e-4);
    let n_h = max(dot(n, h), 1e-4);
    let eta = select(m.ior, 1.0 / m.ior, entering);
    if random() < fresnel_dielectric(v_h, eta) {
        let l = h * (2.0 * v_h) - v;
        let n_l = dot(n, l);
        if n_l <= 0.0 {
            return ENDS;
        }
        let weight = smith(n_l, n_v, m.alpha) * v_h / (n_v * n_h);
        return Bounce(l, false, vec3<f32>(weight * scale), true);
    }
    let cos_t = sqrt(max(1.0 - eta * eta * (1.0 - v_h * v_h), 0.0));
    let l = normalize_or(h * (eta * v_h - cos_t) - v * eta, -v);
    let n_l = dot(n, l);
    if n_l >= 0.0 {
        return ENDS;
    }
    let weight = smith(-n_l, n_v, m.alpha) * v_h / (n_v * n_h);
    return Bounce(l, true, m.tint * (weight * scale), true);
}

// Where a path seen from `v` goes next.
fn bounce(m: Material, n: vec3<f32>, v: vec3<f32>, entering: bool) -> Bounce {
    let n_v = max(dot(n, v), 1e-4);
    var scale = 1.0;
    if m.coat > 0.0 {
        let reflects = m.coat * schlick1(COAT_F0, n_v);
        let p_coat = clamp(reflects, 0.0, 0.95);
        if random() < p_coat {
            let r = mirror(n, v, m.coat_alpha);
            let weight = r.weight * schlick1(COAT_F0, r.v_h) * m.coat / p_coat;
            return Bounce(r.l, false, vec3<f32>(weight), r.weight > 0.0);
        }
        scale = (1.0 - reflects) / (1.0 - p_coat);
    }
    if m.glass > 0.0 {
        if random() < m.glass {
            return glass_bounce(m, n, v, entering, scale);
        }
    }
    let specular = luminance(schlick(m.f0, n_v));
    let diffuse = luminance(m.diffuse);
    if specular + diffuse <= 0.0 {
        return ENDS;
    }
    let p_specular = clamp(specular / (specular + diffuse), 0.05, 0.95);
    if random() < p_specular {
        let r = mirror(n, v, m.alpha);
        return Bounce(r.l, false, schlick(m.f0, r.v_h) * (r.weight / p_specular * scale), r.weight > 0.0);
    }
    let u = random();
    let w = random();
    return Bounce(cosine_hemisphere(n, u, w), false, m.diffuse * (scale / (1.0 - p_specular)), true);
}

// ── Lights without a surface: `shade.rs` ────────────────────────────────────

struct Incoming {
    // Towards the light.
    direction: vec3<f32>,
    distance: f32,
    strength: vec3<f32>,
}

// The light arriving at `p`; strength 0 where none does.
fn arriving(light: Light, p: vec3<f32>) -> Incoming {
    let soft = light.shadow == 2u;
    if light.kind == 2u {
        var towards = -light.direction;
        if soft {
            let u = random();
            let v = random();
            towards = in_cone(towards, SOFT_SUN_ANGLE, u, v);
        }
        return Incoming(towards, FAR, light.color);
    }
    let centre = light.position - p;
    let distance = max(length(centre), 1e-3);
    var amount = 1.0;
    if light.falloff == 1u {
        amount = saturate(1.0 - distance / max(light.radius, 1e-3));
    } else if light.falloff == 2u {
        let ratio = max(light.radius, 1e-3) / distance;
        amount = min(ratio * ratio, 10000.0);
    }
    if light.kind == 1u {
        let cos_angle = dot(-centre / distance, light.direction);
        if light.cos_inner > light.cos_outer + 1e-4 {
            let t = saturate((cos_angle - light.cos_outer) / (light.cos_inner - light.cos_outer));
            amount *= t * t * (3.0 - 2.0 * t);
        } else if cos_angle < light.cos_outer {
            amount = 0.0;
        }
    }
    if amount <= 0.0 {
        return Incoming(vec3<f32>(0.0), 0.0, vec3<f32>(0.0));
    }
    var to_light = centre;
    if soft {
        to_light += in_ball() * SOFT_LIGHT_RADIUS;
    }
    let reach = max(length(to_light), 1e-3);
    return Incoming(to_light / reach, reach, light.color * amount);
}

// ── Lights with a surface: `lights.rs` ──────────────────────────────────────

struct SurfacePoint {
    position: vec3<f32>,
    density: f32,
    normal: vec3<f32>,
}

// The axis of a tube, and the direction across it towards `from`.
fn tube_side(light: Area, from_point: vec3<f32>) -> vec3<f32> {
    let axis = normalize_or(light.half_x, vec3<f32>(0.0, 0.0, 1.0));
    let side = from_point - light.centre;
    return side - axis * dot(side, axis);
}

// The density per area with which `sample_area`, seen from `from_point`,
// picks `point`.
fn area_density(light: Area, from_point: vec3<f32>, point: vec3<f32>, normal: vec3<f32>) -> f32 {
    if light.shape == 2u {
        let distance = length(light.centre - from_point);
        if distance <= light.radius * 1.0001 {
            return 1.0 / light.area;
        }
        let ratio = light.radius / distance;
        let cos_max = sqrt(max(1.0 - ratio * ratio, 0.0));
        let cone = TAU * (1.0 - cos_max);
        let to_point = point - from_point;
        let distance2 = dot(to_point, to_point);
        if cone <= TINY || distance2 <= TINY {
            return 0.0;
        }
        let cosine = max(dot(normal, -to_point), 0.0) / sqrt(distance2);
        return cosine / (distance2 * cone);
    }
    if light.shape == 3u {
        return select(0.0, 2.0 / light.area, dot(normal, tube_side(light, from_point)) >= 0.0);
    }
    return 1.0 / light.area;
}

// A point on the light as seen from `from_point`.
fn sample_area(light: Area, from_point: vec3<f32>, s: f32, t: f32) -> SurfacePoint {
    if light.shape == 0u {
        let position = light.centre + light.half_x * (2.0 * s - 1.0) + light.half_y * (2.0 * t - 1.0);
        return SurfacePoint(position, 1.0 / light.area, light.facing);
    }
    if light.shape == 1u {
        let r = sqrt(s);
        let phi = TAU * t;
        let position = light.centre + light.half_x * (r * cos(phi)) + light.half_y * (r * sin(phi));
        return SurfacePoint(position, 1.0 / light.area, light.facing);
    }
    if light.shape == 2u {
        let to_centre = light.centre - from_point;
        let distance = length(to_centre);
        if distance <= light.radius * 1.0001 {
            let z = 1.0 - 2.0 * s;
            let ring = sqrt(max(1.0 - z * z, 0.0));
            let phi = TAU * t;
            let normal = vec3<f32>(ring * cos(phi), ring * sin(phi), z);
            return SurfacePoint(light.centre + normal * light.radius, 1.0 / light.area, normal);
        }
        let axis = to_centre / distance;
        let w = in_cone(axis, asin(clamp(light.radius / distance, -1.0, 1.0)), s, t);
        let b = dot(to_centre, w);
        let c = distance * distance - light.radius * light.radius;
        let along = b - sqrt(max(b * b - c, 0.0));
        let position = from_point + w * along;
        let normal = normalize_or((position - light.centre) / light.radius, -axis);
        return SurfacePoint(position, area_density(light, from_point, position, normal), normal);
    }
    let axis = normalize_or(light.half_x, vec3<f32>(0.0, 0.0, 1.0));
    let towards = normalize_or(tube_side(light, from_point), frame(axis).t);
    let across = cross(axis, towards);
    let phi = PI * (t - 0.5);
    let normal = towards * cos(phi) + across * sin(phi);
    let position = light.centre + light.half_x * (2.0 * s - 1.0) + normal * light.radius;
    return SurfacePoint(position, 2.0 / light.area, normal);
}

// The cosine at which the light's surface gives off light, or 0.
fn area_emits(light: Area, normal: vec3<f32>, towards: vec3<f32>) -> f32 {
    var cosine = dot(normal, towards);
    if light.two_sided != 0u {
        cosine = abs(cosine);
    }
    return select(0.0, cosine, cosine > 1e-6);
}

// Whether both ways of finding the light are weighed against each other.
fn area_weighed(light: Area) -> bool {
    return light.is_visible != 0u && light.casts != 0u;
}

// Where the ray meets the light: the distance (-1: it does not) and the
// normal there.
fn area_met(light: Area, origin: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    let miss = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    if light.shape <= 1u {
        let plane = cross(light.half_x, light.half_y);
        let denominator = dot(dir, plane);
        if abs(denominator) <= TINY {
            return miss;
        }
        let t = dot(light.centre - origin, plane) / denominator;
        let d = origin + dir * t - light.centre;
        let u = dot(d, light.half_x) / dot(light.half_x, light.half_x);
        let v = dot(d, light.half_y) / dot(light.half_y, light.half_y);
        let inside = select(u * u + v * v <= 1.0, abs(u) <= 1.0 && abs(v) <= 1.0, light.shape == 0u);
        return select(miss, vec4<f32>(light.facing, t), inside);
    }
    let oc = origin - light.centre;
    if light.shape == 2u {
        let b = dot(oc, dir);
        let c = dot(oc, oc) - light.radius * light.radius;
        let discriminant = b * b - c;
        if c <= 0.0 || discriminant < 0.0 {
            return miss;
        }
        let t = -b - sqrt(discriminant);
        return vec4<f32>((origin + dir * t - light.centre) / light.radius, t);
    }
    let axis = normalize_or(light.half_x, vec3<f32>(0.0, 0.0, 1.0));
    let d_perp = dir - axis * dot(dir, axis);
    let o_perp = oc - axis * dot(oc, axis);
    let a = dot(d_perp, d_perp);
    let b = dot(o_perp, d_perp);
    let c = dot(o_perp, o_perp) - light.radius * light.radius;
    let discriminant = b * b - a * c;
    if a <= TINY || c <= 0.0 || discriminant < 0.0 {
        return miss;
    }
    let t = (-b - sqrt(discriminant)) / a;
    let p = oc + dir * t;
    if abs(dot(p, axis)) > length(light.half_x) {
        return miss;
    }
    return vec4<f32>((p - axis * dot(p, axis)) / light.radius, t);
}

// The entry `u` falls on.
fn choose_light(u: f32) -> Entry {
    var low = 0u;
    var high = g.entries;
    while low < high {
        let middle = (low + high) / 2u;
        if entries[middle].cumulative <= u {
            low = middle + 1u;
        } else {
            high = middle;
        }
    }
    return entries[min(low, g.entries - 1u)];
}

// ── Paths: `trace.rs` ───────────────────────────────────────────────────────

struct Path {
    origin: vec3<f32>,
    // The bounces so far.
    depth: u32,
    dir: vec3<f32>,
    // The density with which the last bounce chose `dir`; below 0 for the
    // camera's ray and refracted ones.
    density: f32,
    throughput: vec3<f32>,
    // The triangle the path last left.
    left: u32,
    radiance: vec3<f32>,
}

// What a surface a path meets looks like from it.
struct At {
    triangle: u32,
    object: u32,
    position: vec3<f32>,
    // Both normals turned towards the path.
    n: vec3<f32>,
    geometric: vec3<f32>,
    v: vec3<f32>,
    lifted: vec3<f32>,
    lift: f32,
    entering: bool,
}

// What the sample's path met first, for passes and the denoiser: its depth
// and normal, its colour and 1 if there was anything.
var<private> first_place: vec4<f32>;
var<private> first_color: vec4<f32>;

const ENDED: u32 = 0u;
const GOES_ON: u32 = 1u;
// The camera's ray met nothing.
const MISSED: u32 = 2u;

fn capped(light: vec3<f32>, depth: u32) -> vec3<f32> {
    if depth == 0u || (g.flags & CLAMP) == 0u {
        return light;
    }
    return min(light, vec3<f32>(BOUNCE_CAP));
}

// One sample of the light that lights with a surface send to `at` and that it
// reflects, weighed against finding the same light by a bounce.
fn sample_surface_lights(at: At, m: Material) -> vec3<f32> {
    let nothing = vec3<f32>(0.0);
    let u = random();
    let s = random();
    let t = random();
    let entry = choose_light(u);
    var point: SurfacePoint;
    var emitted: vec3<f32>;
    var weighed = true;
    var shadowed = true;
    var link = NONE;
    if entry.kind == 0u {
        if entry.index == at.triangle {
            return nothing;
        }
        let triangle = triangles[entry.index];
        let normal = cross(triangle.b - triangle.a, triangle.c - triangle.a);
        let area = length(normal) * 0.5;
        if area <= TINY {
            return nothing;
        }
        let r = sqrt(s);
        let a = 1.0 - r;
        let b = r * (1.0 - t);
        point = SurfacePoint(
            triangle.a * a + triangle.b * b + triangle.c * (1.0 - a - b),
            normals[entry.index].chance / area,
            normal / (2.0 * area),
        );
        emitted = objects[triangle.object].emission;
    } else {
        let light = areas[entry.index];
        if !lit_by(at.object, light.link) {
            return nothing;
        }
        point = sample_area(light, at.position, s, t);
        point.density *= light.chance;
        emitted = light.radiance;
        weighed = area_weighed(light);
        shadowed = light.casts != 0u;
        link = light.link;
    }
    let to_light = point.position - at.position;
    let distance2 = dot(to_light, to_light);
    if distance2 <= TINY {
        return nothing;
    }
    let l = to_light / sqrt(distance2);
    if dot(l, at.geometric) <= 0.0 {
        return nothing;
    }
    var cos_light = abs(dot(point.normal, l));
    if entry.kind == 1u {
        cos_light = area_emits(areas[entry.index], point.normal, -l);
    }
    if cos_light <= 1e-6 || largest(emitted) <= 0.0 {
        return nothing;
    }
    let reflected = reflected_light(m, at.n, at.v, l);
    if largest(reflected) <= 0.0 {
        return nothing;
    }
    var passed = vec3<f32>(1.0);
    if shadowed {
        // Up to the light, not into it: from the lifted point to one lifted
        // off the light on this side.
        let facing = select(point.normal, -point.normal, dot(point.normal, l) > 0.0);
        let shadow = point.position + facing * offset_at(point.position) - at.lifted;
        let reach = length(shadow);
        if reach <= TINY {
            return nothing;
        }
        passed = transmittance(at.lifted, shadow / reach, reach, !weighed, link);
        if largest(passed) <= 0.0 {
            return nothing;
        }
    }
    let density = point.density * distance2 / cos_light;
    var weight = 1.0;
    if weighed {
        weight = power_heuristic(density, bounce_density(m, at.n, at.v, l, at.entering));
    }
    return reflected * emitted * passed * (weight / (PI * density));
}

// The light that reaches `at` straight from the lights, reflected towards the
// path.
fn light_at(at: At, m: Material, throughput: vec3<f32>, depth: u32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < g.lights; i++) {
        let light = lights[i];
        if !lit_by(at.object, light.link) {
            continue;
        }
        let incoming = arriving(light, at.position);
        if incoming.distance <= 0.0 || dot(incoming.direction, at.geometric) <= 0.0 {
            continue;
        }
        let reflected = reflected_light(m, at.n, at.v, incoming.direction);
        if largest(reflected) <= 0.0 {
            continue;
        }
        var passed = vec3<f32>(1.0);
        if light.shadow != 0u {
            passed = transmittance(at.lifted, incoming.direction, incoming.distance - at.lift, true, light.link);
        }
        sum += capped(throughput * reflected * incoming.strength * passed, depth);
    }
    if g.entries > 0u {
        sum += capped(throughput * sample_surface_lights(at, m), depth);
    }
    return sum;
}

// The nearest visible area light the ray meets before `reach`: its light,
// weighed against direct sampling; w is 1 if there is one.
fn area_seen(path: Path, reach: f32) -> vec4<f32> {
    var nearest = vec4<f32>(0.0, 0.0, 0.0, FAR);
    var index = NONE;
    for (var i = 0u; i < g.areas; i++) {
        if areas[i].is_visible == 0u {
            continue;
        }
        let met = area_met(areas[i], path.origin, path.dir);
        if met.w > 0.0 && met.w < reach && met.w < nearest.w {
            nearest = met;
            index = i;
        }
    }
    if index == NONE {
        return vec4<f32>(0.0);
    }
    let light = areas[index];
    let normal = nearest.xyz;
    let t = nearest.w;
    let cosine = area_emits(light, normal, -path.dir);
    if cosine <= 0.0 || (path.left != NONE && !lit_by(triangles[path.left].object, light.link)) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var weight = 1.0;
    if !area_weighed(light) {
        weight = select(1.0, 0.0, path.depth > 0u);
    } else if path.density >= 0.0 {
        let point = path.origin + path.dir * t;
        let density = light.chance * area_density(light, path.origin, point, normal) * t * t / cosine;
        weight = power_heuristic(path.density, density);
    }
    return vec4<f32>(light.radiance * weight, 1.0);
}

// Follows the path to the next surface, gathers the light there and turns it
// where the surface sends it.
fn step(path: ptr<function, Path>) -> u32 {
    let sampling = g.entries > 0u;
    let depth = (*path).depth;
    // The ray past the last bounce, for light that was also sampled directly.
    let completing = depth > g.bounces;
    if completing && (*path).density < 0.0 {
        return ENDED;
    }
    let dir = (*path).dir;
    let hit = intersect((*path).origin, dir);
    var reach = FAR;
    if hit.triangle != NONE {
        reach = length(hit.position - (*path).origin);
    }
    if g.areas > 0u {
        let seen = area_seen(*path, reach);
        if seen.w > 0.0 {
            (*path).radiance += capped((*path).throughput * seen.xyz, depth);
            return ENDED;
        }
    }
    if hit.triangle == NONE {
        return select(ENDED, MISSED, depth == 0u);
    }
    let object = objects[hit.object];
    let v = -dir;
    var at: At;
    at.triangle = hit.triangle;
    at.object = hit.object;
    at.position = hit.position;
    at.v = v;
    at.entering = dot(hit.geometric, v) > 0.0;
    at.geometric = select(hit.geometric, -hit.geometric, dot(hit.geometric, v) < 0.0);
    at.n = select(hit.shading, -hit.shading, dot(hit.shading, at.geometric) < 0.0);
    if dot(at.n, v) <= 0.0 {
        at.n = at.geometric;
    }
    if depth == 0u {
        first_place = vec4<f32>(dot(hit.position - g.eye, g.forward), at.n);
        first_color = vec4<f32>(object.color, 1.0);
    }
    if largest(object.emission) > 0.0 {
        var weight = 1.0;
        if (*path).density >= 0.0 {
            // The density with which direct sampling picks this point.
            let triangle = triangles[hit.triangle];
            let area = length(cross(triangle.b - triangle.a, triangle.c - triangle.a)) * 0.5;
            let cosine = abs(dot(at.geometric, v));
            var density = 0.0;
            if area > TINY && cosine > 1e-6 {
                density = normals[hit.triangle].chance / area * (reach * reach) / cosine;
            }
            if completing && density <= 0.0 {
                weight = 0.0;
            } else {
                weight = power_heuristic((*path).density, density);
            }
        }
        (*path).radiance += capped((*path).throughput * object.emission * weight, depth);
    }
    if completing {
        return ENDED;
    }
    let material = material_of(object);
    at.lift = offset_at(hit.position);
    at.lifted = hit.position + at.geometric * at.lift;
    (*path).radiance += light_at(at, material, (*path).throughput, depth);
    if depth == g.bounces && !sampling {
        return ENDED;
    }
    let next = bounce(material, at.n, v, at.entering);
    if !next.goes_on {
        return ENDED;
    }
    // Reflected paths stay on the side they came from, refracted ones cross
    // the surface.
    let side = dot(next.direction, at.geometric);
    if (next.through && side >= 0.0) || (!next.through && side <= 0.0) {
        return ENDED;
    }
    let throughput = (*path).throughput * next.weight;
    if largest(throughput) <= 1e-4 {
        return ENDED;
    }
    (*path).throughput = throughput;
    (*path).density = -1.0;
    if sampling && !next.through {
        (*path).density = bounce_density(material, at.n, v, next.direction, at.entering);
    }
    (*path).origin = select(at.lifted, hit.position - at.geometric * at.lift, next.through);
    (*path).dir = next.direction;
    (*path).left = hit.triangle;
    (*path).depth = depth + 1u;
    return select(ENDED, GOES_ON, depth < g.bounces + select(0u, 1u, sampling));
}

// The camera's ray for sample `index` of a pixel.
fn begin(pixel: vec2<u32>, index: u32) -> Path {
    seed_random(pixel.x, pixel.y, index);
    let size = vec2<f32>(vec2<u32>(g.width, g.height));
    let u = random();
    let v = random();
    let x = (f32(pixel.x) + u) / size.x * 2.0 - 1.0;
    let y = 1.0 - (f32(pixel.y) + v) / size.y * 2.0;
    let across = g.right * (x * g.reach * (size.x / size.y)) + g.up * (y * g.reach);
    var path: Path;
    path.density = -1.0;
    path.throughput = vec3<f32>(1.0);
    path.left = NONE;
    if g.parallel != 0u {
        path.origin = g.eye + across;
        path.dir = g.forward;
    } else {
        path.origin = g.eye;
        path.dir = normalize_or(g.forward + across, g.forward);
    }
    return path;
}

// Each invocation follows its pixel's samples one after another, each to its
// end. (Beginning the next sample inside the same loop, so that a path that
// ends makes room at once, was measured and is no faster.)
@compute @workgroup_size(64)
fn trace(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= g.count {
        return;
    }
    let entry = g.first + id.x;
    let index = pixels[g.list + (entry >> 2u)][entry & 3u];
    let pixel = vec2<u32>(index % g.width, index / g.width);
    var sum = vec4<f32>(0.0);
    var half = vec4<f32>(0.0);
    var place = vec4<f32>(0.0);
    var color = vec4<f32>(0.0);
    for (var i = 0u; i < g.samples; i++) {
        let sample = g.first_sample + i;
        var path = begin(pixel, sample);
        first_place = vec4<f32>(0.0);
        first_color = vec4<f32>(0.0);
        var state = GOES_ON;
        while state == GOES_ON {
            state = step(&path);
        }
        if state == ENDED {
            let one = vec4<f32>(path.radiance, 1.0);
            sum += one;
            if (sample & 1u) == 1u {
                half += one;
            }
        }
        place += first_place;
        color += first_color;
    }
    add(index, sum);
    if g.halves != NONE {
        add(g.halves + index, half);
    }
    if g.firsts != NONE {
        add(g.firsts + index * 2u, place);
        add(g.firsts + index * 2u + 1u, color);
    }
}

fn add(row: u32, value: vec4<f32>) {
    pixels[row] = bitcast<vec4<u32>>(bitcast<vec4<f32>>(pixels[row]) + value);
}
