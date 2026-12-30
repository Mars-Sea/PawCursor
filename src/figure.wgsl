struct Prim {
    // Capsule: (ax, ay, az, ra); Ellip: (cx, cy, cz, max_r); Tri: (p0x, p0y, p0z, r_round).
    a: vec4f,
    // Capsule: (bx, by, bz, rb); Ellip: (mxx, mxy, myy, inv_pzz); Tri: (p1x, p1y, p1z, 0).
    b: vec4f,
    // Capsule: (tufts, first, count, meta); Ellip: (pxz, pyz, pzz, meta); Tri: (tipx, tipy, tipz, meta).
    // meta = part_id + kind * 16 + color_group * 64, + 1024 if it is not of the built-in skeleton,
    // + outline * 2048, + 65536 if it is a limb in the shade.
    c: vec4f,
}

struct Stroke {
    a: vec4f,
    b: vec4f,
    color: vec4f,
    more: vec4f,
}

struct Scene {
    // (unit, prim_count, marks_count, total_strokes).
    view: vec4f,
    // (origin.x, origin.y, shadow_rx, shadow_ry).
    place: vec4f,
    // (shadow_cx, shadow_cy, shadow_alpha, crouch_g).
    shadow: vec4f,
    // (fur.rgb, outline_w).
    fur: vec4f,
    // (rim_line.rgb, pad_count).
    line: vec4f,
    // Ear tip 2D positions (left.x, left.y, right.x, right.y).
    ears: vec4f,
    // Tight cat-unit bounding box (min_x, min_y, max_x, max_y) for vertex quad culling.
    bounds: vec4f,
    // (inv_width_px, inv_height_px, unused, flags: 1 tinted, 2 extras).
    screen: vec4f,
    // The color of each group.
    tints: array<vec4f, 16>,
    pads: array<vec4f, 4>,
    // Per-group SDF union parameters: (intra_k, fuse_k, out_bonus_scale, flags).
    group_blend: array<vec4f, 12>,
    // Per-group inner crease parameters: (strength, z_min, z_max, other_exclude_mask).
    group_crease: array<vec4f, 12>,
    // (ink_half_width, longest_tuft, shade_threshold, tuft_spacing).
    look: vec4f,
    // (what the shade multiplies colors by, 1 if there is any).
    shade: vec4f,
    prims: array<Prim, 96>,
    strokes: array<Stroke, 168>,
}
@group(0) @binding(0) var<uniform> scene: Scene;

const PRIM_CAPSULE: u32 = 0u;
const PRIM_ELLIP: u32 = 1u;

const DISC = 1.0;
const STAR = 2.0;
const RING = 3.0;
const LEAF = 4.0;

const MAX_GROUPS: u32 = 12u;
const PART_BODY: u32 = 0u;
const PART_SKULL: u32 = 1u;

const GRP_ACTIVE: u32 = 1u;
const GRP_HEAD_ATTACHED: u32 = 2u;
const GRP_TIP0_FADE: u32 = 4u;
const GRP_TIP1_FADE: u32 = 8u;
const GRP_OUTSIDE_SKULL: u32 = 16u;

const TINTED: u32 = 1u;
const EXTRAS: u32 = 2u;

// In the tag of a primitive, and in the masks of the marks that are kept on a part.
const EXTRA: u32 = 1024u;
const FAR: u32 = 65536u;
const ON_SKULL: u32 = 65536u;
const ON_BODY: u32 = 131072u;

const STICKER_COLOR = vec3f(0.965, 0.965, 0.953);

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let hi_x = i == 1u || i == 3u || i == 4u;
    let hi_y = i == 2u || i == 4u || i == 5u;
    let c = vec2f(
        select(scene.bounds.x, scene.bounds.z, hi_x),
        select(scene.bounds.y, scene.bounds.w, hi_y),
    );
    let at = c * scene.view.x + scene.place.xy;
    let ndc = vec2f(at.x * scene.screen.x * 2.0 - 1.0, 1.0 - at.y * scene.screen.y * 2.0);
    return vec4f(ndc, 0.0, 1.0);
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    if (k <= 1.0e-4) {
        return min(a, b);
    }
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

// Exact Euclidean SDF for an uneven tapered capsule (returns (dist, t)).
fn uneven_capsule(p: vec2f, pa: vec2f, pb: vec2f, ra: f32, rb: f32) -> vec2f {
    let ba = pb - pa;
    let l2 = dot(ba, ba);
    if (l2 < 1.0e-5) {
        return vec2f(length(p - pa) - max(ra, rb), 0.5);
    }
    let rr = ra - rb;
    let a2 = l2 - rr * rr;
    let il2 = 1.0 / l2;
    let v = p - pa;
    let y = dot(v, ba);
    let t = clamp(y * il2, 0.0, 1.0);
    if (a2 <= 1.0e-4) {
        let da = length(p - pa) - ra;
        let db = length(p - pb) - rb;
        return select(vec2f(db, 1.0), vec2f(da, 0.0), da < db);
    }
    let z = y - l2;
    let w = v * l2 - ba * y;
    let x2 = dot(w, w);
    let y2 = y * y * l2;
    let z2 = z * z * l2;
    let k = sign(rr) * rr * rr * x2;
    if (sign(z) * a2 * z2 > k) {
        return vec2f(sqrt(x2 + z2) * il2 - rb, 1.0);
    }
    if (sign(y) * a2 * y2 < k) {
        return vec2f(sqrt(x2 + y2) * il2 - ra, 0.0);
    }
    let d = (sqrt(x2 * a2 * il2) + y * rr) * il2 - ra;
    return vec2f(d, t);
}

