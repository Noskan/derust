//! Skill book/belt (`5000..=5104`, `5400..=5447`) and Nightmare ticket (`3324..`) tooltip renderers.

use tmclient_common::combat::{get_mana_spent, get_skill_damage_by_spell, get_skill_index, is_passive_skill};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::tables::EF_PARAM_ORDER;
use tmclient_common::types::{Item, ItemListEntry, Mob, SpellEntry};

use crate::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};
use crate::grid_bits::GridKind;
use crate::tooltip_special::TooltipPanel;
use crate::wire_packets::encode_msg_whisper_nig;

/// Renders skill book/belt tooltips (`IsSkill == 1`, `SGrid_Tooltip.cpp:575-771`), fixing UB `&Dex + l`.
#[allow(clippy::too_many_arguments)]
pub fn render_skill_tooltip(
    panel: &mut TooltipPanel,
    item: &Item,
    grid_kind: GridKind,
    mob: &Mob,
    original_face: i32,
    weapon_damage: i32,
    mut weather: i32,
    human_pos: [f32; 2],
    items: &[ItemListEntry],
    spells: &[SpellEntry],
    msgs: &MessageTableView<'_>,
) -> usize {
    const ATTR_MSG: [usize; 6] = [116, 117, 118, 119, 120, 481];
    const REQ_MSG: [usize; 12] = [107, 108, 109, 110, 111, 112, 113, 114, 115, 133, 134, 135];
    const CLS_MSG: [usize; 4] = [121, 122, 123, 124];

    let mut line_id = 0usize;
    let skill_num = get_skill_index(i32::from(item.index));
    let spell = spells.get(skill_num.max(0) as usize).copied().unwrap_or_default();

    c_snprintf(
        &mut panel.params[line_id].text,
        msgs.get(49),
        &[FmtArg::Int(spell.range)],
    );
    panel.params[line_id].color = 0xFFFF_FFFF;
    line_id += 1;

    if skill_num == 22 || skill_num == 31 {
        c_snprintf(&mut panel.params[line_id].text, msgs.get(231), &[]);
        panel.params[line_id].color = 0xFFFF_FFFF;
        line_id += 1;
    } else {
        let mut mana_spent = 0;
        if (0..96).contains(&skill_num) {
            let sp_slot = ((skill_num - 24 * i32::from(mob.class)) / 8 + 1).clamp(0, 3) as usize;
            let special = i32::from(mob.current_score.special[sp_slot]);
            mana_spent = get_mana_spent(spells, skill_num, i32::from(mob.save_mana), special);
        }
        let mut base = InlineText::new();
        c_snprintf(&mut base, msgs.get(50), &[FmtArg::Int(spell.mana_spent)]);
        if mana_spent != 0 {
            c_snprintf(
                &mut panel.params[line_id].text,
                b"%s ( %d )",
                &[FmtArg::Bytes(base.as_bytes()), FmtArg::Int(mana_spent)],
            );
        } else {
            panel.params[line_id].text = base;
        }
        panel.params[line_id].color = 0xFFFF_FFFF;
        line_id += 1;
    }

    let px = (human_pos[0] as i32) >> 7;
    let py = (human_pos[1] as i32) >> 7;
    if px > 26 && px < 31 && py > 20 && py < 25 {
        weather = 2;
    }
    let skill_dmg = get_skill_damage_by_spell(spells, skill_num, mob, weather, weapon_damage, original_face);
    let mut base_dmg = InlineText::new();
    c_snprintf(&mut base_dmg, msgs.get(51), &[FmtArg::Int(spell.instance_value)]);
    if skill_dmg != 0 {
        c_snprintf(
            &mut panel.params[line_id].text,
            b"%s ( %d )",
            &[FmtArg::Bytes(base_dmg.as_bytes()), FmtArg::Int(skill_dmg)],
        );
    } else {
        panel.params[line_id].text = base_dmg;
    }
    panel.params[line_id].color = 0xFFFF_FFFF;
    line_id += 1;

    let mut attr = if spell.instance_attribute <= spell.tick_attribute {
        spell.tick_attribute
    } else {
        spell.instance_attribute
    };
    if skill_num == 92 {
        attr = 5;
    }
    let attr_str = msgs.get(ATTR_MSG[attr.clamp(0, 5) as usize]);
    c_snprintf(
        &mut panel.params[line_id].text,
        msgs.get(52),
        &[FmtArg::Bytes(attr_str)],
    );
    panel.params[line_id].color = 0xFFFF_FFFF;
    line_id += 1;

    for (l, &ef_param) in EF_PARAM_ORDER.iter().enumerate().take(6).skip(3) {
        let req_score = get_item_ability(items, item, ef_param as i8);
        if req_score > 0 {
            let cur_special = i32::from(mob.current_score.special[l - 2] as u16);
            let col = if req_score <= cur_special {
                0xFFFF_FFFF
            } else {
                0xFFFF_0000
            };
            let mut req_id = i32::from(item.index);
            if req_id >= 5400 {
                req_id = (req_id - 5400) / 4;
            } else if req_id >= 5000 {
                req_id = ((req_id - 5000) / 8) / 2;
            }
            let req_name = msgs.get(REQ_MSG[req_id.clamp(0, 11) as usize]);
            c_snprintf(
                &mut panel.params[line_id].text,
                msgs.get(53),
                &[FmtArg::Bytes(req_name), FmtArg::Int(req_score)],
            );
            panel.params[line_id].color = col;
            line_id += 1;
        }
    }

    for (l, &ef_param) in EF_PARAM_ORDER.iter().enumerate().take(3) {
        let req = get_item_ability(items, item, ef_param as i8);
        if req < 0 || line_id >= 11 {
            continue;
        }
        if l == 0 {
            if req == 255 {
                continue;
            }
            let mut col = 0xFFFF_FFFF;
            c_snprintf(
                &mut panel.params[line_id].text,
                b"%s : ",
                &[FmtArg::Bytes(msgs.get(panel.param_msg_indices[0]))],
            );
            for (n, &cmsg) in CLS_MSG.iter().enumerate() {
                if (req & (1 << n)) == (1 << n) {
                    if usize::from(mob.class) != n {
                        col = 0xFFFF_0000;
                    }
                    panel.params[line_id].text.push_bytes(msgs.get(cmsg));
                }
            }
            panel.params[line_id].color = col;
            line_id += 1;
        } else if l == 1 && grid_kind == GridKind::SkillMaster {
            let col = if i32::from(mob.current_score.level) >= req {
                0xFFFF_FFFF
            } else {
                0xFFFF_0000
            };
            c_snprintf(&mut panel.params[line_id].text, msgs.get(54), &[FmtArg::Int(req + 1)]);
            panel.params[line_id].color = col;
            line_id += 1;
        } else if l == 2 && grid_kind == GridKind::SkillMaster && req != 0 {
            let req_id = ((i32::from(item.index) - 5000) / 8).clamp(0, 11) as usize;
            c_snprintf(
                &mut panel.params[line_id].text,
                msgs.get(55),
                &[FmtArg::Bytes(msgs.get(REQ_MSG[req_id])), FmtArg::Int(req)],
            );
            panel.params[line_id].color = 0xFFFF_FFFF;
            line_id += 1;
        }
    }

    if is_passive_skill(spells, i32::from(item.index)) == 1 && line_id < 14 {
        c_snprintf(&mut panel.params[line_id].text, msgs.get(139), &[]);
        panel.params[line_id].color = 0xFFAA_FFAA;
        line_id += 1;
    }
    line_id
}

