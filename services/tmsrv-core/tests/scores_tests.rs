//! Integration tests for `tmsrv_core::scores` and CLI `--slice2` execution.

use std::path::PathBuf;
use std::process::Command;

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use tmsrv_core::scores::bonus_points::{get_bonus_score_point, get_bonus_skill_point, get_hp_mp};
use tmsrv_core::scores::current_score::{get_current_score, get_current_score_soa};
use tmsrv_core::scores::{
    clear_mob, clear_mob_extra, get_item_slot, get_max_ability, get_mob_ability, get_mob_checksum,
};
use tmsrv_core::tables::effects::{EF_AC, EF_DAMAGE, EF_DAMAGE2, EF_RANGE, EF_SANC, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
    SOUL_CF, SOUL_CI, SOUL_F, SOUL_FI, SOUL_IC,
};
use tmsrv_core::tables::spell::load_skill_data_csv;
use tmsrv_core::tables::{MAX_AFFECT, MAX_CARGO};

fn test_list() -> ItemList {
    let hdr = "#define EF_NONE 0\n#define EF_DAMAGE 2\n#define EF_AC 3\n#define EF_POS 17\n\
               #define EF_CLASS 18\n#define EF_MAGIC 60\n#define EF_RANGE 27\n#define EF_HPADD 45\n";
    let effs = EffectTable::parse_header(hdr);
    let mut list = ItemList::new();
    list.apply_csv(
        "60,Bow,1.0,0.0.0.0.0,45,10,64,0,0,EF_DAMAGE,50,EF_RANGE,5,EF_POS,64\n\
         61,Quiver,1.0,0.0.0.0.0,45,10,128,0,0,EF_DAMAGE,30,EF_AC,20,EF_POS,128\n\
         62,Orb,1.0,0.0.0.0.0,47,10,128,0,0,EF_MAGIC,12,EF_POS,128\n\
         63,Armor,1.0,0.0.0.0.0,10,10,4,0,0,EF_AC,80,EF_HPADD,10,EF_POS,4\n\
         2365,Mount,0.0,0.0.0.0.0,0,10,16384,0,0,EF_DAMAGE,1\n\
         3981,TempMount,0.0,0.0.0.0.0,0,10,16384,0,0,EF_AC,1\n",
        &effs,
    );
    list
}

#[test]
fn mob_score_clear_bonus_points_and_abilities() {
    let list = test_list();
    let spells = load_skill_data_csv("0,5,0,10,1,1,0,10,0,0,0,0,0,0\n1,12,0,10,1,1,0,10,0,0,0,0,0,0\n");

    let mut mob = Mob::default();
    let mut extra = Default::default();
    clear_mob(&mut mob);
    clear_mob_extra(&mut extra);
    assert_eq!((mob.home_town_x, mob.home_town_y), (2112, 2112));
    assert_eq!(extra.class_master, CLASS_MASTER_MORTAL);

    mob.class = 3;
    mob.learned_skill[0] = 0x80000 | 1 | 2;
    mob.current_score.level = 250;
    mob.base_score.level = 380;
    mob.base_score.str_stat = 4000;
    extra.mortal_quests[3] = 1;
    assert!(!get_bonus_skill_point(&mut mob, &extra, &spells));

    for cm in [
        CLASS_MASTER_MORTAL,
        CLASS_MASTER_ARCH,
        CLASS_MASTER_CELESTIAL,
        CLASS_MASTER_CELESTIAL_CS,
        CLASS_MASTER_SCELESTIAL,
    ] {
        extra.class_master = cm;
        extra.celestial_levels = [3, 195, 195];
        assert!(get_bonus_score_point(&mut mob, &extra));
        assert!(get_hp_mp(&mut mob, &extra));
    }

    mob.equip[6] = Item::new(
        60,
        [
            ItemEffect {
                effect: EF_SANC,
                value: 9,
            },
            Default::default(),
            Default::default(),
        ],
    );
    mob.equip[7] = Item::new(
        61,
        [
            ItemEffect {
                effect: EF_DAMAGE2,
                value: 15,
            },
            Default::default(),
            Default::default(),
        ],
    );
    assert!(get_mob_ability(&mob, EF_DAMAGE, &list) > 0);
    assert!(get_mob_ability(&mob, EF_RANGE, &list) >= 5);
    assert!(get_max_ability(&mob, EF_AC, &list) > 0);

    let cargo = [Item::empty(); MAX_CARGO];
    assert!(get_item_slot(&mob, &cargo, 0, 6).is_some());
    assert!(get_item_slot(&mob, &cargo, 1, 0).is_some());
    assert!(get_item_slot(&mob, &cargo, 2, 0).is_some());
    assert!(get_item_slot(&mob, &cargo, 9, 0).is_none());
    assert_eq!(get_mob_checksum(&mut mob), 6 * 60 + 7 * 61);
}

