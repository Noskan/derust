//! Pair-coordinated B4 activities and intentional race conditions (`Trade`, `Party`, `PickupRace`).

use crate::bot::{Act, Bot, JointKind};
use crate::protocol::{OP_QUIT_TRADE, encode_accept_party, encode_remove_party, encode_req_party, encode_signal};
use crate::world::World;

/// Pairs `leader` and `follower` for a joint activity (`Trade`, `Party`, or B4 race).
pub fn start_joint(leader: &mut Bot, follower: &mut Bot, kind: JointKind, now: i64) {
    follower.halt();
    follower.target = 0;
    follower.act = Act::Led;
    follower.led = Some(leader.slot);

    leader.led = Some(follower.slot);
    leader.joint = kind;
    leader.act = Act::Joint;
    leader.step = 0;
    leader.step_at = now;
    leader.halt();
    leader.target = 0;
}

/// Releases `partner` when `owner_slot` disconnects or finishes a joint activity.
pub fn release_partner(partner: &mut Bot, owner_slot: usize) {
    if partner.led == Some(owner_slot) {
        partner.led = None;
        if partner.act == Act::Led {
            partner.act = Act::None;
            partner.next_choice = 0;
        } else if partner.act == Act::Joint {
            partner.act = Act::None;
        }
    }
}

fn end_joint(leader: &mut Bot, follower: &mut Bot, now: i64, outcome: &str) {
    let key = format!("joint_{}_{outcome}", leader.joint.label());
    leader.stats.inc(&key);
    let leader_slot = leader.slot;
    leader.led = None;
    release_partner(follower, leader_slot);
    leader.finish(now);
}

/// Advances a pair-coordinated activity (`leader` guides, `follower` obeys).
pub fn step_joint(leader: &mut Bot, follower: &mut Bot, now: i64, world: &World) {
    if !follower.playing() || follower.dead || leader.dead {
        end_joint(leader, follower, now, "parceiro_saiu");
        return;
    }

    let since = now - leader.step_at;
    if leader.step == 0 {
        if leader.dist(follower.x, follower.y) <= 2 {
            if !follower.walking() {
                leader.step = 1;
                leader.step_at = now;
            }
            return;
        }
        if since > 90_000 {
            end_joint(leader, follower, now, "sem_encontro");
            return;
        }
        if !follower.walking() {
            follower.go_to(world, leader.x + 1, leader.y);
            if !follower.walking() {
                end_joint(leader, follower, now, "sem_caminho");
            }
        }
        return;
    }

    match leader.joint {
        JointKind::Trade | JointKind::TradeConfirmCancel | JointKind::TradeDisconnect => {
            step_trade(leader, follower, now, since, world);
        }
        JointKind::Party => step_party(leader, follower, now, since),
        JointKind::PickupRace => step_pickup_race(leader, follower, now, since, world),
    }
}