// Exact Euclidean SDF to a 2D triangle minus smooth rounding radius `r`.
fn rounded_triangle(p: vec2f, p0: vec2f, p1: vec2f, p2: vec2f, r: f32) -> f32 {
    let e0 = p1 - p0;
    let e1 = p2 - p1;
    let e2 = p0 - p2;
    let v0 = p - p0;
    let v1 = p - p1;
    let v2 = p - p2;
    let pq0 = v0 - e0 * clamp(dot(v0, e0) / max(dot(e0, e0), 1.0e-5), 0.0, 1.0);
    let pq1 = v1 - e1 * clamp(dot(v1, e1) / max(dot(e1, e1), 1.0e-5), 0.0, 1.0);
    let pq2 = v2 - e2 * clamp(dot(v2, e2) / max(dot(e2, e2), 1.0e-5), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d0 = vec2f(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x));
    let d1 = vec2f(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x));
    let d2 = vec2f(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x));
    let d = min(min(d0, d1), d2);
    return -sqrt(d.x) * sign(d.y) - r;
}

// The distance to a capsule with its tufts, where `d` is the distance without them.
fn tufted(p: vec2f, pr: Prim, d: f32) -> f32 {
    if (pr.c.x <= 0.0 || d > 5.0 || d < -5.0) {
        return d;
    }
    // On top of the length: 8 if the fur goes on past the start, 16 past the end,
    // or 32 if there are points around the start only.
    let joints = floor(pr.c.x / 8.0);
    let most = pr.c.x - joints * 8.0;
    let ab = pr.b.xy - pr.a.xy;
    let long = max(length(ab), 1.0e-3);
    let v = p - pr.a.xy;
    let aside = (v.x * ab.y - v.y * ab.x) / long;
    let along = dot(v, ab) / long;
    if (joints == 4.0) {
        // The top of a sock is flat, with a few points across it.
        let side = aside / max(pr.a.w, 0.5) * 2.0 + 0.5;
        let up = most * (1.0 - 2.0 * abs(side - floor(side) - 0.5));
        let top = (-along - up) / sqrt(1.0 + 16.0 * most * most / max(pr.a.w * pr.a.w, 0.25));
        let flat_top = select(d, max(abs(aside) - mix(pr.a.w, pr.b.w, clamp(along / long, 0.0, 1.0)), top), along < 0.5 * long);
        // Not where it is seen from its end.
        return mix(d, flat_top, smoothstep(0.4, 1.0, long / max(pr.a.w, 0.5)));
    }
    // Where on the bone it comes from: the sides of a cone lean.
    let lean = asin(clamp((pr.a.w - pr.b.w) / long, -0.95, 0.95));
    let base = along - abs(aside) * tan(lean);
    let t = clamp(base / long, 0.0, 1.0);
    let r = mix(pr.a.w, pr.b.w, t);
    // Around the ends they go on at the same pace as along the sides.
    var at = pr.c.y + t * pr.c.z;
    var fade = min(r / 6.0, 1.0);
    if (base < 0.0) {
        let around = atan2(-along, abs(aside)) + lean;
        at -= around * r / scene.look.w * sign(pr.c.z);
        fade *= select(1.0, 1.0 - smoothstep(0.1, 0.5, around), joints == 1.0 || joints == 3.0);
    } else if (base > long) {
        let around = atan2(along - long, abs(aside)) - lean;
        at += around * r / scene.look.w * sign(pr.c.z);
        fade *= select(1.0, 1.0 - smoothstep(0.1, 0.5, around), joints == 2.0 || joints == 3.0);
    }
    at -= max(d, 0.0) * 0.16;
    let n = floor(at);
    let f = at - n;
    let chance = fract(sin((n + select(0.0, 31.0, aside > 0.0)) * 12.9898) * 43758.547);
    let high = most * smoothstep(0.12, 0.4, chance) * (0.55 + 0.45 * chance) * fade;
    let rise = select((1.0 - f) / 0.24, pow(f / 0.76, 1.7), f < 0.76);
    let steep = high * select(1.0 / 0.24, 1.7 / 0.76 * pow(f / 0.76, 0.7), f < 0.76) / scene.look.w;
    // Less where they are steep, to be a distance again, but only close by: it would
    // jump from tuft to tuft, and show where solids melt together.
    let over = d - high * rise;
    return over * mix(1.0 / sqrt(1.0 + steep * steep), 1.0, smoothstep(0.4, 2.0, abs(over)));
}

