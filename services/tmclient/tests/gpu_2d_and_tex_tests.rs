//! Headless validation suite for `ui_2d.wgsl` (`naga`), `.wyt` TGA (8/16/24/32/RLE + color-key),
//! `.wys` `BC1`/`BC2` DDS decompression, `GpuTextureCache` LRU eviction, `RenderRectProgress2`
//! octagonal fans, `Cp1252FontAtlas` PT-BR glyphs (`"Poção"`, `"Refinação"`) + `bCheckZero`,
//! `TMFont3` damage digits, and `DrawBatcher2D` command sorting (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use tmclient::{
    gpu::{
        BcCompression, BlendMode2D, GpuContext, GpuTextureCache, MODE_DUAL_TEX_MASK, MODE_FONT_R8, MODE_SINGLE_TEX,
        MODE_SOLID, Pipeline2D, TextureHandle, UI_2D_WGSL, UiVertex2D, build_progress_fan_vertices,
        decode_wyt_to_rgba8, parse_wys_dds_chain,
    },
    ui_render::{
        Cp1252FontAtlas, DamageNumber2D, DrawBatcher2D, DualTexturedQuad2D, FONT_ATLAS_DIM, TextRunStyle2D,
        TexturedQuad2D, utf8_to_cp1252,
    },
};
use tmclient_assets::{
    tex_list_soa::{TEXTURE_LIST_RECORD_SIZE, TextureTableSoA},
    tex_policy::TextureCategory,
    tex_set_atlas::UiTextureAtlas,
};

fn build_synthetic_wyt(image_type: u8, w: u16, h: u16, bpp: u8, descriptor: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 18 + payload.len());
    out.extend_from_slice(b"WT10");
    let mut hdr = [0_u8; 18];
    hdr[2] = image_type;
    hdr[12..14].copy_from_slice(&w.to_le_bytes());
    hdr[14..16].copy_from_slice(&h.to_le_bytes());
    (hdr[16], hdr[17]) = (bpp, descriptor);
    out.extend_from_slice(&hdr);
    out.extend_from_slice(payload);
    out
}

fn build_synthetic_wys(is_dxt1: bool, w: u32, h: u32, mips: u32, blocks: &[u8]) -> Vec<u8> {
    let mut out = vec![0_u8; 1 + 128 + blocks.len()];
    out[0] = 0xAA;
    out[1..5].copy_from_slice(b"XDS ");
    out[5..9].copy_from_slice(&124_u32.to_le_bytes());
    out[1 + 12..1 + 16].copy_from_slice(&h.to_le_bytes());
    out[1 + 16..1 + 20].copy_from_slice(&w.to_le_bytes());
    out[1 + 28..1 + 32].copy_from_slice(&mips.to_le_bytes());
    out[1 + 84] = if is_dxt1 { b'2' } else { b'3' };
    out[129..].copy_from_slice(blocks);
    out
}

fn pack_rgb565(r8: u8, g8: u8, b8: u8) -> u16 {
    ((u16::from(r8 >> 3)) << 11) | ((u16::from(g8 >> 2)) << 5) | u16::from(b8 >> 3)
}

#[test]
fn wgsl_ui_2d_parses_and_validates_headless_via_naga() {
    assert_eq!(core::mem::size_of::<UiVertex2D>(), 44);
    let module = wgpu::naga::front::wgsl::parse_str(UI_2D_WGSL).expect("ui_2d.wgsl must parse cleanly");
    let mut validator = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    );
    validator
        .validate(&module)
        .expect("ui_2d.wgsl must pass full WGSL validation");
    let ep_names: Vec<&str> = module.entry_points.iter().map(|ep| ep.name.as_str()).collect();
    assert_eq!(ep_names, vec!["vs_main", "fs_main"]);
}

