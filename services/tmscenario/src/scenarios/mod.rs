//! Registry of all 82 functional `TMSrv` scenarios (`tests/scenario/sc_*.cpp`).

pub mod sc_account;
pub mod sc_combat;
pub mod sc_combine;
pub mod sc_items_a;
pub mod sc_items_b;
pub mod sc_rejects;
pub mod sc_social;
pub mod sc_systems;
pub mod sc_trade;
pub mod sc_world_a;
pub mod sc_world_b;

use crate::harness::ScenarioEnv;

// Verified Language.h message indices used across the 82 scenarios.
pub const NN_ONLY_GUILD_MASTER_CAN_LO: i32 = 24;
pub const NN_CANT_DEPOSIT_THAT_MUCH: i32 = 44;
pub const NN_CANT_WITHDRAW_THAT_MUCH: i32 = 45;
pub const NN_LEVEL_UP: i32 = 53;
pub const SN_NO_CHALLANGER: i32 = 58;
pub const NN_CANT_REFINE_MORE: i32 = 75;
pub const NN_NO_KEY: i32 = 79;
pub const NN_OPPONENT_HAVENT_MONEY: i32 = 84;
pub const NN_NOT_CONNECTED: i32 = 91;
pub const NN_MAXIMUM_POINT_NOW: i32 = 105;
pub const NN_NOT_ENOUGH_MONEY: i32 = 113;
pub const NN_ONLY_MERCHANT_BUY_YOURS: i32 = 116;
pub const NN_NO_ACCOUNT_WITH_THAT_NAME: i32 = 131;
pub const NN_WRONG_PASSWORD: i32 = 133;
pub const NN_GUILD_BATTLE_NOTICE1: i32 = 135;
pub const NN_ONLY_GUILD_MASTER_CAN_HI: i32 = 144;
pub const NN_CARRY_FULL: i32 = 149;
pub const NN_PROCESSING_COMPLETE: i32 = 158;
pub const NN_DENY_WHISPER: i32 = 165;
pub const NN_CANT_SELL_POTION: i32 = 167;
pub const NN_ITEM_SOLD: i32 = 171;
pub const NN_ONLY_VILLAGE: i32 = 172;
pub const NN_REFINE_SUCCESS: i32 = 176;
pub const DN_NEED_D_SAPPHIRE: i32 = 177;
pub const NN_NEED_LEVEL: i32 = 180;
pub const NN_NEWBIE_QUEST_ALREADY1: i32 = 230;
pub const NN_COMBINE_FAILED: i32 = 269;
pub const NN_WRONG_COMBINATION: i32 = 271;
pub const DN_CASTLE_WILL_BE_OPEN: i32 = 275;
pub const DN_CASTLE_OPENED: i32 = 276;
pub const DN_CASTLE_WILL_BE_CLOSED: i32 = 277;
pub const DN_CASTLE_CLOSED: i32 = 278;
pub const NN_LEVEL_LIMIT: i32 = 298;
pub const NN_LEVEL_LIMIT2: i32 = 340;
pub const NN_NO_SPEAK: i32 = 353;
pub const NN_NO_HAVE_QUEST: i32 = 384;
pub const NN_NOT_EQUIP_SATURDAY: i32 = 390;
pub const SN_JOINGUILD: i32 = 422;
pub const NN_NEWBIEEVENTSERVER: i32 = 492;
pub const SN_BRINGITEM: i32 = 519;
pub const SN_CARBUNCLEMSG: i32 = 534;

/// Metadata and function pointer for a single registered functional scenario.
#[derive(Clone, Copy)]
pub struct ScenarioEntry {
    pub name: &'static str,
    pub file: &'static str,
    pub run: fn(&mut ScenarioEnv) -> Result<(), String>,
}

macro_rules! sc {
    ($mod:ident :: $fn:ident, $file:literal) => {
        ScenarioEntry {
            name: stringify!($fn),
            file: $file,
            run: $mod::$fn,
        }
    };
}

