// Grid4D's path tracer on the graphics card.
//
// The same paths as `grid4d-raytrace` follows on the processor, step by step
// and with the same random numbers, so a pixel comes out the same but for
// rounding (see docs/reference/render-gpu.md). A change to one is a change to
// both. The tables are packed by `grid4d_raytrace::pack`.

// How many boxes may wait while a ray crosses the hierarchy: set to what the
// scene needs before the shader is built.
const STACK: u32 = 64u;
// Whether some triangles move while the shutter is open: set likewise. Asked
// for every triangle a ray is tested against, so scenes where nothing moves
// get a shader without the question.
const MOVING: bool = false;
// Whether some material scatters light inside, and whether the light is also
// added up by where it comes from (render passes): set likewise.
const SCATTERING: bool = false;
const SPLIT: bool = false;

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
const EDGE_TOLERANCE: f32 = 1e-5;
const SOFT_LIGHT_RADIUS: f32 = 2.5;
const SOFT_SUN_ANGLE: f32 = 0.0043633;
const COAT_F0: f32 = 0.04;

// A triangle's flags: where its surface is there it stops the light of a
// lamp that glass throws no light through, it always does, and it may be cut
// out (to be looked up where the ray meets it). 0: it is nowhere there.
const SOLID: u32 = 1u;
const OPAQUE: u32 = 2u;
const PARTLY: u32 = 4u;
// The three of them; the bits above are the place in `triangles` where the
// triangle is at the first moment of the shutter interval, the other moments
// behind it (0: it stands still).
const FLAGS: u32 = 7u;
const MOMENTS: u32 = 4u;

// The render's flags: light after a bounce is capped, rays start on an
// aperture, each sample has its moment.
const CLAMP: u32 = 1u;
const LENS: u32 = 2u;
const SHUTTER: u32 = 4u;

// A layer's flag, above a bit for each channel with a picture: it is there
// everywhere.
const EVERYWHERE: u32 = 0x80000000u;
const BASE_COLOR: u32 = 1u;
const METALLIC: u32 = 2u;
const ROUGHNESS: u32 = 4u;
const SPECULAR: u32 = 8u;
const NORMAL: u32 = 16u;
const BUMP: u32 = 32u;
const EMISSION: u32 = 64u;
const OPACITY: u32 = 128u;
const TRANSMISSION: u32 = 256u;
const CLEARCOAT: u32 = 512u;
// The channels that make a surface; the others cut it out or bend it.
const SURFACE: u32 = 847u;

// How a picture is stored, and whether it is grey.
const SRGB: u32 = 0u;
const HALF: u32 = 2u;
const KIND: u32 = 3u;
const GREY: u32 = 4u;

// Where light comes from, for the passes.
const FROM_SURFACES: u32 = 0u;
const FROM_AROUND: u32 = 1u;
const DIFFUSE_DIRECT: u32 = 2u;
const DIFFUSE_INDIRECT: u32 = 3u;
const SPECULAR_DIRECT: u32 = 4u;
const SPECULAR_INDIRECT: u32 = 5u;
const THROUGH_GLASS: u32 = 6u;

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
    // Those the hierarchy leads to.
    triangles: u32,
    // The row of `details` with what surrounds the scene (NONE: nothing).
    around: u32,
    // The aperture: its radius, how far away is sharp, its turn, its blades.
    aperture: f32,
    focus: f32,
    aperture_turn: f32,
    blades: u32,
    // The row of `details` with the camera's way (NONE: it stands still), and
    // at how many moments triangles that move are known.
    way: u32,
    moments: u32,
    unused3: u32,
    unused4: u32,
    // This dispatch: the pixels of the list from `first` on, how many, and
    // the first and the number of their samples.
    first: u32,
    count: u32,
    first_sample: u32,
    samples: u32,
    // Where the parts of `pixels` start (NONE: not asked for).
    halves: u32,
    passes: u32,
    list: u32,
    // How many rows of `passes` a pixel has, and at which of its floats what
    // starts (NONE: not asked for): the light of the seven parts, the light
    // groups and how many there are, what the first surface is, the IDs.
    pass_rows: u32,
    parts: vec4<u32>,
    more_parts: vec3<u32>,
    groups: u32,
    group_count: u32,
    depth: u32,
    normal: u32,
    position: u32,
    albedo: u32,
    hits: u32,
    object: u32,
    material: u32,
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
    // Its layers in `details`, the top one first, and how many; 0: it looks
    // the same all over, as above.
    layers: u32,
    layer_count: u32,
    // The scene's number of its first triangle.
    first_triangle: u32,
    // For the passes: its own (the low half) and its material's.
    ids: u32,
}

// One Material tag of an object: rows of `details`.
struct Layer {
    material: u32,
    // The channels whose pictures count, and EVERYWHERE.
    channels: u32,
    // Where its pictures lie: the corners' coordinates (2 rows for each of
    // the object's triangles) or a camera they are seen through, or NONE.
    coordinates: u32,
    camera: u32,
    // 3 rows for each of the object's triangles, or NONE.
    tangents: u32,
    colors: u32,
}

// A picture on a channel.
struct Slot {
    tiling: vec2<f32>,
    offset: vec2<f32>,
    // What black and white mean, how much the picture counts, and which of
    // its channels a number is read from.
    low: f32,
    high: f32,
    strength: f32,
    source: u32,
    // Its first word in `texels`.
    first: u32,
    width: u32,
    height: u32,
    kind: u32,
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
    group: u32,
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
    group: u32,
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
// The lights, then the area lights, then the table they are chosen from.
@group(0) @binding(5) var<storage, read> lamps: array<vec4<u32>>;
// Layers, cameras, materials and what corners have for them; what surrounds
// the scene; the camera's way: see `grid4d_raytrace`'s `details.rs`,
// `environment.rs` and `pack.rs`.
@group(0) @binding(6) var<storage, read> details: array<vec4<u32>>;
@group(0) @binding(7) var<storage, read> texels: array<u32>;
// Per pixel, one part after the other: the sum of its samples' colours, and
// how many met a surface; the same of its odd-numbered samples (`halves`);
// its sums for the passes (`passes`). Then the numbers of the pixels to
// sample (`list`).
@group(0) @binding(8) var<storage, read_write> pixels: array<vec4<u32>>;

// ── Rows as what they stand for ─────────────────────────────────────────────

fn light_of(index: u32) -> Light {
    let row = index * 4u;
    let a = lamps[row];
    let b = lamps[row + 1u];
    let c = lamps[row + 2u];
    let d = lamps[row + 3u];
    return Light(
        bitcast<vec3<f32>>(a.xyz), a.w & 255u,
        bitcast<vec3<f32>>(b.xyz), b.w,
        bitcast<vec3<f32>>(c.xyz), c.w,
        bitcast<f32>(d.x), bitcast<f32>(d.y), bitcast<f32>(d.z), d.w,
        a.w >> 8u,
    );
}

fn area_of(index: u32) -> Area {
    let row = g.lights * 4u + index * 6u;
    let a = lamps[row];
    let b = lamps[row + 1u];
    let c = lamps[row + 2u];
    let d = lamps[row + 3u];
    let e = lamps[row + 4u];
    let f = lamps[row + 5u];
    return Area(
        bitcast<vec3<f32>>(a.xyz), a.w,
        bitcast<vec3<f32>>(b.xyz), b.w,
        bitcast<vec3<f32>>(c.xyz), c.w,
        bitcast<vec3<f32>>(d.xyz), d.w,
        bitcast<vec3<f32>>(e.xyz), e.w,
        bitcast<f32>(f.x), bitcast<f32>(f.y), bitcast<f32>(f.z), f.w,
    );
}

fn entry_of(index: u32) -> Entry {
    let row = lamps[g.lights * 4u + g.areas * 6u + index];
    return Entry(bitcast<f32>(row.x), row.y, row.z, row.w);
}

fn layer_of(row: u32) -> Layer {
    let a = details[row];
    let b = details[row + 1u];
    return Layer(a.x, a.y, a.z, a.w, b.x, b.y);
}

// The slot of the channel with number `channel` of the material at `row`.
fn slot_of(row: u32, channel: u32) -> Slot {
    let first = row + 7u + channel * 3u;
    let a = bitcast<vec4<f32>>(details[first]);
    let b = details[first + 1u];
    let c = details[first + 2u];
    return Slot(a.xy, a.zw, bitcast<f32>(b.x), bitcast<f32>(b.y), bitcast<f32>(b.z), b.w, c.x, c.y, c.z, c.w);
}

fn row3(row: u32) -> vec3<f32> {
    return bitcast<vec3<f32>>(details[row].xyz);
}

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
    return in_cap(axis, cos(angle), u, v);
}