fn prim_sdf(p: vec2f, pr: Prim) -> f32 {
    let tag = u32(pr.c.w + 0.5);
    let kind = (tag >> 4u) & 3u;
    if (kind == PRIM_CAPSULE) {
        let pad = max(pr.a.w, pr.b.w) + 24.0;
        let lo = min(pr.a.xy, pr.b.xy) - pad;
        let hi = max(pr.a.xy, pr.b.xy) + pad;
        if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
            return 1.0e4;
        }
        let to = uneven_capsule(p, pr.a.xy, pr.b.xy, pr.a.w, pr.b.w);
        return tufted(p, pr, to.x);
    }
    if (kind == PRIM_ELLIP) {
        let d = p - pr.a.xy;
        if (abs(d.x) > pr.a.w || abs(d.y) > pr.a.w) {
            return 1.0e4;
        }
        let q = pr.b.x * d.x * d.x + 2.0 * pr.b.y * d.x * d.y + pr.b.z * d.y * d.y;
        let gx = pr.b.x * d.x + pr.b.y * d.y;
        let gy = pr.b.y * d.x + pr.b.z * d.y;
        let gl = max(length(vec2f(gx, gy)), 1.0e-6);
        if (q > 1.0e-6) {
            let sq = sqrt(q);
            return (q - sq) / gl;
        }
        return -1.0 / sqrt(max(0.5 * (pr.b.x + pr.b.z), 1.0e-6));
    }
    let pad = pr.a.w + 24.0;
    let lo = min(min(pr.a.xy, pr.b.xy), pr.c.xy) - pad;
    let hi = max(max(pr.a.xy, pr.b.xy), pr.c.xy) + pad;
    if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
        return 1.0e4;
    }
    return rounded_triangle(p, pr.a.xy, pr.b.xy, pr.c.xy, pr.a.w);
}

// How near the front of a primitive is; up to `soft` outside of it, how near its edge is.
fn prim_depth(p: vec2f, pr: Prim, soft: f32) -> f32 {
    let tag = u32(pr.c.w + 0.5);
    let kind = (tag >> 4u) & 3u;
    if (kind == PRIM_CAPSULE) {
        let rmax = max(pr.a.w, pr.b.w) + soft + scene.look.y;
        let lo = min(pr.a.xy, pr.b.xy) - rmax;
        let hi = max(pr.a.xy, pr.b.xy) + rmax;
        if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
            return -1.0e5;
        }
        let res = uneven_capsule(p, pr.a.xy, pr.b.xy, pr.a.w, pr.b.w);
        if (tufted(p, pr, res.x) < soft) {
            let c = mix(pr.a, pr.b, res.y);
            var away = length(p - c.xy);
            if (pr.c.x >= 32.0) {
                let ab = pr.b.xy - pr.a.xy;
                let side = abs((p.x - pr.a.x) * ab.y - (p.y - pr.a.y) * ab.x) / max(length(ab), 1.0e-3);
                away = mix(away, side, smoothstep(0.4, 1.0, length(ab) / max(pr.a.w, 0.5)));
            }
            return c.z + sqrt(max(c.w * c.w - away * away, 0.0));
        }
        return -1.0e5;
    }
    if (kind == PRIM_ELLIP) {
        let d = p - pr.a.xy;
        if (abs(d.x) > pr.a.w || abs(d.y) > pr.a.w) {
            return -1.0e5;
        }
        let q = pr.b.x * d.x * d.x + 2.0 * pr.b.y * d.x * d.y + pr.b.z * d.y * d.y;
        // `q` grows twice as fast as the distance relative to the shortest radius.
        if (q < 1.0 + 2.0 * soft * sqrt(max(pr.b.x, pr.b.z))) {
            let b = pr.c.x * d.x + pr.c.y * d.y;
            let dz = (-b + sqrt(max((1.0 - q) * pr.c.z, 0.0))) * pr.b.w;
            return pr.a.z + dz;
        }
        return -1.0e5;
    }
    let r = pr.a.w + soft;
    let lo = min(min(pr.a.xy, pr.b.xy), pr.c.xy) - r;
    let hi = max(max(pr.a.xy, pr.b.xy), pr.c.xy) + r;
    if (p.x < lo.x || p.x > hi.x || p.y < lo.y || p.y > hi.y) {
        return -1.0e5;
    }
    let d = rounded_triangle(p, pr.a.xy, pr.b.xy, pr.c.xy, pr.a.w);
    if (d < soft) {
        // Interpolate 3D triangle plane depth via clamped barycentrics + subtle dome thickness.
        let v0 = pr.b.xy - pr.a.xy;
        let v1 = pr.c.xy - pr.a.xy;
        let v2 = p - pr.a.xy;
        let denom = v0.x * v1.y - v1.x * v0.y;
        var w1 = 0.33;
        var w2 = 0.33;
        if (abs(denom) > 1.0e-3) {
            w1 = clamp((v2.x * v1.y - v1.x * v2.y) / denom, 0.0, 1.0);
            w2 = clamp((v0.x * v2.y - v2.x * v0.y) / denom, 0.0, 1.0);
        }
        let w0 = max(1.0 - w1 - w2, 0.0);
        let sum = max(w0 + w1 + w2, 1.0e-4);
        let zp = (w0 * pr.a.z + w1 * pr.b.z + w2 * pr.c.z) / sum;
        return zp + sqrt(max(-d * 4.5, 0.0));
    }
    return -1.0e5;
}

