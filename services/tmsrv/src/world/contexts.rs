//! Scoped `tmsrv-core` context builders on [`TmWorld`].

use dbsrv_core::protocol::account_types::Mob;
use tmsrv_core::dispatch::DispatchWorld;
use tmsrv_core::systems::attack_state::AttackContext;
use tmsrv_core::systems::client_state::ClientMessageContext;
use tmsrv_core::systems::combine_state::CombineContext;
use tmsrv_core::systems::imple_state::ImpleContext;
use tmsrv_core::systems::item_handlers_state::ItemHandlerContext;
use tmsrv_core::systems::item_spawn_soa::ItemSpawnContext;
use tmsrv_core::systems::mob_killed_state::MobKilledContext;
use tmsrv_core::systems::quest_ext_state::QuestExtContext;
use tmsrv_core::systems::sec_timer_state::SecTimerContext;
use tmsrv_core::systems::session_state::SessionContext;
use tmsrv_core::systems::social_state::SocialContext;
use tmsrv_core::systems::spawn_context::SpawnContext;
use tmsrv_core::systems::trade_state::TradeContext;
use tmsrv_core::systems::use_item_state::UseItemContext;
use tmsrv_core::systems::whisper_state::WhisperContext;
use tmsrv_core::systems::world_event_state::WorldEventContext;
use tmsrv_core::systems::world_quest_state::WorldQuestContext;
use tmsrv_core::tables::HitRateTable;

use super::TmWorld;

macro_rules! build_world_ctx {
    ($self:ident, $bcast:expr, $charged:expr) => {
        WorldEventContext {
            mobs: &mut $self.mobs,
            users: &mut $self.users,
            ground_items: &mut $self.ground_items,
            mob_grid: &mut $self.mob_grid,
            item_grid: &mut $self.item_grid,
            heights: &$self.heights,
            item_list: &$self.item_list,
            lang: &$self.lang,
            guild_names: &mut $self.guild_names,
            rejects: &mut $self.rejects,
            guild_info: &mut $self.guild_info,
            guild_war: &mut $self.guild_war,
            guild_ally: &mut $self.guild_ally,
            pista: &mut $self.pista,
            charged_guild_list: $charged,
            tax_charge_scratch: [(0, 0, 0); 5],
            state: &mut $self.world_state,
            broadcast_soa: $bcast,
            event_soa: None,
            rng: &mut $self.rng,
            use_soa: false,
        }
    };
}

macro_rules! with_sess {
    ($self:ident, |$sctx:ident| $body:expr) => {{
        let charged = $self.session.charged_guild_list;
        let mut wctx = build_world_ctx!($self, Some(&mut $self.broadcast_soa), &charged);
        let mut sctx = SessionContext {
            world: &mut wctx,
            attr: &$self.attr,
            spells: &$self.spells,
            session: &mut $self.session,
            soa: Some(&mut $self.session_soa),
        };
        let $sctx = &mut sctx;
        $body
    }};
}

macro_rules! with_dispatch_world {
    ($self:ident, |$dw:ident, $wctx:ident| $body:expr) => {{
        let charged = $self.session.charged_guild_list;
        let mut $wctx = build_world_ctx!($self, None, &charged);
        $wctx.refresh_tax_charge_scratch();
        let pista4_leaders = [
            $wctx.pista[4].party[0].leader_id as i32,
            $wctx.pista[4].party[1].leader_id as i32,
            $wctx.pista[4].party[2].leader_id as i32,
        ];
        let mut dw = DispatchWorld {
            mobs: $wctx.mobs,
            users: $wctx.users,
            ground_items: $wctx.ground_items,
            mob_grid: $wctx.mob_grid,
            item_grid: $wctx.item_grid,
            heights: $wctx.heights,
            soa: None,
            item_list: $wctx.item_list,
            lang: $wctx.lang,
            guild_names: $wctx.guild_names,
            rejects: $wctx.rejects,
            guild_zones_tax_charge: &$wctx.tax_charge_scratch,
            charged_guild_list: $wctx.charged_guild_list,
            guild_war: $wctx.guild_war,
            guild_ally: $wctx.guild_ally,
            pista4_leaders,
            summon_max_hp: &$self.summon_max_hp,
            npc_gen_resists: &$self.npc_gen_resists,
            current_time: $wctx.state.current_time,
            now_secs: $wctx.state.now_secs,
            server_index: $wctx.state.server_index,
            server_group: $wctx.state.server_group,
            br_state: $wctx.state.br_state,
            rvr_state: $wctx.state.rvr_state,
            castle_state: $wctx.state.castle_state,
            g_torre_state: $self.war_tower.gtorre_state,
            current_weather: $self.session.current_weather,
            newbie_event_server: $wctx.state.newbie_event_server,
        };
        let $dw = &mut dw;
        $body
    }};
}