// A direction whose cosine to `axis` is at least `cos_max`.
fn in_cap(axis: vec3<f32>, cos_max: f32, u: f32, v: f32) -> vec3<f32> {
    let cos_theta = 1.0 - u * (1.0 - cos_max);
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let phi = TAU * v;
    let f = frame(axis);
    return normalize_or(f.t * (sin_theta * cos(phi)) + f.b * (sin_theta * sin(phi)) + axis * cos_theta, axis);
}

// The angle of (`x`, `y`), -π to π. The card's own atan2 may be off by a
// thousandth, which is a texel or more of a large picture; this one is good to
// the last digits (the polynomial is the one of the Cephes library's atanf).
fn angle_of(y: f32, x: f32) -> f32 {
    let along = abs(x);
    let up = abs(y);
    let low = min(along, up);
    let high = max(along, up);
    if high <= 0.0 {
        return 0.0;
    }
    var t = low / high;
    var angle = 0.0;
    if t > 0.41421356 {
        // Nearer to 45° than to 0°.
        t = (low - high) / (low + high);
        angle = PI / 4.0;
    }
    let z = t * t;
    angle += (((0.0805374449538 * z - 0.138776856032) * z + 0.199777106478) * z - 0.333329491539) * z * t + t;
    if up > along {
        angle = PI / 2.0 - angle;
    }
    if x < 0.0 {
        angle = PI - angle;
    }
    return select(angle, -angle, y < 0.0);
}

fn arc_cosine(x: f32) -> f32 {
    return angle_of(sqrt(max((1.0 - x) * (1.0 + x), 0.0)), x);
}

// ── The shutter ─────────────────────────────────────────────────────────────

// The path's moment: which of the known ones was before it, and how far it is
// on the way to the next.
var<private> moment: u32;
var<private> between: f32;

fn set_moment(time: f32) {
    if g.moments < 2u {
        return;
    }
    let at = saturate(time) * f32(g.moments - 1u);
    moment = min(u32(at), g.moments - 2u);
    between = at - f32(moment);
}

// Triangle `i` where it is at the path's moment.
fn triangle_at(i: u32) -> Triangle {
    var triangle = triangles[i];
    if MOVING {
        let first = triangle.flags >> MOMENTS;
        if first != 0u {
            let place = first + moment;
            triangle.a = mix(triangles[place].a, triangles[place + 1u].a, between);
            triangle.b = mix(triangles[place].b, triangles[place + 1u].b, between);
            triangle.c = mix(triangles[place].c, triangles[place + 1u].c, between);
        }
    }
    return triangle;
}

