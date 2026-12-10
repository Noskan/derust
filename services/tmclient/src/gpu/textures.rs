//! GPU texture cache indexing `UI`/`Effect`/`Model`/`Env` [`TextureTableSoA`] tables,
//! `ItemIcon01..99.wyt` sheets, the `R8Unorm` CP1252 font atlas, and the `512x512`
//! dynamic minimap composite surface with LRU `evict_expired_soa(now_ms)` residency.

use std::collections::{BTreeMap, BTreeSet};

use tmclient_assets::{
    dyn_blitter::{DynamicBlitParams, blit_dynamic_subrect_32},
    tex_list_soa::{DEFAULT_ALPHA_TAG, TextureTableSoA},
    tex_policy::{DeviceTexCaps, TextureCategory, d3d_fmt, evaluate_texture_load_policy},
    tex_set_atlas::{MAX_ITEM_ICON_SHEET, UiTextureAtlas},
};

use crate::gpu::{
    CachedTextureEntry, DecodedRgbaImage, TextureDecodeError, TextureHandle, create_2d_texture,
    pipeline_2d::Pipeline2D,
    tga_dds::{DecodedDdsChain, decode_wyt_to_rgba8, parse_wys_dds_chain},
    write_texture_mip,
};

/// Pixel width and height (`512x512`) of the dynamic minimap composition surface.
pub const MINIMAP_DIM: usize = 512;

/// Optional borrowed `wgpu` upload triple `(device, queue, pipeline_2d)`.
pub type GpuUploadCtx<'a> = Option<(&'a wgpu::Device, &'a wgpu::Queue, &'a Pipeline2D)>;

/// Unified GPU + SoA LRU texture manager replacing `TextureManager.cpp`.
pub struct GpuTextureCache {
    tables: [TextureTableSoA; 4],
    ui_atlas: UiTextureAtlas,
    entries: BTreeMap<TextureHandle, CachedTextureEntry>,
    dual_bind_groups: BTreeMap<(TextureHandle, TextureHandle), wgpu::BindGroup>,
    minimap_rgba_u32: Vec<u32>,
    failed_uploads: BTreeMap<(u8, u32), String>,
    skin_tex_by_stem: BTreeMap<String, TextureHandle>,
    failed_skin_stems: BTreeSet<String>,
    supports_bc_compression: bool,
    mip_map_setting: i32,
    view_generation: u64,
}

impl GpuTextureCache {
    /// Creates an empty texture cache configured for the device's `BC1`/`BC2` capability.
    pub fn new(supports_bc_compression: bool, mip_map_setting: i32) -> Self {
        let empty = || TextureTableSoA::from_global_bytes(&[], 0);
        let minimap_rgba_u32 = vec![0xFF00_0000_u32; MINIMAP_DIM * MINIMAP_DIM];
        Self {
            tables: [empty(), empty(), empty(), empty()],
            ui_atlas: UiTextureAtlas::default(),
            entries: BTreeMap::new(),
            dual_bind_groups: BTreeMap::new(),
            minimap_rgba_u32,
            failed_uploads: BTreeMap::new(),
            skin_tex_by_stem: BTreeMap::new(),
            failed_skin_stems: BTreeSet::new(),
            supports_bc_compression,
            mip_map_setting,
            view_generation: 0,
        }
    }

    /// Monotonic counter incremented whenever resident GPU texture views are evicted or replaced.
    #[inline]
    #[must_use]
    pub const fn view_generation(&self) -> u64 {
        self.view_generation
    }

    /// Replaces the [`TextureTableSoA`] for `category` and clears any stale entries in that table.
    pub fn set_table(&mut self, category: TextureCategory, table: TextureTableSoA) {
        self.entries
            .retain(|h, _| h.category_and_index().is_none_or(|(cat, _)| cat != category));
        self.dual_bind_groups.clear();
        self.tables[category as usize] = table;
        self.view_generation = self.view_generation.wrapping_add(1);
    }

    /// Immutable access to `category`'s [`TextureTableSoA`].
    #[inline]
    pub fn table(&self, category: TextureCategory) -> &TextureTableSoA {
        &self.tables[category as usize]
    }

    /// Installs the parsed `UITextureSetList.txt` [`UiTextureAtlas`].
    pub fn set_ui_atlas(&mut self, atlas: UiTextureAtlas) {
        self.ui_atlas = atlas;
    }

    /// Immutable access to the `UITextureSetList.txt` [`UiTextureAtlas`].
    #[inline]
    pub fn ui_atlas(&self) -> &UiTextureAtlas {
        &self.ui_atlas
    }

    /// `O(1)` extension-agnostic stem lookup inside `category`.
    #[inline]
    pub fn find_index_by_stem(&self, category: TextureCategory, query: &str) -> Option<usize> {
        self.tables[category as usize].find_by_stem(query)
    }