macro_rules! with_spawn_ctx_inner {
    ($self:ident, |$sctx:ident| $body:expr) => {{
        let summons: Vec<Mob> = (0..50)
            .map(|i| $self.summon_table.get(i).cloned().unwrap_or_default())
            .collect();
        with_dispatch_world!($self, |dw, wctx| {
            let mut sctx = SpawnContext {
                world: dw,
                attr: &$self.attr,
                spells: &$self.spells,
                summon_table: &summons,
                npc_gen: &mut $self.npc_gen_runtime,
                mob_merc: &$self.sec_timer.mob_merc,
                guild_info: wctx.guild_info,
                guild_imposto_id: &mut $self.sec_timer.guild_imposto_id,
                empty_mob_cursor: &mut $self.empty_mob_cursor,
                war_tower: &mut $self.war_tower,
                castle_zakum: &mut $self.castle_zakum,
                sec_counter: $self.sec_timer.sec_counter,
                br_state: wctx.state.br_state,
                rvr_state: wctx.state.rvr_state,
                mob_pos_soa: None,
                sim_soa: None,
                spawn_soa: None,
                rng: wctx.rng,
            };
            let $sctx = &mut sctx;
            $body
        })
    }};
}

impl TmWorld {
    /// Invokes `f` with a borrowed `WorldEventContext`.
    pub fn with_world_ctx<R>(&mut self, f: impl FnOnce(&mut WorldEventContext<'_>) -> R) -> R {
        let charged = self.session.charged_guild_list;
        let mut ctx = build_world_ctx!(self, Some(&mut self.broadcast_soa), &charged);
        f(&mut ctx)
    }

    /// Invokes `f` with a borrowed `SessionContext`.
    pub fn with_session_ctx<R>(&mut self, f: impl FnOnce(&mut SessionContext<'_, '_>) -> R) -> R {
        with_sess!(self, |sctx| f(sctx))
    }

    /// Invokes `f` with a borrowed `ClientMessageContext`.
    pub fn with_client_ctx<R>(&mut self, f: impl FnOnce(&mut ClientMessageContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = ClientMessageContext {
                sess: sctx,
                client: &mut self.client,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `SecTimerContext`.
    pub fn with_sec_timer_ctx<R>(&mut self, f: impl FnOnce(&mut SecTimerContext<'_, '_>) -> R) -> R {
        let charged = self.session.charged_guild_list;
        let mut wctx = build_world_ctx!(self, Some(&mut self.broadcast_soa), &charged);
        let mut ctx = SecTimerContext {
            world: &mut wctx,
            state: &mut self.sec_timer,
            soa: None,
        };
        f(&mut ctx)
    }

    /// Invokes `f` with a borrowed `AttackContext` and `HitRateTable`.
    pub fn with_attack_ctx<R>(&mut self, f: impl FnOnce(&mut AttackContext<'_, '_, '_>, &HitRateTable) -> R) -> R {
        let hit_rates = &self.hit_rates;
        with_sess!(self, |sctx| {
            let mut ctx = AttackContext {
                sess: sctx,
                state: &mut self.attack,
                npc_soa: None,
            };
            f(&mut ctx, hit_rates)
        })
    }

    /// Invokes `f` with a borrowed `TradeContext`.
    pub fn with_trade_ctx<R>(&mut self, f: impl FnOnce(&mut TradeContext<'_, '_, '_>) -> R) -> R {
        let guild_imposto_id = self.sec_timer.guild_imposto_id;
        with_sess!(self, |sctx| {
            let mut ctx = TradeContext {
                sess: sctx,
                state: &mut self.trade,
                guild_imposto_id: &guild_imposto_id,
                slot_soa: None,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `SocialContext`.
    pub fn with_social_ctx<R>(&mut self, f: impl FnOnce(&mut SocialContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = SocialContext {
                sess: sctx,
                state: &mut self.social,
                social_soa: None,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `WhisperContext`.
    pub fn with_whisper_ctx<R>(&mut self, f: impl FnOnce(&mut WhisperContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = WhisperContext {
                sess: sctx,
                state: &mut self.whisper,
                whisper_soa: None,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `CombineContext`.
    pub fn with_combine_ctx<R>(&mut self, f: impl FnOnce(&mut CombineContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = CombineContext {
                sess: sctx,
                state: &mut self.combine,
                combine_soa: None,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `ItemHandlerContext`.
    pub fn with_item_handler_ctx<R>(&mut self, f: impl FnOnce(&mut ItemHandlerContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = ItemHandlerContext {
                sess: sctx,
                mob_merc: &mut self.sec_timer.mob_merc,
                level_items: &self.spawn_level_items,
                guild_imposto_id: &self.sec_timer.guild_imposto_id,
                state: &mut self.item_handlers,
                item_soa: None,
                merc_soa: Some(&self.mob_merc_soa),
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `ItemSpawnContext`.
    pub fn with_item_spawn_ctx<R>(&mut self, f: impl FnOnce(&mut ItemSpawnContext<'_, '_>) -> R) -> R {
        with_dispatch_world!(self, |dw, wctx| {
            let mut ctx = ItemSpawnContext {
                world: dw,
                level_items: &self.spawn_level_items,
                state: &mut self.item_handlers.item_spawn,
                item_soa: None,
                rng: wctx.rng,
                use_soa: false,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `UseItemContext`.
    pub fn with_use_item_ctx<R>(&mut self, f: impl FnOnce(&mut UseItemContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = UseItemContext {
                sess: sctx,
                cfg: &self.use_item_cfg,
                use_soa: None,
                msg_vec: &mut self.use_item_msg_vec,
                log_buf: &mut self.use_item_log_buf,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `QuestExtContext`.
    pub fn with_quest_ext_ctx<R>(&mut self, f: impl FnOnce(&mut QuestExtContext<'_, '_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut wq = WorldQuestContext {
                sess: sctx,
                state: &mut self.world_quest,
                wq_soa: None,
            };
            let mut ctx = QuestExtContext {
                wq: &mut wq,
                cfg: &self.quest_ext_cfg,
                ext_soa: None,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `ImpleContext`.
    pub fn with_imple_ctx<R>(&mut self, f: impl FnOnce(&mut ImpleContext<'_, '_, '_>) -> R) -> R {
        with_sess!(self, |sctx| {
            let mut ctx = ImpleContext {
                sess: sctx,
                imple: &mut self.imple,
                soa: None,
            };
            f(&mut ctx)
        })
    }

    /// Invokes `f` with a borrowed `SpawnContext`.
    pub fn with_spawn_ctx<R>(&mut self, f: impl FnOnce(&mut SpawnContext<'_, '_>) -> R) -> R {
        with_spawn_ctx_inner!(self, |sctx| f(sctx))
    }

    /// Invokes `f` with a borrowed `MobKilledContext`.
    pub fn with_mob_killed_ctx<R>(&mut self, f: impl FnOnce(&mut MobKilledContext<'_, '_, '_>) -> R) -> R {
        self.mob_killed.pista = self.pista;
        self.mob_killed.kefra_live = self.sec_timer.kefra_live;
        let res = with_spawn_ctx_inner!(self, |sctx| {
            let mut mctx = MobKilledContext {
                spawn: sctx,
                state: &mut self.mob_killed,
            };
            f(&mut mctx)
        });
        self.pista = self.mob_killed.pista;
        self.sec_timer.kefra_live = self.mob_killed.kefra_live;
        self.session.kefra_live = self.mob_killed.kefra_live;
        self.world_quest.kefra_live = self.mob_killed.kefra_live;
        res
    }
}
