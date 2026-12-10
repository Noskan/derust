//! Wave 18 Part A (`skin-gpu-18`) integration suite: headless `naga` & `wgpu` validation of
//! `skinned_msh.wgsl`, exact `48 B` `SkinnedVertexGpu` normalization across FVFs `4374..=4380`,
//! `SkeletonAnimCache` `4x` quaternion Slerp + parent-child hierarchy propagation, and
//! `HumanVisualAssembler` (`God2Exception`, `MantleException`, costumes, dyes, mounts, and `Derust/`).

#![forbid(unsafe_code)]

use std::{
    f32::consts::{FRAC_1_SQRT_2, SQRT_2},
    fs,
    path::{Path, PathBuf},
};
use tmclient::{
    gpu::GpuContext,
    skin_render::{
        ActorVisualRequest, AnimEvalRequest, FVF_SKIN_1BONE, FVF_SKIN_2BONE, FVF_SKIN_3BONE, FVF_SKIN_4BONE,
        HumanPartSlot, HumanVisualAssembler, IDENTITY_MAT4, SKIN_FLAG_DISABLE_ALPHA_TEST, SKIN_FLAG_EDGE_PASS,
        SKIN_FLAG_STAGE1_UV0, SKINNED_MSH_WGSL, SkeletonAnimCache, SkinDrawUniform, SkinMeshGpuCache, SkinSceneUniform,
        SkinnedMshPipeline, SkinnedVertexGpu, mat4_translation_d3d, normalize_msh_to_gpu_vertices, quat_to_d3d_matrix,
        transform_point3_d3d,
    },
    vfs::AssetVfs,
};
use tmclient_assets::msh_parser::parse_msh;

fn push_f32s(out: &mut Vec<u8>, vals: &[f32]) {
    for &v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn build_synthetic_msh(fvf: u32, influence: u32, num_palette: u32, weights: &[f32], joints: [u8; 4]) -> Vec<u8> {
    let wf = (influence - 1) as usize;
    let stride = (36 + wf * 4) as u32;
    let mut raw = Vec::new();
    for h in [0_u32, 1, fvf, stride, influence, num_palette, 3, 3] {
        raw.extend_from_slice(&h.to_le_bytes());
    }
    for _ in [0_u8; 40].iter().take(num_palette as usize) {
        push_f32s(&mut raw, &IDENTITY_MAT4);
    }
    for (b, _) in [0_u8; 40].iter().enumerate().take(num_palette as usize) {
        raw.extend_from_slice(&(b as u32).to_le_bytes());
    }
    for pos in [[-0.5_f32, -0.5, 0.5], [0.5, -0.5, 0.5], [0.0, 0.5, 0.5]] {
        push_f32s(&mut raw, &pos);
        push_f32s(&mut raw, &weights[..wf]);
        raw.extend_from_slice(&joints);
        push_f32s(&mut raw, &[0.0, 0.0, 1.0, 0.25, 0.75]);
    }
    for idx in [0_u16, 1, 2] {
        raw.extend_from_slice(&idx.to_le_bytes());
    }
    raw
}

fn build_bon_bytes(edges: &[(i32, u32)]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(edges.len() * 8);
    for &(parent, bone) in edges {
        raw.extend_from_slice(&parent.to_le_bytes());
        raw.extend_from_slice(&bone.to_le_bytes());
    }
    raw
}

fn build_ani_bytes(num_ticks: u32, num_frames: u32, mut mat_at: impl FnMut(u32, u32) -> [f32; 16]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(8 + (num_ticks * num_frames) as usize * 64);
    raw.extend_from_slice(&num_ticks.to_le_bytes());
    raw.extend_from_slice(&num_frames.to_le_bytes());
    let mut tick = 0_u32;
    while tick < num_ticks {
        let mut frame = 0_u32;
        while frame < num_frames {
            push_f32s(&mut raw, &mat_at(tick, frame));
            frame += 1;
        }
        tick += 1;
    }
    raw
}

fn make_temp_vfs_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tmclient_w18_{}_{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("Mesh")).unwrap();
    fs::create_dir_all(dir.join("mesh")).unwrap();
    dir
}