fn step_trade(leader: &mut Bot, follower: &mut Bot, now: i64, since: i64, world: &World) {
    match leader.step {
        1 => {
            leader.trade_from = 0;
            follower.trade_from = 0;
            leader.trade_check = false;
            follower.trade_check = false;
            leader.trade_closed = false;
            follower.trade_closed = false;
            leader.send_trade(follower.id, &[], 0, false, now);
            leader.step = 2;
            leader.step_at = now;
        }
        2 => {
            if follower.trade_from == leader.id {
                follower.send_trade(leader.id, &[], 0, false, now);
                leader.step = 3;
                leader.step_at = now;
            } else if since > 5_000 {
                end_joint(leader, follower, now, "pedido_perdido");
            }
        }
        3 => {
            if since < 800 {
                return;
            }
            let slots: Vec<usize> = leader.find_carry(world.junk).into_iter().collect();
            leader.offer_money = 100 + leader.rand(900);
            let money = leader.offer_money.min(leader.coin);
            leader.send_trade(follower.id, &slots, money, false, now);
            if leader.joint == JointKind::TradeDisconnect {
                leader.stats.inc_race("trade_disconnect");
                follower.halt();
                let leader_slot = leader.slot;
                let delay = 4_000 + i64::from(leader.rand(3_000));
                let _ = leader.close(now, delay, true);
                release_partner(follower, leader_slot);
                return;
            }
            leader.step = 4;
            leader.step_at = now;
        }
        4 => {
            if since < 800 {
                return;
            }
            let slots: Vec<usize> = leader.find_carry(world.junk).into_iter().collect();
            let money = leader.offer_money.min(leader.coin);
            leader.send_trade(follower.id, &slots, money, true, now);
            if leader.joint == JointKind::TradeConfirmCancel {
                let tick = follower.server_tick(now);
                follower.send_raw(encode_signal(OP_QUIT_TRADE, follower.id as i16, tick));
                leader.stats.inc_race("trade_confirm_cancel");
                leader.step = 6;
                leader.step_at = now;
                return;
            }
            leader.step = 5;
            leader.step_at = now;
        }
        5 => {
            if leader.trade_check || since > 2_000 {
                follower.send_trade(leader.id, &[], 0, true, now);
                leader.step = 6;
                leader.step_at = now;
            }
        }
        _ => {
            if leader.trade_closed || follower.trade_closed || since > 3_000 {
                if leader.joint == JointKind::Trade {
                    leader.stats.inc(if leader.trade_closed || follower.trade_closed {
                        "trades"
                    } else {
                        "trade_no_close"
                    });
                }
                end_joint(leader, follower, now, "ok");
            }
        }
    }
}

fn step_party(leader: &mut Bot, follower: &mut Bot, now: i64, since: i64) {
    match leader.step {
        1 => {
            follower.party_invite = 0;
            let tick = leader.server_tick(now);
            leader.send_raw(encode_req_party(
                leader.id as i16,
                leader.plan.cls,
                leader.level,
                &leader.plan.name,
                follower.id,
                tick,
            ));
            leader.step = 2;
            leader.step_at = now;
        }
        2 => {
            if follower.party_invite == leader.id {
                let tick = follower.server_tick(now);
                follower.send_raw(encode_accept_party(
                    follower.id as i16,
                    leader.id as i16,
                    &leader.plan.name,
                    tick,
                ));
                leader.step = 3;
                leader.step_at = now;
            } else if since > 5_000 {
                end_joint(leader, follower, now, "convite_perdido");
            }
        }
        3 => {
            if since < 1_500 {
                return;
            }
            leader.send_whisper("", "=vamos", now);
            follower.send_whisper("", "=bora", now);
            leader.stats.inc("party_chats");
            leader.step = 4;
            leader.step_at = now;
        }
        _ => {
            if since < 3_000 {
                return;
            }
            let tick = follower.server_tick(now);
            follower.send_raw(encode_remove_party(follower.id as i16, tick));
            leader.stats.inc("parties");
            end_joint(leader, follower, now, "ok");
        }
    }
}

fn step_pickup_race(leader: &mut Bot, follower: &mut Bot, now: i64, since: i64, world: &World) {
    match leader.step {
        1 => {
            let Some(slot) = leader.find_carry(world.junk) else {
                end_joint(leader, follower, now, "sem_item");
                return;
            };
            leader.drop_item = world.junk;
            leader.ground_id = 0;
            leader.send_drop(slot, now);
            leader.step = 2;
            leader.step_at = now;
        }
        2 => {
            if leader.ground_id != 0 && follower.ground.contains_key(&leader.ground_id) {
                leader.step = 3;
                leader.step_at = now;
            } else if since > 5_000 {
                leader.drop_item = 0;
                end_joint(leader, follower, now, "item_sumiu");
            }
        }
        3 => {
            let gid = leader.ground_id;
            let gitem = leader.ground_item;
            if let Some(a) = leader.free_carry() {
                leader.send_get_item(gid, gitem, a, now);
            }
            if let Some(b) = follower.free_carry() {
                follower.send_get_item(gid, gitem, b, now);
            }
            leader.stats.inc_race("pickup_race");
            leader.step = 4;
            leader.step_at = now;
        }
        _ => {
            if since > 2_000 {
                end_joint(leader, follower, now, "ok");
            }
        }
    }
}
