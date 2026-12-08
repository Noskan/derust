//! Unit, latent-bug regression, and `proptest` tests for Wave 12 `ground_item`
//! (`TMItem.cpp` `< 6500` bounds check, special billboards, Stage-1 glow, and coins).

use core::f32::consts::FRAC_PI_2;

use proptest::prelude::*;
use tmclient_entities::ground_item::{
    DEFAULT_ITEM_LABEL_ARGB, GroundItemClassifyInput, GroundItemRenderInput, HIGHLIGHT_ITEM_LABEL_ARGB,
    classify_ground_item, format_ground_coin_label, is_valid_item_index, resolve_ground_item_render,
};

#[test]
fn ground_item_6500_oob_guard_classification_render_and_coin_formatter() {
    // Regression for TMItem.cpp:70,77 `sIndex <= 6500` OOB read past g_pItemList[6500]
    assert!(!is_valid_item_index(6500));
    assert!(!is_valid_item_index(-1));
    assert!(is_valid_item_index(6499));
    assert_eq!(
        classify_ground_item(&GroundItemClassifyInput {
            item_index: 6500,
            ..Default::default()
        })
        .valid_index,
        0
    );

    // Coin high+low byte preservation (fixing 8-bit truncation in TMItem.cpp:166)
    let coin = classify_ground_item(&GroundItemClassifyInput {
        base_text_color: DEFAULT_ITEM_LABEL_ARGB,
        item_index: 412,
        item_type: 2,
        ab_coin_hi: 0x04,
        ab_coin_lo: 0xD2,
        ..Default::default()
    });
    assert_eq!(
        (coin.valid_index, coin.coin_amount, coin.special_color_argb),
        (1, 1234, 0xFF66_6600)
    );
    assert_eq!(format_ground_coin_label(coin.coin_amount, "%d Gold"), "1234 Gold");
    assert_eq!(format_ground_coin_label(77, "%u GP"), "77 GP");
    assert_eq!(format_ground_coin_label(99, ""), "99 Gold");
    assert_eq!(format_ground_coin_label(50, "Coins"), "50 Coins");

    // Special item ranges, potion types, unique=51 ten_color, and guild mark extraction
    for (idx, itype, hp, col) in [
        (1739_i16, 1_i16, 10_i16, DEFAULT_ITEM_LABEL_ARGB),
        (400, 1, 0, DEFAULT_ITEM_LABEL_ARGB),
        (401, 1, 10, DEFAULT_ITEM_LABEL_ARGB),
        (402, 4, 0, DEFAULT_ITEM_LABEL_ARGB),
        (403, 5, 0, DEFAULT_ITEM_LABEL_ARGB),
        (404, 10, 0, DEFAULT_ITEM_LABEL_ARGB),
        (747, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (780, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (3914, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (3400, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (4020, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (5316, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (4010, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (785, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (662, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (667, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (440, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (5120, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (419, 0, 0, HIGHLIGHT_ITEM_LABEL_ARGB),
        (420, 0, 0, 0xFFFF_AA00),
        (753, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (412, 0, 0, HIGHLIGHT_ITEM_LABEL_ARGB),
        (413, 0, 0, 0xFFFF_AA00),
        (100, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
        (3146, 0, 0, DEFAULT_ITEM_LABEL_ARGB),
    ] {
        let c = classify_ground_item(&GroundItemClassifyInput {
            base_text_color: col,
            item_index: idx,
            raw_sanc: 11,
            item_grade: if idx == 419 { 0 } else { 4 },
            item_unique: if idx == 419 { 51 } else { 0 },
            color_effect: if idx == 420 { 118 } else { 0 },
            ten_color: 3,
            item_type: itype,
            hp_ability: hp,
            ab_guild_hi: 0x21,
            ab_guild_lo: 0x05,
            ..Default::default()
        });
        assert_eq!(c.valid_index, 1);
    }

    // Render mesh 27 texture remap, multi-tex glow tiers, pick radii, and axis angles
    for (idx, mesh, tex, multi, leg, m_over, obj_t) in [
        (1705_i16, 27_i32, 7_i32, 9_i16, 120_i16, 0_u8, 1607_u32),
        (169, 27, 13, 0, 0, 1, 0),
        (1752, 27, 19, 5, 4, 0, 0),
        (1745, 27, 22, 6, 6, 0, 0),
        (3443, 10, 1, 8, 10, 0, 0),
        (5338, 10, 1, 3, 0, 0, 0),
        (5134, 10, 1, 0, 0, 0, 0),
        (3447, 10, 1, 0, 0, 0, 0),
        (3200, 10, 1, 0, 0, 0, 0),
        (3146, 10, 1, 0, 0, 1, 0),
        (1727, 10, 1, 0, 0, 0, 0),
        (5115, 10, 1, 0, 0, 0, 0),
    ] {
        let r = resolve_ground_item_render(&GroundItemRenderInput {
            obj_type: obj_t,
            mesh_index: mesh,
            texture_index: tex,
            ground_rgb: [0.5, 0.5, 0.5],
            item_index: idx,
            item_type: if idx == 169 { 1 } else { 0 },
            multi_texture: multi,
            legend_type: leg,
            mouse_over: m_over,
            ..Default::default()
        });
        if idx == 5115 {
            assert!((r.axis_angle_rad + FRAC_PI_2).abs() < 1e-6);
        }
        assert!(r.pick_radius_xz > 0.0 && r.pick_radius_y > 0.0);
    }
}

proptest! {
    #[test]
    fn prop_ground_item_classifier_and_renderer_stay_bounded(
        item_idx in -200_i16..7000,
        sanc in -5_i16..20,
        grade in -2_i16..130,
        mesh in 0_i32..800,
        tex in -5_i32..30,
    ) {
        let c = classify_ground_item(&GroundItemClassifyInput {
            base_text_color: DEFAULT_ITEM_LABEL_ARGB,
            item_index: item_idx,
            raw_sanc: sanc,
            item_grade: grade,
            ..Default::default()
        });
        prop_assert_eq!(c.valid_index == 1, (0..6500).contains(&item_idx));
        prop_assert!((0..=12).contains(&c.multi_texture));

        let r = resolve_ground_item_render(&GroundItemRenderInput {
            mesh_index: mesh,
            texture_index: tex,
            ground_rgb: [0.4, 0.5, 0.6],
            item_index: item_idx,
            multi_texture: c.multi_texture,
            legend_type: c.legend_type,
            ..Default::default()
        });
        prop_assert!(r.axis_angle_rad.is_finite() && r.height_offset.is_finite());
        prop_assert!(r.emissive_rgb.iter().all(|v| v.is_finite()));
    }
}
