//! Single-threaded deterministic fleet scheduler driving concurrent `tokio` bot TCP tasks.

use std::io::Write as _;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::bot::actions::TickEffect;
use crate::bot::joint::{release_partner, start_joint, step_joint};
use crate::bot::{Act, Bot, BotOptions};
use crate::net::NetEvent;
use crate::plan::make_plans;
use crate::world::World;

/// Parameters for executing a bot fleet run (`loadbot run`).
#[derive(Debug, Clone)]
pub struct FleetRunConfig {
    pub first: usize,
    pub count: usize,
    pub seed: u64,
    pub duration_secs: f64,
    pub login_rate: f64,
    pub ramp_step: usize,
    pub ramp_interval_secs: f64,
    pub options: BotOptions,
}

/// Completed fleet state and elapsed duration for report serialization.
pub struct FleetRunOutput {
    pub bots: Vec<Bot>,
    pub elapsed_secs: f64,
}

#[inline]
fn split_pair(bots: &mut [Bot], a: usize, b: usize) -> (&mut Bot, &mut Bot) {
    if a < b {
        let (left, right) = bots.split_at_mut(b);
        (&mut left[a], &mut right[0])
    } else {
        let (left, right) = bots.split_at_mut(a);
        (&mut right[0], &mut left[b])
    }
}

fn elapsed_ms(origin: Instant) -> i64 {
    i64::try_from(origin.elapsed().as_millis()).unwrap_or(i64::MAX)
}

