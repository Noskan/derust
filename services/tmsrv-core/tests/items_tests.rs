//! Integration & legacy compatibility tests for `tmsrv_core::items` (`w2pp_common_tests.cpp` + extensions).

use dbsrv_core::protocol::types::{Item, ItemEffect, Score};
use tmsrv_core::items::ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
    get_item_ability_nosanc_soa, get_item_ability_soa, get_static_item_ability, get_static_item_ability_soa,
};
use tmsrv_core::items::date::{ItemDate, check_fairy_date, check_item_date_at, set_item_date_at};
use tmsrv_core::items::equip::can_equip;
use tmsrv_core::items::inventory::{
    can_cargo, can_carry, can_carry_slot, can_trade, carry_usable, next_carry, sort_trade_item, update_item,
    update_item2,
};
use tmsrv_core::items::sanc::{
    get_growth_rate, get_item_gem, get_item_sanc, get_item_sanc_success, get_success_rate, has_sanc_add, set_item_sanc,
};
use tmsrv_core::items::stack::{
    consume_item_amount, get_item_amount, is_quest_stack_item, is_stackable_item, set_item_amount, stack_item_in_carry,
};
use tmsrv_core::items::visual::{get_item_code, visual_anct_code, visual_item_code};
use tmsrv_core::items::{
    change_or_add_effect_value, clear_item, get_item_guild, get_item_index, need_log, remove_effect,
};
use tmsrv_core::tables::effects::{
    EF_AC, EF_AMOUNT, EF_ATTSPEED, EF_CRITICAL, EF_CRITICAL2, EF_DAMAGE, EF_DAMAGE2, EF_DAMAGEADD, EF_GRID, EF_HPADD,
    EF_HPADD2, EF_HWORDGUILD, EF_HWORDINDEX, EF_INCUBATE, EF_LEVEL, EF_LWORDGUILD, EF_LWORDINDEX, EF_MAGIC,
    EF_MAGICADD, EF_MOUNTFEED, EF_MOUNTHP, EF_MOUNTKILL, EF_MOUNTLIFE, EF_MOUNTSANC, EF_MPADD, EF_MPADD2, EF_PARRY,
    EF_POS, EF_REQ_CON, EF_REQ_DEX, EF_REQ_INT, EF_REQ_STR, EF_RESISTALL, EF_RUNSPEED, EF_SANC, EF_TRANS, EF_UNIQUE,
    EF_WTYPE, EffectTable,
};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::{MAX_CARGO, MAX_CARRY, MAX_EQUIP, MAX_TRADE};
use tmsrv_core::world::terrain::HeightMap;

fn ef(effect: u8, value: u8) -> ItemEffect {
    ItemEffect { effect, value }
}

fn sample_list() -> ItemList {
    let hdr = "#define EF_NONE 0\n#define EF_DAMAGE 2\n#define EF_AC 3\n#define EF_POS 17\n\
               #define EF_CLASS 18\n#define EF_WTYPE 21\n#define EF_ATTSPEED 26\n\
               #define EF_RUNSPEED 29\n#define EF_GRID 33\n#define EF_HPADD 45\n#define EF_MAGIC 60\n";
    let effs = EffectTable::parse_header(hdr);
    let mut list = ItemList::new();
    let csv = "50,Sword_Test,1.0,10.20.5.5.5,46,5000,64,0,0,EF_DAMAGE,30,EF_ATTSPEED,1,EF_CLASS,1,EF_RUNSPEED,4\n\
               51,Shield_TwoHand,1.0,0.0.0.0.0,45,200,128,0,0,EF_AC,25,EF_CLASS,1,EF_GRID,5\n\
               52,Boot_Tall,1.0,0.0.0.0.0,0,50,16,0,0,EF_AC,10,EF_GRID,2,EF_RUNSPEED,2,EF_HPADD,5\n\
               2365,Fenrir_Test,.0,0.0.0.0.0,0,100,16384,0,0,EF_DAMAGE,1\n\
               3981,TempMount,0.0,0.0.0.0.0,0,100,16384,0,0,EF_AC,1\n";
    list.apply_csv(csv, &effs);
    list
}

