//! `#![forbid(unsafe_code)]` Safe Rust visual asset parsers, transcoders, cipher
//! verifiers, skeletal animation kernels, and UI binary layout decoders for the
//! WYD 7662 / Global DirectX 9 client (**Wave 7 / Frente 3**).
//!
//! ## Architecture Overview
//!
//! `tmclient-assets` isolates all untrusted file/byte-stream parsing from Direct3D9 COM
//! interfaces (*Humble Renderer* boundary):
//!
//! - [`tex_list_soa`] & [`tex_set_atlas`]: Struct-of-Arrays texture lists (`528`-byte Global
//!   records) with `O(1)` open-addressed FNV-1a stem lookup and flat `UITextureSetList.txt`
//!   sub-rectangle atlases.
//! - [`tex_container`], [`tex_policy`], & [`dyn_blitter`]: zero-UB `.wyt` (`WT10` -> TGA v2.0
//!   with exact 18-byte footer) and `.wys` (`WS10` -> DDS `DXT1`/`DXT3`) transcoders, pure
//!   Direct3D9 format/mipmap decision logic, and bounds-clipped dynamic surface blitters.
//! - [`object_mask`]: wrapping-32-bit checksum verifier (`-2,134,401,419`) and row-hoisted
//!   170-byte rolling cipher decryptor for `object.bin`.
//! - [`msa_parser`], [`msa_uv_anim`], [`legend_stage`], & [`msh_parser`]: bounds-checked
//!   `.msa` static/effect and `.msh` skeletal mesh decoders, `RDVERTEX2` UV scroll animators,
//!   and multi-texture equipment sheen resolvers.
//! - [`bone_ani`] & [`skin_resolver`]: `.bon` skeleton and `.ani` `4x4` matrix-to-quaternion
//!   Shepperd batch converters, `60x60x56` weapon/motion clip lookup tables, and `TMSkinMesh`
//!   costume/mantle/God2 path & frame-tick resolvers.
//! - [`rc_bin_parser`] & [`msg_text_loader`]: `FieldScene2.bin` (`ReadRCBin`) UI widget tree
//!   deserializer and Latin-1/CP1252-safe color-tagged quest/help text loaders.
//!
//! # Examples
//!
//! ```
//! use tmclient_assets::tex_container::{TGA_V2_FOOTER, transcode_wyt_to_tga};
//! use tmclient_assets::tex_set_atlas::compute_item_icon_coord;
//!
//! let mut wyt = vec![0_u8; 24];
//! wyt[..4].copy_from_slice(b"WT10");
//! wyt[16..18].copy_from_slice(&128_u16.to_le_bytes());
//! wyt[18..20].copy_from_slice(&64_u16.to_le_bytes());
//! wyt[20] = 32;
//! let (tga, meta) = transcode_wyt_to_tga(&wyt).unwrap();
//! assert_eq!((meta.width, meta.height), (128, 64));
//! assert_eq!(&tga[tga.len() - 18..], &TGA_V2_FOOTER);
//!
//! let (sheet, rect) = compute_item_icon_coord(1, 1000).unwrap();
//! assert_eq!((sheet, rect.start_x, rect.start_y, rect.width), (1, 0, 0, 100));
//! ```

#![forbid(unsafe_code)]

pub mod audio_wav;
pub mod bgm_codec;
pub mod binary_cursor;
pub mod bone_ani;
pub mod dyn_blitter;
pub mod error;
pub mod legend_stage;
pub mod msa_parser;
pub mod msa_uv_anim;
pub mod msg_text_loader;
pub mod msh_parser;
pub mod object_mask;
pub mod rc_bin_parser;
pub mod skin_resolver;
pub mod tex_container;
pub mod tex_list_soa;
pub mod tex_policy;
pub mod tex_set_atlas;
pub mod workload;
pub mod workload_audio;
pub mod workload_fixture;
pub mod workload_kernels;
pub mod workload_mesh_ui;