#[test]
fn wyt_tga_decodes_8_16_24_32_rle_origins_and_colorkey() {
    let img_g8 = decode_wyt_to_rgba8(&build_synthetic_wyt(3, 2, 1, 8, 0x20, &[0, 180]), 0xFF00_0000).unwrap();
    assert_eq!(&img_g8.rgba8, &[0, 0, 0, 0, 180, 180, 180, 255]);

    // 16-bit BGR555 bottom-left (`0x00`): row 0 in file is bottom row -> flipped to row 1.
    let mut p16 = Vec::new();
    p16.extend_from_slice(&0_u16.to_le_bytes());
    p16.extend_from_slice(&(31_u16 << 10).to_le_bytes());
    let img_16 = decode_wyt_to_rgba8(&build_synthetic_wyt(2, 1, 2, 16, 0x00, &p16), 0xFF00_0000).unwrap();
    assert_eq!(&img_16.rgba8, &[255, 0, 0, 255, 0, 0, 0, 0]);

    // 24-bit BGR top-left (`0x20`) + color-keying.
    let img_24 = decode_wyt_to_rgba8(
        &build_synthetic_wyt(2, 2, 1, 24, 0x20, &[0, 0, 0, 10, 20, 30]),
        0xFF00_0000,
    )
    .unwrap();
    assert_eq!(&img_24.rgba8, &[0, 0, 0, 0, 30, 20, 10, 255]);

    // 32-bit BGRA: opaque black (0,0,0,255) color-keys to alpha=0, translucent shadow (0,0,0,128) keeps 128.
    let wyt_32 = build_synthetic_wyt(2, 2, 1, 32, 0x28, &[0, 0, 0, 255, 0, 0, 0, 128]);
    assert_eq!(
        &decode_wyt_to_rgba8(&wyt_32, 0xFF00_0000).unwrap().rgba8,
        &[0, 0, 0, 0, 0, 0, 0, 128]
    );
    assert_eq!(&decode_wyt_to_rgba8(&wyt_32, 0).unwrap().rgba8[0..4], &[0, 0, 0, 255]);

    // RLE 24-bit & RLE 32-bit (`image_type = 10`).
    let img_rle24 = decode_wyt_to_rgba8(
        &build_synthetic_wyt(10, 4, 1, 24, 0x20, &[0x82, 0, 255, 0, 0x00, 0, 0, 0]),
        0xFF00_0000,
    )
    .unwrap();
    assert_eq!(
        &img_rle24.rgba8,
        &[0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 0, 0, 0]
    );
    let img_rle32 = decode_wyt_to_rgba8(
        &build_synthetic_wyt(10, 2, 1, 32, 0x28, &[0x81, 255, 0, 0, 200]),
        0xFF00_0000,
    )
    .unwrap();
    assert_eq!(&img_rle32.rgba8, &[0, 0, 255, 200, 0, 0, 255, 200]);
}