#[test]
fn item_sanc_gem_growth_and_amount() {
    let mut it = Item::new(50, [ef(EF_SANC, 5), Default::default(), Default::default()]);
    assert!(has_sanc_add(EF_SANC));
    assert!(has_sanc_add(120));
    assert!(!has_sanc_add(126));
    assert_eq!(get_item_sanc(&it), 5);
    assert_eq!(get_item_gem(&it), -1);
    assert!(set_item_sanc(&mut it, 12, 1));
    assert_eq!(get_item_sanc(&it), 12);
    assert_eq!(get_item_gem(&it), 1);
    assert_eq!(get_item_sanc_success(&it), 0);

    let ref10 = Item::new(50, [ef(EF_SANC, 230), Default::default(), Default::default()]);
    assert_eq!(get_success_rate(&ref10, 0), 15);
    assert_eq!(get_success_rate(&ref10, 2), 100);
    assert_eq!(get_success_rate(&it, 9), 0);

    // Mount growth bounds fix: level >= 120 returns 0 cleanly without OOB read.
    let m120 = Item::new(2365, [ef(10, 0), ef(120, 0), Default::default()]);
    let m20 = Item::new(2365, [ef(10, 0), ef(20, 0), Default::default()]);
    assert_eq!(get_growth_rate(&m120), 0);
    assert_eq!(get_growth_rate(&m20), 60);
    assert_eq!(get_growth_rate(&it), 0);

    // Stack & amount manipulation.
    let mut lac = Item::new(413, [ef(EF_UNIQUE, 7), Default::default(), Default::default()]);
    assert!(is_stackable_item(413));
    assert!(is_quest_stack_item(4040));
    assert!(!is_stackable_item(50));
    set_item_amount(&mut lac, 5);
    assert_eq!(get_item_amount(&lac), 5);
    consume_item_amount(&mut lac, 2);
    assert_eq!(get_item_amount(&lac), 3);
    consume_item_amount(&mut lac, 0);
    assert_eq!(get_item_amount(&lac), 2);
    consume_item_amount(&mut lac, 10);
    assert_eq!(lac.index, 0);

    let mut carry = [Item::empty(); MAX_CARRY];
    let mut mods = Vec::new();
    let dust = Item::new(412, [ef(EF_AMOUNT, 150), Default::default(), Default::default()]);
    assert_eq!(stack_item_in_carry(&mut carry, &dust, &mut mods), Some(2));
    assert_eq!(mods, vec![0, 1]);
    assert_eq!(get_item_amount(&carry[0]), 120);
    assert_eq!(get_item_amount(&carry[1]), 30);
    carry[1].effects[0].value = 110;
    mods.clear();
    let small = Item::new(412, [ef(EF_AMOUNT, 25), Default::default(), Default::default()]);
    assert_eq!(stack_item_in_carry(&mut carry, &small, &mut mods), Some(2));
}

#[test]
fn item_abilities_visual_codes_dates_and_logs() {
    let list = sample_list();
    let sword = Item::new(50, [ef(EF_DAMAGE2, 10), ef(EF_SANC, 238), ef(118, 238)]);
    for t in [
        EF_LEVEL,
        EF_REQ_STR,
        EF_REQ_INT,
        EF_REQ_DEX,
        EF_REQ_CON,
        EF_POS,
        EF_DAMAGE,
        EF_ATTSPEED,
        EF_RUNSPEED,
        EF_GRID,
        EF_DAMAGEADD,
        EF_MAGICADD,
        EF_CRITICAL,
        EF_CRITICAL2,
        EF_HPADD,
        EF_HPADD2,
        EF_MPADD,
        EF_MPADD2,
        EF_AC,
        EF_INCUBATE,
    ] {
        assert_eq!(
            get_item_ability(&sword, t, &list),
            get_item_ability_soa(&sword, t, &list)
        );
        assert_eq!(
            get_item_ability_nosanc(&sword, t, &list),
            get_item_ability_nosanc_soa(&sword, t, &list)
        );
        assert_eq!(
            get_static_item_ability(&sword, t, &list),
            get_static_item_ability_soa(&sword, t, &list)
        );
    }
    assert!(get_bonus_item_ability(&sword, EF_DAMAGE2, &list) > 0);
    assert_eq!(get_bonus_item_ability_nosanc(&sword, EF_DAMAGE2), 10);
    assert_eq!(get_bonus_item_ability(&Item::empty(), EF_DAMAGE, &list), 0);

    let mount = Item::new(2365, [ef(10, 0), ef(50, 20), ef(10, 15)]);
    for mt in [
        EF_MOUNTHP,
        EF_MOUNTSANC,
        EF_MOUNTLIFE,
        EF_MOUNTFEED,
        EF_MOUNTKILL,
        EF_DAMAGE,
        EF_MAGIC,
        EF_PARRY,
        EF_RESISTALL,
    ] {
        assert_eq!(
            get_item_ability(&mount, mt, &list),
            get_item_ability_soa(&mount, mt, &list)
        );
    }
    let tmount = Item::new(3981, Default::default());
    assert!(get_item_ability(&tmount, EF_DAMAGE, &list) > 0);
    assert_eq!(visual_item_code(&mount, 14), 2365 | (5 * 0x1000));
    assert!(visual_item_code(&sword, 0) > 50);
    assert_ne!(visual_anct_code(&sword), 0);
    assert_eq!(
        visual_anct_code(&Item::new(2365, [ef(10, 0), ef(0, 0), ef(0, 12)])),
        0x10C
    );
    assert!(get_item_code(&sword, &list).contains("Sword_Test : 50."));
    assert!(get_item_code(&Item::empty(), &list).is_empty());

    let mut guild_it = Item::new(50, [ef(EF_HWORDGUILD, 1), ef(EF_LWORDGUILD, 2), ef(EF_HWORDINDEX, 3)]);
    assert_eq!(get_item_guild(&guild_it), 258);
    assert_eq!(get_item_index(&guild_it), 768);
    assert!(need_log(&guild_it, -1, &list));
    remove_effect(&mut guild_it, EF_HWORDGUILD);
    assert_eq!(get_item_guild(&guild_it), 2);
    change_or_add_effect_value(&mut guild_it, EF_LWORDINDEX, 4);
    assert_eq!(get_item_index(&guild_it), 772);
    clear_item(&mut guild_it);
    assert!(guild_it.is_empty());

    // Gregorian date rollover and fairy expiry.
    let mut dated = Item::new(3900, [ef(0, 0), ef(0, 2), ef(0, 1)]);
    set_item_date_at(&mut dated, 2, ItemDate::from_tm_parts(126, 1, 28));
    assert!(!check_item_date_at(
        &dated,
        ItemDate {
            year: 2026,
            month: 3,
            day: 1
        }
    ));
    assert!(check_item_date_at(
        &dated,
        ItemDate {
            year: 2026,
            month: 3,
            day: 2
        }
    ));

    let mut fairy = Item::new(3900, [ef(0, 1), ef(0, 0), ef(0, 1)]);
    check_fairy_date(&mut fairy);
    assert_eq!(
        (fairy.effects[0].value, fairy.effects[1].value, fairy.effects[2].value),
        (0, 23, 59)
    );
    let mut fairy_end = Item::new(3900, [ef(0, 0), ef(0, 0), ef(0, 1)]);
    check_fairy_date(&mut fairy_end);
    assert!(fairy_end.is_empty());
}

