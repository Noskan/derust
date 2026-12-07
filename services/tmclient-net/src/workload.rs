//! Deterministic 100-seed benchmark & A/B parity workload matching `bench_legacy.cpp`.
//!
//! Exercises full packet encryption (`add_message`), `SendQueue` login `SecretCode` rotation,
//! fixed vs random keyword paths, `INIT_CODE` handshake, partial TCP stream batching,
//! `refresh_send_buffer` / `refresh_recv_buffer` compactions, and corrupted-payload checksum
//! detection across variable packet sizes (`12..=3600` bytes).

use crate::header::{INIT_CODE, MAX_KEYWORD_QUEUE, PacketHeader, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE};
use crate::prng::{Fnv1a64, W2Rng};
use crate::session::ClientNetSession;

const SIZES: [u16; 8] = [12, 24, 52, 120, 268, 528, 1828, 3600];

/// Executes a single deterministic `seed` over `ops` WYD client packet round-trips.
///
/// Produces the exact 64-bit FNV-1a digest emitted by `bench_legacy.cpp` for `seed`.
///
/// # Examples
///
/// ```rust
/// use tmclient_net::workload::run_seed;
///
/// let d_simd = run_seed(0, 64, true);
/// let d_scalar = run_seed(0, 64, false);
/// assert_eq!(d_simd, d_scalar);
/// ```
#[must_use]
pub fn run_seed(seed: u32, ops: usize, use_simd: bool) -> u64 {
    let mut tx = ClientNetSession::new_connected();
    let mut rx = ClientNetSession::new_uninitialized_connected();
    run_seed_with_sessions(seed, ops, use_simd, &mut tx, &mut rx)
}

/// Executes `seed` reusing pre-allocated `tx`/`rx` workspaces (`soa_simd` zero-reallocation path).
#[must_use]
pub fn run_seed_with_sessions(
    seed: u32,
    ops: usize,
    use_simd: bool,
    tx: &mut ClientNetSession,
    rx: &mut ClientNetSession,
) -> u64 {
    let mut rng = W2Rng::new(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
    let encode_bytes = [0u8; 4];

    tx.reset(true, true);
    rx.reset(true, false);
    tx.set_simd_enabled(use_simd);
    rx.set_simd_enabled(use_simd);

    if (seed & 1) != 0 {
        for slot in &mut tx.send_queue[..MAX_KEYWORD_QUEUE] {
            *slot = ((rng.next_i32() % 254) + 1) as u8;
        }
    }

    rx.append_recv(&INIT_CODE.to_le_bytes())
        .expect("handshake fits in fresh recv buffer");

    let mut digest = Fnv1a64::new();
    let mut plain_buf = [0u8; 4096];

    for step in 0..ops {
        let pkt_size = usize::from(SIZES[(rng.next_i32() & 7) as usize]);
        let opcode = 0x0100u16.wrapping_add(rng.next_u16() & 0x07FF);
        let entity_id = rng.next_u16() & 0x0FFF;
        let current_time = 100_000u32
            .wrapping_add(seed.wrapping_mul(1000))
            .wrapping_add((step as u32).wrapping_mul(17));

        plain_buf[..12].fill(0);
        PacketHeader {
            size: pkt_size as u16,
            keyword: 0,
            checksum: 0,
            msg_type: opcode,
            id: entity_id,
            tick: 0,
        }
        .encode(&mut plain_buf[..pkt_size])
        .expect("pkt_size >= 12");

        for (offset, b) in plain_buf[12..pkt_size].iter_mut().enumerate() {
            let i = (offset + 12) as u32;
            *b = ((rng.next_u16() as u32).wrapping_add(i.wrapping_mul(31)) & 0xFF) as u8;
        }

        if tx.send_pos + pkt_size >= SEND_BUFFER_SIZE - 4096 {
            tx.sent_pos = tx.send_pos / 2;
            tx.refresh_send_buffer();
            tx.send_pos = 0;
            tx.sent_pos = 0;
        }

        let prev_send_pos = tx.send_pos;
        let fixed_kw = if (step & 15) == 7 {
            Some(((rng.next_i32() % 255) + 1) as u8)
        } else {
            None
        };

        let ok = i32::from(
            tx.add_message(&mut plain_buf[..pkt_size], fixed_kw, current_time, &mut rng)
                .is_ok(),
        );
        digest.write_i32(ok);

        let wire_len = tx.send_pos - prev_send_pos;
        digest.write_i32(wire_len as i32);

        let all_pending = tx.pending_send_bytes();
        let pending_offset = prev_send_pos - tx.sent_pos;
        let wire_slice = &all_pending[pending_offset..pending_offset + wire_len];
        digest.write(&wire_slice[..pkt_size.min(32)]);

        if rx.recv_pos + wire_len >= RECV_BUFFER_SIZE - 4096 {
            rx.refresh_recv_buffer();
        }

        // Copy wire packet into rx; every 64th packet flip 1 ciphertext byte to test ErrorCode = 1.
        let corrupt = (step & 63) == 31 && wire_len > 16;
        if corrupt {
            let mut corrupted = [0u8; 4096];
            corrupted[..wire_len].copy_from_slice(wire_slice);
            corrupted[14] ^= 0x5A;
            rx.append_recv(&corrupted[..wire_len]).expect("rx buffer compacted");
        } else {
            rx.append_recv(wire_slice).expect("rx buffer compacted");
        }

        if (step & 3) != 2 || step + 1 == ops {
            loop {
                match rx.read_message(&encode_bytes) {
                    Ok(Some(out)) => {
                        digest.write_i32(out.error_code as i32);
                        digest.write_i32(out.error_type);
                        digest.write(rx.last_message());
                    }
                    Ok(None) => {
                        digest.write_i32(0);
                        digest.write_i32(0);
                        break;
                    }
                    Err(rej) => {
                        digest.write_i32(rej.error_code as i32);
                        digest.write_i32(rej.error_type);
                        break;
                    }
                }
            }
            if (step & 15) == 11 {
                rx.refresh_recv_buffer();
            }
        }
    }

    digest.write_i32(tx.send_count);
    digest.write_i32(rx.recv_count);
    digest.write_u32(tx.last_send_time);
    digest.finish()
}

/// Runs `seeds` deterministic seeds of `ops` packets each and returns `(per_seed_digests, combined)`.
#[must_use]
pub fn run_workload(seeds: u32, ops: usize, use_simd: bool) -> (Vec<u64>, u64) {
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::new();
    if use_simd {
        let mut tx = ClientNetSession::new_connected();
        let mut rx = ClientNetSession::new_uninitialized_connected();
        for s in 0..seeds {
            let d = run_seed_with_sessions(s, ops, true, &mut tx, &mut rx);
            digests.push(d);
            combined.write_u64(d);
        }
    } else {
        for s in 0..seeds {
            let d = run_seed(s, ops, false);
            digests.push(d);
            combined.write_u64(d);
        }
    }
    (digests, combined.finish())
}