// The smoothed normal of `triangle`, the one with number `i`, where its
// corners count as `weights` say.
fn normal_at(i: u32, triangle: Triangle, weights: vec3<f32>) -> vec3<f32> {
    if MOVING {
        let first = triangle.flags >> MOMENTS;
        if first != 0u {
            let place = first + moment;
            return mix(normals[place].a, normals[place + 1u].a, between) * weights.x
                + mix(normals[place].b, normals[place + 1u].b, between) * weights.y
                + mix(normals[place].c, normals[place + 1u].c, between) * weights.z;
        }
    }
    return normals[i].a * weights.x + normals[i].b * weights.y + normals[i].c * weights.z;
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

// How far along the ray triangle `i` is met, or -1.
fn met_at(i: u32, origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    if MOVING {
        let now = triangle_at(i);
        return ray_triangle(origin, dir, now.a, now.b, now.c);
    }
    return ray_triangle(origin, dir, triangles[i].a, triangles[i].b, triangles[i].c);
}

// A little past `t`: where a ray enters a box is rounded too.
fn past(t: f32) -> f32 {
    return t * (1.0 + 1e-5) + 1e-12;
}

// The boxes waiting while a ray crosses the hierarchy, and where it enters
// them. One for the whole shader: a local one would be cleared for every ray.
var<private> waiting: array<u32, STACK>;
var<private> entered: array<f32, STACK>;

// Where a walk through the hierarchy is: how many boxes wait, the leaf it is
// in and the leaf's triangles still to be tested, a bit each. A walk stops at
// a surface that must be looked up (one with holes, or one light passes
// through) and goes on from there with the answer: looked up on the way, it
// would slow down every ray of every scene, and starting the ray again behind
// each hole costs several times more.
var<private> walk_length: u32;
var<private> walk_leaf: u32;
var<private> walk_left: u32;

fn walk_begins() {
    waiting[0] = 0u;
    entered[0] = 0.0;
    walk_length = select(0u, 1u, g.triangles > 0u);
    walk_left = 0u;
}

// The triangles of `leaf`, a bit each.
fn all_of(leaf: u32) -> u32 {
    return (2u << ((leaf >> 28u) & 7u)) - 1u;
}

// Goes on to the nearest triangle the ray meets, in `best`: until it is found
// (NONE) or a nearer one may be cut out where it is met (that one). Boxes are
// crossed until a leaf is reached, then its triangles tested: neighbouring
// rays do the same kind of work at the same time (Aila and Laine, 2009).
fn walk_to_nearest(origin: vec3<f32>, dir: vec3<f32>, best: ptr<function, Found>) -> Found {
    let inverse = inverse_of(dir);
    var found = *best;
    var length = walk_length;
    var at = walk_leaf;
    var left = walk_left;
    loop {
        let first = at & 0x0fffffffu;
        while left != 0u {
            let i = first + firstTrailingBit(left);
            left &= left - 1u;
            let t = met_at(i, origin, dir);
            if t >= 0.0 && t <= found.t {
                let face = triangles[i].face;
                let flags = triangles[i].flags & FLAGS;
                // Equal distances go to the lower number, whatever the order
                // the boxes were visited in.
                if (t < found.t || face < found.face) && flags != 0u {
                    if (flags & PARTLY) != 0u {
                        walk_length = length;
                        walk_leaf = at;
                        walk_left = left;
                        *best = found;
                        return Found(t, i, face);
                    }
                    found = Found(t, i, face);
                }
            }
        }
        at = NONE;
        let limit = past(found.t);
        while at == NONE && length > 0u {
            length--;
            if entered[length] <= limit {
                at = waiting[length];
            }
        }
        while at < LEAF {
            let pair = nodes[at];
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
        left = all_of(at);
    }
    *best = found;
    return Found(FAR, NONE, NONE);
}

// The nearest triangle the ray meets up to `reach`, where it is not cut out.
fn closest(origin: vec3<f32>, dir: vec3<f32>, reach: f32) -> Found {
    var best = Found(reach, NONE, NONE);
    walk_begins();
    loop {
        let asked = walk_to_nearest(origin, dir, &best);
        if asked.triangle == NONE {
            break;
        }
        let triangle = triangle_at(asked.triangle);
        if shown_at(objects[triangle.object], triangle, origin + dir * asked.t).there {
            best = asked;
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

// What a shadow ray's walk ends with, in place of a triangle.
const BLOCKED: u32 = 0xfffffffeu;

// Goes on to a triangle in the way before `reach`, in any order: one that
// stops the light everywhere (BLOCKED), one that may be cut out or let light
// through where the ray meets it, or none (NONE).
fn walk_to_any(origin: vec3<f32>, dir: vec3<f32>, reach: f32, stops: u32, link: u32) -> Found {
    let inverse = inverse_of(dir);
    var length = walk_length;
    var at = walk_leaf;
    var left = walk_left;
    loop {
        let first = at & 0x0fffffffu;
        while left != 0u {
            let i = first + firstTrailingBit(left);
            left &= left - 1u;
            let t = met_at(i, origin, dir);
            if t < 0.0 || t >= reach {
                continue;
            }
            let flags = triangles[i].flags & FLAGS;
            if flags == 0u || !lit_by(triangles[i].object, link) {
                continue;
            }
            if (flags & (stops | PARTLY)) == stops {
                return Found(t, BLOCKED, NONE);
            }
            walk_length = length;
            walk_leaf = at;
            walk_left = left;
            return Found(t, i, NONE);
        }
        at = NONE;
        if length > 0u {
            length--;
            at = waiting[length];
        }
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
        left = all_of(at);
    }
    return Found(FAR, NONE, NONE);
}

// ── Pictures: `picture.rs` ──────────────────────────────────────────────────

fn linear_of(c: vec3<f32>) -> vec3<f32> {
    let curved = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(curved, c / 12.92, c <= vec3<f32>(0.04045));
}

fn texel(slot: Slot, x: u32, y: u32) -> vec4<f32> {
    let index = y * slot.width + x;
    let kind = slot.kind & KIND;
    if kind == HALF {
        let word = slot.first + index * 2u;
        return vec4<f32>(unpack2x16float(texels[word]), unpack2x16float(texels[word + 1u]));
    }
    let value = unpack4x8unorm(texels[slot.first + index]);
    if kind == SRGB {
        return vec4<f32>(linear_of(value.rgb), value.a);
    }
    return value;
}

// The column or row `i`, a whole number, in a picture of `n` that repeats.
fn repeated(i: f32, n: f32) -> f32 {
    // The division rounds: a whole turn may come out just below one.
    var r = i - n * floor(i / n);
    if r >= n {
        r -= n;
    }
    if r < 0.0 {
        r += n;
    }
    return clamp(r, 0.0, n - 1.0);
}

// The picture at `uv` (through the slot's tiling and offset), between the
// four nearest texels.
fn sampled(slot: Slot, uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(f32(slot.width), f32(slot.height));
    let at = (uv * slot.tiling + slot.offset) * size - 0.5;
    let whole = floor(at);
    let between = at - whole;
    let x0 = u32(repeated(whole.x, size.x));
    let y0 = u32(repeated(whole.y, size.y));
    let x1 = select(x0 + 1u, 0u, x0 + 1u >= slot.width);
    let y1 = select(y0 + 1u, 0u, y0 + 1u >= slot.height);
    let top = mix(texel(slot, x0, y0), texel(slot, x1, y0), between.x);
    let bottom = mix(texel(slot, x0, y1), texel(slot, x1, y1), between.x);
    return mix(top, bottom, between.y);
}

// What a number channel's picture says: its value on the slot's range.
fn ranged(slot: Slot, value: vec4<f32>) -> f32 {
    var number = value.x;
    if slot.source == 1u {
        number = value.y;
    } else if slot.source == 2u {
        number = value.z;
    } else if slot.source == 3u {
        number = value.w;
    }
    return slot.low + (slot.high - slot.low) * number;
}

// ── Materials: `scene.rs` and `channels.rs` ─────────────────────────────────

struct Surface {
    color: vec3<f32>,
    roughness: f32,
    emission: vec3<f32>,
    metallic: f32,
    specular: f32,
    transmission: f32,
    ior: f32,
    clearcoat: f32,
    clearcoat_roughness: f32,
    // How much of the light goes inside, and the colour it takes there.
    subsurface: f32,
    subsurface_color: vec3<f32>,
}

// The layer seen at a point of an object that does not look the same all over.
struct Shown {
    // Every layer is cut out there if not; the rest tells of the last one.
    there: bool,
    layer: u32,
    material: u32,
    // The channels whose pictures are read there.
    channels: u32,
    // Where in them.
    uv: vec2<f32>,
}

// How much each corner of the triangle counts at `position`.
fn weights_of(triangle: Triangle, position: vec3<f32>) -> vec3<f32> {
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
    return vec3<f32>(1.0 - wb - wc, wb, wc);
}

// Where the camera at `row` sees `p` in its picture, turned, tiled and moved
// by the tag; z is 0 where it cannot (at its own plane).
fn projected(row: u32, p: vec3<f32>) -> vec3<f32> {
    let d = p - row3(row);
    var at = vec2<f32>(dot(d, row3(row + 1u)), dot(d, row3(row + 2u)));
    let turn = bitcast<vec4<f32>>(details[row + 4u]);
    let rest = bitcast<vec4<f32>>(details[row + 5u]);
    let sees = rest.zw;
    var seen = sees.y > 0.0;
    if details[row].w == 0u {
        let depth = dot(d, row3(row + 3u));
        if abs(depth) <= TINY {
            seen = false;
        } else {
            at /= depth;
        }
    }
    if !seen {
        return vec3<f32>(0.0);
    }
    let on = vec2<f32>(0.5 + at.x / sees.x * 0.5, 0.5 - at.y / sees.y * 0.5);
    return vec3<f32>(turn.xy * on.x + turn.zw * on.y + rest.xy, 1.0);
}

// The layer's coordinates at the corners of the object's triangle number
// `local`.
struct Coordinates {
    a: vec2<f32>,
    b: vec2<f32>,
    c: vec2<f32>,
}

fn coordinates_of(layer: Layer, local: u32) -> Coordinates {
    let row = layer.coordinates + local * 2u;
    let ab = bitcast<vec4<f32>>(details[row]);
    let c = bitcast<vec4<f32>>(details[row + 1u]);
    return Coordinates(ab.xy, ab.zw, c.xy);
}

// From the top layer down, the first one that is there at `position`.
fn shown_at(object: Object, triangle: Triangle, position: vec3<f32>) -> Shown {
    let weights = weights_of(triangle, position);
    let local = triangle.face - object.first_triangle;
    var shown = Shown(false, object.layers, 0u, 0u, vec2<f32>(0.0));
    for (var i = 0u; i < object.layer_count; i++) {
        let row = object.layers + i * 2u;
        let layer = layer_of(row);
        var channels = layer.channels;
        var uv = vec2<f32>(0.0);
        if layer.coordinates != NONE {
            let at = coordinates_of(layer, local);
            uv = at.a * weights.x + at.b * weights.y + at.c * weights.z;
        } else if layer.camera != NONE {
            let at = projected(layer.camera, position);
            uv = at.xy;
            if at.z == 0.0 {
                channels = 0u;
            }
        }
        if (layer.channels & EVERYWHERE) == 0u {
            let values = bitcast<vec4<f32>>(details[layer.material + 3u]);
            var opacity = values.y;
            if (channels & OPACITY) != 0u {
                let slot = slot_of(layer.material, 7u);
                opacity += (ranged(slot, sampled(slot, uv)) - opacity) * slot.strength;
            }
            shown.there = opacity >= values.z;
        } else {
            shown.there = true;
        }
        shown.layer = row;
        shown.material = layer.material;
        shown.channels = channels;
        shown.uv = uv;
        if shown.there {
            break;
        }
    }
    return shown;
}

// The surface of an object that looks the same all over.
fn plain(object: Object) -> Surface {
    return Surface(
        object.color, object.roughness, object.emission, object.metallic, object.specular, object.transmission,
        object.ior, object.clearcoat, object.clearcoat_roughness, 0.0, vec3<f32>(0.0),
    );
}

// The surface at a point where `shown` is seen, with the pictures of the
// channels `wanted`.
fn surface_of(object: Object, triangle: Triangle, position: vec3<f32>, shown: Shown, wanted: u32) -> Surface {
    let a = bitcast<vec4<f32>>(details[shown.material]);
    let b = bitcast<vec4<f32>>(details[shown.material + 1u]);
    let c = bitcast<vec4<f32>>(details[shown.material + 2u]);
    let d = bitcast<vec4<f32>>(details[shown.material + 3u]);
    var s = Surface(a.xyz, a.w, b.xyz, b.w, c.x, c.y, c.z, c.w, d.x, 0.0, vec3<f32>(0.0));
    // A picture at a time, whichever channel it is on: neighbouring paths on
    // different materials still do the same work.
    var left = shown.channels & wanted;
    while left != 0u {
        let channel = firstTrailingBit(left);
        left &= left - 1u;
        let slot = slot_of(shown.material, channel);
        let value = sampled(slot, shown.uv);
        let grey = (slot.kind & GREY) != 0u;
        let number = ranged(slot, value);
        switch channel {
            // A grey picture scales a colour, a coloured one is it.
            case 0u: {
                s.color = mix(s.color, select(value.rgb, s.color * value.rgb, grey), slot.strength);
            }
            case 1u: {
                s.metallic += (number - s.metallic) * slot.strength;
            }
            case 2u: {
                s.roughness += (number - s.roughness) * slot.strength;
            }
            case 3u: {
                s.specular += (number - s.specular) * slot.strength;
            }
            case 6u: {
                s.emission = mix(s.emission, select(value.rgb * d.w, s.emission * value.rgb, grey), slot.strength);
            }
            case 8u: {
                s.transmission += (number - s.transmission) * slot.strength;
            }
            case 9u: {
                s.clearcoat += (number - s.clearcoat) * slot.strength;
            }
            default: {}
        }
    }
    if SCATTERING {
        let inside = bitcast<vec4<f32>>(details[shown.material + 5u]);
        s.subsurface = inside.w;
        s.subsurface_color = select(s.color, inside.xyz, details[shown.material + 6u].w != 0u);
    }
    let colors = details[shown.layer + 1u].y;
    if colors != NONE && (wanted & BASE_COLOR) != 0u {
        let weights = weights_of(triangle, position);
        let row = colors + (triangle.face - object.first_triangle) * 3u;
        let tint = bitcast<vec4<f32>>(details[row]) * weights.x
            + bitcast<vec4<f32>>(details[row + 1u]) * weights.y
            + bitcast<vec4<f32>>(details[row + 2u]) * weights.z;
        s.color *= mix(vec3<f32>(1.0), tint.rgb, tint.a);
    }
    return s;
}

// How a triangle's points change along its pictures' u and v.
struct Derivatives {
    pu: vec3<f32>,
    pv: vec3<f32>,
    // Its coordinates have an area.
    found: bool,
}

fn derivatives(triangle: Triangle, at: Coordinates) -> Derivatives {
    let dp1 = triangle.b - triangle.a;
    let dp2 = triangle.c - triangle.a;
    let d1 = at.b - at.a;
    let d2 = at.c - at.a;
    let determinant = d1.x * d2.y - d1.y * d2.x;
    if !(abs(determinant) > 1e-12 && abs(determinant) < FAR) {
        return Derivatives(vec3<f32>(0.0), vec3<f32>(0.0), false);
    }
    return Derivatives(
        (dp1 * d2.y - dp2 * d1.y) / determinant,
        (dp2 * d1.x - dp1 * d2.x) / determinant,
        true,
    );
}

// `n` (turned towards the viewer) bent by the Normal or the Bump picture of
// the layer shown.
fn bent(object: Object, triangle: Triangle, position: vec3<f32>, shown: Shown, n: vec3<f32>) -> vec3<f32> {
    let layer = layer_of(shown.layer);
    let local = triangle.face - object.first_triangle;
    let strengths = bitcast<vec4<f32>>(details[shown.material + 4u]);
    let normal_map = (shown.channels & NORMAL) != 0u;
    var tangent = vec4<f32>(0.0);
    var change = Derivatives(vec3<f32>(0.0), vec3<f32>(0.0), false);
    if normal_map && layer.tangents != NONE {
        let weights = weights_of(triangle, position);
        let row = layer.tangents + local * 3u;
        tangent = bitcast<vec4<f32>>(details[row]) * weights.x
            + bitcast<vec4<f32>>(details[row + 1u]) * weights.y
            + bitcast<vec4<f32>>(details[row + 2u]) * weights.z;
    } else {
        var at: Coordinates;
        if layer.coordinates != NONE {
            at = coordinates_of(layer, local);
        } else {
            let a = projected(layer.camera, triangle.a);
            let b = projected(layer.camera, triangle.b);
            let c = projected(layer.camera, triangle.c);
            if a.z * b.z * c.z == 0.0 {
                return n;
            }
            at = Coordinates(a.xy, b.xy, c.xy);
        }
        change = derivatives(triangle, at);
        if !change.found {
            return n;
        }
        if normal_map {
            // The triangle's own tangent; up the picture is decreasing v.
            let along = normalize_or(change.pu, vec3<f32>(0.0));
            let normal = cross(triangle.b - triangle.a, triangle.c - triangle.a);
            tangent = vec4<f32>(along, select(1.0, -1.0, dot(cross(normal, along), -change.pv) < 0.0));
        }
    }
    if normal_map {
        let slot = slot_of(shown.material, 4u);
        let picture = sampled(slot, shown.uv).xyz * 2.0 - 1.0;
        let scale = strengths.x * slot.strength;
        let flat = tangent.xyz - n * dot(n, tangent.xyz);
        let t = normalize_or(flat, vec3<f32>(0.0));
        if dot(t, t) == 0.0 {
            return n;
        }
        let b = cross(n, t) * tangent.w;
        return normalize_or(t * (picture.x * scale) + b * (picture.y * scale) + n * max(picture.z, 0.001), n);
    }
    // Half a texel either way: the picture's slope where it is read.
    let slot = slot_of(shown.material, 5u);
    let texel_size = 1.0
        / (vec2<f32>(f32(slot.width), f32(slot.height)) * max(abs(slot.tiling), vec2<f32>(1e-3)));
    var slope = vec2<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let side = select(-1.0, 1.0, (i & 1u) == 0u);
        let axis = select(vec2<f32>(side, 0.0), vec2<f32>(0.0, side), i >= 2u);
        let height = ranged(slot, sampled(slot, shown.uv + texel_size * 0.5 * axis)) * strengths.y * slot.strength;
        slope += axis * height;
    }
    slope /= texel_size;
    let area = cross(change.pu, change.pv);
    let size = length(area);
    if size <= TINY {
        return n;
    }
    let side = select(1.0, -1.0, dot(area, n) < 0.0);
    let tilt = (cross(n, change.pv) * slope.x + cross(change.pu, n) * slope.y) * (side / size);
    return normalize_or(n + tilt, n);
}

// The light a triangle gives off at `position`.
fn emission_at(index: u32, position: vec3<f32>) -> vec3<f32> {
    let triangle = triangle_at(index);
    let object = objects[triangle.object];
    if object.layer_count == 0u {
        return object.emission;
    }
    let shown = shown_at(object, triangle, position);
    if !shown.there {
        return vec3<f32>(0.0);
    }
    return surface_of(object, triangle, position, shown, EMISSION).emission;
}

// How much light passes along the ray before `reach`: none through an opaque
// surface, tinted through glass if `through_glass`.
fn transmittance(origin: vec3<f32>, dir: vec3<f32>, reach: f32, through_glass: bool, link: u32) -> vec3<f32> {
    let stops = select(SOLID, OPAQUE, through_glass);
    var passed = vec3<f32>(1.0);
    walk_begins();
    loop {
        let met = walk_to_any(origin, dir, reach, stops, link);
        if met.triangle == NONE {
            break;
        }
        if met.triangle == BLOCKED {
            return vec3<f32>(0.0);
        }
        let position = origin + dir * met.t;
        let triangle = triangle_at(met.triangle);
        let object = objects[triangle.object];
        var surface = plain(object);
        if object.layer_count > 0u {
            let shown = shown_at(object, triangle, position);
            if !shown.there {
                continue;
            }
            if (triangle.flags & stops) != 0u {
                return vec3<f32>(0.0);
            }
            surface = surface_of(object, triangle, position, shown, BASE_COLOR | TRANSMISSION | METALLIC);
        }
        let through = transmitted(surface);
        if through <= 0.0 {
            return vec3<f32>(0.0);
        }
        passed *= surface.color * through;
        if largest(passed) <= 1e-4 {
            return vec3<f32>(0.0);
        }
    }
    return passed;
}

struct Hit {
    // NONE: nothing met.
    triangle: u32,
    object: u32,
    position: vec3<f32>,
    // The triangle's own normal and the smoothed one there.
    geometric: vec3<f32>,
    shading: vec3<f32>,
    // The layer seen there, if the object has any.
    shown: Shown,
}

// The nearest surface the ray meets up to `reach`.
fn intersect(origin: vec3<f32>, dir: vec3<f32>, reach: f32) -> Hit {
    var hit: Hit;
    let found = closest(origin, dir, reach);
    hit.triangle = found.triangle;
    if found.triangle == NONE {
        return hit;
    }
    let position = origin + dir * found.t;
    let triangle = triangle_at(found.triangle);
    let object = objects[triangle.object];
    if object.layer_count > 0u {
        hit.shown = shown_at(object, triangle, position);
    }
    let weights = weights_of(triangle, position);
    hit.object = triangle.object;
    hit.position = position;
    hit.geometric = normalize_or(
        cross(triangle.b - triangle.a, triangle.c - triangle.a),
        vec3<f32>(0.0, 1.0, 0.0),
    );
    hit.shading = normalize_or(normal_at(found.triangle, triangle, weights), hit.geometric);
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
    // The share of the light the matte part sends inside, and how much that
    // counts beside what it reflects.
    subsurface: f32,
    inside: f32,
}

// Where a walk inside an object comes out, the light leaves evenly in every
// direction (the walk gave it its colour).
const WHITE: Material = Material(vec3<f32>(1.0), 1.0, vec3<f32>(0.0), 0.0, vec3<f32>(1.0), 1.5, 0.0, 1.0, 0.0, 0.0);

fn transmitted(s: Surface) -> f32 {
    return saturate(s.transmission) * (1.0 - saturate(s.metallic));
}

fn material_of(s: Surface) -> Material {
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
    if SCATTERING {
        // Of the matte part, the share that scatters inside.
        let inside = saturate(s.subsurface);
        m.diffuse *= 1.0 - inside;
        m.subsurface = matte * inside;
        m.inside = luminance(saturate(s.subsurface_color)) * m.subsurface;
    }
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
    let matte = luminance(m.diffuse);
    let diffuse = matte + m.inside;
    if specular + diffuse > 0.0 {
        let p_specular = clamp(specular / (specular + diffuse), 0.05, 0.95);
        var p_matte = 1.0 - p_specular;
        if SCATTERING && m.inside > 0.0 {
            p_matte *= 1.0 - m.inside / diffuse;
        }
        density += rest * (p_specular * lobe + p_matte * n_l / PI);
    }
    return density;
}

struct Bounce {
    direction: vec3<f32>,
    // The part of the surface it took.
    lobe: u32,
    // The path's throughput weight.
    weight: vec3<f32>,
    // Whether the path goes on.
    goes_on: bool,
}

// The matte layer; a highlight, a mirror, glass's reflection or the coat;
// through glass; into the surface.
const DIFFUSE: u32 = 0u;
const GLOSSY: u32 = 1u;
const REFRACTED: u32 = 2u;
const INSIDE: u32 = 3u;

const ENDS: Bounce = Bounce(vec3<f32>(0.0), DIFFUSE, vec3<f32>(0.0), false);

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
        return Bounce(l, GLOSSY, vec3<f32>(weight * scale), true);
    }
    let cos_t = sqrt(max(1.0 - eta * eta * (1.0 - v_h * v_h), 0.0));
    let l = normalize_or(h * (eta * v_h - cos_t) - v * eta, -v);
    let n_l = dot(n, l);
    if n_l >= 0.0 {
        return ENDS;
    }
    let weight = smith(-n_l, n_v, m.alpha) * v_h / (n_v * n_h);
    return Bounce(l, REFRACTED, m.tint * (weight * scale), true);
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
            return Bounce(r.l, GLOSSY, vec3<f32>(weight), r.weight > 0.0);
        }
        scale = (1.0 - reflects) / (1.0 - p_coat);
    }
    if m.glass > 0.0 {
        if random() < m.glass {
            return glass_bounce(m, n, v, entering, scale);
        }
    }
    let specular = luminance(schlick(m.f0, n_v));
    let diffuse = luminance(m.diffuse) + m.inside;
    if specular + diffuse <= 0.0 {
        return ENDS;
    }
    let p_specular = clamp(specular / (specular + diffuse), 0.05, 0.95);
    if random() < p_specular {
        let r = mirror(n, v, m.alpha);
        return Bounce(r.l, GLOSSY, schlick(m.f0, r.v_h) * (r.weight / p_specular * scale), r.weight > 0.0);
    }
    var p_matte = 1.0 - p_specular;
    if SCATTERING && m.inside > 0.0 {
        // Into the surface, as often as it scatters light there.
        let p_inside = m.inside / diffuse;
        if random() < p_inside {
            let u = random();
            let w = random();
            let weight = m.subsurface * scale / (p_matte * p_inside);
            return Bounce(cosine_hemisphere(-n, u, w), INSIDE, vec3<f32>(weight), true);
        }
        p_matte *= 1.0 - p_inside;
    }
    let u = random();
    let w = random();
    return Bounce(cosine_hemisphere(n, u, w), DIFFUSE, m.diffuse * (scale / p_matte), true);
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
        if entry_of(middle).cumulative <= u {
            low = middle + 1u;
        } else {
            high = middle;
        }
    }
    return entry_of(min(low, g.entries - 1u));
}