    /// Returns `(width, height)` for a resident handle, or `None` if not loaded.
    #[inline]
    pub fn dimensions(&self, handle: TextureHandle) -> Option<(u32, u32)> {
        self.entries.get(&handle).map(|e| (e.width, e.height))
    }

    /// Immutable lookup of a resident [`CachedTextureEntry`].
    #[inline]
    pub fn get(&self, handle: TextureHandle) -> Option<&CachedTextureEntry> {
        self.entries.get(&handle)
    }

    /// Total number of currently resident textures across all categories and special handles.
    #[inline]
    pub fn resident_count(&self) -> usize {
        self.entries.len()
    }

    /// Records a categorized texture load failure (`(category_u8, index)` -> error message) for audit diagnostics.
    pub fn record_upload_failure(&mut self, category: TextureCategory, index: usize, reason: String) {
        self.failed_uploads.insert((category as u8, index as u32), reason);
    }

    /// Returns `true` if `(category, index)` previously failed to load from VFS, preventing redundant disk probes.
    #[inline]
    pub fn has_upload_failed(&self, category: TextureCategory, index: usize) -> bool {
        self.failed_uploads.contains_key(&(category as u8, index as u32))
    }

    /// Snapshot of categorized texture upload failures observed so far.
    #[inline]
    pub fn failed_uploads(&self) -> &BTreeMap<(u8, u32), String> {
        &self.failed_uploads
    }

    /// Decodes and uploads a categorized `.wyt` or `.wys` asset into `category[index]`,
    /// recording `now_ms` and `ttl_ms` in the underlying [`TextureTableSoA`].
    #[allow(clippy::too_many_arguments)]
    pub fn upload_categorized_bytes(
        &mut self,
        gpu: GpuUploadCtx<'_>,
        category: TextureCategory,
        index: usize,
        raw_bytes: &[u8],
        is_wys: bool,
        now_ms: u32,
        ttl_ms: u32,
    ) -> Result<TextureHandle, TextureDecodeError> {
        let alpha_tag = self.tables[category as usize]
            .alpha_at(index)
            .unwrap_or(DEFAULT_ALPHA_TAG);
        let caps = DeviceTexCaps {
            default_d3d_format: d3d_fmt::X8R8G8B8,
            supports_hw_dxt: self.supports_bc_compression,
            force_16bit: false,
            mip_map_setting: self.mip_map_setting,
        };
        let policy = evaluate_texture_load_policy(category, is_wys, alpha_tag, index as i32, caps);
        let entry = if is_wys {
            let chain = parse_wys_dds_chain(raw_bytes, policy.mip_levels)?;
            build_dds_entry(chain, self.supports_bc_compression, gpu)?
        } else {
            build_rgba_entry(&decode_wyt_to_rgba8(raw_bytes, policy.color_key)?, false, gpu)
        };

        let table = &mut self.tables[category as usize];
        if index < table.len() {
            (
                table.loaded[index],
                table.last_used_ms[index],
                table.show_time_ms[index],
            ) = (1, now_ms, ttl_ms);
        }
        let handle = TextureHandle::from_category(category, index as u32);
        self.dual_bind_groups.retain(|&(p, s), _| p != handle && s != handle);
        self.entries.insert(handle, entry);
        Ok(handle)
    }

    /// Decodes and caches a `.msh` skin/armor texture directly from `vfs` (`{stem}.wys` or `{stem}.wyt`)
    /// when not listed in `MeshTextureList.bin` (`TextureManager::GetModelTexture` filesystem fallback).
    pub fn get_or_upload_skin_vfs(
        &mut self,
        gpu: GpuUploadCtx<'_>,
        vfs: &crate::vfs::AssetVfs,
        tex_path: &str,
    ) -> Option<TextureHandle> {
        let norm = tex_path.trim().replace('\\', "/").to_ascii_lowercase();
        let stem = norm
            .strip_suffix(".wyt")
            .or_else(|| norm.strip_suffix(".wys"))
            .unwrap_or(&norm)
            .to_owned();
        if stem.is_empty() || self.failed_skin_stems.contains(&stem) {
            return None;
        }
        if let Some(&h) = self.skin_tex_by_stem.get(&stem) {
            return Some(h);
        }
        let seq = (self.skin_tex_by_stem.len() as u32).saturating_add(1);
        let h = TextureHandle::skin_vfs(seq);
        for (cand, wys) in [(format!("{stem}.wys"), true), (format!("{stem}.wyt"), false)] {
            if let Ok(raw) = vfs.read(&cand) {
                let entry_res = if wys {
                    parse_wys_dds_chain(&raw, 0).and_then(|ch| build_dds_entry(ch, self.supports_bc_compression, gpu))
                } else {
                    decode_wyt_to_rgba8(&raw, 0xFF00_0000).map(|img| build_rgba_entry(&img, false, gpu))
                };
                if let Ok(entry) = entry_res {
                    self.entries.insert(h, entry);
                    self.skin_tex_by_stem.insert(stem, h);
                    return Some(h);
                }
            }
        }
        self.failed_skin_stems.insert(stem);
        None
    }