// The way the front of a primitive faces, and about how round it is there.
fn prim_normal(p: vec2f, pr: Prim) -> vec4f {
    let kind = (u32(pr.c.w + 0.5) >> 4u) & 3u;
    if (kind == PRIM_CAPSULE) {
        let to = uneven_capsule(p, pr.a.xy, pr.b.xy, pr.a.w, pr.b.w);
        let c = mix(pr.a, pr.b, to.y);
        let r = max(c.w, 0.5);
        var out = (p - c.xy) / r;
        out /= max(length(out), 1.0);
        return vec4f(out, sqrt(max(1.0 - dot(out, out), 0.0)), r);
    }
    if (kind == PRIM_ELLIP) {
        let d = p - pr.a.xy;
        let q = pr.b.x * d.x * d.x + 2.0 * pr.b.y * d.x * d.y + pr.b.z * d.y * d.y;
        let dz = (-(pr.c.x * d.x + pr.c.y * d.y) + sqrt(max((1.0 - q) * pr.c.z, 0.0))) * pr.b.w;
        let n = vec3f(
            (pr.b.x + pr.c.x * pr.c.x * pr.b.w) * d.x + (pr.b.y + pr.c.x * pr.c.y * pr.b.w) * d.y + pr.c.x * dz,
            (pr.b.y + pr.c.x * pr.c.y * pr.b.w) * d.x + (pr.b.z + pr.c.y * pr.c.y * pr.b.w) * d.y + pr.c.y * dz,
            pr.c.x * d.x + pr.c.y * d.y + pr.c.z * dz,
        );
        return vec4f(n / max(length(n), 1.0e-6), max(pr.a.w - 14.0, 0.5));
    }
    return vec4f(0.0, 0.0, 1.0, 8.0);
}

// How much of `p` is in the shade: what faces away from the light, what is
// right below the head, and the limbs behind the body.
fn shaded(p: vec2f, unit: f32, count: i32, d_head: f32) -> f32 {
    var sum = vec4f(0.0);
    var total = 0.0;
    var top = -1.0e5;
    var tag = 0u;
    var furry = false;
    var below = 0.0;
    let soft = 0.8 / unit + scene.look.y;
    for (var i = 0; i < count; i++) {
        let pr = scene.prims[i];
        let skull = u32(pr.c.w + 0.5) & (15u | EXTRA);
        if (skull == PART_SKULL && below == 0.0) {
            let away = p - pr.a.xy;
            below = smoothstep(0.5, 0.8, away.y / max(length(away), 1.0e-3));
        }
        let z = prim_depth(p, pr, soft);
        if (z < -1.0e4) {
            continue;
        }
        // The nearest counts most, and those that meet share their shade.
        let w = exp2(clamp(z, -90.0, 90.0) * 0.8);
        sum += prim_normal(p, pr) * w;
        total += w;
        if (z > top) {
            top = z;
            tag = u32(pr.c.w + 0.5);
            furry = pr.c.x > 0.0 && ((tag >> 4u) & 3u) == PRIM_CAPSULE;
        }
    }
    if (total <= 0.0) {
        return 0.0;
    }
    let n = sum / total;
    let blur = 0.7 / (unit * max(n.w, 2.0));
    let lit = dot(normalize(n.xyz + vec3f(0.0, 0.0, 1.0e-4)), vec3f(-0.36, -0.76, 0.54));
    let start = scene.look.z;
    // The light comes down in points between the tufts.
    var tuft = 0.0;
    if (furry) {
        let at = dot(p, vec2f(0.9, -0.43)) / scene.look.w + 0.35 * sin(p.x * 0.21);
        let n = floor(at);
        let f = at - n;
        tuft = select((1.0 - f) / 0.4, f / 0.6, f < 0.6) * (0.45 + 0.55 * fract(sin(n * 78.233) * 43758.547));
    }
    var dark = 1.0 - smoothstep(start - blur, start + blur, lit + tuft * 0.2);
    let part = tag & 15u;
    if (part != PART_SKULL && part != 2u && part != 3u && part != 9u && below > 0.0) {
        // Farther in, the head is behind what is here.
        let thrown = clamp(0.5 - (d_head - (4.4 - tuft * 2.6) * below) * unit, 0.0, 1.0);
        dark = max(dark, thrown * smoothstep(-2.4, -1.0, d_head));
    }
    return max(dark, select(0.0, 1.0, (tag & FAR) != 0u));
}