// ── What surrounds the scene: `environment.rs` and `grid4d_eval`'s `sky.rs` ──

const AROUND_PICTURE: u32 = 1u;
const AROUND_SKY: u32 = 2u;

fn in_sun(dir: vec3<f32>) -> bool {
    let sun = bitcast<vec4<f32>>(details[g.around + 2u]);
    return dot(dir, sun.xyz) >= sun.w;
}

// A world direction in the frame of the picture around, and back.
fn to_picture(dir: vec3<f32>) -> vec3<f32> {
    if details[g.around].x != AROUND_PICTURE {
        return dir;
    }
    return row3(g.around + 4u) * dir.x + row3(g.around + 5u) * dir.y + row3(g.around + 6u) * dir.z;
}

fn from_picture(dir: vec3<f32>) -> vec3<f32> {
    if details[g.around].x != AROUND_PICTURE {
        return dir;
    }
    return vec3<f32>(dot(row3(g.around + 4u), dir), dot(row3(g.around + 5u), dir), dot(row3(g.around + 6u), dir));
}

// Where a picture of everything around shows `dir`: the middle is along -Z, u
// goes towards +X, v from straight up to straight down.
fn equirect(dir: vec3<f32>) -> vec2<f32> {
    let u = angle_of(dir.x, -dir.z) / TAU + 0.5;
    return vec2<f32>(u - floor(u), arc_cosine(clamp(dir.y, -1.0, 1.0)) / PI);
}

