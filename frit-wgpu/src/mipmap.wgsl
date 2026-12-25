// Draws a mip level from the one above it: each texel is the average of the texels it covers, whole or in part, so
// that levels of odd sizes don't shift the image. Alpha is straight, so colors are weighted by it.

@group(0) @binding(0)
var source: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    // A triangle that covers the target.
    return vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let size = textureDimensions(source);
    let ratio = vec2f(size) / vec2f(max(size / 2u, vec2u(1u)));
    let start = floor(position.xy) * ratio;
    let end = min(start + ratio, vec2f(size));
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var y = u32(start.y); f32(y) < end.y; y++) {
        for (var x = u32(start.x); f32(x) < end.x; x++) {
            let texel = vec2f(f32(x), f32(y));
            let covered = min(end, texel + 1.0) - max(start, texel);
            let weight = covered.x * covered.y;
            let color = textureLoad(source, vec2u(x, y), 0);
            sum += vec4f(color.rgb * color.a, color.a) * weight;
            total += weight;
        }
    }
    return vec4f(sum.rgb / max(sum.a, 1e-6), sum.a / total);
}