/// Complete registry of all 82 scenarios (1:1 parity with `tests/scenario/sc_*.cpp`).
pub const ALL_SCENARIOS: &[ScenarioEntry] = &[
    // sc_account (9)
    sc!(sc_account::account_wrong_password_closes, "sc_account.rs"),
    sc!(sc_account::account_unknown_account_closes, "sc_account.rs"),
    sc!(sc_account::account_already_playing_refused, "sc_account.rs"),
    sc!(sc_account::account_create_login_logout_delete, "sc_account.rs"),
    sc!(sc_account::account_relogin_keeps_state, "sc_account.rs"),
    sc!(sc_account::account_numeric_password, "sc_account.rs"),
    sc!(sc_account::account_transfer_request, "sc_account.rs"),
    sc!(sc_account::account_message_log_is_silent, "sc_account.rs"),
    sc!(sc_account::account_restart_after_death, "sc_account.rs"),
    // sc_combat (14)
    sc!(sc_combat::combat_porco_kill_gives_exp, "sc_combat.rs"),
    sc!(sc_combat::combat_level_up_reward_tk, "sc_combat.rs"),
    sc!(sc_combat::combat_level_up_reward_fm, "sc_combat.rs"),
    sc!(sc_combat::combat_level_up_reward_bm, "sc_combat.rs"),
    sc!(sc_combat::combat_level_up_reward_ht, "sc_combat.rs"),
    sc!(sc_combat::combat_learn_and_use_skill_tk, "sc_combat.rs"),
    sc!(sc_combat::combat_learn_and_use_skill_fm, "sc_combat.rs"),
    sc!(sc_combat::combat_learn_and_use_skill_bm, "sc_combat.rs"),
    sc!(sc_combat::combat_learn_and_use_skill_ht, "sc_combat.rs"),
    sc!(sc_combat::combat_walk_seen_by_others, "sc_combat.rs"),
    sc!(sc_combat::combat_motion_broadcast, "sc_combat.rs"),
    sc!(sc_combat::combat_pk_mode, "sc_combat.rs"),
    sc!(sc_combat::combat_short_skill_bar_persists, "sc_combat.rs"),
    sc!(sc_combat::combat_apply_bonus_points, "sc_combat.rs"),
    // sc_combine (9)
    sc!(sc_combine::combine_odin_seven_413, "sc_combine.rs"),
    sc!(sc_combine::combine_ehre_soul, "sc_combine.rs"),
    sc!(sc_combine::combine_item_mismatch_refused, "sc_combine.rs"),
    sc!(sc_combine::combine_alquimia_ht, "sc_combine.rs"),
    sc!(sc_combine::combine_compositor_rolls, "sc_combine.rs"),
    sc!(sc_combine::combine_npc_refusals, "sc_combine.rs"),
    sc!(sc_combine::combine_extracao, "sc_combine.rs"),
    sc!(sc_combine::combine_tiny_ancient, "sc_combine.rs"),
    sc!(sc_combine::combine_ailyn_charges_once, "sc_combine.rs"),
    // sc_items (15)
    sc!(sc_items_a::items_monster_drop_carry11, "sc_items_a.rs"),
    sc!(sc_items_a::items_shop_list_and_buy, "sc_items_a.rs"),
    sc!(sc_items_a::items_use_potion_heals, "sc_items_a.rs"),
    sc!(sc_items_a::items_cargo_deposit_withdraw, "sc_items_a.rs"),
    sc!(sc_items_a::items_delete_item, "sc_items_a.rs"),
    sc!(sc_items_a::items_use_refused_resends_slot, "sc_items_a.rs"),
    sc!(sc_items_a::items_drop_disabled, "sc_items_a.rs"),
    sc!(sc_items_b::items_get_item_from_ground, "sc_items_b.rs"),
    sc!(sc_items_b::items_sell_to_shop, "sc_items_b.rs"),
    sc!(sc_items_b::items_split_stack, "sc_items_b.rs"),
    sc!(sc_items_b::items_capsule_info_and_seal, "sc_items_b.rs"),
    sc!(sc_items_b::items_use_return_scroll, "sc_items_b.rs"),
    sc!(sc_items_b::items_use_silver_bar, "sc_items_b.rs"),
    sc!(sc_items_b::items_use_bag_unlocks_slots, "sc_items_b.rs"),
    sc!(sc_items_b::items_update_item_gates, "sc_items_b.rs"),
    // sc_rejects (2)
    sc!(sc_rejects::rejects_count_real_requests, "sc_rejects.rs"),
    sc!(sc_rejects::rejects_counting_rules, "sc_rejects.rs"),
    // sc_social (8)
    sc!(sc_social::social_chat_grid, "sc_social.rs"),
    sc!(sc_social::social_whisper, "sc_social.rs"),
    sc!(sc_social::social_player_command_day, "sc_social.rs"),
    sc!(sc_social::social_gm_commands, "sc_social.rs"),
    sc!(sc_social::social_party, "sc_social.rs"),
    sc!(sc_social::social_guild_invite_and_chat, "sc_social.rs"),
    sc!(sc_social::social_guild_ally_and_war, "sc_social.rs"),
    sc!(sc_social::social_city_challenge, "sc_social.rs"),
    // sc_systems (4)
    sc!(sc_systems::systems_mob_respawn, "sc_systems.rs"),
    sc!(sc_systems::systems_aggressive_mob_attacks, "sc_systems.rs"),
    sc!(sc_systems::systems_city_war_schedule, "sc_systems.rs"),
    sc!(sc_systems::systems_castle_war, "sc_systems.rs"),
    // sc_trade (6)
    sc!(sc_trade::trade_equip_weapon_from_carry, "sc_trade.rs"),
    sc!(sc_trade::trade_cargo_needs_storage_npc, "sc_trade.rs"),
    sc!(sc_trade::trade_two_players_exchange, "sc_trade.rs"),
    sc!(sc_trade::trade_quit_and_tamper, "sc_trade.rs"),
    sc!(sc_trade::trade_personal_shop, "sc_trade.rs"),
    sc!(sc_trade::trade_deprivate_needs_guild_master, "sc_trade.rs"),
    // sc_world (15)
    sc!(sc_world_a::world_carbuncle_wind_buffs_bug5, "sc_world_a.rs"),
    sc!(sc_world_a::world_quest_coveiro, "sc_world_a.rs"),
    sc!(sc_world_a::world_quest_perzen_grade10, "sc_world_a.rs"),
    sc!(sc_world_a::world_quest_sobrevivente, "sc_world_a.rs"),
    sc!(sc_world_a::world_quest_npc_without_quest, "sc_world_a.rs"),
    sc!(sc_world_a::world_quest_jardineiro, "sc_world_a.rs"),
    sc!(sc_world_a::world_quest_treinador1, "sc_world_a.rs"),
    sc!(sc_world_a::world_teleport_gates, "sc_world_a.rs"),
    sc!(sc_world_b::world_castle_zakum_room_blocks_move, "sc_world_b.rs"),
    sc!(sc_world_b::world_change_city, "sc_world_b.rs"),
    sc!(sc_world_b::world_no_view_mob, "sc_world_b.rs"),
    sc!(sc_world_b::world_ranking_request, "sc_world_b.rs"),
    sc!(sc_world_b::world_king_mantle_sapphire, "sc_world_b.rs"),
    sc!(sc_world_b::world_empty_grid_checks_candidate, "sc_world_b.rs"),
    sc!(sc_world_b::world_action_occupied_target_redirects, "sc_world_b.rs"),
];