// The sky's formula (Preetham and others, 1999) for one of luminance, x and
// y: `from_sun` is the angle from the sun, `cosine` its cosine.
fn perez(row: u32, height: f32, from_sun: f32, cosine: f32) -> f32 {
    let c = bitcast<vec4<f32>>(details[row]);
    let rest = bitcast<vec4<f32>>(details[row + 1u]);
    return rest.y * (1.0 + c.x * exp(c.y / max(height, 0.01)))
        * (1.0 + c.z * exp(c.w * from_sun) + rest.x * cosine * cosine);
}

fn sky_light(dir: vec3<f32>) -> vec3<f32> {
    let row = g.around + 4u;
    if dir.y <= 0.0 {
        return row3(row + 7u);
    }
    let sun = bitcast<vec4<f32>>(details[row + 6u]);
    let cosine = clamp(dot(dir, sun.xyz), -1.0, 1.0);
    let from_sun = arc_cosine(cosine);
    let luminance = perez(row, dir.y, from_sun, cosine);
    let x = perez(row + 2u, dir.y, from_sun, cosine);
    let y = perez(row + 4u, dir.y, from_sun, cosine);
    if y <= 1e-6 || luminance <= 0.0 {
        return vec3<f32>(0.0);
    }
    // CIE xyY to linear sRGB.
    let big_x = x / y * luminance;
    let big_z = (1.0 - x - y) / y * luminance;
    let color = vec3<f32>(
        3.2406 * big_x - 1.5372 * luminance - 0.4986 * big_z,
        -0.9689 * big_x + 1.8758 * luminance + 0.0415 * big_z,
        0.0557 * big_x - 0.2040 * luminance + 1.0570 * big_z,
    );
    return max(color, vec3<f32>(0.0)) * sun.w;
}

// The light from `dir`, with the sun's if it is `sunny` there.
fn light_around(dir: vec3<f32>, sunny: bool) -> vec3<f32> {
    let source = details[g.around].x;
    var light: vec3<f32>;
    if source == AROUND_SKY {
        light = sky_light(dir);
    } else if source == AROUND_PICTURE {
        let picture = details[g.around + 7u];
        let slot = Slot(
            vec2<f32>(1.0), vec2<f32>(0.0), 0.0, 1.0, 1.0, 0u,
            picture.x, picture.y, picture.z, picture.w,
        );
        light = sampled(slot, equirect(to_picture(dir))).rgb * bitcast<f32>(details[g.around + 4u].w);
    } else {
        light = row3(g.around + 4u);
    }
    if sunny {
        light += row3(g.around + 3u);
    }
    return light;
}

// Number `index` of the running sums that start at `row`, four to a row.
fn sum_of(row: u32, index: u32) -> f32 {
    return bitcast<f32>(details[row + (index >> 2u)][index & 3u]);
}

// The chance per unit of the picture that a cell of the table is chosen.
fn cell_density(column: u32, line: u32) -> f32 {
    let size = details[g.around].zw;
    let sums = details[g.around + 1u].xy;
    let at = line * (size.x + 1u) + column;
    return (sum_of(sums.x, at + 1u) - sum_of(sums.x, at)) / sum_of(sums.y, size.y) * f32(size.x) * f32(size.y);
}

// The density per solid angle with which `sample_around` picks `dir`.
fn density_around(dir: vec3<f32>, sunny: bool) -> f32 {
    let chances = bitcast<vec2<f32>>(details[g.around + 1u].zw);
    let size = details[g.around].zw;
    var rest = 1.0 / (4.0 * PI);
    if size.x > 0u {
        let at = equirect(to_picture(dir));
        let sine = sin(at.y * PI);
        rest = 0.0;
        if sine > 1e-6 {
            let cell = min(vec2<u32>(clamp(at, vec2<f32>(0.0), vec2<f32>(0.999999)) * vec2<f32>(size)), size - 1u);
            rest = cell_density(cell.x, cell.y) / (2.0 * PI * PI * sine);
        }
    }
    return select(0.0, chances.y, sunny) + (1.0 - chances.x) * rest;
}

struct Picked {
    index: u32,
    // 0 to 1; below 0: no interval has any width.
    within: f32,
}