/// Runs the full bot fleet until `duration_secs` elapses or `SIGINT`/`SIGTERM` is received.
pub async fn run_fleet(world: &World, cfg: &FleetRunConfig) -> FleetRunOutput {
    let origin = Instant::now();
    let plans = make_plans(world, cfg.first, cfg.count, cfg.seed);
    let rate = if cfg.login_rate > 0.0 { cfg.login_rate } else { 5.0 };

    let mut bots: Vec<Bot> = plans
        .into_iter()
        .enumerate()
        .map(|(slot, plan)| {
            let mut bot = Bot::new(slot, plan, cfg.seed);
            let offset_ms = if let Some(wave_idx) = slot.checked_div(cfg.ramp_step) {
                let wave = wave_idx as f64 * cfg.ramp_interval_secs * 1_000.0;
                let within = (slot % cfg.ramp_step) as f64 * 1_000.0 / rate;
                (wave + within) as i64
            } else {
                (slot as f64 * 1_000.0 / rate) as i64
            };
            bot.start_at(1 + offset_ms);
            bot
        })
        .collect();

    println!(
        "loadbot: {} bots ({}..{}), semente {}, {}:{}, {:.0} s",
        cfg.count,
        cfg.first,
        cfg.first + cfg.count.saturating_sub(1),
        cfg.seed,
        cfg.options.host,
        cfg.options.port,
        cfg.duration_secs
    );
    let _ = std::io::stdout().flush();

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<NetEvent>();
    let mut next_conn_id = 1u64;
    let mut stopping = false;
    let mut stop_at = 0i64;
    let mut next_status = 10_000i64;
    let duration_ms = (cfg.duration_secs * 1_000.0) as i64;
    let mut ticker = tokio::time::interval(Duration::from_millis(20));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();

    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            Some(ev) = event_rx.recv() => {
                let now = elapsed_ms(origin);
                handle_net_event(&mut bots, ev, now, world, &cfg.options);
                while let Ok(more) = event_rx.try_recv() {
                    handle_net_event(&mut bots, more, now, world, &cfg.options);
                }
            }
            _ = tokio::signal::ctrl_c(), if !stopping => {
                begin_shutdown(&mut bots, elapsed_ms(origin), &mut stopping, &mut stop_at);
            }
            _ = async {
                if let Some(s) = sigterm.as_mut() {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if !stopping => {
                begin_shutdown(&mut bots, elapsed_ms(origin), &mut stopping, &mut stop_at);
            }
        }

        let now = elapsed_ms(origin);
        if !stopping && now >= duration_ms {
            begin_shutdown(&mut bots, now, &mut stopping, &mut stop_at);
        }
        if stopping && (bots.iter().all(Bot::done) || now - stop_at > 45_000) {
            break;
        }

        for i in 0..bots.len() {
            if bots[i].playing() && bots[i].act == Act::Joint {
                if let Some(partner_slot) = bots[i].led
                    && partner_slot < bots.len()
                    && partner_slot != i
                {
                    let (leader, follower) = split_pair(&mut bots, i, partner_slot);
                    step_joint(leader, follower, now, world);
                } else {
                    bots[i].finish(now);
                }
                continue;
            }

            let buddy = bots[i]
                .plan
                .buddy
                .and_then(|b_idx| b_idx.checked_sub(cfg.first))
                .and_then(|b_slot| bots.get(b_slot))
                .map(Bot::buddy_info);

            match bots[i].tick_solo(now, world, &cfg.options, buddy.as_ref()) {
                TickEffect::None => {}
                TickEffect::WantConnect => {
                    let cid = next_conn_id;
                    next_conn_id += 1;
                    bots[i].connect(now, cid, &cfg.options, &event_tx);
                }
                TickEffect::StartJoint { follower_slot, kind } => {
                    if follower_slot < bots.len() && follower_slot != i {
                        let (leader, follower) = split_pair(&mut bots, i, follower_slot);
                        start_joint(leader, follower, kind, now);
                    }
                }
                TickEffect::ReleasedPartner(partner_slot) => {
                    if let Some(p) = bots.get_mut(partner_slot) {
                        release_partner(p, i);
                    }
                }
            }
        }

        if now >= next_status {
            next_status = now + 10_000;
            let mut playing = 0usize;
            let mut logins = 0i64;
            let mut kills = 0i64;
            let mut deaths = 0i64;
            for b in &bots {
                if b.playing() {
                    playing += 1;
                }
                logins += b.stats.count.get("logins").copied().unwrap_or(0);
                kills += b.stats.count.get("kills").copied().unwrap_or(0);
                deaths += b.stats.count.get("deaths").copied().unwrap_or(0);
            }
            println!(
                "loadbot: {:.0} s, {} jogando, {} logins, {} kills, {} mortes",
                now as f64 / 1_000.0,
                playing,
                logins,
                kills,
                deaths
            );
            let _ = std::io::stdout().flush();
        }
    }

    let elapsed_secs = origin.elapsed().as_secs_f64();
    let snap = bots.iter().filter(|b| b.final_snapshot.is_some()).count();
    println!(
        "loadbot: fim, {:.0} s, {} de {} com inventário final",
        elapsed_secs,
        snap,
        bots.len()
    );
    FleetRunOutput { bots, elapsed_secs }
}

fn handle_net_event(bots: &mut [Bot], ev: NetEvent, now: i64, world: &World, opt: &BotOptions) {
    let slot = match &ev {
        NetEvent::Connected { bot_slot, .. }
        | NetEvent::ConnectFailed { bot_slot, .. }
        | NetEvent::Packet { bot_slot, .. }
        | NetEvent::ProtocolError { bot_slot, .. }
        | NetEvent::Closed { bot_slot, .. } => *bot_slot,
    };
    let Some(bot) = bots.get_mut(slot) else {
        return;
    };
    if let Some(partner_slot) = bot.on_net_event(ev, now, world, opt)
        && let Some(p) = bots.get_mut(partner_slot)
    {
        release_partner(p, slot);
    }
}

fn begin_shutdown(bots: &mut [Bot], now: i64, stopping: &mut bool, stop_at: &mut i64) {
    *stopping = true;
    *stop_at = now;
    for i in 0..bots.len() {
        if let Some(partner_slot) = bots[i].begin_stop(now)
            && let Some(p) = bots.get_mut(partner_slot)
        {
            release_partner(p, i);
        }
    }
    println!("loadbot: saindo (logout de todos)");
    let _ = std::io::stdout().flush();
}
