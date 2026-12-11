// Unified WYD `.msh` skeletal skinning shader (`skinned_msh.wgsl`).
//
// Collapses all 8 legacy Direct3D9 `skinmesh1..8.bin` vertex shaders (1..4 bone influences
// x standard vs `BoneAniIndex == 61` 1.4x fog range), `CMesh::RenderMesh` Stage-0 / Stage-1
// `sLegend`/`sSanc` multi-texture sheen combiners, and mouse-over silhouette/edge highlight
// rendering into one deterministic WGSL module.

struct SkinSceneUniform {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    // xyz = normalized world directional light vector, w = sheen scroll progress in [0, 1)
    light_dir: vec4<f32>,
    // rgb = linear fog color, a = unused
    fog_color: vec4<f32>,
    // x = fog_start, y = fog_end, z = fog_enabled (1.0 = on), w = alpha_test_cutoff
    fog_params: vec4<f32>,
};

struct SkinDrawUniform {
    bones: array<mat4x4<f32>, 40>,
    mat_diffuse: vec4<f32>,
    mat_amb_emissive: vec4<f32>,
    edge_color: vec4<f32>,
    // x = edge_extrude along skinned normal, yzw = world-space highlight shift
    edge_params: vec4<f32>,
    // x = bone_ani_index, y = stage0_color_op, z = stage1_color_op,
    // w = bitflags (1u = edge pass, 2u = disable alpha test, 4u = stage1 uses uv0)
    flags: vec4<u32>,
};

@group(0) @binding(0)
var<uniform> scene: SkinSceneUniform;

@group(1) @binding(0)
var<uniform> draw: SkinDrawUniform;

@group(2) @binding(0)
var primary_tex: texture_2d<f32>;
@group(2) @binding(1)
var primary_sampler: sampler;
@group(2) @binding(2)
var sheen_tex: texture_2d<f32>;
@group(2) @binding(3)
var sheen_sampler: sampler;

struct VertexInput {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) lit_color: vec4<f32>,
    @location(3) fog_factor: f32,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let w0 = in.weights.x;
    let w1 = in.weights.y;
    let w2 = in.weights.z;
    let w3 = max(0.0, 1.0 - w0 - w1 - w2);

    let j0 = min(in.joints.x, 39u);
    let j1 = min(in.joints.y, 39u);
    let j2 = min(in.joints.z, 39u);
    let j3 = min(in.joints.w, 39u);

    let p = vec4<f32>(in.pos, 1.0);
    let n = vec4<f32>(in.normal, 0.0);

    var world_pos = (draw.bones[j0] * p).xyz * w0;
    var world_nrm = (draw.bones[j0] * n).xyz * w0;

    if (w1 > 0.0) {
        world_pos = world_pos + (draw.bones[j1] * p).xyz * w1;
        world_nrm = world_nrm + (draw.bones[j1] * n).xyz * w1;
    }
    if (w2 > 0.0) {
        world_pos = world_pos + (draw.bones[j2] * p).xyz * w2;
        world_nrm = world_nrm + (draw.bones[j2] * n).xyz * w2;
    }
    if (w3 > 0.0) {
        world_pos = world_pos + (draw.bones[j3] * p).xyz * w3;
        world_nrm = world_nrm + (draw.bones[j3] * n).xyz * w3;
    }

    let nrm_len = length(world_nrm);
    let unit_world_nrm = select(vec3<f32>(0.0, 1.0, 0.0), world_nrm / nrm_len, nrm_len > 1e-6);

    let is_edge_pass = (draw.flags.w & 1u) != 0u;
    if (is_edge_pass) {
        world_pos = world_pos + unit_world_nrm * draw.edge_params.x + draw.edge_params.yzw;
    }

    let view_pos = scene.view * vec4<f32>(world_pos, 1.0);
    let view_nrm_raw = (scene.view * vec4<f32>(unit_world_nrm, 0.0)).xyz;
    let vn_len = length(view_nrm_raw);
    let unit_view_nrm = select(vec3<f32>(0.0, 1.0, 0.0), view_nrm_raw / vn_len, vn_len > 1e-6);

    var out: VertexOutput;
    out.clip_pos = scene.proj * view_pos;
    out.uv0 = in.uv;

    let sheen_prog = scene.light_dir.w;
    let stage1_uses_uv0 = (draw.flags.w & 4u) != 0u;
    out.uv1 = select(
        vec2<f32>(unit_view_nrm.x + sheen_prog, view_pos.y + sheen_prog),
        in.uv,
        stage1_uses_uv0,
    );

    // `skinmesh5..8.bin` (`BoneAniIndex == 61`, falling leaves): unlit sum + 1.4x fog range.
    let is_bone_61 = draw.flags.x == 61u;
    let ndotl = max(dot(unit_world_nrm, scene.light_dir.xyz), 0.0);
    out.lit_color = select(
        min(draw.mat_diffuse * ndotl + draw.mat_amb_emissive, vec4<f32>(1.0)),
        min(draw.mat_amb_emissive + draw.mat_diffuse, vec4<f32>(1.0)),
        is_bone_61,
    );

    let fog_end_scale = select(1.0, 1.4, is_bone_61);
    let eff_fog_end = scene.fog_params.y * fog_end_scale;
    let fog_span = max(eff_fog_end - scene.fog_params.x, 0.01);
    out.fog_factor = clamp((eff_fog_end - view_pos.z) / fog_span, 0.0, 1.0);
    return out;
}