// The one of `count` intervals between the running sums from number `start`
// on that a share `u` of the whole falls in, and where in it.
fn pick(row: u32, start: u32, count: u32, u: f32) -> Picked {
    let wanted = u * sum_of(row, start + count);
    var low = 0u;
    var high = count + 1u;
    while low < high {
        let middle = (low + high) / 2u;
        if sum_of(row, start + middle) <= wanted {
            low = middle + 1u;
        } else {
            high = middle;
        }
    }
    var index = clamp(low, 1u, count) - 1u;
    while index > 0u && sum_of(row, start + index + 1u) <= sum_of(row, start + index) {
        index--;
    }
    let a = sum_of(row, start + index);
    let b = sum_of(row, start + index + 1u);
    if b <= a {
        return Picked(index, -1.0);
    }
    return Picked(index, clamp((wanted - a) / (b - a), 0.0, 0.999999));
}

// The light group of what is around the scene.
fn group_around() -> u32 {
    return details[g.around + 3u].w;
}

struct Around {
    dir: vec3<f32>,
    // 0: none was found.
    density: f32,
    light: vec3<f32>,
}

// A direction to what surrounds the scene, more often where it is bright.
fn sample_around() -> Around {
    let u = random();
    let s = random();
    let t = random();
    var chosen: Around;
    let sunny = u < bitcast<f32>(details[g.around + 1u].z);
    let size = details[g.around].zw;
    if sunny {
        let sun = bitcast<vec4<f32>>(details[g.around + 2u]);
        chosen.dir = in_cap(sun.xyz, sun.w, s, t);
    } else if size.x > 0u {
        let sums = details[g.around + 1u].xy;
        let line = pick(sums.y, 0u, size.y, s);
        if line.within < 0.0 {
            return chosen;
        }
        let column = pick(sums.x, line.index * (size.x + 1u), size.x, t);
        if column.within < 0.0 {
            return chosen;
        }
        let phi = ((f32(column.index) + column.within) / f32(size.x) - 0.5) * TAU;
        let theta = (f32(line.index) + line.within) / f32(size.y) * PI;
        chosen.dir = from_picture(vec3<f32>(sin(phi) * sin(theta), cos(theta), -cos(phi) * sin(theta)));
    } else {
        let z = 1.0 - 2.0 * s;
        let ring = sqrt(max(1.0 - z * z, 0.0));
        chosen.dir = vec3<f32>(ring * cos(TAU * t), z, ring * sin(TAU * t));
    }
    // The sun's disc is so small that rounding decides at its edge: what was
    // drawn from it is in it.
    let lit = sunny || in_sun(chosen.dir);
    chosen.density = density_around(chosen.dir, lit);
    chosen.light = light_around(chosen.dir, lit);
    return chosen;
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
    // The part of the first surface it went on through (for the passes).
    lobe: u32,
}

// A path's way through the inside of an object.
struct Walk {
    // Per cm and colour, how often light meets a particle, and how much of
    // it goes on from there.
    extinction: vec3<f32>,
    // The steps so far, 0: the path is outside.
    steps: u32,
    scattered: vec3<f32>,
    // The light that is left.
    weight: vec3<f32>,
}

var<private> walk: Walk;

// Steps before a walk gives up, and after which it may end early.
const MOST_STEPS: u32 = 256u;
const ROULETTE_AFTER: u32 = 8u;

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
// and normal, its colour and 1 if there was anything, where it is, its IDs.
var<private> first_place: vec4<f32>;
var<private> first_color: vec4<f32>;
var<private> first_position: vec3<f32>;
var<private> first_ids: u32;

// The first float of the pixel's sums for the passes. The rows they lie in are
// the pixel's own: nobody else writes there meanwhile.
var<private> own_sums: u32;

fn sum_at(slot: u32) -> f32 {
    let at = own_sums + slot;
    return bitcast<f32>(pixels[at >> 2u][at & 3u]);
}

fn set_sum(slot: u32, value: f32) {
    let at = own_sums + slot;
    pixels[at >> 2u][at & 3u] = bitcast<u32>(value);
}

fn add_to(slot: u32, value: f32) {
    if slot != NONE {
        set_sum(slot, sum_at(slot) + value);
    }
}

fn add_to3(slot: u32, value: vec3<f32>) {
    if slot != NONE {
        add_to(slot, value.x);
        add_to(slot + 1u, value.y);
        add_to(slot + 2u, value.z);
    }
}

// Adds light to the sums of the part it came from and of its light group.
fn split(from_where: u32, group: u32, light: vec3<f32>) {
    if from_where < 4u {
        add_to3(g.parts[from_where], light);
    } else {
        add_to3(g.more_parts[from_where - 4u], light);
    }
    if g.groups != NONE {
        add_to3(g.groups + 3u * select(0u, group, group < g.group_count), light);
    }
}

// Where light found by a ray after the first bounce came from: straight from a
// light if it is that bounce's own ray, else after bounces.
fn found_part(depth: u32, lobe: u32) -> u32 {
    if lobe == REFRACTED {
        return THROUGH_GLASS;
    }
    return select(DIFFUSE_DIRECT, SPECULAR_DIRECT, lobe == GLOSSY) + select(1u, 0u, depth <= 1u);
}

// One vote for `id` among the samples' (the one in the lead, by how much).
fn vote(slot: u32, id: u32) {
    if slot == NONE {
        return;
    }
    let mine = f32(id);
    let lead = sum_at(slot + 1u);
    if lead <= 0.0 {
        set_sum(slot, mine);
        set_sum(slot + 1u, 1.0);
    } else {
        set_sum(slot + 1u, lead + select(-1.0, 1.0, sum_at(slot) == mine));
    }
}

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

// The matte layer's share of what `at` reflects of light from `l`.
fn matte_light(m: Material, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>) -> vec3<f32> {
    let coat = m.coat * schlick1(COAT_F0, max(dot(n, v), 1e-4));
    return m.diffuse * (max(dot(n, l), 0.0) * (1.0 - m.glass) * (1.0 - coat));
}

// Light drawn from a light at a surface: all it reflects of it, the matte
// layer's share (for the passes) and the light's group.
struct Lit {
    total: vec3<f32>,
    group: u32,
    matte: vec3<f32>,
}

const DARK: Lit = Lit(vec3<f32>(0.0), 0u, vec3<f32>(0.0));

// The light `at` reflects of `light` from `l`.
fn lit(at: At, m: Material, l: vec3<f32>, reflected: vec3<f32>, light: vec3<f32>, group: u32) -> Lit {
    if SPLIT {
        return Lit(reflected * light, group, matte_light(m, at.n, at.v, l) * light);
    }
    return Lit(reflected * light, 0u, vec3<f32>(0.0));
}

// One sample of the light that lights with a surface send to `at` and that it
// reflects, weighed against finding the same light by a bounce.
fn sample_surface_lights(at: At, m: Material) -> Lit {
    let nothing = DARK;
    let u = random();
    let s = random();
    let t = random();
    let entry = choose_light(u);
    var point: SurfacePoint;
    var emitted: vec3<f32>;
    var weighed = true;
    var shadowed = true;
    var link = NONE;
    var group = 0u;
    if entry.kind == 0u {
        if entry.index == at.triangle {
            return nothing;
        }
        let triangle = triangle_at(entry.index);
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
        emitted = emission_at(entry.index, point.position);
    } else {
        let light = area_of(entry.index);
        if !lit_by(at.object, light.link) {
            return nothing;
        }
        point = sample_area(light, at.position, s, t);
        point.density *= light.chance;
        emitted = light.radiance;
        weighed = area_weighed(light);
        shadowed = light.casts != 0u;
        link = light.link;
        group = light.group;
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
        cos_light = area_emits(area_of(entry.index), point.normal, -l);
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
    return lit(at, m, l, reflected, emitted * passed * (weight / (PI * density)), group);
}

// One sample of the light that what surrounds the scene sends to `at` and that
// it reflects, weighed likewise.
fn sample_surround(at: At, m: Material) -> Lit {
    let nothing = DARK;
    let chosen = sample_around();
    if !(chosen.density > 0.0 && chosen.density < FAR) {
        return nothing;
    }
    if dot(chosen.dir, at.geometric) <= 0.0 || largest(chosen.light) <= 0.0 {
        return nothing;
    }
    let reflected = reflected_light(m, at.n, at.v, chosen.dir);
    if largest(reflected) <= 0.0 {
        return nothing;
    }
    // Glass stops it: refracted paths bring its light.
    let passed = transmittance(at.lifted, chosen.dir, FAR, false, NONE);
    if largest(passed) <= 0.0 {
        return nothing;
    }
    let weight = power_heuristic(chosen.density, bounce_density(m, at.n, at.v, chosen.dir, at.entering));
    let light = chosen.light * passed * (weight / (PI * chosen.density));
    return lit(at, m, chosen.dir, reflected, light, group_around());
}

// The path's light from a light at a surface, added up by where it comes from
// if the passes want that. `direct`: straight from the light to the first
// surface seen, split into what is matte and what is glossy.
fn reached(from_light: Lit, throughput: vec3<f32>, depth: u32, lobe: u32, direct: bool) -> vec3<f32> {
    let light = capped(throughput * from_light.total, depth);
    if SPLIT {
        if direct {
            let matte = throughput * from_light.matte;
            split(DIFFUSE_DIRECT, from_light.group, matte);
            split(SPECULAR_DIRECT, from_light.group, light - matte);
        } else {
            // As light found after more than one bounce.
            split(found_part(2u, lobe), from_light.group, light);
        }
    }
    return light;
}

// The light that reaches `at` straight from the lights and from all round,
// reflected towards the path.
fn light_at(at: At, m: Material, throughput: vec3<f32>, depth: u32, lobe: u32, direct: bool) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < g.lights; i++) {
        let light = light_of(i);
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
        let from_light = lit(at, m, incoming.direction, reflected, incoming.strength * passed, light.group);
        sum += reached(from_light, throughput, depth, lobe, direct);
    }
    if g.entries > 0u {
        sum += reached(sample_surface_lights(at, m), throughput, depth, lobe, direct);
    }
    if g.around != NONE {
        sum += reached(sample_surround(at, m), throughput, depth, lobe, direct);
    }
    return sum;
}

