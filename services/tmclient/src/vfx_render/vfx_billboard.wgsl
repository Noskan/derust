// Unified 3D VFX Billboard, Sword-Swing Ribbon & Effect-Mesh Pipeline (`vfx_billboard.wgsl`).
//
// Replaces Direct3D9 fixed-function `FVF 322` (`RDLVERTEX`: `pos: vec3<f32>`, `diffuse: u32`,
// `uv: vec2<f32>`) draws across `TMEffectBillBoard1..3`, `TMEffectSWSwing`, `TMArrow`,
// `TMEffectMesh*`, `TMEffectCharge`, `TMEffectStart`, `TMEffectLevelUp`, particle emitters,
// and all 24 visual skills:
//   - Transforms 3D vertex positions by `model` and left-handed `[0, 1]` `view_proj`.
//   - Unpacks saturating `0xAARRGGBB` (`dwA | dwR | dwG | dwB`) vertex colors directly on GPU,
//     preserving `TMEffectCharge` scaled `dwA` alpha (`Bug #3` fix).
//   - Samples `EffectTextureList.bin` Stage-0 texture uniformly prior to optional black
//     color-key (`0xFF000000`) and alpha-threshold discard.
//   - Applies `D3DFOG_LINEAR` distance fog fading toward `vec3<f32>(0.0)` in additive
//     `EF_BRIGHT` (`blend_mode == 1u`) so distant spells never white-out fog, and toward
//     `fog_rgb` in translucent `EF_DEFAULT` (`blend_mode == 0u`).

struct VfxUniforms {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    tint_rgba: vec4<f32>,
    // xyz = camera world-space eye position, w = linear fog_start distance.
    camera_pos_fog_start: vec4<f32>,
    // rgb = linear fog color RGB, w = linear fog_end distance.
    fog_rgb_fog_end: vec4<f32>,
    // xy = global UV scroll offset, z = alpha discard cutoff, w = black color-key threshold.
    uv_scroll_alpha_key: vec4<f32>,
    // x = flags bitmask (bit0=fog, bit1=alpha_discard, bit2=black_color_key, bit3=select_tex_alpha),
    // y = blend_mode (0u = AlphaDefault / EF_DEFAULT, 1u = AdditiveBright / EF_BRIGHT).
    flags_vec: vec4<u32>,
};

@group(0) @binding(0)
var<uniform> u_vfx: VfxUniforms;

@group(1) @binding(0)
var effect_tex: texture_2d<f32>;
@group(1) @binding(1)
var effect_samp: sampler;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) color_argb: u32,
    @location(2) uv: vec2<f32>,
    @location(3) uv_delta: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color_rgba: vec4<f32>,
};

// Unpacks Direct3D9 `0xAARRGGBB` (`dwA | dwR | dwG | dwB`) into clamped `[r, g, b, a]`.
fn unpack_argb_saturating(argb: u32) -> vec4<f32> {
    let inv = 1.0 / 255.0;
    let dw_a = f32((argb >> 24u) & 0xFFu) * inv;
    let dw_r = f32((argb >> 16u) & 0xFFu) * inv;
    let dw_g = f32((argb >> 8u) & 0xFFu) * inv;
    let dw_b = f32(argb & 0xFFu) * inv;
    return clamp(vec4<f32>(dw_r, dw_g, dw_b, dw_a), vec4<f32>(0.0), vec4<f32>(1.0));
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let world4 = u_vfx.model * vec4<f32>(in.pos, 1.0);
    let unpacked = unpack_argb_saturating(in.color_argb);
    let flags = u_vfx.flags_vec.x;
    let tint = clamp(u_vfx.tint_rgba, vec4<f32>(0.0), vec4<f32>(2.0));
    let v_alpha = select(unpacked.a * tint.a, tint.a, (flags & 8u) != 0u);

    var out: VertexOut;
    out.clip_pos = u_vfx.view_proj * world4;
    out.world_pos = world4.xyz;
    out.uv = in.uv + in.uv_delta + u_vfx.uv_scroll_alpha_key.xy;
    out.color_rgba = vec4<f32>(clamp(unpacked.rgb * tint.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(v_alpha, 0.0, 1.0));
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Sample texture in uniform control flow before any conditional discard.
    let texel = textureSample(effect_tex, effect_samp, in.uv);
    let flags = u_vfx.flags_vec.x;
    let blend_mode = u_vfx.flags_vec.y;

    var tex_alpha = texel.a;
    if (flags & 4u) != 0u {
        let max_ch = max(texel.r, max(texel.g, texel.b));
        if max_ch <= u_vfx.uv_scroll_alpha_key.w {
            tex_alpha = 0.0;
        }
    }

    var rgb = clamp(texel.rgb * in.color_rgba.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let alpha = clamp(tex_alpha * in.color_rgba.a, 0.0, 1.0);

    if (flags & 2u) != 0u && alpha <= u_vfx.uv_scroll_alpha_key.z {
        discard;
    }

    if (flags & 1u) != 0u {
        let fog_start = u_vfx.camera_pos_fog_start.w;
        let fog_end = u_vfx.fog_rgb_fog_end.w;
        let dist = distance(in.world_pos, u_vfx.camera_pos_fog_start.xyz);
        let fog_factor = clamp((fog_end - dist) / max(fog_end - fog_start, 0.001), 0.0, 1.0);
        let fog_target = select(u_vfx.fog_rgb_fog_end.rgb, vec3<f32>(0.0), blend_mode == 1u);
        rgb = mix(fog_target, rgb, fog_factor);
    }

    return vec4<f32>(rgb, alpha);
}
