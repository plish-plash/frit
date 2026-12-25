// What a quad's texture holds, as in `QuadKind` (render.rs): colors with straight alpha, the coverage of a template's
// parts, or colors premultiplied by their alpha.
const KIND_TEMPLATE: u32 = 1u;
const KIND_PREMULTIPLIED: u32 = 2u;
// Colors with straight alpha, without smoothing between the texels.
const KIND_SHARP: u32 = 3u;
// No texture: a checkerboard of color0 and color1, with the texture coordinates counting its squares.
const KIND_CHECKERBOARD: u32 = 4u;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) rect: vec4i,
    @location(1) uv: vec4f,
    // The color the texture is multiplied by, or for a template, the color of each channel (red to alpha).
    @location(2) color0: vec4f,
    @location(3) color1: vec4f,
    @location(4) color2: vec4f,
    @location(5) color3: vec4f,
    // One of the KIND constants.
    @location(6) kind: u32,
}

struct VertexOutput {
    @invariant @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color0: vec4f,
    @location(2) @interpolate(flat) color1: vec4f,
    @location(3) @interpolate(flat) color2: vec4f,
    @location(4) @interpolate(flat) color3: vec4f,
    @location(5) @interpolate(flat) kind: u32,
    // The mip level to sample a texture that isn't a template at.
    @location(6) @interpolate(flat) level: f32,
}

struct Params {
    screen_resolution: vec2u,
    // Non-zero when the render target stores gamma-encoded values (an integer format that isn't sRGB), so the shader
    // encodes its linear output itself. On sRGB targets the GPU does it.
    encode_srgb: u32,
    _pad: u32,
}

@group(0) @binding(0)
var<uniform> params: Params;

@group(1) @binding(0)
var tex: texture_2d<f32>;

@group(1) @binding(1)
var sam: sampler;

@vertex
fn vs_main(in_vert: VertexInput) -> VertexOutput {
    let corner_position = vec2f(vec2u(
        in_vert.vertex_idx & 1u,
        (in_vert.vertex_idx >> 1u) & 1u,
    ));
    let pos = mix(vec2f(in_vert.rect.xy), vec2f(in_vert.rect.zw), corner_position);
    let uv = mix(in_vert.uv.xy, in_vert.uv.zw, corner_position);

    var out_vert: VertexOutput;
    out_vert.position = vec4f(2.0 * pos / vec2f(params.screen_resolution) - 1.0, 0.0, 1.0);
    out_vert.position.y *= -1.0;
    out_vert.uv = uv;
    out_vert.color0 = in_vert.color0;
    out_vert.color1 = in_vert.color1;
    out_vert.color2 = in_vert.color2;
    out_vert.color3 = in_vert.color3;
    out_vert.kind = in_vert.kind;
    // Quads aren't rotated, so the whole quad has the same texels per pixel. Textures without mip levels are sampled at
    // their only one.
    let texels = abs(in_vert.uv.zw - in_vert.uv.xy) * vec2f(textureDimensions(tex));
    let texels_per_pixel = texels / max(vec2f(in_vert.rect.zw - in_vert.rect.xy), vec2f(1.0));
    out_vert.level = log2(max(max(texels_per_pixel.x, texels_per_pixel.y), 1.0));
    return out_vert;
}

fn linear_to_srgb(linear: vec3f) -> vec3f {
    let low = linear * 12.92;
    let high = 1.055 * pow(linear, vec3f(1.0 / 2.4)) - 0.055;
    return select(high, low, linear <= vec3f(0.0031308));
}

@fragment
fn fs_main(in_frag: VertexOutput) -> @location(0) vec4f {
    var color = in_frag.color0;
    if in_frag.kind == KIND_TEMPLATE {
        // Each channel is how much of one part covers the pixel. The parts don't overlap, so their colors, weighted by
        // coverage and premultiplied by their alpha, add up.
        let coverage = textureSampleLevel(tex, sam, in_frag.uv, 0.0);
        let colors = mat4x4f(in_frag.color0, in_frag.color1, in_frag.color2, in_frag.color3);
        let alphas = vec4f(in_frag.color0.a, in_frag.color1.a, in_frag.color2.a, in_frag.color3.a);
        let weights = coverage * alphas;
        let alpha = dot(weights, vec4f(1.0));
        let premultiplied = (colors * weights).rgb;
        color = vec4f(premultiplied / max(alpha, 1e-6), alpha);
    } else if in_frag.kind == KIND_CHECKERBOARD {
        let square = vec2i(floor(in_frag.uv));
        if ((square.x + square.y) & 1) == 1 {
            color = in_frag.color1;
        }
    } else if in_frag.kind == KIND_SHARP {
        let size = vec2f(textureDimensions(tex));
        let texel = clamp(floor(in_frag.uv * size), vec2f(0.0), size - 1.0);
        color *= textureLoad(tex, vec2i(texel), 0);
    } else if in_frag.uv.x >= -1.0 {
        var texel = textureSampleLevel(tex, sam, in_frag.uv, in_frag.level);
        if in_frag.kind == KIND_PREMULTIPLIED {
            texel = vec4f(texel.rgb / max(texel.a, 1e-6), texel.a);
        }
        color *= texel;
    }
    if params.encode_srgb != 0u {
        color = vec4f(linear_to_srgb(color.rgb), color.a);
    }
    return color;
}