// The nearest visible area light the ray meets before `reach`: its light,
// weighed against direct sampling; w is 1 if there is one, and its light group
// more.
fn area_seen(path: Path, reach: f32) -> vec4<f32> {
    var nearest = vec4<f32>(0.0, 0.0, 0.0, FAR);
    var index = NONE;
    for (var i = 0u; i < g.areas; i++) {
        let light = area_of(i);
        if light.is_visible == 0u {
            continue;
        }
        let met = area_met(light, path.origin, path.dir);
        if met.w > 0.0 && met.w < reach && met.w < nearest.w {
            nearest = met;
            index = i;
        }
    }
    if index == NONE {
        return vec4<f32>(0.0);
    }
    let light = area_of(index);
    let normal = nearest.xyz;
    let t = nearest.w;
    let cosine = area_emits(light, normal, -path.dir);
    if cosine <= 0.0 || (path.left != NONE && !lit_by(triangles[path.left].object, light.link)) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0 + f32(light.group));
    }
    var weight = 1.0;
    if !area_weighed(light) {
        weight = select(1.0, 0.0, path.depth > 0u);
    } else if path.density >= 0.0 {
        let point = path.origin + path.dir * t;
        let density = light.chance * area_density(light, path.origin, point, normal) * t * t / cosine;
        weight = power_heuristic(path.density, density);
    }
    return vec4<f32>(light.radiance * weight, 1.0 + f32(light.group));
}

// Adds light a ray found to the path's: what it met there gives off `light`,
// `from_where` if the camera's own ray sees it.
fn add_found(path: ptr<function, Path>, light: vec3<f32>, from_where: u32, group: u32) {
    let depth = (*path).depth;
    let found = capped((*path).throughput * light, depth);
    (*path).radiance += found;
    if SPLIT {
        split(select(found_part(depth, (*path).lobe), from_where, depth == 0u), group, found);
    }
}

// In the medium of the material at `row`, just after going in.
fn walk_inside(row: u32, color: vec3<f32>) {
    let radius = bitcast<vec3<f32>>(details[row + 6u].xyz);
    // The share of light a particle scatters so that a thick slab gives back
    // `color` (van de Hulst's relation, turned round).
    let a = clamp(color, vec3<f32>(0.0), vec3<f32>(0.999));
    let root = 4.09712 + 4.20863 * a - sqrt(9.59217 + 41.6808 * a + 17.7126 * a * a);
    let albedo = clamp(1.0 - root * root, vec3<f32>(0.0), vec3<f32>(0.9999));
    walk.extinction = 1.0 / max(radius, vec3<f32>(1e-3));
    walk.scattered = walk.extinction * albedo;
    walk.weight = vec3<f32>(1.0);
    walk.steps = 1u;
}

// The light meets a particle after `flight` cm, and goes on from there to any
// side; `chance`: how likely each colour was to be the one the flight was
// drawn with.
fn scatter(path: ptr<function, Path>, flight: f32, chance: vec3<f32>) -> u32 {
    let passed = exp(-walk.extinction * flight);
    let density = dot(chance * walk.extinction, passed);
    if density <= 0.0 {
        return ENDED;
    }
    walk.weight *= walk.scattered * passed / density;
    (*path).origin += (*path).dir * flight;
    let u = random();
    let v = random();
    let z = 1.0 - 2.0 * u;
    let ring = sqrt(max(1.0 - z * z, 0.0));
    (*path).dir = vec3<f32>(ring * cos(TAU * v), ring * sin(TAU * v), z);
    if walk.steps > ROULETTE_AFTER {
        let keep = min(largest(walk.weight), 0.95);
        if random() >= keep {
            return ENDED;
        }
        walk.weight /= keep;
    }
    walk.steps += 1u;
    return select(GOES_ON, ENDED, walk.steps > MOST_STEPS);
}

