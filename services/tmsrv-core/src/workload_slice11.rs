//! Slice 11 (`ScheduledEventSystem` + `ProcessSecMinTimer`) A/B differential parity & benchmark harness.

pub use crate::workload_slice11_data::Slice11GameData;

use dbsrv_core::prng::Fnv1a64;

use crate::systems::min_timer::process_min_timer;
use crate::systems::sec_timer::process_sec_timer;
use crate::systems::sec_timer_state::SecTimerTime;
use crate::workload_slice11_setup::Slice11Workspace;
use crate::workload_slice11_sink::Slice11BenchSink;

const K_SEC_TIMES: [SecTimerTime; 6] = [
    SecTimerTime {
        year: 2025,
        month: 1,
        mday: 1,
        wday: 3,
        hour: 12,
        min: 0,
        sec: 0,
        epoch_secs: 1_735_732_800,
    },
    SecTimerTime {
        year: 2025,
        month: 1,
        mday: 1,
        wday: 3,
        hour: 12,
        min: 4,
        sec: 0,
        epoch_secs: 1_735_733_040,
    },
    SecTimerTime {
        year: 2025,
        month: 1,
        mday: 1,
        wday: 3,
        hour: 12,
        min: 9,
        sec: 0,
        epoch_secs: 1_735_733_340,
    },
    SecTimerTime {
        year: 2025,
        month: 1,
        mday: 1,
        wday: 3,
        hour: 12,
        min: 15,
        sec: 0,
        epoch_secs: 1_735_733_700,
    },
    SecTimerTime {
        year: 2024,
        month: 12,
        mday: 31,
        wday: 2,
        hour: 12,
        min: 0,
        sec: 0,
        epoch_secs: 1_735_646_400,
    },
    SecTimerTime {
        year: 2025,
        month: 1,
        mday: 1,
        wday: 3,
        hour: 12,
        min: 24,
        sec: 0,
        epoch_secs: 1_735_734_240,
    },
];

fn hash_final_state(ws: &Slice11Workspace, h: &mut Fnv1a64) {
    for &v in &[
        ws.timer_state.sec_counter as i32,
        ws.timer_state.min_counter as i32,
        ws.timer_state.save_count as i32,
        ws.timer_state.carta_time,
        ws.timer_state.carta_sala,
        ws.timer_state.current_weather,
        ws.world_state.castle_server,
        ws.world_state.newbie_event_server,
        ws.timer_state.kefra_live,
        ws.timer_state.kingdom1_clear,
        ws.timer_state.kingdom2_clear,
    ] {
        h.write_i32(v);
    }
    for &i in &ws.player_slots {
        h.write_i32(ws.mobs[i].mob.current_score.hp);
        h.write_i32(ws.mobs[i].mob.current_score.mp);
        h.write_i32(ws.users[i].mode);
        h.write_i32(ws.users[i].req_hp);
        h.write_i32(ws.users[i].req_mp);
        h.write_i32(ws.mobs[i].quest_flag);
    }
    for g in 17..26usize {
        h.write_i32(ws.ground_items[g].state);
        h.write_i32(ws.ground_items[g].delay);
    }
}

fn run_seed(ws: &mut Slice11Workspace, data: &Slice11GameData, seed: u32, use_soa: bool) -> u64 {
    ws.setup_seed_world(seed, use_soa);
    let mut sink = Slice11BenchSink::new(ws.sock_active, 100_000);

    for round in 0..3usize {
        ws.timer_state.water_clear1[0][1] = 2;
        ws.timer_state.water_clear1[1][8] = 2;
        ws.timer_state.carta_time = 2;
        ws.timer_state.carta_sala = 1 + (round % 3) as i32;
        for t in 0..36usize {
            sink.tick_now = 100_000 + (round as u32) * 5_000 + (t as u32) * 100;
            if t == 10 {
                ws.timer_state.billing = 1;
                ws.timer_state.bill_counter = 1;
            }
            let now = K_SEC_TIMES[(round + t) % 6];
            ws.with_ctx(data, use_soa, |ctx| process_sec_timer(ctx, &mut sink, now));
        }
        sink.tick_now = 120_000 + (round as u32) * 100;
        let min_now = if round == 2 {
            SecTimerTime {
                year: 2025,
                month: 1,
                mday: 2,
                wday: 4,
                hour: 12,
                min: 0,
                sec: 0,
                epoch_secs: 1_735_819_200,
            }
        } else {
            K_SEC_TIMES[0]
        };
        ws.with_ctx(data, use_soa, |ctx| process_min_timer(ctx, &mut sink, min_now));
    }

    hash_final_state(ws, sink.hash());
    sink.hash().finish()
}

/// Runs Slice 11 differential parity / benchmark workload and returns `(digests, combined)`.
#[must_use]
pub fn run_workload_slice11(data: &Slice11GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice11Workspace::new(use_soa);
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::OFFSET;
    for r in 0..reps.max(1) {
        combined = Fnv1a64::OFFSET;
        for s in 0..seeds {
            let d = run_seed(&mut ws, data, s, use_soa);
            if r == 0 {
                digests.push(d);
            }
            combined ^= d;
            combined = combined.wrapping_mul(Fnv1a64::PRIME);
        }
    }
    (digests, combined)
}