#[test]
fn wys_bc1_and_bc2_decompression_and_lru_cache_residency() {
    let (red, blue, idx_row0) = (pack_rgb565(255, 0, 0), pack_rgb565(0, 0, 255), 0b11_10_01_00_u32);
    let mut bc1_opaque = [0_u8; 8];
    bc1_opaque[0..2].copy_from_slice(&red.to_le_bytes());
    bc1_opaque[2..4].copy_from_slice(&blue.to_le_bytes());
    bc1_opaque[4..8].copy_from_slice(&idx_row0.to_le_bytes());
    let chain1 = parse_wys_dds_chain(&build_synthetic_wys(true, 4, 4, 1, &bc1_opaque), 4).unwrap();
    assert_eq!(chain1.compression, BcCompression::Bc1);
    let dec1 = chain1.decompress_mip_rgba8(0).unwrap();
    assert_eq!(
        &dec1.rgba8[0..16],
        &[255, 0, 0, 255, 0, 0, 255, 255, 170, 0, 85, 255, 85, 0, 170, 255]
    );

    // BC1 1-bit punch-through (`c0 <= c1` -> code 3 = `[0, 0, 0, 0]`).
    let mut bc1_alpha = [0_u8; 8];
    bc1_alpha[0..2].copy_from_slice(&blue.to_le_bytes());
    bc1_alpha[2..4].copy_from_slice(&red.to_le_bytes());
    bc1_alpha[4..8].copy_from_slice(&idx_row0.to_le_bytes());
    let dec1_a = parse_wys_dds_chain(&build_synthetic_wys(true, 4, 4, 1, &bc1_alpha), 1)
        .unwrap()
        .decompress_mip_rgba8(0)
        .unwrap();
    assert_eq!(&dec1_a.rgba8[8..16], &[127, 0, 127, 255, 0, 0, 0, 0]);

    // BC2 (`DXT3`): explicit 4-bit alpha nibbles (`0x0`, `0x8`, `0xF`) + 4-color interpolation even when `c0 <= c1`.
    let mut bc2_blk = [0_u8; 16];
    bc2_blk[0..8].copy_from_slice(&((0x8_u64 << 4) | (0xF << 8) | (0xF << 12)).to_le_bytes());
    bc2_blk[8..16].copy_from_slice(&bc1_alpha);
    let wys_bc2 = build_synthetic_wys(false, 4, 4, 1, &bc2_blk);
    let chain2 = parse_wys_dds_chain(&wys_bc2, 1).unwrap();
    assert_eq!(chain2.compression, BcCompression::Bc2);
    let dec2 = chain2.decompress_mip_rgba8(0).unwrap();
    assert_eq!(&dec2.rgba8[0..8], &[0, 0, 255, 0, 255, 0, 0, 0x88]);
    assert_eq!(&dec2.rgba8[12..16], &[170, 0, 85, 255]);

    // GpuTextureCache software BC fallback + SoA stem lookup + minimap blit + LRU eviction.
    let mut raw_soa = vec![0_u8; TEXTURE_LIST_RECORD_SIZE * 2];
    raw_soa[..16].copy_from_slice(b"UI\\btn_ok.wys\0\0\0");
    raw_soa[510] = b'A';
    let mut cache = GpuTextureCache::new(false, 35);
    cache.set_table(TextureCategory::Ui, TextureTableSoA::from_global_bytes(&raw_soa, 2));
    assert_eq!(cache.find_index_by_stem(TextureCategory::Ui, "ui/BTN_OK.wyt"), Some(0));
    let h = cache
        .upload_categorized_bytes(None, TextureCategory::Ui, 0, &wys_bc2, true, 1_000, 500)
        .unwrap();
    assert_eq!(cache.get(h).unwrap().format, wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(
        cache.blit_minimap_subrect(&[0xFF11_2233_u32; 16], (4, 4), (10, 10), (0, 0), (4, 4), None),
        16
    );
    assert_eq!(cache.minimap_pixels()[10 * 512 + 10], 0xFF11_2233);
    assert_eq!((cache.evict_expired_soa(1_400), cache.evict_expired_soa(1_600)), (0, 1));
    assert!(cache.get(h).is_none());
}

#[test]
fn progress_fan_vertices_match_exact_octant_counts_and_areas() {
    let area_of = |verts: &[UiVertex2D]| -> f32 {
        verts
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                ((t[1].pos[0] - t[0].pos[0]) * (t[2].pos[1] - t[0].pos[1])
                    - (t[2].pos[0] - t[0].pos[0]) * (t[1].pos[1] - t[0].pos[1]))
                    .abs()
                    * 0.5
            })
            .sum()
    };
    let (w, h, full_area) = (80.0_f32, 40.0_f32, 3200.0_f32);
    assert!(build_progress_fan_vertices(10.0, 20.0, w, h, 0.0, 0x80FF_0000).is_empty());
    for (p, expected_v) in [(0.25_f32, 6_usize), (0.50, 12), (0.75, 18), (1.00, 24)] {
        let fan = build_progress_fan_vertices(10.0, 20.0, w, h, p, 0x80FF_0000);
        assert_eq!(fan.len(), expected_v);
        assert!((area_of(&fan) - full_area * p).abs() < 1e-3);
    }
}