#[rustfmt::skip]
fn eval_req(bone_ani_index: usize, server_time_ms: u32, left_weapon_mesh: i16) -> AnimEvalRequest {
    AnimEvalRequest { bone_ani_index, server_time_ms, left_weapon_mesh, ..Default::default() }
}

#[test]
fn wgsl_skinned_msh_validates_via_naga_and_renders_headless() {
    assert_eq!(core::mem::size_of::<SkinnedVertexGpu>(), 48);
    assert_eq!(SkinnedVertexGpu::buffer_layout().array_stride, 48);
    assert_eq!(core::mem::size_of::<SkinSceneUniform>(), 176);
    assert_eq!(core::mem::size_of::<SkinDrawUniform>(), 2640);
    let module = wgpu::naga::front::wgsl::parse_str(SKINNED_MSH_WGSL).expect("skinned_msh.wgsl must parse");
    let mut validator = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    );
    validator.validate(&module).expect("skinned_msh.wgsl must validate");
    let eps: Vec<&str> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(eps, vec!["vs_main", "fs_main"]);

    let parsed = parse_msh(&build_synthetic_msh(
        FVF_SKIN_4BONE,
        4,
        4,
        &[0.4, 0.3, 0.2],
        [0, 1, 2, 3],
    ))
    .unwrap();
    if let Some(ctx) = GpuContext::new_headless_if_available() {
        let pipe = SkinnedMshPipeline::for_context(&ctx);
        pipe.update_scene(ctx.queue(), &SkinSceneUniform::default());
        let mut mesh_cache = SkinMeshGpuCache::new();
        let entry = mesh_cache.upload_parsed(Some((ctx.device(), ctx.queue())), "mesh\\ch010101.msh", &parsed);
        let (vb, ib) = entry.gpu_buffers().expect("GPU VB/IB uploaded");
        let main_u = SkinDrawUniform::default();
        let edge_u = main_u.as_highlight_pass([1.0, 0.9, 0.3, 0.7], 0.02, [0.0, 0.05, 0.0]);
        assert_ne!(edge_u.flags[3] & SKIN_FLAG_EDGE_PASS, 0);
        let (_, main_bg) = pipe.create_draw_binding(ctx.device(), &main_u);
        let (_, edge_bg) = pipe.create_draw_binding(ctx.device(), &edge_u);
        #[rustfmt::skip]
        let mut enc = ctx.device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            #[rustfmt::skip]
            let c_att = [Some(wgpu::RenderPassColorAttachment {
                view: ctx.offscreen_color_view().unwrap(), depth_slice: None, resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })];
            #[rustfmt::skip]
            let d_att = Some(wgpu::RenderPassDepthStencilAttachment {
                view: ctx.depth_view(), stencil_ops: None,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
            });
            #[rustfmt::skip]
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("w18_skin"), color_attachments: &c_att, depth_stencil_attachment: d_att,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            rpass.set_bind_group(0, pipe.scene_bind_group(), &[]);
            rpass.set_bind_group(2, pipe.white_bind_group(), &[]);
            rpass.set_vertex_buffer(0, vb.slice(..));
            rpass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint16);
            for (pl, bg) in [(pipe.main_pipeline(), &main_bg), (pipe.highlight_pipeline(), &edge_bg)] {
                rpass.set_pipeline(pl);
                rpass.set_bind_group(1, bg, &[]);
                rpass.draw_indexed(0..entry.index_count, 0, 0..1);
            }
        }
        ctx.queue().submit(core::iter::once(enc.finish()));
    }
}