// Follows the path to the next surface and adds the light it finds there; or,
// inside an object that scatters light, to the next particle or out.
fn step(path: ptr<function, Path>) -> u32 {
    let sampling = g.entries > 0u || g.around != NONE;
    let depth = (*path).depth;
    // The ray past the last bounce, for light that was also sampled directly.
    let completing = depth > g.bounces;
    if completing && (*path).density < 0.0 {
        return ENDED;
    }
    let dir = (*path).dir;
    let inside = SCATTERING && walk.steps > 0u;
    var flight = 0.0;
    var within = FAR;
    var chance = vec3<f32>(0.0);
    if inside {
        // How far the light gets, drawn with one colour's distance, as often
        // as that colour still has light.
        let total = walk.weight.x + walk.weight.y + walk.weight.z;
        if total <= 1e-6 {
            return ENDED;
        }
        chance = walk.weight / total;
        let u = random();
        var extinction = walk.extinction.z;
        if u < chance.x {
            extinction = walk.extinction.x;
        } else if u < chance.x + chance.y {
            extinction = walk.extinction.y;
        }
        flight = -log(max(1.0 - random(), 1e-12)) / extinction;
        // Only what lies within the flight matters, and flights are short: the
        // rest of the scene is not searched. The margin covers the rounding of
        // `reach` below.
        within = flight * 1.0001 + offset_at((*path).origin);
    }
    let hit = intersect((*path).origin, dir, within);
    var reach = FAR;
    if hit.triangle != NONE {
        reach = length(hit.position - (*path).origin);
    }
    var at: At;
    at.triangle = hit.triangle;
    at.object = hit.object;
    at.position = hit.position;
    var material: Material;
    var inner_color = vec3<f32>(0.0);
    if inside {
        if flight < reach || hit.triangle == NONE {
            return scatter(path, flight, chance);
        }
        // Out through the surface.
        let passed = exp(-walk.extinction * reach);
        let likely = dot(chance, passed);
        if likely <= 0.0 {
            return ENDED;
        }
        (*path).throughput *= walk.weight * passed / likely;
        if largest((*path).throughput) <= 1e-4 {
            return ENDED;
        }
        walk.steps = 0u;
        at.geometric = select(-hit.geometric, hit.geometric, dot(hit.geometric, dir) > 0.0);
        at.n = at.geometric;
        at.v = at.geometric;
        material = WHITE;
    } else {
        if g.areas > 0u {
            let seen = area_seen(*path, reach);
            if seen.w > 0.0 {
                add_found(path, seen.xyz, FROM_SURFACES, u32(seen.w) - 1u);
                return ENDED;
            }
        }
        if hit.triangle == NONE {
            if g.around == NONE {
                return select(ENDED, MISSED, depth == 0u);
            }
            if depth == 0u && details[g.around].y == 0u {
                return MISSED;
            }
            let sunny = in_sun(dir);
            var weight = 1.0;
            if (*path).density >= 0.0 {
                weight = power_heuristic((*path).density, density_around(dir, sunny));
            }
            add_found(path, light_around(dir, sunny) * weight, FROM_AROUND, group_around());
            return ENDED;
        }
        let object = objects[hit.object];
        let v = -dir;
        at.v = v;
        at.entering = dot(hit.geometric, v) > 0.0;
        at.geometric = select(hit.geometric, -hit.geometric, dot(hit.geometric, v) < 0.0);
        at.n = select(hit.shading, -hit.shading, dot(hit.shading, at.geometric) < 0.0);
        if dot(at.n, v) <= 0.0 {
            at.n = at.geometric;
        }
        var surface = plain(object);
        if object.layer_count > 0u {
            let triangle = triangle_at(hit.triangle);
            surface = surface_of(object, triangle, hit.position, hit.shown, SURFACE);
            if (hit.shown.channels & (NORMAL | BUMP)) != 0u {
                let n = bent(object, triangle, hit.position, hit.shown, at.n);
                if dot(n, v) > 0.0 {
                    at.n = n;
                }
            }
        }
        if depth == 0u {
            first_place = vec4<f32>(dot(hit.position - view.eye, view.forward), at.n);
            first_color = vec4<f32>(surface.color, 1.0);
            first_position = hit.position;
            first_ids = object.ids;
        }
        if largest(surface.emission) > 0.0 {
            var weight = 1.0;
            if (*path).density >= 0.0 {
                // The density with which direct sampling picks this point.
                let triangle = triangle_at(hit.triangle);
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
            add_found(path, surface.emission * weight, FROM_SURFACES, 0u);
        }
        if completing {
            return ENDED;
        }
        material = material_of(surface);
        inner_color = surface.subsurface_color;
    }
    at.lift = offset_at(hit.position);
    at.lifted = hit.position + at.geometric * at.lift;
    // The walk belongs to the surface it began at: light found where it comes
    // out is capped, or not, as there, but it is not straight from a light.
    let direct = depth == 0u && !inside;
    (*path).radiance += light_at(at, material, (*path).throughput, depth, (*path).lobe, direct);
    if depth == g.bounces && !sampling {
        return ENDED;
    }
    var next: Bounce;
    if inside {
        let u = random();
        let w = random();
        next = Bounce(cosine_hemisphere(at.n, u, w), DIFFUSE, vec3<f32>(1.0), true);
    } else {
        next = bounce(material, at.n, at.v, at.entering);
    }
    if !next.goes_on {
        return ENDED;
    }
    if SCATTERING && next.lobe == INSIDE {
        (*path).throughput *= next.weight;
        (*path).origin = hit.position - at.geometric * at.lift;
        (*path).dir = next.direction;
        walk_inside(hit.shown.material, inner_color);
        return GOES_ON;
    }
    // Reflected paths stay on the side they came from, refracted ones cross
    // the surface.
    let through = next.lobe == REFRACTED;
    let side = dot(next.direction, at.geometric);
    if (through && side >= 0.0) || (!through && side <= 0.0) {
        return ENDED;
    }
    let throughput = (*path).throughput * next.weight;
    if largest(throughput) <= 1e-4 {
        return ENDED;
    }
    if depth == 0u {
        (*path).lobe = next.lobe;
    }
    (*path).throughput = throughput;
    (*path).density = -1.0;
    if sampling && !through {
        (*path).density = bounce_density(material, at.n, at.v, next.direction, at.entering);
    }
    (*path).origin = select(at.lifted, hit.position - at.geometric * at.lift, through);
    (*path).dir = next.direction;
    (*path).left = hit.triangle;
    (*path).depth = depth + 1u;
    return select(ENDED, GOES_ON, depth < g.bounces + select(0u, 1u, sampling));
}

// Where the camera is at the path's moment, and which way it looks.
struct View {
    eye: vec3<f32>,
    right: vec3<f32>,
    up: vec3<f32>,
    forward: vec3<f32>,
}

var<private> view: View;

// The camera at `time` (0 to 1 over the shutter interval): straight from one
// place to the other, turning evenly.
fn view_at(time: f32) -> View {
    if g.way == NONE {
        return View(g.eye, g.right, g.up, g.forward);
    }
    let from_place = bitcast<vec4<f32>>(details[g.way]);
    let to_place = bitcast<vec4<f32>>(details[g.way + 1u]);
    let from_turn = bitcast<vec4<f32>>(details[g.way + 2u]);
    let to_turn = bitcast<vec4<f32>>(details[g.way + 3u]);
    let angle = bitcast<f32>(details[g.way + 4u].x);
    var q = mix(from_turn, to_turn, time);
    if angle > 0.0 {
        q = from_turn * sin(angle * (1.0 - time)) + to_turn * sin(angle * time);
    }
    q = normalize(q);
    // The scale along X: negative in a mirrored camera.
    let place = mix(from_place, to_place, time);
    let side = select(1.0, -1.0, place.w < 0.0);
    return View(
        place.xyz,
        side * vec3<f32>(
            1.0 - 2.0 * (q.y * q.y + q.z * q.z),
            2.0 * (q.x * q.y + q.z * q.w),
            2.0 * (q.x * q.z - q.y * q.w),
        ),
        vec3<f32>(
            2.0 * (q.x * q.y - q.z * q.w),
            1.0 - 2.0 * (q.x * q.x + q.z * q.z),
            2.0 * (q.y * q.z + q.x * q.w),
        ),
        -vec3<f32>(
            2.0 * (q.x * q.z + q.y * q.w),
            2.0 * (q.y * q.z - q.x * q.w),
            1.0 - 2.0 * (q.x * q.x + q.y * q.y),
        ),
    );
}

// A point of the aperture, round or with blades.
fn aperture_point(u: f32, v: f32) -> vec2<f32> {
    if g.blades < 3u {
        let r = sqrt(u) * g.aperture;
        return vec2<f32>(r * cos(TAU * v), r * sin(TAU * v));
    }
    // In one of the triangles between the middle and an edge.
    let n = f32(g.blades);
    let scaled = min(u * n, n - 1e-3);
    let k = floor(scaled);
    let a0 = g.aperture_turn + TAU * k / n;
    let a1 = a0 + TAU / n;
    let s = sqrt(scaled - k);
    return (vec2<f32>(cos(a0), sin(a0)) * (s * (1.0 - v)) + vec2<f32>(cos(a1), sin(a1)) * (s * v)) * g.aperture;
}

// The camera's ray for sample `index` of a pixel.
fn begin(pixel: vec2<u32>, index: u32) -> Path {
    seed_random(pixel.x, pixel.y, index);
    let size = vec2<f32>(vec2<u32>(g.width, g.height));
    let u = random();
    let v = random();
    let x = (f32(pixel.x) + u) / size.x * 2.0 - 1.0;
    let y = 1.0 - (f32(pixel.y) + v) / size.y * 2.0;
    // Drawn only where they matter: a picture without them stays the same.
    var time = 0.0;
    if (g.flags & SHUTTER) != 0u {
        time = random();
        set_moment(time);
    }
    view = view_at(time);
    var on_lens = vec2<f32>(0.0);
    if (g.flags & LENS) != 0u {
        let s = random();
        let t = random();
        on_lens = aperture_point(s, t);
    }
    let across = view.right * (x * g.reach * (size.x / size.y)) + view.up * (y * g.reach);
    var path: Path;
    path.density = -1.0;
    path.throughput = vec3<f32>(1.0);
    path.left = NONE;
    if g.parallel != 0u {
        path.origin = view.eye + across;
        path.dir = view.forward;
        return path;
    }
    path.origin = view.eye;
    path.dir = normalize_or(view.forward + across, view.forward);
    if (g.flags & LENS) != 0u {
        // Towards its point of the plane that is sharp.
        let sharp = view.eye + path.dir * (g.focus / dot(path.dir, view.forward));
        path.origin = view.eye + view.right * on_lens.x + view.up * on_lens.y;
        path.dir = normalize_or(sharp - path.origin, path.dir);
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
    own_sums = (g.passes + index * g.pass_rows) * 4u;
    var sum = vec4<f32>(0.0);
    var half = vec4<f32>(0.0);
    var place = vec4<f32>(0.0);
    var color = vec4<f32>(0.0);
    var position = vec3<f32>(0.0);
    for (var i = 0u; i < g.samples; i++) {
        let sample = g.first_sample + i;
        var path = begin(pixel, sample);
        first_place = vec4<f32>(0.0);
        first_color = vec4<f32>(0.0);
        first_position = vec3<f32>(0.0);
        first_ids = 0u;
        walk.steps = 0u;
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
        position += first_position;
        if g.passes != NONE {
            vote(g.object, first_ids & 0xffffu);
            vote(g.material, first_ids >> 16u);
        }
    }
    add(index, sum);
    if g.halves != NONE {
        add(g.halves + index, half);
    }
    if g.passes != NONE {
        add_to(g.depth, place.x);
        add_to3(g.normal, place.yzw);
        add_to3(g.position, position);
        add_to3(g.albedo, color.rgb);
        add_to(g.hits, color.a);
    }
}

fn add(row: u32, value: vec4<f32>) {
    pixels[row] = bitcast<vec4<u32>>(bitcast<vec4<f32>>(pixels[row]) + value);
}