#[test]
fn cp1252_font_atlas_ptbr_accents_bcheckzero_wrap_tmfont3_and_batcher() {
    let (pocao, refinacao) = (utf8_to_cp1252("Poção"), utf8_to_cp1252("Refinação"));
    assert_eq!(pocao, vec![b'P', b'o', 0xE7, 0xE3, b'o']);
    assert_eq!(refinacao, vec![b'R', b'e', b'f', b'i', b'n', b'a', 0xE7, 0xE3, b'o']);

    let bmp_atlas = Cp1252FontAtlas::new_bitmap_fallback();
    let ttf_atlas = Cp1252FontAtlas::from_ttf_bytes(epaint_default_fonts::UBUNTU_LIGHT, 14.0).unwrap();
    for atlas in [&bmp_atlas, &ttf_atlas] {
        assert_eq!(atlas.pixels().len(), (FONT_ATLAS_DIM * FONT_ATLAS_DIM) as usize);
        let (c_plain, c_cedilla) = (atlas.extract_cell_pixels(b'c'), atlas.extract_cell_pixels(0xE7));
        let (a_plain, a_tilde) = (atlas.extract_cell_pixels(b'a'), atlas.extract_cell_pixels(0xE3));
        assert!(c_cedilla.iter().any(|&v| v > 0) && c_cedilla != c_plain);
        assert!(a_tilde.iter().any(|&v| v > 0) && a_tilde != a_plain);
        assert!(atlas.measure_cp1252_width(&refinacao, 1.0) > atlas.measure_cp1252_width(&pocao, 1.0));
    }

    let wrapped = Cp1252FontAtlas::wrap_tmfont2_lines(&[b'A'; 100]);
    assert_eq!(
        (wrapped.len(), wrapped[0].len(), wrapped[1].len(), wrapped[2].len()),
        (3, 42, 42, 16)
    );

    let mut batcher = DrawBatcher2D::new();
    batcher.push_cp1252_text(
        &bmp_atlas,
        10.0,
        20.0,
        b"100",
        &TextRunStyle2D {
            shade_argb: None,
            check_zero: false,
            ..Default::default()
        },
    );
    assert_eq!(batcher.finalize_batches().0.len(), 3 * 6);

    batcher.clear();
    batcher.push_cp1252_text(
        &bmp_atlas,
        10.0,
        20.0,
        b"100",
        &TextRunStyle2D {
            shade_argb: Some(0xFF00_0000),
            check_zero: true,
            ..Default::default()
        },
    );
    let (v_slashed, _) = batcher.finalize_batches();
    assert_eq!(v_slashed.len(), (3 + 2) * 2 * 6);
    assert!(v_slashed.iter().all(|v| v.mode == MODE_FONT_R8));

    let mut set_txt = String::from("[Dmg]\r\nSetIndex: 137\r\nItemCount: 16\r\n");
    for i in 0..16 {
        set_txt.push_str(&format!("7,{},0,12,16,0,0\r\n", i * 12));
    }
    let (ui_atlas, cache) = (UiTextureAtlas::parse_text(&set_txt), GpuTextureCache::new(true, 0));
    batcher.clear();
    let (t_ui, t_mask) = (
        TextureHandle::from_category(TextureCategory::Ui, 7),
        TextureHandle::from_category(TextureCategory::Ui, 9),
    );
    batcher.push_textured_quad(&TexturedQuad2D {
        texture: t_ui,
        dst_rect: [0.0, 0.0, 32.0, 32.0],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        argb_color: 0xFFFF_FFFF,
        rotation_rad: 0.0,
        blend_mode: BlendMode2D::Additive,
    });
    batcher.push_solid_rect(0.0, 0.0, 10.0, 10.0, 0xFFFF_0000, BlendMode2D::Alpha);
    batcher.push_dual_textured_quad(&DualTexturedQuad2D {
        primary_tex: TextureHandle::DYNAMIC_MINIMAP,
        secondary_tex: t_mask,
        dst_rect: [4.0, 4.0, 64.0, 64.0],
        uv1_rect: [0.0, 0.0, 1.0, 1.0],
        uv2_rect: [0.0, 0.0, 1.0, 1.0],
        argb_color: 0xFFFF_FFFF,
        blend_mode: BlendMode2D::Alpha,
    });
    batcher.push_tmfont3_damage(
        &bmp_atlas,
        &ui_atlas,
        &cache,
        &DamageNumber2D {
            text: b"12",
            origin_px: [50.0, 50.0],
            damage_type: 1,
            curr_scale: 1.0,
            visual_progress: 0.0,
        },
    );
    let (verts, cmds) = batcher.finalize_batches();
    assert_eq!(
        (cmds.len(), cmds[0].blend_mode, cmds[0].primary_tex, cmds[3].blend_mode),
        (4, BlendMode2D::Alpha, TextureHandle::NONE, BlendMode2D::Additive)
    );
    assert!(
        verts.iter().any(|v| v.mode == MODE_SOLID)
            && verts.iter().any(|v| v.mode == MODE_SINGLE_TEX)
            && verts.iter().any(|v| v.mode == MODE_DUAL_TEX_MASK)
    );

    if let Some(ctx) = GpuContext::new_headless_if_available() {
        let mut pipe = Pipeline2D::for_context(&ctx);
        let mut gpu_cache = GpuTextureCache::new(ctx.supports_bc_compression, 20);
        bmp_atlas.upload_to_cache(&mut gpu_cache, Some((ctx.device(), ctx.queue(), &pipe)));
        let mut encoder = ctx
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("headless_2d_smoke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: ctx.offscreen_color_view().unwrap(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: ctx.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            batcher.render_in_pass(
                ctx.device(),
                ctx.queue(),
                &mut pipe,
                &mut gpu_cache,
                [800.0, 600.0],
                &mut rpass,
            );
        }
        ctx.queue().submit(core::iter::once(encoder.finish()));
    }
}
