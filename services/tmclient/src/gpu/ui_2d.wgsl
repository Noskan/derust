// 2D UI, Sprite, Dual-Texture Mask, Progress Fan & R8Unorm Font Pipeline (`ui_2d.wgsl`).
//
// Modes:
//   0u -> Solid untextured vertex color (`RenderRectNoTex` / `RenderRectProgress2`)
//   1u -> Single-texture modulated (`FVF 324`: `tex0(uv1) * color_rgba`)
//   2u -> Dual-texture mask (`FVF 580`: `tex0(uv1) * tex1(uv2) * color_rgba`,
//         fixing the legacy `RenderDevice_Rect.cpp:426,506,586` wrong-buffer stride bug!)
//   3u -> `R8Unorm` CP1252 font coverage glyph (`vec4(color.rgb, color.a * tex0(uv1).r)`)

struct ScreenUniform2D {
    viewport_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> screen: ScreenUniform2D;

@group(1) @binding(0)
var tex_primary: texture_2d<f32>;
@group(1) @binding(1)
var samp_primary: sampler;
@group(1) @binding(2)
var tex_secondary: texture_2d<f32>;
@group(1) @binding(3)
var samp_secondary: sampler;

struct VertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) uv2: vec2<f32>,
    @location(3) color_rgba: vec4<f32>,
    @location(4) mode: u32,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv1: vec2<f32>,
    @location(1) uv2: vec2<f32>,
    @location(2) color_rgba: vec4<f32>,
    @location(3) @interpolate(flat) mode: u32,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let safe_vp = max(screen.viewport_size, vec2<f32>(1.0, 1.0));
    let ndc_x = (in.pos.x / safe_vp.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / safe_vp.y) * 2.0;

    var out: VertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv1 = in.uv1;
    out.uv2 = in.uv2;
    out.color_rgba = in.color_rgba;
    out.mode = in.mode;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Sample outside flat-mode branching to preserve WGSL uniform control flow for derivatives.
    let s0 = textureSample(tex_primary, samp_primary, in.uv1);
    let s1 = textureSample(tex_secondary, samp_secondary, in.uv2);

    switch in.mode {
        case 0u: {
            return in.color_rgba;
        }
        case 1u: {
            return s0 * in.color_rgba;
        }
        case 2u: {
            return s0 * s1 * in.color_rgba;
        }
        case 3u: {
            return vec4<f32>(in.color_rgba.rgb, in.color_rgba.a * s0.r);
        }
        default: {
            return in.color_rgba;
        }
    }
}
