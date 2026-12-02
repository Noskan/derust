//! Mount summon, HP link, and adult mount vitality decay (`server/tmsrv/systems/MountSystem.cpp`).

use crate::dispatch::{DispatchSink, DispatchWorld};
use crate::items::ability::get_item_ability;
use crate::tables::effects::EF_MOUNTHP;
use crate::tables::item_list::ItemList;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_MOB, MAX_PARTY, MAX_SUMMONLIST, MAX_USER, USER_PLAY};

/// Synchronizes baby/adult mount summon with slot `14` (`MountSystem.cpp::MountProcess`).
pub fn mount_process(
    world: &mut DispatchWorld<'_>,
    items: &ItemList,
    sink: &mut dyn DispatchSink,
    conn: usize,
    mount: Option<&dbsrv_core::protocol::types::Item>,
) {
    if conn == 0 || conn >= MAX_USER || conn >= world.mobs.len() {
        return;
    }
    let mitem = world.mobs[conn].mob.equip[14];
    let Some(m) = mount else {
        return;
    };
    if *m != mitem {
        return;
    }
    let mut leader_id = world.mobs[conn].leader;
    if leader_id <= 0 {
        leader_id = conn as i32;
    }
    if (leader_id as usize) < world.mobs.len() {
        let party = world.mobs[leader_id as usize].party_list;
        for &raw in party.iter().take(MAX_PARTY) {
            let pc = raw as usize;
            if raw <= 0 || pc >= MAX_MOB || pc >= world.mobs.len() {
                continue;
            }
            let face = world.mobs[pc].mob.equip[0].index;
            if world.mobs[pc].summoner == conn as i32 && (315..345).contains(&face) {
                sink.on_delete_mob(pc, 3);
            }
        }
    }

    let baby_id = i32::from(mitem.index) - 2320;
    if (10..40).contains(&baby_id) && get_item_ability(&mitem, EF_MOUNTHP, items) > 0 {
        sink.on_generate_summon(conn, baby_id, &mitem, 1);
    }
}

/// Propagates live summoned-mount entity HP back into owner equip slot `14` (`LinkMountHp`).
pub fn link_mount_hp(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, mob_conn: usize) {
    if !(MAX_USER..MAX_MOB).contains(&mob_conn) || mob_conn >= world.mobs.len() {
        return;
    }
    if world.mobs[mob_conn].mob.clan != 4 {
        return;
    }
    let face = i32::from(world.mobs[mob_conn].mob.equip[0].index);
    if !(315..345).contains(&face) {
        return;
    }
    let summoner = world.mobs[mob_conn].summoner;
    if summoner <= 0 || summoner as usize >= MAX_USER || summoner as usize >= world.users.len() {
        return;
    }
    let su = summoner as usize;
    if world.mobs[su].mode == crate::tables::MOB_EMPTY || world.users[su].mode != USER_PLAY {
        return;
    }
    let mount_id = i32::from(world.mobs[su].mob.equip[14].index) - 2330;
    if (face - 315) != mount_id {
        return;
    }
    let mitem = &world.mobs[su].mob.equip[14];
    let cur_item_hp = i16::from_le_bytes([mitem.effects[0].effect, mitem.effects[0].value]);
    let mob_hp = world.mobs[mob_conn].mob.current_score.hp as i16;
    if cur_item_hp == mob_hp {
        return;
    }
    let bytes = mob_hp.to_le_bytes();
    world.mobs[su].mob.equip[14].effects[0].effect = bytes[0];
    world.mobs[su].mob.equip[14].effects[0].value = bytes[1];
    let item_copy = world.mobs[su].mob.equip[14];
    crate::dispatch::unicast::send_item(world, sink, su, ITEM_PLACE_EQUIP, 14, &item_copy);
}

/// Applies combat vitality loss to adult mounts (`2360..2390`) (`ProcessAdultMount`).
pub fn process_adult_mount(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, hp_lost: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= world.mobs.len() {
        return;
    }
    let idx = i32::from(world.mobs[conn].mob.equip[14].index);
    if !(2360..2390).contains(&idx) {
        return;
    }
    let midx = (idx - 2360) as usize;
    let sum_idx = midx + 10;
    if sum_idx >= MAX_SUMMONLIST || sum_idx >= world.summon_max_hp.len() {
        return;
    }
    let max_hp = world.summon_max_hp[sum_idx];
    let item = &mut world.mobs[conn].mob.equip[14];
    let feed = i32::from(item.effects[2].effect);
    if feed <= 0 && (item.effects[0].effect != 0 || item.effects[0].value != 0) {
        let cur = i16::from_le_bytes([item.effects[0].effect, item.effects[0].value]);
        if cur > 0 {
            item.effects[0].effect = 0;
            item.effects[0].value = 0;
        }
    }
    let old_hp = i32::from(i16::from_le_bytes([item.effects[0].effect, item.effects[0].value]));
    let new_hp = (old_hp - hp_lost).min(max_hp);
    let hp_bytes = (new_hp as i16).to_le_bytes();
    item.effects[0].effect = hp_bytes[0];
    item.effects[0].value = hp_bytes[1];
    if new_hp <= 0 {
        item.effects[2].effect = 0;
    }

    if (old_hp <= 0 && new_hp > 0) || (new_hp <= 0 && old_hp > 0) {
        crate::dispatch::unicast::send_equip(world, sink, conn, 0);
    }
    if old_hp != new_hp {
        let item_copy = world.mobs[conn].mob.equip[14];
        crate::dispatch::unicast::send_item(world, sink, conn, ITEM_PLACE_EQUIP, 14, &item_copy);
    }
}