#[test]
fn normalize_msh_unifies_all_four_fvfs_into_exact_48b_vertices() {
    #[rustfmt::skip]
    let cases = [
        (FVF_SKIN_1BONE, 1_u32, &[0.0_f32; 0][..], [2_u8, 99, 77, 1], [2_u8, 0, 0, 0], [1.0_f32, 0.0, 0.0, 0.0]),
        (FVF_SKIN_2BONE, 2, &[0.65][..], [1, 3, 88, 0], [1, 3, 0, 0], [0.65, 0.35, 0.0, 0.0]),
        (FVF_SKIN_3BONE, 3, &[0.5, 0.3][..], [0, 1, 2, 99], [0, 1, 2, 0], [0.5, 0.3, 0.2, 0.0]),
        (FVF_SKIN_4BONE, 4, &[0.4, 0.25, 0.2][..], [0, 1, 2, 3], [0, 1, 2, 3], [0.4, 0.25, 0.2, 0.15]),
    ];
    for (fvf, inf, w_in, j_in, exp_j, exp_w4) in cases {
        let parsed = parse_msh(&build_synthetic_msh(fvf, inf, 4, w_in, j_in)).unwrap();
        let verts = normalize_msh_to_gpu_vertices(&parsed);
        assert_eq!(verts.len(), 3);
        let v0 = verts[0];
        assert_eq!((v0.joints, v0.uv), (exp_j, [0.25, 0.75]));
        assert_eq!((v0.pos, v0.normal), ([-0.5, -0.5, 0.5], [0.0, 0.0, 1.0]));
        let got_w4 = v0.weights4();
        for (&g, &e) in got_w4.iter().zip(&exp_w4) {
            assert!((g - e).abs() < 1e-6, "FVF {fvf}: got {got_w4:?}, expected {exp_w4:?}");
        }
        assert!((got_w4.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }
}

#[test]
fn skeleton_anim_cache_evaluates_4x_slerp_hierarchy_palette_and_hands() {
    let dir = make_temp_vfs_dir("skel");
    fs::write(dir.join("Mesh/BoneAni4.txt"), "0 2 8 mesh\\ch01\n49 1 1 mesh\\KK01\n").unwrap();
    let bon = build_bon_bytes(&[(6, 70), (6, 19), (6, 25), (1, 6), (-1, 1)]);
    fs::write(dir.join("mesh/ch01.bon"), &bon).unwrap();
    fs::write(dir.join("mesh/KK01.bon"), build_bon_bytes(&[(-1, 1)])).unwrap();

    let rot_z90 = quat_to_d3d_matrix(&[0.0, 0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2]);
    let ani = build_ani_bytes(2, 72, |tick, bone| match (tick, bone) {
        (0, 1) => mat4_translation_d3d(1.0, 2.0, 3.0),
        (1, 1) => {
            let mut m = rot_z90;
            (m[12], m[13], m[14]) = (5.0, 6.0, 7.0);
            m
        }
        (_, 6) => mat4_translation_d3d(2.0, 0.0, 0.0),
        (_, 19) => mat4_translation_d3d(0.0, 1.0, 0.0),
        (_, 70) => mat4_translation_d3d(0.0, 0.0, 4.0),
        _ => IDENTITY_MAT4,
    });
    fs::write(dir.join("mesh/ch010001.ani"), &ani).unwrap();
    let kk_ani = build_ani_bytes(3, 2, |t, _| mat4_translation_d3d(t as f32, 0.0, 0.0));
    fs::write(dir.join("mesh/KK010001.ani"), &kk_ani).unwrap();

    let vfs = AssetVfs::from_dir(&dir).unwrap();
    let cache = SkeletonAnimCache::from_vfs(&vfs).unwrap();
    assert_eq!(cache.lookup().get(0, 0, 0), 0);

    for (t_ms, exp_a) in [(0_u32, 0.0_f32), (30, 0.25), (60, 0.50), (90, 0.75)] {
        let p = cache.evaluate_pose(&eval_req(0, t_ms, 0)).unwrap();
        assert!((p.subframe_alpha - exp_a).abs() < 1e-6);
    }
    let pose_half = cache.evaluate_pose(&eval_req(0, 60, 1705)).unwrap();
    let p_spine = transform_point3_d3d([0.0, 0.0, 0.0], &pose_half.out_matrix);
    // `TMSkinMesh.cpp:548-555` (`mod == 2`): normal playback linearly interpolates raw `4x4` `matAnimation`
    // matrices so `det = -1` mirrored human limbs & bone scales survive intact (`mid = (I + rot_z90) * 0.5`).
    assert!((p_spine[0] - 4.0).abs() < 1e-4 && (p_spine[1] - 5.0).abs() < 1e-4);
    assert!((p_spine[2] - 5.0).abs() < 1e-4);
    let p_ext70 = transform_point3_d3d([0.0, 0.0, 0.0], &pose_half.world_bone(70));
    assert!((p_ext70[2] - 9.0).abs() < 1e-4);

    let pal = pose_half.build_gpu_palette(&[6, 70], &[mat4_translation_d3d(-2.0, 0.0, 0.0), IDENTITY_MAT4]);
    assert!((pal[0][3][0] - 3.0).abs() < 1e-4 && (pal[1][3][2] - 9.0).abs() < 1e-4);

    // Quaternion Slerp fallback remains verified when `raw_matrices` is empty.
    let mut slerp_only = cache.clone();
    let mut skel_q = slerp_only.skeleton(0).unwrap().clone();
    skel_q.raw_matrices.clear();
    slerp_only.insert_skeleton(skel_q);
    let p_slerp = transform_point3_d3d(
        [0.0, 0.0, 0.0],
        &slerp_only.evaluate_pose(&eval_req(0, 60, 1705)).unwrap().out_matrix,
    );
    assert!((p_slerp[0] - (3.0 + SQRT_2)).abs() < 1e-4 && (p_slerp[1] - (4.0 + SQRT_2)).abs() < 1e-4);
    assert!((p_slerp[2] - 5.0).abs() < 1e-4);

    let pose_no_shield = cache.evaluate_pose(&eval_req(0, 60, 0)).unwrap();
    assert_ne!(pose_half.right_hand_matrix, pose_no_shield.right_hand_matrix);
    assert_ne!(pose_half.left_hand_matrix, IDENTITY_MAT4);

    let kk_pose = cache.evaluate_pose(&eval_req(49, 240, 0)).unwrap();
    assert_eq!((kk_pose.frame_offset, kk_pose.subframe_alpha), (0, 0.0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn human_visual_assembler_handles_exceptions_costumes_dyes_mounts_and_derust() {
    let mut asm = HumanVisualAssembler::new();
    asm.load_mesh_list_txt("15 mesh\\\\Sw0101.msa\n1705 mesh\\\\Sh0105.msa\n");

    let mut req = ActorVisualRequest::default();
    (req.equip.look.right_mesh, req.equip.look.left_mesh) = (15, 1705);
    (req.equip.mantua, req.equip.mantua_skin) = (1, 174);
    (req.equip.color_info.sanc[2], req.equip.sanc_info.sanc[2]) = (118, 9);
    (
        req.equip.mount.mounted,
        req.equip.mount.skin_mesh_type,
        req.equip.mount.scale,
    ) = (1, 31, 1.0);
    let actor = asm.assemble(&req);
    assert_eq!(actor.body_parts.len(), 7);
    let coat = &actor.body_parts[2];
    assert!(coat.is_dye && coat.sheen.enabled && coat.sheen.disable_alpha_test);
    let draw_u = SkinDrawUniform::from_palette_and_sheen(SkinDrawUniform::default().bones, 0, coat.sheen, coat.is_dye);
    assert_eq!(draw_u.flags[3], SKIN_FLAG_DISABLE_ALPHA_TEST | SKIN_FLAG_STAGE1_UV0);

    let mantle = actor
        .body_parts
        .iter()
        .find(|p| p.slot == HumanPartSlot::Mantle)
        .unwrap();
    assert_eq!(mantle.msh_path, "mesh\\mt010131.msh");
    assert_eq!(mantle.tex_path, "mesh\\mt0101175.wyt");
    assert!(
        actor
            .compose_mantua_root_matrix(&mat4_translation_d3d(0.0, 1.5, 0.0))
            .is_some()
    );

    let (rw, lw) = (
        actor.right_weapon.as_ref().unwrap(),
        actor.left_weapon.as_ref().unwrap(),
    );
    assert_eq!((rw.msa_path.as_str(), rw.hand_bone_id), ("mesh\\Sw0101.msa", 19));
    assert_eq!((lw.is_shield, lw.hand_bone_id), (true, 25));

    let mnt = actor.mount.as_ref().unwrap();
    assert_eq!(mnt.parts.len(), 3);
    assert_eq!(
        (mnt.parts[1].msh_path.as_str(), mnt.parts[1].tex_path.as_str()),
        ("mesh\\hs010201.msh", "mesh\\hs010101.wyt")
    );
    let rider_root = mnt.compose_rider_root_matrix(&mat4_translation_d3d(2.0, 1.0, -3.0));
    assert!((rider_root[12] - 2.0).abs() < 1.0);

    let mut hc_req = req;
    (hc_req.costume_type, hc_req.equip.mantua_index, hc_req.equip.citizen) = (100, 545, 9);
    let hc_parts = asm.assemble(&hc_req).body_parts;
    let hc_m = hc_parts.iter().find(|p| p.slot == HumanPartSlot::Mantle).unwrap();
    assert_eq!(
        (hc_m.msh_path.as_str(), hc_m.tex_path.as_str(), hc_m.sanc),
        ("mesh\\newmt.msh", "mesh\\newmtB000.wys", 9)
    );

    #[rustfmt::skip]
    let santa = asm.assemble(&ActorVisualRequest { costume_type: 8, ..Default::default() });
    assert_eq!(
        (
            santa.body_parts[0].msh_path.as_str(),
            santa.body_parts[5].msh_path.as_str(),
            santa.body_parts[5].tex_path.as_str()
        ),
        ("mesh\\ch020196.msh", "mesh\\ch020696.msh", "mesh\\RedSanta.wyt")
    );
    #[rustfmt::skip]
    let dr02 = asm.assemble(&ActorVisualRequest { bone_ani_index: 39, ..Default::default() });
    assert_eq!(
        (
            dr02.body_parts[1].msh_path.as_str(),
            dr02.body_parts[1].tex_path.as_str()
        ),
        ("mesh\\dr020201.msh", "mesh\\dr020101.wyt")
    );

    let derust = Path::new("/home/noskan/Documentos/derust/build/derust-cliente/Derust");
    if derust.is_dir() {
        let vfs = AssetVfs::from_dir(derust).unwrap();
        let skels = SkeletonAnimCache::from_vfs_slots(&vfs, &[0, 1, 31, 61, 85]).unwrap();
        let vfs_asm = HumanVisualAssembler::from_vfs(&vfs);
        let mut msh_cache = SkinMeshGpuCache::new();
        for p in [
            "mesh\\mt010101.msh",
            "mesh\\lf010101.msh",
            "mesh\\hs010101.msh",
            "mesh\\ch010101.msh",
        ] {
            let e = msh_cache.get_or_load_from_vfs(&vfs, None, p).unwrap();
            assert!(!e.vertices.is_empty() && (e.vertices[0].weights4().iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
        let ch_pose = skels.evaluate_pose(&eval_req(0, 45, 0)).unwrap();
        let ch_msh = msh_cache.get("mesh/ch010101").unwrap();
        assert_eq!(
            ch_pose
                .build_gpu_palette(&ch_msh.palette_bone_names, &ch_msh.inv_bind_matrices)
                .len(),
            40
        );
        for part in &vfs_asm.assemble(&ActorVisualRequest::default()).body_parts {
            assert!(vfs.exists(&part.msh_path), "missing real Derust msh {}", part.msh_path);
        }
    }
}