fn eval_stage0_color(op: u32, tex0: vec3<f32>, lit: vec3<f32>) -> vec3<f32> {
    switch (op) {
        // D3DTOP_SELECTARG1 (2)
        case 2u: {
            return tex0;
        }
        // D3DTOP_MODULATE2X (5)
        case 5u: {
            return clamp(tex0 * lit * 2.0, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_MODULATE4X (6)
        case 6u: {
            return clamp(tex0 * lit * 4.0, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_DOTPRODUCT3 (24) with legacy dye factor 0xFFFF8C78
        case 24u: {
            let tf = vec3<f32>(1.0, 140.0 / 255.0, 120.0 / 255.0);
            let d = clamp(dot((tex0 - 0.5) * 2.0, (tf - 0.5) * 2.0), 0.0, 1.0);
            return vec3<f32>(d);
        }
        // D3DTOP_LERP (26)
        case 26u: {
            return mix(lit, tex0, 0.5);
        }
        // Default: D3DTOP_MODULATE (4)
        default: {
            return tex0 * lit;
        }
    }
}

fn eval_stage1_color(op: u32, stage0_rgb: vec3<f32>, stage0_a: f32, tex1: vec4<f32>) -> vec3<f32> {
    switch (op) {
        // D3DTOP_DISABLE (1)
        case 1u: {
            return stage0_rgb;
        }
        // D3DTOP_SELECTARG1 (2)
        case 2u: {
            return tex1.rgb;
        }
        // D3DTOP_MODULATE (4)
        case 4u: {
            return stage0_rgb * tex1.rgb;
        }
        // D3DTOP_MODULATE2X (5)
        case 5u: {
            return clamp(stage0_rgb * tex1.rgb * 2.0, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_MODULATE4X (6)
        case 6u: {
            return clamp(stage0_rgb * tex1.rgb * 4.0, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_ADD (7)
        case 7u: {
            return clamp(stage0_rgb + tex1.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_ADDSIGNED (8)
        case 8u: {
            return clamp(stage0_rgb + tex1.rgb - vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_ADDSMOOTH (11): c0 + c1 * (1 - c0)
        case 11u: {
            return clamp(stage0_rgb + tex1.rgb * (vec3<f32>(1.0) - stage0_rgb), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_MODULATEALPHA_ADDCOLOR (18): current.rgb + current.a * tex1.rgb
        case 18u: {
            return clamp(stage0_rgb + tex1.rgb * stage0_a, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        // D3DTOP_LERP (26)
        case 26u: {
            return mix(stage0_rgb, tex1.rgb, tex1.a);
        }
        default: {
            return stage0_rgb;
        }
    }
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex0 = textureSample(primary_tex, primary_sampler, in.uv0);
    let tex1 = textureSample(sheen_tex, sheen_sampler, in.uv1);

    let alpha_test_disabled = (draw.flags.w & 2u) != 0u;
    if (!alpha_test_disabled && tex0.a < scene.fog_params.w) {
        discard;
    }

    let is_edge_pass = (draw.flags.w & 1u) != 0u;
    if (is_edge_pass) {
        return vec4<f32>(draw.edge_color.rgb, draw.edge_color.a * tex0.a);
    }

    let stage0_a = tex0.a * in.lit_color.a;
    let stage0_rgb = eval_stage0_color(draw.flags.y, tex0.rgb, in.lit_color.rgb);
    let combined_rgb = eval_stage1_color(draw.flags.z, stage0_rgb, stage0_a, tex1);

    let fog_on = scene.fog_params.z > 0.5;
    let final_rgb = select(combined_rgb, mix(scene.fog_color.rgb, combined_rgb, in.fog_factor), fog_on);
    // Bit 3 (`SKIN_FLAG_TRANSLUCENT`): stealth (`affect 28`) & ghost mobs (`class 32/59`) alpha-blend.
    let is_translucent = (draw.flags.w & 8u) != 0u;
    let out_alpha = select(1.0, clamp(draw.mat_diffuse.a * tex0.a, 0.15, 0.85), is_translucent);
    return vec4<f32>(final_rgb, out_alpha);
}