// How much of `p` the ink lines around the pet's own solids cover.
fn outlines(p: vec2f, unit: f32, count: i32, half_w: f32) -> f32 {
    var ink = 0.0;
    for (var i = 0; i < count; i++) {
        let pr = scene.prims[i];
        let line = (u32(pr.c.w + 0.5) >> 11u) & 31u;
        if (line == 0u) {
            continue;
        }
        let d = prim_sdf(p, pr);
        if (abs(d) * unit > half_w * unit + 0.5) {
            continue;
        }
        let z = prim_depth(p, pr, half_w + 1.0 / unit);
        var alpha = clamp(0.5 + (half_w - abs(d)) * unit, 0.0, 1.0);
        for (var j = 0; j < count; j++) {
            if (j == i) {
                continue;
            }
            let other = scene.prims[j];
            if (((u32(other.c.w + 0.5) >> 11u) & 31u) == line) {
                alpha = min(alpha, clamp(0.5 + (prim_sdf(p, other) + half_w) * unit, 0.0, 1.0));
            } else if (prim_depth(p, other, 0.0) > z + 2.2) {
                alpha = 0.0;
            }
            if (alpha <= 0.0) {
                break;
            }
        }
        ink = max(ink, alpha);
    }
    return ink;
}

fn hq_depth(p: vec2f, exclude_mask: u32, count: i32, soft: f32) -> f32 {
    var best = -1.0e5;
    for (var i = 0; i < count; i++) {
        let pr = scene.prims[i];
        let pid = u32(pr.c.w + 0.5) & 15u;
        if (((1u << pid) & exclude_mask) != 0u) {
            continue;
        }
        best = max(best, prim_depth(p, pr, soft));
    }
    return best;
}

// How much of what is at depth `z` the pet's own solids cover.
fn extra_cover(p: vec2f, z: f32, unit: f32, count: i32) -> f32 {
    var cover = 0.0;
    for (var i = 0; i < count; i++) {
        let pr = scene.prims[i];
        if ((u32(pr.c.w + 0.5) & EXTRA) != 0u && prim_depth(p, pr, 0.6 / unit) > z) {
            cover = max(cover, clamp(0.5 - prim_sdf(p, pr) * unit, 0.0, 1.0));
        }
    }
    return cover;
}

// The color of the fur at `p`: that of what is in front there, smooth at every edge.
fn tint(p: vec2f, unit: f32, count: i32) -> vec3f {
    var dist: array<f32, 16>;
    var depth: array<f32, 16>;
    for (var g = 0; g < 16; g++) {
        dist[g] = 1.0e4;
        depth[g] = -1.0e5;
    }
    for (var i = 0; i < count; i++) {
        let pr = scene.prims[i];
        let g = (u32(pr.c.w + 0.5) >> 6u) & 15u;
        let d = prim_sdf(p, pr);
        dist[g] = min(dist[g], d);
        if (d * unit < 0.6) {
            depth[g] = max(depth[g], prim_depth(p, pr, 0.7 / unit));
        }
    }

    // Where parts melt together nothing covers `p`, and the two nearest share it.
    var near = vec2u(0u, 0u);
    var far = vec2f(1.0e5, 1.0e5);
    for (var g = 0u; g < 16u; g++) {
        if (dist[g] < far.x) {
            near = vec2u(g, near.x);
            far = vec2f(dist[g], far.x);
        } else if (dist[g] < far.y) {
            near.y = g;
            far.y = dist[g];
        }
    }
    var color = mix(scene.tints[near.y].rgb, scene.tints[near.x].rgb, clamp(0.5 + (far.y - far.x) * unit * 0.5, 0.0, 1.0));

    // The three in front, from the back.
    var front = array<u32, 3>(16u, 16u, 16u);
    for (var n = 0; n < 3; n++) {
        var most = -1.0e4;
        for (var g = 0u; g < 16u; g++) {
            if (depth[g] > most && g != front[0] && g != front[1]) {
                most = depth[g];
                front[n] = g;
            }
        }
    }
    for (var n = 2; n >= 0; n--) {
        let g = front[n];
        if (g > 15u) {
            continue;
        }
        var cover = clamp(0.5 - dist[g] * unit, 0.0, 1.0);
        // Where one surface comes out of another, neither is quite in front.
        if (n < 2 && front[n + 1] < 16u) {
            let next = front[n + 1];
            let under = clamp(0.5 - dist[next] * unit, 0.0, 1.0);
            cover *= 1.0 - 0.5 * under * (1.0 - smoothstep(0.0, 0.9, depth[g] - depth[next]));
        }
        color = mix(color, scene.tints[g].rgb, cover);
    }
    return color;
}

