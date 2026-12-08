struct Globals {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var layer: texture_2d<f32>;
@group(0) @binding(4) var background: texture_2d<f32>;
@group(0) @binding(5) var skin: texture_2d<f32>;
@group(0) @binding(6) var overlay: texture_2d<f32>;

const GLYPH_COLUMNS: f32 = 16.0;
const GLYPH_ROWS: f32 = 6.0;
// Must match atlas.rs: CELL and SPREAD.
const GLYPH_CELL: f32 = 128.0;
const GLYPH_SPREAD: f32 = 6.0;

struct Inst {
    @location(0) center: vec2<f32>,
    @location(1) half: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) kind: u32,
    @location(5) rot: f32,
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) half: vec2<f32>,
    @location(2) @interpolate(flat) kind: u32,
    @location(3) color: vec4<f32>,
    @location(4) params: vec4<f32>,
};

const RECT: u32 = 0u;
const CIRCLE: u32 = 1u;
const APPROACH: u32 = 2u;
const CURSOR: u32 = 3u;
const TRAIL: u32 = 4u;
const SLIDER_BALL: u32 = 7u;
const SPINNER: u32 = 8u;
const GLYPH: u32 = 9u;
const COMPOSITE: u32 = 10u;
const REVERSE: u32 = 11u;
const BACKGROUND: u32 = 12u;
const SLIDER_BODY: u32 = 13u;
const TEXTURE: u32 = 14u;
const SHAPE: u32 = 15u;
const OVERLAY: u32 = 16u;
const SECTOR: u32 = 17u;

@vertex
fn vs(@builtin(vertex_index) vi: u32, inst: Inst) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u) * 2.0 - 1.0, f32((vi >> 1u) & 1u) * 2.0 - 1.0);
    var ext = inst.half + 2.0;
    if inst.kind == SLIDER_BALL {
        ext = inst.half * 2.5 + 2.0;
    } else if inst.kind == CURSOR {
        ext = inst.half * 1.6 + 2.0;
    } else if inst.kind == GLYPH || inst.kind == COMPOSITE || inst.kind == TEXTURE || inst.kind == OVERLAY {
        ext = inst.half;
    } else if inst.kind == BACKGROUND {
        ext = g.size;
    }
    let local = corner * ext;
    let cs = vec2<f32>(cos(inst.rot), sin(inst.rot));
    var px = inst.center + vec2<f32>(local.x * cs.x - local.y * cs.y, local.x * cs.y + local.y * cs.x);
    if inst.kind == BACKGROUND {
        px = g.size * 0.5 + corner * g.size * 0.5;
    }
    var out: VOut;
    out.pos = vec4<f32>(px.x / g.size.x * 2.0 - 1.0, 1.0 - px.y / g.size.y * 2.0, 0.0, 1.0);
    out.local = local;
    out.half = inst.half;
    out.kind = inst.kind;
    out.color = inst.color;
    out.params = inst.params;
    return out;
}

// Coverage of a disc of radius r at distance d, 1px anti-aliased.
fn disc(d: f32, r: f32) -> f32 {
    return clamp(r - d + 0.5, 0.0, 1.0);
}

