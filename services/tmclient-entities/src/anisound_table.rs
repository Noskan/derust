//! Bounds-checked `AniSound4.txt` animation/speed/sound table parser
//! (`ObjectManager::InitAniSoundTable` in `client/src/scene/ObjectManager.cpp:887-938`)
//! and frame-offset trigger re-exports.
//!
//! ## Latent Bugs Eliminated
//! - **Unbounded `fscanf("%s", szDummy)` stack overflow**: Arbitrary-length ASCII/EUC-KR
//!   dummy tokens are skipped in-place over `&[u8]` without copying into fixed stack buffers.
//! - **Unclamped `nObjType` OOB write**: Legacy C++ indexed `g_MobAniTable[nObjType]` (`60`)
//!   and `g_MobAniTableEx[0..3][nObjType]` (`2`) without checking `nObjType < 0` or `>= 60`.

pub use crate::anisound_triggers::{AniFrameSoundInput, lookup_frame_sound, resolve_zone_walk_sound};

/// Number of `SkinMeshType` rows in `g_MobAniTable` (`0..60`).
pub const MAX_ANI_TYPE: usize = 60;
/// Number of motion slots per `SkinMeshType` (`0..28` foot, `28..56` mounted).
pub const MAX_ANI_MOTION: usize = 56;
/// Number of extended player classes in `g_MobAniTableEx[4][2]`.
pub const MAX_EXT_CLASSES: usize = 4;
/// Number of extended human `SkinMeshType` rows (`0` and `1`) in `g_MobAniTableEx[4][2]`.
pub const MAX_EXT_OBJ_TYPES: usize = 2;

/// Structured errors returned when parsing untrusted `AniSound4.txt` byte streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AniSoundError {
    /// Header declared `nObjType` outside `0..60`.
    OutOfBoundsObjType(i32),
    /// Numeric field failed integer parsing.
    InvalidNumber,
    /// File ended mid-block before reading all `56` motion rows.
    UnexpectedEof { obj_type: usize, motion_slot: usize },
}

/// Safe Struct-of-Arrays representation of `g_MobAniTable[60]` and `g_MobAniTableEx[4][2]`.
#[derive(Debug, Clone)]
pub struct AniSoundTable {
    /// Base clip speed (`dwSpeed[60][56]`).
    pub mob_speed: [[u32; MAX_ANI_MOTION]; MAX_ANI_TYPE],
    /// Base animation clip ID (`dwAniTable[60][56]`).
    pub mob_ani: [[u32; MAX_ANI_MOTION]; MAX_ANI_TYPE],
    /// Base sound ID (`dwSoundTable[60][56]`).
    pub mob_sound: [[u32; MAX_ANI_MOTION]; MAX_ANI_TYPE],
    /// Extended human class clip speed (`g_MobAniTableEx[4][2].dwSpeed[56]`).
    pub ext_speed: [[[u32; MAX_ANI_MOTION]; MAX_EXT_OBJ_TYPES]; MAX_EXT_CLASSES],
    /// Extended human class animation clip ID (`g_MobAniTableEx[4][2].dwAniTable[56]`).
    pub ext_ani: [[[u32; MAX_ANI_MOTION]; MAX_EXT_OBJ_TYPES]; MAX_EXT_CLASSES],
}

impl Default for AniSoundTable {
    fn default() -> Self {
        Self {
            mob_speed: [[0; MAX_ANI_MOTION]; MAX_ANI_TYPE],
            mob_ani: [[0; MAX_ANI_MOTION]; MAX_ANI_TYPE],
            mob_sound: [[0; MAX_ANI_MOTION]; MAX_ANI_TYPE],
            ext_speed: [[[0; MAX_ANI_MOTION]; MAX_EXT_OBJ_TYPES]; MAX_EXT_CLASSES],
            ext_ani: [[[0; MAX_ANI_MOTION]; MAX_EXT_OBJ_TYPES]; MAX_EXT_CLASSES],
        }
    }
}

