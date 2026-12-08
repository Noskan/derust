// Unified Static & World-Effect `.msa` Mesh Pipeline (`static_msa.wgsl`).
//
// Unifies Direct3D9 `FVF 530` (`RDVERTEX2`: pos3, normal3, uv1, uv2) and `FVF 322`
// (`RDLVERTEX`: pos3, diffuse, uv1) static world objects, weapon/equipment meshes,
// house roofs/waterfalls, and world-space weather batches:
//   - Per-draw `model` and `view_proj` transforms (`[0, 1]` left-handed clip depth).
//   - GPU uniform `uv_scroll: vec2<f32>` eliminating per-frame CPU `m_pVB->Lock/Unlock`.
//   - Directional Lambertian + ambient lighting (toggleable via `flags & 1u`).
//   - Alpha-test discard (`a0 < alpha_ref`).
//   - Exact Direct3D9 `Legend` / `Sanc` Stage-1 multi-texture combiners (`0u..=7u`):
//       0u = SingleTex               (`c0`)
//       1u = Modulate                (`c0 * c1`)
//       2u = Modulate2x              (`clamp(c0 * c1 * 2.0, 0.0, 1.0)`)
//       3u = Modulate4x              (`clamp(c0 * c1 * 4.0, 0.0, 1.0)`)
//       4u = Add                     (`clamp(c0 + c1, 0.0, 1.0)`)
//       5u = AddSmooth               (`clamp(c0 + c1 * (1.0 - c0), 0.0, 1.0)`)
//       6u = ModulateAlphaAddColor   (`clamp(c0 + a0 * c1, 0.0, 1.0)`)
//       7u = Lerp                    (`mix(c0, c1, clamp(a1, 0.0, 1.0))`)
//   - Linear distance fog (`D3DFOG_LINEAR`, toggleable via `flags & 2u`).

struct MsaDrawUniforms {
    model: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    tint_rgba: vec4<f32>,
    // xyz = normalized directional light vector, w = stage-0 modulation multiplier (1.0 / 2.0 / 4.0).
    light_dir_scale0: vec4<f32>,
    // rgb = directional light RGB, w = minimum ambient scalar floor.
    light_rgb_floor: vec4<f32>,
    // rgb = ambient/emissive RGB offset, w = normalized alpha_ref threshold (0.0 disables discard).
    ambient_rgb_alpha_ref: vec4<f32>,
    // xyz = camera world-space position, w = linear fog_start distance.
    camera_pos_fog_start: vec4<f32>,
    // rgb = linear fog color RGB, w = linear fog_end distance.
    fog_rgb_fog_end: vec4<f32>,
    // Per-draw UV animation delta computed from `c_multi` and `server_time_ms`.
    uv_scroll: vec2<f32>,
    // Stage-1 multi-texture combiner selector (`0u..=7u`).
    combiner_mode: u32,
    // Bit 0: lighting enabled; Bit 1: linear fog enabled; Bits 2..3: UV scroll target (0=uv2, 1=uv1, 2=both).
    flags: u32,
};

@group(0) @binding(0)
var<uniform> draw: MsaDrawUniforms;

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
    @location(0) world_pos: vec3<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) uv2: vec2<f32>,
    @location(3) lit_color: vec4<f32>,
};

fn evaluate_stage1_combiner(
    mode: u32,
    c0: vec3<f32>,
    a0: f32,
    c1: vec3<f32>,
    a1: f32,
) -> vec3<f32> {
    let zero3 = vec3<f32>(0.0);
    let one3 = vec3<f32>(1.0);
    switch mode {
        case 0u: {
            return c0;
        }
        case 1u: {
            return clamp(c0 * c1, zero3, one3);
        }
        case 2u: {
            return clamp(c0 * c1 * 2.0, zero3, one3);
        }
        case 3u: {
            return clamp(c0 * c1 * 4.0, zero3, one3);
        }
        case 4u: {
            return clamp(c0 + c1, zero3, one3);
        }
        case 5u: {
            return clamp(c0 + c1 * (one3 - c0), zero3, one3);
        }
        case 6u: {
            return clamp(c0 + c1 * a0, zero3, one3);
        }
        case 7u: {
            return mix(c0, c1, clamp(a1, 0.0, 1.0));
        }
        default: {
            return c0;
        }
    }
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let world_pos4 = draw.model * vec4<f32>(in.pos, 1.0);
    var base_color = in.color_rgba * draw.tint_rgba;

    if (draw.flags & 1u) != 0u {
        let raw_n = (draw.model * vec4<f32>(in.normal, 0.0)).xyz;
        let n_len = length(raw_n);
        let world_n = select(vec3<f32>(0.0, 1.0, 0.0), raw_n / n_len, n_len > 1e-5);

        let raw_l = draw.light_dir_scale0.xyz;
        let l_len = length(raw_l);
        let light_dir = select(vec3<f32>(0.0, 1.0, 0.0), raw_l / l_len, l_len > 1e-5);

        let ndotl = max(dot(world_n, light_dir), draw.light_rgb_floor.w);
        let shade_rgb = clamp(
            draw.ambient_rgb_alpha_ref.rgb + draw.light_rgb_floor.rgb * ndotl,
            vec3<f32>(0.0),
            vec3<f32>(2.0),
        );
        base_color = vec4<f32>(base_color.rgb * shade_rgb, base_color.a);
    }

    let uv_target = (draw.flags >> 2u) & 3u;
    var uv1 = in.uv1;
    var uv2 = in.uv2;
    if uv_target == 0u {
        uv2 = uv2 + draw.uv_scroll;
    } else if uv_target == 1u {
        uv1 = uv1 + draw.uv_scroll;
    } else {
        uv1 = uv1 + draw.uv_scroll;
        uv2 = uv2 + draw.uv_scroll;
    }

    var out: VertexOut;
    out.clip_pos = draw.view_proj * world_pos4;
    out.world_pos = world_pos4.xyz;
    out.uv1 = uv1;
    out.uv2 = uv2;
    out.lit_color = base_color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Sample both stages before alpha-test discard to maintain uniform derivative control flow.
    let s0 = textureSample(tex_stage0, samp_stage0, in.uv1);
    let s1 = textureSample(tex_stage1, samp_stage1, in.uv2);

    let stage0_scale = max(draw.light_dir_scale0.w, 0.0);
    let c0 = clamp(s0.rgb * in.lit_color.rgb * stage0_scale, vec3<f32>(0.0), vec3<f32>(1.0));
    let a0 = clamp(s0.a * in.lit_color.a, 0.0, 1.0);

    if a0 < draw.ambient_rgb_alpha_ref.w {
        discard;
    }

    var rgb = evaluate_stage1_combiner(draw.combiner_mode, c0, a0, s1.rgb, s1.a);

    if (draw.flags & 2u) != 0u {
        let fog_start = draw.camera_pos_fog_start.w;
        let fog_end = draw.fog_rgb_fog_end.w;
        let dist = distance(in.world_pos, draw.camera_pos_fog_start.xyz);
        let fog_factor = clamp((fog_end - dist) / max(fog_end - fog_start, 0.001), 0.0, 1.0);
        rgb = mix(draw.fog_rgb_fog_end.rgb, rgb, fog_factor);
    }

    return vec4<f32>(rgb, a0);
}
