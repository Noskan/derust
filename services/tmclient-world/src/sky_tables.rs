//! Static lighting tables (`TMSky::m_LightVal`), fog range presets (`TMSky::FogList`), star dome
//! geometry, and sun lens-flare specifications (`TMSun::m_stFlareArray`).

/// Scene type IDs matching `ESCENE_TYPE` (`FIELD`, `SELCHAR`, `SELECT_SERVER`, `DEMO`) and sky base texture.
pub const SCENE_TYPE_FIELD: i32 = 0x7530;
pub const SCENE_TYPE_SELCHAR: i32 = 0x7531;
pub const SCENE_TYPE_SELECT_SERVER: i32 = 0x7534;
pub const SCENE_TYPE_DEMO: i32 = 0x7535;
pub const SKY_BASE_TEXTURE_INDEX: i32 = 67;

/// Directional light `[r, g, b, a]` presets for weather states `0..=3` (`TMSky::m_LightVal`).
pub const SKY_LIGHT_VAL: [[f32; 4]; 4] = [
    [0.7, 0.7, 0.7, 0.1],
    [0.3, 0.3, 0.3, 1.0],
    [0.5, 0.4, 0.2, 1.0],
    [0.26, 0.34, 0.34, 1.0],
];

/// Sky background clear-color `[R, G, B]` presets for weather textures `67..=70`.
pub const SKY_CLEAR_RGB: [[u8; 3]; 4] = [[28, 120, 189], [51, 54, 42], [98, 47, 4], [19, 46, 51]];

/// Static `[fog_start, fog_end]` range lookup table (`TMSky::FogList[16][2]`).
pub const SKY_FOG_LIST: [[f32; 2]; 16] = [
    [14.0, 34.0],
    [25.0, 34.0],
    [55.0, 70.0],
    [25.0, 34.0],
    [14.0, 23.0],
    [14.0, 22.0],
    [16.0, 34.0],
    [16.0, 34.0],
    [39.0, 70.0],
    [19.0, 30.0],
    [19.0, 30.0],
    [19.0, 70.0],
    [29.0, 40.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
];

/// Star billboard ARGB color cycle (`TMSky::TMSky`).
pub const STAR_COLOR_PALETTE: [u32; 5] = [0xFFFF_FFFF, 0xFF88_88AA, 0xFFFF_9955, 0xFFFF_FFAA, 0xFFAA_FFAA];
/// Moon billboard relative offset from camera (`(-1.0, 0.5, 0.3) * 15.0`).
pub const MOON_BASE_OFFSET: [f32; 3] = [-15.0, 7.5, 4.5];

/// Lens-flare element specification (`TMSun::m_stFlareArray[12]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunFlareSpec {
    pub tex_index: i32,
    pub loc: f32,
    pub scale_factor: f32,
    pub diffuse: u32,
}

impl SunFlareSpec {
    const fn new(tex_index: i32, loc: f32, scale_factor: f32, diffuse: u32) -> Self {
        Self {
            tex_index,
            loc,
            scale_factor,
            diffuse,
        }
    }
}

/// All 12 sun lens-flare elements from `TMSun::InitObject`.
pub const SUN_FLARE_SPECS: [SunFlareSpec; 12] = [
    SunFlareSpec::new(206, -0.6, 0.4, 0x00AA_8888),
    SunFlareSpec::new(212, -0.4, 0.23, 0x00AA_AA22),
    SunFlareSpec::new(212, -0.3, 0.09, 0x00AA_22AA),
    SunFlareSpec::new(211, 0.0, 1.6, 0x00FF_FFFF),
    SunFlareSpec::new(210, 0.0, 0.93, 0x00AA_AAAA),
    SunFlareSpec::new(211, 0.0, 2.81, 0x00AA_AAAA),
    SunFlareSpec::new(212, 0.0, 9.43, 0x00AA_AAAA),
    SunFlareSpec::new(213, 0.0, 10.6, 0x00FF_FFFF),
    SunFlareSpec::new(210, 0.1, 0.42, 0x00AA_AAAA),
    SunFlareSpec::new(209, 0.2, 0.64, 0x00AA_AAAA),
    SunFlareSpec::new(206, 0.3, 0.73, 0x00AA_AAAA),
    SunFlareSpec::new(208, 0.6, 1.56, 0x00AA_AAAA),
];

/// Maps a sky texture index (`67..=70`) to a clamped `0..=3` table slot, preventing negative OOB reads.
///
/// # Examples
/// ```
/// use tmclient_world::sky_slot_from_texture;
///
/// assert_eq!(sky_slot_from_texture(0), 0);
/// assert_eq!(sky_slot_from_texture(69), 2);
/// assert_eq!(sky_slot_from_texture(999), 3);
/// ```
#[inline]
#[must_use]
pub fn sky_slot_from_texture(tex_index: i32) -> usize {
    (tex_index - SKY_BASE_TEXTURE_INDEX).clamp(0, 3) as usize
}

/// Maps a weather state (`0..=3` or `10..=13`) to a clamped `0..=3` light/color table slot.
#[inline]
#[must_use]
pub fn sky_slot_from_state(state: i32) -> usize {
    (state.rem_euclid(10)).clamp(0, 3) as usize
}

/// Computes the parabolic star dome elevation `0.5 - (sqrt(x^2 + z^2) / 50.0) * 20.0`.
#[inline]
#[must_use]
pub fn compute_star_dome_y(x: f32, z: f32) -> f32 {
    0.5 - (((x * x) + (z * z)).sqrt() / 50.0) * 20.0
}

/// Computes the sun flare light direction vector `[-1.0, def_size * 0.7, 0.3]` (`TMSun::Render`).
#[inline]
#[must_use]
pub fn compute_sun_direction(def_size: f32) -> [f32; 3] {
    [-1.0, def_size * 0.7, 0.3]
}

/// Computed screen-space lens-flare quad geometry (`[center_x, center_y, half_extent, z]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunFlareQuad {
    pub center: [f32; 2],
    pub half_extent: f32,
    pub depth_z: f32,
    pub spec: SunFlareSpec,
}

/// Computes screen-space quad bounds for sun lens-flare index `flare_idx` (`0..12`).
#[must_use]
pub fn compute_sun_flare_quad(
    flare_idx: usize,
    width_ratio: f32,
    viewport_wh: [u32; 2],
    flare_xy: [f32; 2],
    def_size: f32,
) -> SunFlareQuad {
    let spec = SUN_FLARE_SPECS[flare_idx.min(11)];
    let (dx, dy) = (
        ((viewport_wh[0] >> 1) as f32) - flare_xy[0],
        ((viewport_wh[1] >> 1) as f32) - flare_xy[1],
    );
    SunFlareQuad {
        center: [(dx * spec.loc) + flare_xy[0], (dy * spec.loc) + flare_xy[1]],
        half_extent: (spec.scale_factor * (width_ratio * 50.0)) * def_size,
        depth_z: 0.8 - ((flare_idx.min(11) as f32) * 0.04),
        spec,
    }
}