fn ring(d: f32, r: f32, thickness: f32) -> f32 {
    return clamp(thickness * 0.5 - abs(d - r) + 0.5, 0.0, 1.0);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let d = length(in.local);
    let r = in.half.x;
    var rgb = in.color.rgb;
    var cov = 0.0;
    switch in.kind {
        case RECT: {
            let q = abs(in.local) - in.half;
            let sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
            cov = clamp(0.5 - sd, 0.0, 1.0);
        }
        case CIRCLE: {
            let border = r * 0.12;
            let inner = mix(in.color.rgb * 0.55, in.color.rgb, 1.0 - d / r);
            let b = smoothstep(r - border - 1.0, r - border, d);
            rgb = mix(inner, vec3<f32>(1.0), b);
            let shadow = clamp((r + 2.0 - d) / 3.0, 0.0, 1.0) * 0.5;
            cov = max(disc(d, r), shadow);
            rgb = rgb * disc(d, r) / max(cov, 1e-4);
        }
        case APPROACH: {
            cov = ring(d, r - in.params.x * 0.05, in.params.x * 0.1);
        }
        case CURSOR: {
            let core = disc(d, r * 0.55);
            let edge = ring(d, r * 0.55, r * 0.18);
            let glow = exp(-pow(max(d - r * 0.5, 0.0) / (r * 0.45), 2.0)) * 0.55;
            rgb = mix(in.color.rgb, vec3<f32>(1.0), max(edge, core * 0.35));
            cov = max(max(core, edge), glow);
        }
        case TRAIL: {
            cov = 1.0 - smoothstep(r * 0.3, r, d);
        }
        case SLIDER_BALL: {
            let ball = disc(d, r * 0.85);
            let follow = ring(d, r * 2.3, 3.0);
            rgb = mix(vec3<f32>(1.0), in.color.rgb, ball);
            cov = max(ball, follow * 0.8);
        }
        case SPINNER: {
            let outer = ring(d, r, 4.0);
            let shrink = ring(d, r * (1.0 - in.params.x) + 6.0, 6.0);
            cov = max(outer * 0.6, shrink);
        }
        case GLYPH: {
            let uv01 = in.local / in.half * 0.5 + 0.5;
            let cell = vec2<f32>(in.params.x % GLYPH_COLUMNS, floor(in.params.x / GLYPH_COLUMNS));
            let uv = (cell + uv01) / vec2<f32>(GLYPH_COLUMNS, GLYPH_ROWS);
            // Signed distance field: 0.5 is the outline. Convert to screen px at
            // the size this glyph is drawn and anti-alias over one pixel.
            let sd = textureSampleLevel(atlas, atlas_sampler, uv, 0.0).r;
            let texel_px = in.half.x * 2.0 / GLYPH_CELL;
            cov = clamp((sd - 0.5) * 2.0 * GLYPH_SPREAD * texel_px + 0.5, 0.0, 1.0);
            // params.yz: vertical clip band in screen px (rolling digits), soft 1px edges.
            if in.params.z > in.params.y {
                cov *= clamp(in.pos.y - in.params.y, 0.0, 1.0) * clamp(in.params.z - in.pos.y, 0.0, 1.0);
            }
        }
        case COMPOSITE: {
            let c = textureLoad(layer, vec2<i32>(in.pos.xy), 0);
            rgb = c.rgb;
            cov = c.a;
        }
        case REVERSE: {
            let dir = in.params.xy;
            let q = vec2<f32>(dot(in.local, dir), dot(in.local, vec2<f32>(-dir.y, dir.x)));
            let tip = vec2<f32>(r * 0.35, 0.0);
            let a = vec2<f32>(-r * 0.3, -r * 0.55);
            let b = vec2<f32>(-r * 0.3, r * 0.55);
            let sd = min(seg(q, a, tip), seg(q, b, tip)) - r * 0.11;
            cov = clamp(0.5 - sd, 0.0, 1.0);
        }
        case TEXTURE: {
            let uv01 = in.local / in.half * 0.5 + 0.5;
            let uv = mix(in.params.xy, in.params.zw, uv01);
            let c = textureSampleLevel(skin, atlas_sampler, uv, 0.0);
            rgb = c.rgb / max(c.a, 1e-4) * in.color.rgb;
            cov = c.a;
        }
        case OVERLAY: {
            let uv01 = in.local / in.half * 0.5 + 0.5;
            let uv = mix(in.params.xy, in.params.zw, uv01);
            let c = textureSampleLevel(overlay, atlas_sampler, uv, 0.0);
            rgb = c.rgb / max(c.a, 1e-4) * in.color.rgb;
            cov = c.a;
        }
        case BACKGROUND: {
            let dims = vec2<f32>(textureDimensions(background));
            let scale = max(g.size.x / dims.x, g.size.y / dims.y);
            // params.xy: parallax shift (px), params.z: zoom so the shift never shows an edge.
            let zoom = max(in.params.z, 1.0);
            let p = (in.pos.xy - g.size * 0.5 - in.params.xy) / zoom + g.size * 0.5;
            let uv = (p - (g.size - dims * scale) * 0.5) / (dims * scale);
            rgb = textureSampleLevel(background, atlas_sampler, uv, 0.0).rgb * in.color.rgb;
            cov = 1.0;
        }
        case SECTOR: {
            let angle = atan2(in.local.x, -in.local.y + 0.00001);
            let turn = fract(angle / 6.2831853 + 1.0);
            let fraction = in.params.x;
            if fraction >= 1.0 || turn <= fraction {
                cov = clamp(0.5 + r - d, 0.0, 1.0);
            }
        }
        case SHAPE: {
            // Rounded rectangle: params.x corner radius, params.y outline width (0 = filled).
            let rad = min(in.params.x, min(in.half.x, in.half.y));
            let q = abs(in.local) - in.half + rad;
            let sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rad;
            cov = clamp(0.5 - sd, 0.0, 1.0);
            if in.params.y > 0.0 {
                cov *= clamp(sd + in.params.y + 0.5, 0.0, 1.0);
            }
            // params.z: vertical fade, +1 darkest at the top, -1 at the bottom
            // (eased, for the soft edge shades).
            if in.params.z != 0.0 {
                let v = clamp(in.local.y / (2.0 * in.half.y) + 0.5, 0.0, 1.0);
                let f = select(v, 1.0 - v, in.params.z > 0.0);
                cov *= f * f;
            }
        }
        default: {}
    }
    return vec4<f32>(rgb, cov * in.color.a);
}

fn seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

struct BodyOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

// Slider body disc as a cone: depth = distance from the path, so with a Less depth test
// every pixel keeps the nearest disc and is shaded from its true distance to the path.
@fragment
fn fs_body(in: VOut) -> BodyOut {
    let d = length(in.local);
    let r = in.half.x;
    if d > r + 0.5 {
        discard;
    }
    // Lazer's LegacySliderBody: shadow, border, then a gradient from the darkened track
    // colour at the edge to the lightened colour at the centre, partly transparent.
    let from_edge = clamp(1.0 - d / r, 0.0, 1.0);
    let shadow = 0.078;
    let border = 0.128;
    let px = 1.0 / r;
    let track = in.color.rgb;
    let outer = track / 1.1;
    // Lazer lightens the centre by 1.5x; 1.25x keeps bright combo colours
    // from washing out over the lighter 9:16 background.
    let inner = min(track * 1.25, vec3<f32>(1.0));
    let g = clamp((from_edge - shadow - border) / (1.0 - shadow - border), 0.0, 1.0);
    var rgb = mix(outer, inner, g);
    var a = mix(0.75, 0.25, g);
    let in_border = smoothstep(shadow - px, shadow + px, from_edge)
        * (1.0 - smoothstep(shadow + border - px, shadow + border + px, from_edge));
    rgb = mix(rgb, in.params.rgb, in_border);
    a = mix(a, 1.0, in_border);
    if from_edge < shadow {
        rgb = vec3<f32>(0.0);
        a = 0.25 * from_edge / shadow;
    }
    var out: BodyOut;
    out.color = vec4<f32>(rgb, a * clamp(r - d + 0.5, 0.0, 1.0));
    out.depth = d / r;
    return out;
}