// The shadow on the ground and under each paw.
fn ground(p: vec2f) -> f32 {
    var dark = 0.0;
    if (scene.place.z > 0.0 && scene.place.w > 0.0) {
        let g = (p - scene.shadow.xy) / scene.place.zw;
        let gd = length(g);
        if (gd < 1.38) {
            dark = scene.shadow.z * (1.0 - smoothstep(0.45, 1.32, gd));
        }
    }
    let pads = i32(scene.line.w);
    for (var i = 0; i < pads; i++) {
        let g = scene.pads[i];
        let away = length(vec2f(p.x - g.x, (p.y - g.y) / 0.52)) - g.z;
        dark = max(dark, g.w * (1.0 - smoothstep(-3.0, 3.2, away)));
    }
    return dark;
}

fn safe_norm(g: vec2f) -> vec2f {
    let l = length(g);
    return select(vec2f(1.0, 0.0), g / l, l > 1.0e-5);
}

fn nearest(p: vec2f, s: Stroke) -> vec4f {
    let ab = s.b.xy - s.a.xy;
    let long = max(length(ab), 1.0e-3);
    let v = p - s.a.xy;
    let along = dot(v, ab) / long;
    let aside = abs(v.x * ab.y - v.y * ab.x) / long;
    let taper = s.a.w - s.b.w;
    let lean = taper / sqrt(max(long * long - taper * taper, 1.0e-4));
    return mix(s.a, s.b, clamp((along - aside * lean) / long, 0.0, 1.0));
}

// The distance to one half of a LEAF, from `start` on, and the depth there.
fn leaf_half(p: vec2f, s: Stroke, start: f32) -> vec2f {
    let ab = s.b.xyz - s.a.xyz;
    let bend = vec3f(s.more.y, s.b.w, s.more.z);
    var t = start + 0.25;
    for (var i = 0; i < 4; i++) {
        let off = s.a.xy + ab.xy * t + bend.xy * 4.0 * t * (1.0 - t) - p;
        let along = ab.xy + bend.xy * 4.0 * (1.0 - 2.0 * t);
        let steep = dot(along, along);
        let curve = max(steep - 8.0 * dot(off, bend.xy), 0.3 * steep + 1.0e-3);
        t = clamp(t - dot(off, along) / curve, start, start + 0.5);
    }
    let full = 4.0 * t * (1.0 - t);
    let c = s.a.xyz + ab * t + bend * full;
    return vec2f(length(p - c.xy) - s.a.w * sqrt(full), c.z);
}

fn five_points(at: vec2f, r: f32) -> f32 {
    let k1 = vec2f(0.809017, -0.587785);
    let k2 = vec2f(-k1.x, k1.y);
    var p = vec2f(abs(at.x), -at.y);
    p -= 2.0 * max(dot(k1, p), 0.0) * k1;
    p -= 2.0 * max(dot(k2, p), 0.0) * k2;
    p = vec2f(abs(p.x), p.y - r);
    let ba = 0.5 * vec2f(-k1.y, k1.x) - vec2f(0.0, 1.0);
    let h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
    return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}

fn shape(p: vec2f, s: Stroke) -> vec2f {
    if (s.more.x == DISC || s.more.x == RING) {
        let v = p - s.a.xy;
        let det = s.b.x * s.b.w - s.b.y * s.b.z;
        if (abs(det) < 1.0e-3) {
            return vec2f(1.0e5, -1.0e5);
        }
        let q = vec2f(v.x * s.b.w - v.y * s.b.z, v.y * s.b.x - v.x * s.b.y) / det;
        let l = length(q);
        let slope = vec2f(q.x * s.b.w - q.y * s.b.y, q.y * s.b.x - q.x * s.b.z) / (det * max(l, 1.0e-3));
        var sd = (l - 1.0) / max(length(slope), 1.0e-3);
        let z = s.a.z + dot(q, s.more.yz);
        if (s.more.x == RING) {
            return vec2f(abs(sd) - s.a.w, z);
        }
        if (s.a.w > 0.0) {
            // A lid hangs over it: nothing above a line through it shows.
            let steep = floor(s.a.w / 4.0);
            let at = (s.a.w - steep * 4.0 - 1.0) * 3.0 - 3.0;
            let lean = steep / 64.0 - 2.0;
            let up = vec2f(-lean, 1.0);
            let away = vec2f(up.x * s.b.w - up.y * s.b.y, up.y * s.b.x - up.x * s.b.z) / det;
            sd = max(sd, (q.y - lean * q.x - at) / max(length(away), 1.0e-3));
        }
        return vec2f(sd, z);
    }
    if (s.more.x == STAR) {
        return vec2f(five_points(p - s.a.xy, s.a.w), s.a.z);
    }
    if (s.more.x == LEAF) {
        // Seen from the side, a stripe turns back over itself: each half has a
        // nearest point of its own, and the one in front hides the other.
        let one = leaf_half(p, s, 0.0);
        let two = leaf_half(p, s, 0.5);
        if (max(one.x, two.x) < 0.0) {
            return select(one, two, two.y > one.y);
        }
        return select(one, two, two.x < one.x);
    }
    let c = nearest(p, s);
    return vec2f(length(p - c.xy) - c.w, c.z);
}