/// Renders Nightmare entrance ticket timers (`3324..=3326, 3328..=3329, 3390..=3392`).
pub fn render_nightmare_tooltip(
    panel: &mut TooltipPanel,
    item_index: i16,
    server_time: u32,
    char_id: u16,
    msgs: &MessageTableView<'_>,
    out_packets: &mut Vec<Vec<u8>>,
) -> usize {
    let mut line_id = 0usize;
    if panel.last_nightmare_time == 0 || server_time > panel.last_nightmare_time.wrapping_add(60_000) {
        out_packets.push(encode_msg_whisper_nig(char_id).to_vec());
        if panel.last_nightmare_time == 0 {
            panel.last_nightmare_time = server_time;
            panel.nightmare_hms = [0, 0, 0];
        }
        let now_nt = server_time.wrapping_sub(panel.last_nightmare_time) / 1000;
        let next_nt = u32::from(panel.nightmare_hms[2])
            + 60 * u32::from(panel.nightmare_hms[1])
            + 3600 * u32::from(panel.nightmare_hms[0]);
        let night_time = now_nt.wrapping_add(next_nt);
        let mut min = 20u32;
        let left_time = match item_index {
            3324 | 3390 => 1200 * (night_time / 1200) + 1200,
            3325 | 3391 => 1200 * (night_time / 1200) + 1500,
            3326 | 3392 => 1200 * (night_time / 1200) + 1800,
            _ => {
                min = 30;
                1800 * (night_time / 1800) + 1800
            }
        };
        let diff = left_time.wrapping_sub(night_time);
        if min - 4 <= ((diff / 60) % min) {
            panel.params[line_id].text.set_bytes(b"0 : 0");
            panel.params[line_id].color = 0xFFFF_FFAA;
            line_id += 1;
            c_snprintf(&mut panel.params[line_id].text, msgs.get(280), &[]);
            panel.params[line_id].color = 0xFFFF_FFFF;
            line_id += 1;
        } else {
            c_snprintf(
                &mut panel.params[line_id].text,
                b"%02d : %02d",
                &[FmtArg::Uint((diff / 60) % min), FmtArg::Uint(diff % 60)],
            );
            panel.nightmare_time = server_time;
            panel.params[line_id].color = 0xFFAA_FFAA;
            line_id += 1;
            c_snprintf(&mut panel.params[line_id].text, msgs.get(281), &[]);
            panel.params[line_id].color = 0xFFAA_FFAA;
        }
    }
    line_id + 1
}