fn parse_i32_token(tok: &[u8]) -> Result<i32, AniSoundError> {
    let s = core::str::from_utf8(tok).map_err(|_| AniSoundError::InvalidNumber)?;
    s.parse::<i32>().map_err(|_| AniSoundError::InvalidNumber)
}

fn parse_u32_token(tok: &[u8]) -> Result<u32, AniSoundError> {
    let v = parse_i32_token(tok)?;
    Ok(v as u32)
}

impl AniSoundTable {
    /// Parses `AniSound4.txt` bytes (`0..=60` object blocks), returning `(table, blocks_parsed)`.
    ///
    /// Dummy label tokens may contain arbitrary non-UTF-8 EUC-KR or Latin-1 bytes and any length.
    ///
    /// # Examples
    ///
    /// ```
    /// use tmclient_entities::anisound_table::{AniSoundTable, MAX_ANI_MOTION};
    ///
    /// let mut txt = String::from("HumanMale 0\n");
    /// for m in 0..MAX_ANI_MOTION {
    ///     txt.push_str(&format!("M{m} 10 30 11 31 12 32 13 33 {}\n", 100 + m));
    /// }
    /// txt.push_str("Boar 20\n");
    /// for m in 0..MAX_ANI_MOTION {
    ///     txt.push_str(&format!("M{m} {} 25 {}\n", m + 1, 200 + m));
    /// }
    /// let (tbl, count) = AniSoundTable::parse_bytes(txt.as_bytes()).unwrap();
    /// assert_eq!(count, 2);
    /// assert_eq!((tbl.ext_ani(2, 0, 4), tbl.ext_speed(3, 0, 4), tbl.sound(0, 14)), (12, 33, 114));
    /// assert_eq!((tbl.ani(20, 3), tbl.speed(20, 3), tbl.sound(20, 3)), (4, 25, 203));
    /// ```
    pub fn parse_bytes(raw: &[u8]) -> Result<(Self, usize), AniSoundError> {
        let mut table = Self::default();
        let mut tokens = raw
            .split(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            .filter(|t| !t.is_empty());
        let mut blocks = 0_usize;

        while blocks < MAX_ANI_TYPE {
            let Some(_obj_label) = tokens.next() else {
                break;
            };
            let Some(obj_id_tok) = tokens.next() else {
                return Err(AniSoundError::UnexpectedEof {
                    obj_type: blocks,
                    motion_slot: 0,
                });
            };
            let obj_type_i32 = parse_i32_token(obj_id_tok)?;
            if !(0..MAX_ANI_TYPE as i32).contains(&obj_type_i32) {
                return Err(AniSoundError::OutOfBoundsObjType(obj_type_i32));
            }
            let obj = obj_type_i32 as usize;

            if obj < MAX_EXT_OBJ_TYPES {
                let mut rows = [[(0_u32, 0_u32); MAX_EXT_CLASSES]; MAX_ANI_MOTION];
                for (slot, ((row_pairs, (a_dst, s_dst)), snd_dst)) in rows
                    .iter_mut()
                    .zip(table.mob_ani[obj].iter_mut().zip(&mut table.mob_speed[obj]))
                    .zip(&mut table.mob_sound[obj])
                    .enumerate()
                {
                    let _motion_label = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                        obj_type: obj,
                        motion_slot: slot,
                    })?;
                    for pair in row_pairs.iter_mut() {
                        let ani_tok = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                            obj_type: obj,
                            motion_slot: slot,
                        })?;
                        let spd_tok = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                            obj_type: obj,
                            motion_slot: slot,
                        })?;
                        *pair = (parse_u32_token(ani_tok)?, parse_u32_token(spd_tok)?);
                    }
                    let snd_tok = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                        obj_type: obj,
                        motion_slot: slot,
                    })?;
                    *a_dst = row_pairs[0].0;
                    *s_dst = row_pairs[0].1;
                    *snd_dst = parse_u32_token(snd_tok)?;
                }
                for (cls_idx, (ext_a, ext_s)) in table.ext_ani.iter_mut().zip(&mut table.ext_speed).enumerate() {
                    for ((da, ds), row_pairs) in ext_a[obj].iter_mut().zip(&mut ext_s[obj]).zip(&rows) {
                        (*da, *ds) = row_pairs[cls_idx];
                    }
                }
            } else {
                let ani_row = &mut table.mob_ani[obj];
                let spd_row = &mut table.mob_speed[obj];
                let snd_row = &mut table.mob_sound[obj];
                for (slot, ((a_dst, s_dst), snd_dst)) in ani_row
                    .iter_mut()
                    .zip(spd_row.iter_mut())
                    .zip(snd_row.iter_mut())
                    .enumerate()
                {
                    let _motion_label = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                        obj_type: obj,
                        motion_slot: slot,
                    })?;
                    let a_tok = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                        obj_type: obj,
                        motion_slot: slot,
                    })?;
                    let s_tok = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                        obj_type: obj,
                        motion_slot: slot,
                    })?;
                    let snd_tok = tokens.next().ok_or(AniSoundError::UnexpectedEof {
                        obj_type: obj,
                        motion_slot: slot,
                    })?;
                    *a_dst = parse_u32_token(a_tok)?;
                    *s_dst = parse_u32_token(s_tok)?;
                    *snd_dst = parse_u32_token(snd_tok)?;
                }
            }
            blocks += 1;
        }

        Ok((table, blocks))
    }

    /// Safe bounds-checked lookup of `g_MobAniTable[obj_type].dwAniTable[motion]` (`0` if OOB).
    #[inline]
    pub fn ani(&self, obj_type: i32, motion: i32) -> u32 {
        if (0..MAX_ANI_TYPE as i32).contains(&obj_type) && (0..MAX_ANI_MOTION as i32).contains(&motion) {
            self.mob_ani[obj_type as usize][motion as usize]
        } else {
            0
        }
    }

    /// Safe bounds-checked lookup of `g_MobAniTable[obj_type].dwSpeed[motion]` (`0` if OOB).
    #[inline]
    pub fn speed(&self, obj_type: i32, motion: i32) -> u32 {
        if (0..MAX_ANI_TYPE as i32).contains(&obj_type) && (0..MAX_ANI_MOTION as i32).contains(&motion) {
            self.mob_speed[obj_type as usize][motion as usize]
        } else {
            0
        }
    }

    /// Safe bounds-checked lookup of `g_MobAniTable[obj_type].dwSoundTable[motion]` (`0` if OOB).
    #[inline]
    pub fn sound(&self, obj_type: i32, motion: i32) -> u32 {
        if (0..MAX_ANI_TYPE as i32).contains(&obj_type) && (0..MAX_ANI_MOTION as i32).contains(&motion) {
            self.mob_sound[obj_type as usize][motion as usize]
        } else {
            0
        }
    }

    /// Safe bounds-checked lookup of `g_MobAniTableEx[ext_class][obj_type].dwAniTable[motion]`.
    #[inline]
    pub fn ext_ani(&self, ext_class: usize, obj_type: i32, motion: i32) -> u32 {
        if ext_class < MAX_EXT_CLASSES
            && (0..MAX_EXT_OBJ_TYPES as i32).contains(&obj_type)
            && (0..MAX_ANI_MOTION as i32).contains(&motion)
        {
            self.ext_ani[ext_class][obj_type as usize][motion as usize]
        } else {
            0
        }
    }

    /// Safe bounds-checked lookup of `g_MobAniTableEx[ext_class][obj_type].dwSpeed[motion]`.
    #[inline]
    pub fn ext_speed(&self, ext_class: usize, obj_type: i32, motion: i32) -> u32 {
        if ext_class < MAX_EXT_CLASSES
            && (0..MAX_EXT_OBJ_TYPES as i32).contains(&obj_type)
            && (0..MAX_ANI_MOTION as i32).contains(&motion)
        {
            self.ext_speed[ext_class][obj_type as usize][motion as usize]
        } else {
            0
        }
    }
}