#[test]
fn get_current_score_scalar_matches_soa_across_evolutions_and_affects() {
    let list = test_list();
    for (cm, soul, lvl, cls, mount_idx) in [
        (CLASS_MASTER_MORTAL, SOUL_F, 300, 0u8, 2365i16),
        (CLASS_MASTER_MORTAL, SOUL_FI, 390, 2u8, 3981i16),
        (CLASS_MASTER_CELESTIAL, SOUL_IC, 180, 3u8, 0i16),
        (CLASS_MASTER_ARCH, SOUL_CF, 399, 1u8, 2365i16),
        (CLASS_MASTER_CELESTIAL, SOUL_CI, 199, 2u8, 2365i16),
    ] {
        let mut base = Mob {
            class: cls,
            ..Default::default()
        };
        base.learned_skill[0] = u32::MAX;
        base.base_score.level = lvl;
        base.base_score.ac = 500;
        base.base_score.damage = 700;
        base.base_score.max_hp = 5000;
        base.base_score.max_mp = 3000;
        base.base_score.hp = 4000;
        base.base_score.mp = 2000;
        base.base_score.str_stat = 600;
        base.base_score.int_stat = 600;
        base.base_score.dex_stat = 400;
        base.base_score.con_stat = 400;
        base.equip[0].index = if cls == 2 { 22 } else { i16::from(cls) * 10 + 1 };
        base.equip[1].index = 63;
        base.equip[1].effects[0] = ItemEffect {
            effect: EF_SANC,
            value: 9,
        };
        base.equip[6].index = 60;
        base.equip[7].index = 62;
        base.equip[14].index = mount_idx;
        base.equip[14].effects[0] = ItemEffect { effect: 50, value: 0 };
        base.equip[15].index = 543;

        let extra = MobExtra {
            class_master: cm,
            soul,
            mortal_face: 21,
            ..Default::default()
        };

        let mut affects = [Affect::default(); MAX_AFFECT];
        for (i, kind) in [
            1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 19, 21, 24, 25, 26, 27, 28, 29, 30, 31, 34, 35,
            36, 37, 38, 39,
        ]
        .into_iter()
        .enumerate()
        {
            affects[i] = Affect {
                kind,
                level: 5,
                value: 255,
                time: 100,
            };
        }

        let mut m1 = base.clone();
        let mut m2 = base;
        let out1 = get_current_score(&mut m1, &affects, &extra, false, &list);
        let out2 = get_current_score_soa(&mut m2, &affects, &extra, false, &list);
        assert_eq!(m1, m2);
        assert_eq!(out1, out2);
        assert_ne!(out1.exp_bonus, 0);
        assert_ne!(out1.accuracy, 0);
        assert_ne!(out1.abs_hp, 0);
    }
}

#[test]
fn soul_and_transformation_cover_all_variants() {
    let list = test_list();
    for cm in [CLASS_MASTER_MORTAL, CLASS_MASTER_CELESTIAL] {
        for soul in 2i8..=17 {
            let mut m1 = Mob {
                class: 2,
                learned_skill: [u32::MAX, 0],
                ..Default::default()
            };
            m1.base_score.level = 390;
            m1.base_score.max_hp = 4000;
            m1.base_score.max_mp = 2000;
            m1.base_score.str_stat = 400;
            m1.base_score.int_stat = 400;
            m1.base_score.dex_stat = 400;
            m1.base_score.con_stat = 400;
            m1.equip[0].index = 21;
            let extra = MobExtra {
                class_master: cm,
                soul,
                mortal_face: 21,
                ..Default::default()
            };
            for form in 1u8..=5 {
                let mut aff = [Affect::default(); MAX_AFFECT];
                aff[0] = Affect {
                    kind: 29,
                    level: 1,
                    value: 1,
                    time: 100,
                };
                aff[1] = Affect {
                    kind: 16,
                    level: form,
                    value: 150,
                    time: 100,
                };
                let mut a = m1.clone();
                let mut b = m1.clone();
                let o1 = get_current_score(&mut a, &aff, &extra, false, &list);
                let o2 = get_current_score_soa(&mut b, &aff, &extra, false, &list);
                assert_eq!(a, b);
                assert_eq!(o1, o2);
            }
        }
    }
}

#[test]
fn cli_slice2_runs_scalar_soa_parity_and_rejects_missing_tree() {
    let tree = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("build")
        .join("linux")
        .join("game-tree");
    if !tree.join("Common").join("itemlist.csv").is_file() {
        return;
    }
    let bin = env!("CARGO_BIN_EXE_tmsrv-core-cli");
    let tree_str = tree.to_str().expect("utf8 path");
    for extra_args in [
        &["--slice2", tree_str, "2", "4"][..],
        &["--slice2", "--soa", tree_str, "2", "4"][..],
        &["--slice2", "--parity", tree_str, "2", "4"][..],
        &["--slice2", "--soa", "--parity", tree_str, "2", "4"][..],
    ] {
        let out = Command::new(bin).args(extra_args).output().expect("run cli");
        assert!(out.status.success(), "{extra_args:?} failed");
        assert!(String::from_utf8_lossy(&out.stdout).contains("COMBINED "));
    }
    let miss = Command::new(bin).arg("--slice2").output().expect("missing tree");
    assert!(!miss.status.success());
}