fn over(under: vec4f, color: vec3f, alpha: f32) -> vec4f {
    let a = clamp(alpha, 0.0, 1.0);
    return vec4f(color * a, a) + under * (1.0 - a);
}

@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let unit = scene.view.x;
    let p = (at.xy - scene.place.xy) / unit;
    let prim_count = i32(scene.view.y);
    let marks = i32(scene.view.z);
    let all = i32(scene.view.w);
    let flags = u32(scene.screen.w + 0.5);
    let extras = (flags & EXTRAS) != 0u;

    var out = vec4f(0.0);

    if (prim_count > 0) {
        var d_grp: array<f32, 12>;
        for (var g = 0u; g < MAX_GROUPS; g++) {
            d_grp[g] = 1.0e4;
        }

        // Accumulate continuous SDF primitives into data-driven anatomical groups.
        for (var i = 0; i < prim_count; i++) {
            let pr = scene.prims[i];
            let d = prim_sdf(p, pr);
            if (d > 80.0) {
                continue;
            }
            let pid = min(u32(pr.c.w + 0.5) & 15u, MAX_GROUPS - 1u);
            d_grp[pid] = smin(d_grp[pid], d, scene.group_blend[pid].x);
        }

        // Compute hardware 2x2 quad gradients in uniform control flow for all groups needing creases.
        var grads: array<vec2f, 12>;
        for (var g = 0u; g < MAX_GROUPS; g++) {
            if (scene.group_crease[g].x > 0.005) {
                let dg = d_grp[g];
                grads[g] = vec2f(dpdx(dg), dpdy(dg));
            } else {
                grads[g] = vec2f(1.0, 0.0);
            }
        }

        let d_body = d_grp[PART_BODY];
        let d_skull = d_grp[PART_SKULL];

        // Sharp-tip preservation for sticker outline (ears, horns, beaks, etc.).
        let d_tip = min(length(p - scene.ears.xy), length(p - scene.ears.zw));
        let tip_soft = smoothstep(4.0, 13.0, d_tip);
        let bonus = 2.6 * tip_soft;

        // First fuse head-attached subgroups (e.g. ears/horns) into the skull group.
        var d_head_att = 1.0e4;
        var att_k = 0.0;
        var att_bonus = 0.0;
        for (var g = 2u; g < MAX_GROUPS; g++) {
            let gb = scene.group_blend[g];
            let gf = u32(gb.w + 0.5);
            if ((gf & (GRP_ACTIVE | GRP_HEAD_ATTACHED)) == (GRP_ACTIVE | GRP_HEAD_ATTACHED)) {
                d_head_att = min(d_head_att, d_grp[g]);
                att_k = max(att_k, gb.y);
                att_bonus = max(att_bonus, gb.z);
            }
        }
        let d_he = smin(d_skull, d_head_att, att_k);
        let d_he_out = smin(d_skull, d_head_att, att_k + bonus * att_bonus);

        // Fuse skull + head attachments into body, then all remaining active body-level groups.
        let g_skull_b = scene.group_blend[PART_SKULL];
        var d_fur = d_body;
        var d_out = d_body;
        if ((u32(g_skull_b.w + 0.5) & GRP_ACTIVE) != 0u) {
            d_fur = smin(d_fur, d_he, g_skull_b.y);
            d_out = smin(d_out, d_he_out, g_skull_b.y + bonus * g_skull_b.z);
        }
        for (var g = 2u; g < MAX_GROUPS; g++) {
            let gb = scene.group_blend[g];
            let gf = u32(gb.w + 0.5);
            if ((gf & GRP_ACTIVE) != 0u && (gf & GRP_HEAD_ATTACHED) == 0u) {
                d_fur = smin(d_fur, d_grp[g], gb.y);
                d_out = smin(d_out, d_grp[g], gb.y + bonus * gb.z);
            }
        }

        let ink = scene.look.x;

        // Soft elliptical ground shadow + paw contact shadows.
        out.a = ground(p);

        // Soft drop halo + crisp #F6F6F3 die-cut sticker outline.
        let rim = scene.fur.w;
        out = over(out, vec3f(0.0), 0.09 * min(rim, 1.0) * (1.0 - smoothstep(rim + 0.5, rim + 6.4, d_out)));
        out = over(out, STICKER_COLOR, clamp(0.5 - (d_out - rim) * unit, 0.0, 1.0));

        if (ink > 0.0) {
            out = over(out, scene.line.rgb, clamp(0.5 - (d_fur - ink) * unit, 0.0, 1.0));
        }

        // Flat cel-shaded fur + curved leaf stripes + crisp sparse interior creases + eyes!
        let inside = clamp(0.5 - d_fur * unit, 0.0, 1.0);
        if (inside > 0.0) {
            var color = scene.fur.rgb;
            if ((flags & TINTED) != 0u) {
                color = tint(p, unit, prim_count);
            }

            // Curved pointed LEAF tabby stripes and painted marks (first pass under creases & eyes).
            for (var i = 0; i < marks; i++) {
                let s = scene.strokes[i];
                let mask = u32(s.more.w + 0.5);
                if (s.more.x == LEAF || mask >= ON_SKULL) {
                    let to = shape(p, s);
                    if (to.x * unit < 0.6) {
                        let occl = hq_depth(p, mask, prim_count, 0.0);
                        if (to.y + 1.8 > occl) {
                            var alpha = clamp(0.5 - to.x * unit, 0.0, 1.0) * s.color.a;
                            if ((mask & ON_SKULL) != 0u) {
                                alpha *= clamp(0.5 - d_skull * unit, 0.0, 1.0);
                            } else if ((mask & ON_BODY) != 0u) {
                                alpha *= clamp(0.5 - d_body * unit, 0.0, 1.0);
                            }
                            if (extras) {
                                alpha *= 1.0 - extra_cover(p, to.y + 1.8, unit, prim_count);
                            }
                            color = mix(color, s.color.rgb, alpha);
                        }
                    }
                }
            }

            if (scene.shade.w > 0.5) {
                color *= mix(vec3f(1.0), scene.shade.rgb, shaded(p, unit, prim_count, d_he));
            }

            // Data-driven interior depth-discontinuity creases across all active groups.
            // Without an ink line around the pet these would end in nothing at its edge.
            let inner_mask = select(smoothstep(0.9, 2.7, -d_fur), 1.0, ink > 0.0);
            if (inner_mask > 0.02) {
                let stroke_half = select(0.66, ink * 0.8, ink > 0.0);
                for (var g = 0u; g < MAX_GROUPS; g++) {
                    let gc = scene.group_crease[g];
                    if (gc.x <= 0.005) {
                        continue;
                    }
                    let dg = d_grp[g];
                    if (abs(dg) >= stroke_half + 1.0) {
                        continue;
                    }
                    let gf = u32(scene.group_blend[g].w + 0.5);
                    if ((gf & GRP_OUTSIDE_SKULL) != 0u && d_skull <= -1.5) {
                        continue;
                    }
                    var tip_fade = 1.0;
                    if ((gf & GRP_TIP0_FADE) != 0u) {
                        tip_fade = smoothstep(5.0, 13.0, length(p - scene.ears.xy));
                    } else if ((gf & GRP_TIP1_FADE) != 0u) {
                        tip_fade = smoothstep(5.0, 13.0, length(p - scene.ears.zw));
                    }
                    if (tip_fade <= 0.02) {
                        continue;
                    }
                    let n = safe_norm(grads[g]);
                    let bit = 1u << g;
                    let z_self = hq_depth(p - n * 0.5, ~bit, prim_count, scene.look.y);
                    let other_mask = u32(gc.w + 0.5);
                    let z_other = hq_depth(p + n * 0.8, other_mask, prim_count, 0.0);
                    let step = smoothstep(gc.y, gc.z, z_self - z_other);
                    if (step > 0.05 && z_other > -1.0e4) {
                        let la = clamp(0.5 + (stroke_half - abs(dg)) * unit, 0.0, 1.0);
                        color = mix(color, scene.line.rgb, la * step * tip_fade * inner_mask * gc.x);
                    }
                }
            }

            if (extras) {
                let half_w = select(0.6, ink * 0.8, ink > 0.0);
                color = mix(color, scene.line.rgb, outlines(p, unit, prim_count, half_w));
            }

            // Eyes, pupils, catchlights, mouth, fangs, and loading spinner.
            for (var i = 0; i < marks; i++) {
                let s = scene.strokes[i];
                let mask = u32(s.more.w + 0.5);
                if (s.more.x != LEAF && mask < ON_SKULL) {
                    let to = shape(p, s);
                    if (to.x * unit < 0.6) {
                        var visible = true;
                        if (mask != 0u) {
                            let occl = hq_depth(p, mask, prim_count, 0.0);
                            visible = to.y + 1.6 > occl;
                        }
                        if (visible) {
                            var alpha = clamp(0.5 - to.x * unit, 0.0, 1.0) * s.color.a;
                            if (extras) {
                                alpha *= 1.0 - extra_cover(p, to.y + 1.6, unit, prim_count);
                            }
                            color = mix(color, s.color.rgb, alpha);
                        }
                    }
                }
            }

            if (ink > 0.0) {
                color = mix(color, scene.line.rgb, clamp(0.5 + (d_fur + ink) * unit, 0.0, 1.0));
            }
            out = over(out, color, inside);
        }
    }

    // Screen-space effects (or standalone cursor dot).
    for (var i = marks; i < all; i++) {
        let s = scene.strokes[i];
        out = over(out, s.color.rgb, clamp(0.5 - shape(p, s).x * unit, 0.0, 1.0) * s.color.a);
    }
    return out;
}