    /// Decodes and caches a 1-based `ItemIcon` `.wyt` sheet (`1..100`) with `0xFF00_0000` color-keying.
    pub fn upload_item_icon_sheet(
        &mut self,
        gpu: GpuUploadCtx<'_>,
        sheet: u32,
        wyt_bytes: &[u8],
    ) -> Result<TextureHandle, TextureDecodeError> {
        if sheet == 0 || sheet >= MAX_ITEM_ICON_SHEET as u32 {
            return Err(TextureDecodeError::InvalidDimensions);
        }
        let img = decode_wyt_to_rgba8(wyt_bytes, 0xFF00_0000)?;
        let handle = TextureHandle::item_icon_sheet(sheet);
        self.entries.insert(handle, build_rgba_entry(&img, false, gpu));
        Ok(handle)
    }

    /// Uploads or refreshes the `R8Unorm` CP1252 font glyph atlas ([`TextureHandle::FONT_ATLAS`]).
    pub fn upload_r8_font_atlas(&mut self, gpu: GpuUploadCtx<'_>, w: u32, h: u32, r8: &[u8]) -> TextureHandle {
        let entry = build_uncompressed_entry((w, h), wgpu::TextureFormat::R8Unorm, w, r8, true, gpu);
        self.entries.insert(TextureHandle::FONT_ATLAS, entry);
        TextureHandle::FONT_ATLAS
    }

    /// Blits a `u32` (`Rgba8Unorm` packed LE) sub-rectangle into the `512x512` dynamic minimap
    /// surface via [`blit_dynamic_subrect_32`] and uploads to GPU if provided.
    pub fn blit_minimap_subrect(
        &mut self,
        src_pixels: &[u32],
        (sw, sh): (usize, usize),
        (dx, dy): (i32, i32),
        (sx, sy): (i32, i32),
        (cw, ch): (i32, i32),
        gpu: GpuUploadCtx<'_>,
    ) -> usize {
        let params = DynamicBlitParams {
            src_surface_w: sw,
            src_surface_h: sh,
            dst_surface_w: MINIMAP_DIM,
            dst_surface_h: MINIMAP_DIM,
            dst_x: dx,
            dst_y: dy,
            src_x: sx,
            src_y: sy,
            width: cw,
            height: ch,
        };
        let written = blit_dynamic_subrect_32(src_pixels, sw, &mut self.minimap_rgba_u32, MINIMAP_DIM, params);
        let (dim, rgba8) = (MINIMAP_DIM as u32, bytemuck::cast_slice(&self.minimap_rgba_u32));
        if let (Some((_, queue, _)), Some(existing)) = (gpu, self.entries.get(&TextureHandle::DYNAMIC_MINIMAP))
            && let Some((tex, _, _)) = &existing.gpu
        {
            write_texture_mip(queue, tex, 0, (dim, dim), (dim * 4, dim), rgba8);
            return written;
        }
        let entry = build_uncompressed_entry((dim, dim), wgpu::TextureFormat::Rgba8Unorm, dim * 4, rgba8, false, gpu);
        self.dual_bind_groups
            .retain(|&(p, s), _| p != TextureHandle::DYNAMIC_MINIMAP && s != TextureHandle::DYNAMIC_MINIMAP);
        self.entries.insert(TextureHandle::DYNAMIC_MINIMAP, entry);
        self.view_generation = self.view_generation.wrapping_add(1);
        written
    }

    /// Raw CPU backing slice (`512 * 512` packed `u32` pixels) of the dynamic minimap texture.
    #[inline]
    pub fn minimap_pixels(&self) -> &[u32] {
        &self.minimap_rgba_u32
    }

    /// Updates `last_used_ms` for `handle` inside its [`TextureTableSoA`] to prevent LRU eviction.
    pub fn touch(&mut self, handle: TextureHandle, now_ms: u32) {
        if let Some((cat, idx)) = handle.category_and_index()
            && let Some(slot) = self.tables[cat as usize].last_used_ms.get_mut(idx)
        {
            *slot = now_ms;
        }
    }

