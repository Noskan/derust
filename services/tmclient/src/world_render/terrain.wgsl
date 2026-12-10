// Multi-Texture `.trn` Terrain Pipeline (`terrain.wgsl` — Direct3D9 `FVF 594` equivalent).
//
// Stage-1 combiner modes (`uniforms.stage1_mode`):
//   0u -> Stage 1 disabled (single-texture dungeon rock & Stage-0 scrolling lava)
//   1u -> Stage 1 modulate (`D3DTOP_MODULATE`: `stage0 * stage1`, open-field `BackTile` detail)
//   2u -> Stage 1 alpha-blend (`mix(stage0, stage1 * lit_color, stage1.a)`, `BackTile` overlay)
//   3u -> Stage 1 additive (`D3DTOP_ADD`: `clamp(stage0 + stage1, 0, 1)`, dungeon water/caustics)

struct TerrainUniforms {
    view_proj: mat4x4<f32>,
    light_dir_weight: vec4<f32>,
    light_color_ambient: vec4<f32>,
    fill_light_dir_intensity: vec4<f32>,
    fog_color_start: vec4<f32>,
    scroll_uv01: vec4<f32>,
    fog_end: f32,
    fog_enabled: u32,
    stage1_mode: u32,
    _pad: u32,
};

@group(0) @binding(0)
var<uniform> uniforms: TerrainUniforms;

@group(1) @binding(0)
var tex_stage0: texture_2d<f32>;
@group(1) @binding(1)
var samp_stage0: sampler;
@group(1) @binding(2)
var tex_stage1: texture_2d<f32>;
@group(1) @binding(3)
var samp_stage1: sampler;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv1: vec2<f32>,
    @location(3) uv2: vec2<f32>,
    @location(4) color_rgba: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv1: vec2<f32>,
    @location(1) uv2: vec2<f32>,
    @location(2) lit_color: vec4<f32>,
    @location(3) view_dist: f32,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let clip_pos = uniforms.view_proj * vec4<f32>(in.pos, 1.0);

    let n_len = length(in.normal);
    let n = select(vec3<f32>(0.0, 1.0, 0.0), in.normal / n_len, n_len > 1e-5);
    let l0_raw = uniforms.light_dir_weight.xyz;
    let l0 = select(vec3<f32>(0.0, 1.0, 0.0), normalize(l0_raw), length(l0_raw) > 1e-5);
    let l1_raw = uniforms.fill_light_dir_intensity.xyz;
    let l1 = select(vec3<f32>(0.0, 0.0, -1.0), normalize(l1_raw), length(l1_raw) > 1e-5);

    let ndotl0 = max(dot(n, l0), 0.0);
    let ndotl1 = max(dot(n, l1), 0.0) * uniforms.fill_light_dir_intensity.w;
    let gouraud = clamp(
        vec3<f32>(uniforms.light_color_ambient.w) + uniforms.light_color_ambient.rgb * (ndotl0 + ndotl1),
        vec3<f32>(0.0),
        vec3<f32>(1.25),
    );
    let lit_factor = mix(vec3<f32>(1.0), gouraud, clamp(uniforms.light_dir_weight.w, 0.0, 1.0));

    var out: VertexOut;
    out.clip_pos = clip_pos;
    out.uv1 = in.uv1;
    out.uv2 = in.uv2;
    out.lit_color = vec4<f32>(in.color_rgba.rgb * lit_factor, in.color_rgba.a);
    out.view_dist = max(clip_pos.w, 0.0);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let uv1 = in.uv1 + uniforms.scroll_uv01.xy;
    let scroll_uv = uniforms.scroll_uv01.zw;
    let uv2 = in.uv2 + scroll_uv;

    // Sample both stages in uniform control flow for valid mipmap derivatives.
    let s0 = textureSample(tex_stage0, samp_stage0, uv1);
    let s1 = textureSample(tex_stage1, samp_stage1, uv2);
    let stage0_rgb = s0.rgb * in.lit_color.rgb;

    var combined_rgb = stage0_rgb;
    switch uniforms.stage1_mode {
        case 1u: {
            combined_rgb = stage0_rgb * s1.rgb;
        }
        case 2u: {
            combined_rgb = mix(stage0_rgb, s1.rgb * in.lit_color.rgb, s1.a);
        }
        case 3u: {
            combined_rgb = clamp(stage0_rgb + s1.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        case 4u: {
            combined_rgb = clamp(stage0_rgb * s1.rgb * 2.0, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        default: {
            combined_rgb = stage0_rgb;
        }
    }

    let fog_start = uniforms.fog_color_start.w;
    let fog_end = uniforms.fog_end;
    let dist = in.view_dist;
    let linear_fog = clamp((fog_end - dist) / max(fog_end - fog_start, 0.001), 0.0, 1.0);
    let fog_factor = select(1.0, linear_fog, uniforms.fog_enabled != 0u);
    let final_rgb = mix(uniforms.fog_color_start.rgb, combined_rgb, fog_factor);
    return vec4<f32>(final_rgb, 1.0);
}
