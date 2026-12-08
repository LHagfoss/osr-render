// Finished RGBA frame -> NV12 (BT.709, limited range), packed into u32s:
// a w*h Y plane, then a w*(h/2) plane of interleaved U,V at half resolution.
// One invocation converts a 4x2 pixel block: two Y words and one UV word.
// The `[edit]` transition (zoom about the centre, flash to white, fade to
// black) is applied while sampling, so the CPU never touches the frame.

struct Params {
    width: u32,
    height: u32,
    zoom: f32,
    flash: f32,
    black: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<storage, read_write> outbuf: array<u32>;
@group(0) @binding(3) var<uniform> p: Params;

fn pixel(x: u32, y: u32) -> vec3<f32> {
    var c: vec3<f32>;
    if p.zoom > 1.0005 {
        let size = vec2<f32>(f32(p.width), f32(p.height));
        let centre = size * 0.5;
        let at = centre + (vec2<f32>(f32(x), f32(y)) + 0.5 - centre) / p.zoom;
        c = textureSampleLevel(src, samp, at / size, 0.0).rgb;
    } else {
        c = textureLoad(src, vec2<i32>(i32(x), i32(y)), 0).rgb;
    }
    return (c + (1.0 - c) * p.flash) * (1.0 - p.black);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn byte(v: f32) -> u32 {
    return u32(clamp(round(v), 0.0, 255.0));
}

fn y8(c: vec3<f32>) -> u32 {
    return byte(16.0 + 219.0 * luma(c));
}

// U | V << 8 for the average colour of a 2x2 square.
fn uv8(c: vec3<f32>) -> u32 {
    let l = luma(c);
    let u = 128.0 + 224.0 * (c.b - l) / 1.8556;
    let v = 128.0 + 224.0 * (c.r - l) / 1.5748;
    return byte(u) | (byte(v) << 8u);
}

@compute @workgroup_size(16, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x * 4u;
    let y = id.y * 2u;
    if x >= p.width || y >= p.height {
        return;
    }
    var top: array<vec3<f32>, 4>;
    var bot: array<vec3<f32>, 4>;
    var ytop = 0u;
    var ybot = 0u;
    for (var i = 0u; i < 4u; i++) {
        top[i] = pixel(x + i, y);
        bot[i] = pixel(x + i, y + 1u);
        ytop |= y8(top[i]) << (8u * i);
        ybot |= y8(bot[i]) << (8u * i);
    }
    let w4 = p.width / 4u;
    outbuf[y * w4 + id.x] = ytop;
    outbuf[(y + 1u) * w4 + id.x] = ybot;
    let c0 = (top[0] + top[1] + bot[0] + bot[1]) * 0.25;
    let c1 = (top[2] + top[3] + bot[2] + bot[3]) * 0.25;
    outbuf[p.height * w4 + id.y * w4 + id.x] = uv8(c0) | (uv8(c1) << 16u);
}