    /// Sweeps all 4 [`TextureTableSoA`] tables via `evict_expired_soa(now_ms)` and drops
    /// unloaded GPU textures/bind-groups, returning the total number of evicted slots.
    pub fn evict_expired_soa(&mut self, now_ms: u32) -> u32 {
        let total: u32 = self.tables.iter_mut().map(|t| t.evict_expired_soa(now_ms)).sum();
        if total > 0 {
            let tables = &self.tables;
            self.entries.retain(|h, _| {
                h.category_and_index()
                    .is_none_or(|(cat, idx)| tables[cat as usize].loaded.get(idx).copied().unwrap_or(0) != 0)
            });
            let entries = &self.entries;
            self.dual_bind_groups.retain(|&(p, s), _| {
                (p.is_none() || entries.contains_key(&p)) && (s.is_none() || entries.contains_key(&s))
            });
            self.view_generation = self.view_generation.wrapping_add(1);
        }
        total
    }

    /// Ensures a dual-texture `@group(1)` bind group exists in cache for `(primary, secondary)`.
    pub fn prepare_dual_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipe: &Pipeline2D,
        p: TextureHandle,
        s: TextureHandle,
    ) {
        if p.is_none() || s.is_none() || self.dual_bind_groups.contains_key(&(p, s)) {
            return;
        }
        if let (Some(pv), Some(sv)) = (
            self.entries.get(&p).and_then(|e| e.view()),
            self.entries.get(&s).and_then(|e| e.view()),
        ) {
            let bg = pipe.create_texture_bind_group(device, pv, p == TextureHandle::FONT_ATLAS, Some(sv));
            self.dual_bind_groups.insert((p, s), bg);
        }
    }

    /// Immutable `@group(1)` bind group lookup (call [`Self::prepare_dual_bind_group`] beforehand for dual-tex pairs).
    pub fn get_bind_group<'a>(
        &'a self,
        pipe: &'a Pipeline2D,
        p: TextureHandle,
        s: TextureHandle,
    ) -> &'a wgpu::BindGroup {
        let white = || pipe.white_bind_group();
        if p.is_none() {
            return white();
        }
        if s.is_none() {
            return self
                .entries
                .get(&p)
                .and_then(|e| e.single_bind_group())
                .unwrap_or_else(white);
        }
        self.dual_bind_groups.get(&(p, s)).unwrap_or_else(white)
    }
}

fn build_rgba_entry(img: &DecodedRgbaImage, nearest: bool, gpu: GpuUploadCtx<'_>) -> CachedTextureEntry {
    let fmt = wgpu::TextureFormat::Rgba8Unorm;
    build_uncompressed_entry((img.width, img.height), fmt, img.width * 4, &img.rgba8, nearest, gpu)
}

fn build_uncompressed_entry(
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    row_bytes: u32,
    bytes: &[u8],
    nearest: bool,
    gpu: GpuUploadCtx<'_>,
) -> CachedTextureEntry {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let gpu_res = gpu.map(|(device, queue, pipe)| {
        let tex = create_2d_texture(device, "tmclient_uncompressed", width, height, 1, format, usage);
        write_texture_mip(queue, &tex, 0, (width, height), (row_bytes, height), bytes);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = pipe.create_texture_bind_group(device, &view, nearest, None);
        (tex, view, bg)
    });
    CachedTextureEntry {
        width,
        height,
        format,
        mip_level_count: 1,
        gpu: gpu_res,
    }
}

fn build_dds_entry(
    chain: DecodedDdsChain,
    supports_bc: bool,
    gpu: GpuUploadCtx<'_>,
) -> Result<CachedTextureEntry, TextureDecodeError> {
    if !supports_bc || !chain.width.is_multiple_of(4) || !chain.height.is_multiple_of(4) {
        return Ok(build_rgba_entry(&chain.decompress_mip_rgba8(0)?, false, gpu));
    }
    let valid_mips = chain
        .mips
        .iter()
        .take_while(|m| m.width >= 4 && m.height >= 4 && m.width.is_multiple_of(4) && m.height.is_multiple_of(4))
        .count()
        .max(1);
    let (fmt, bsize) = (chain.compression.wgpu_format(), chain.compression.block_bytes() as u32);
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let gpu_res = gpu.map(|(device, queue, pipe)| {
        let (w, h, mips) = (chain.width, chain.height, valid_mips as u32);
        let tex = create_2d_texture(device, "tmclient_bc", w, h, mips, fmt, usage);
        for (lvl, mip) in chain.mips.iter().take(valid_mips).enumerate() {
            let layout = ((mip.width / 4) * bsize, mip.height / 4);
            write_texture_mip(
                queue,
                &tex,
                lvl as u32,
                (mip.width, mip.height),
                layout,
                &mip.block_data,
            );
        }
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = pipe.create_texture_bind_group(device, &view, false, None);
        (tex, view, bg)
    });
    Ok(CachedTextureEntry {
        width: chain.width,
        height: chain.height,
        format: fmt,
        mip_level_count: valid_mips as u32,
        gpu: gpu_res,
    })
}