#[test]
fn equip_carry_cargo_trade_and_ground_masks() {
    let list = sample_list();
    let score = Score {
        level: 200,
        str_stat: 200,
        int_stat: 200,
        dex_stat: 200,
        con_stat: 200,
        ..Score::default()
    };
    let mut eq = [Item::empty(); MAX_EQUIP];
    eq[0].index = 1;
    let sword = Item::new(50, [ef(EF_TRANS, 2), ef(EF_WTYPE, 2), Default::default()]);
    let shield = Item::new(51, Default::default());
    assert!(can_equip(&sword, &score, 6, 1, &eq, 1, false, &list));
    eq[6] = sword;
    assert!(can_equip(&shield, &score, 7, 1, &eq, 1, false, &list));
    assert!(!can_equip(&sword, &score, 15, 1, &eq, 1, false, &list));

    // Regression: Carry[9] occupied, Cargo[9] width 9 columns check.
    let tall = Item::new(52, Default::default());
    let mut carry = [Item::empty(); MAX_CARRY];
    carry[9] = tall;
    assert_eq!(can_carry(&tall, &carry, 0, 1, &list), Err(10));
    assert_eq!(can_carry(&tall, &carry, 0, 10, &list), Err(-1));
    assert_eq!(can_carry(&tall, &carry, 1, 0, &list), Ok(()));

    let mut cargo = [Item::empty(); MAX_CARGO];
    cargo[9] = tall;
    assert!(!can_cargo(&tall, &cargo, 0, 1, &list));
    assert!(can_cargo(&tall, &cargo, 1, 0, &list));

    assert!(carry_usable(&carry, 0));
    assert!(!carry_usable(&carry, 35));
    assert_eq!(next_carry(&carry, 29), 60);
    carry[60].index = 3467;
    assert_eq!(next_carry(&carry, 29), 30);
    assert!(!can_carry_slot(&carry, 50));

    let mut opp = [Item::empty(); MAX_TRADE];
    opp[0] = Item::new(52, Default::default());
    opp[1] = Item::new(51, Default::default());
    let mut sorted = opp;
    sort_trade_item(&mut sorted, EF_GRID, &list);
    assert_eq!(sorted[0].index, 51);
    let mut dest = [Item::empty(); MAX_CARRY];
    let my_trade = [255u8; MAX_TRADE];
    assert!(can_trade(&mut dest, &carry, &my_trade, &opp, &list));

    let mut hm = HeightMap::new(2040, 2040, 32, 32);
    assert_eq!(update_item(1, 1, 3, 2050, 2050, &mut hm, 0), Some(18));
    assert_eq!(update_item(1, 3, 1, 2050, 2050, &mut hm, 0), Some(0));
    assert_eq!(update_item(99, 1, 3, 2050, 2050, &mut hm, 0), None);
    assert!(update_item2(1, 2050, 2050, &mut hm, 1, 24));
    assert!(!update_item2(-1, 2050, 2050, &mut hm, 1, 0));
}
