//! Fuzz target for `PacketFramer` (`fuzz_sock_read.cpp` equivalent against production Rust framing).

use std::fs;
use std::path::Path;

use dbsrv_core::protocol::framer::PacketFramer;
use dbsrv_core::protocol::{HEADER_SIZE, INITCODE, MAX_MESSAGE_SIZE, RECV_BUFFER_SIZE};

use crate::rng::fnv1a_64;

/// Runs one raw network-byte fuzz input against `PacketFramer` (both single-shot and split-chunk delivery).
///
/// Returns a behavioral signature hash so the fuzzer rewards inputs exploring new framing paths.
#[must_use]
pub fn run_sock_input(data: &[u8]) -> u64 {
    if data.is_empty() || data.len() > RECV_BUFFER_SIZE {
        return 0;
    }
    let sig_whole = exercise_framer(data, data.len());
    // Also exercise byte-split streaming so partial headers/INITCODE across TCP reads are covered.
    let chunk = (usize::from(data[0]) % 31) + 1;
    let sig_chunked = exercise_framer(data, chunk);
    sig_whole ^ sig_chunked.rotate_left(17)
}

fn exercise_framer(data: &[u8], chunk_size: usize) -> u64 {
    let mut framer = PacketFramer::with_capacities(data.len().max(HEADER_SIZE), 0, 0);
    let mut sig = 0xcbf2_9ce4_8422_2325u64;
    let mut frames_popped = 0usize;

    for chunk in data.chunks(chunk_size.max(1)) {
        if let Err(err) = framer.push_recv_bytes(chunk) {
            sig ^= fnv1a_64(format!("{err:?}").as_bytes());
            break;
        }
        loop {
            match framer.pop_message() {
                Ok(Some((frame, payload))) => {
                    assert_eq!(frame.size, payload.len(), "PacketFramer size/payload mismatch");
                    assert!(
                        (HEADER_SIZE..=MAX_MESSAGE_SIZE).contains(&frame.size),
                        "PacketFramer emitted out-of-bounds frame size {}",
                        frame.size
                    );
                    let hdr_size = usize::from(u16::from_le_bytes([payload[0], payload[1]]));
                    assert_eq!(
                        hdr_size, frame.size,
                        "PacketFramer decrypted header Size disagrees with frame.size"
                    );
                    let opcode = u16::from_le_bytes([payload[4], payload[5]]);
                    sig = sig.wrapping_mul(0x0100_0000_01b3) ^ (u64::from(opcode) << 1) ^ u64::from(frame.checksum_ok);
                    frames_popped += 1;
                    assert!(
                        frames_popped <= data.len() / HEADER_SIZE + 2,
                        "PacketFramer popped more frames than input bytes could contain"
                    );
                }
                Ok(None) => break,
                Err(err) => {
                    sig ^= fnv1a_64(format!("{err:?}").as_bytes());
                    return sig;
                }
            }
        }
    }
    sig ^ (frames_popped as u64)
}

/// Builds deterministic initial seeds for the `sock` target (raw + validly encrypted streams).
#[must_use]
pub fn default_sock_seeds() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let init = INITCODE.to_le_bytes();

    // Exact 4 raw header seeds matching tools/fuzz_tmsrv.py::sock_seeds
    out.push(("init-only".to_owned(), init.to_vec()));

    let header = |size: i16, typ: i16| -> [u8; 12] {
        let mut h = [0u8; 12];
        h[0..2].copy_from_slice(&size.to_le_bytes());
        h[4..6].copy_from_slice(&typ.to_le_bytes());
        h[6..8].copy_from_slice(&1i16.to_le_bytes());
        h
    };

    let mut one = init.to_vec();
    one.extend_from_slice(&header(12, 0x03A0));
    out.push(("one-header".to_owned(), one));

    let mut two = init.to_vec();
    two.extend_from_slice(&header(16, 0x036C));
    two.extend_from_slice(&[0u8; 4]);
    two.extend_from_slice(&header(12, 0x03A0));
    out.push(("two-packets".to_owned(), two));

    let mut big = init.to_vec();
    big.extend_from_slice(&header(120, 0x020D));
    big.extend_from_slice(&[b'A'; 108]);
    out.push(("big".to_owned(), big));

    // Also include a genuinely encrypted stream so the fuzzer mutates valid checksum/cipher frames too.
    let mut enc_sender = PacketFramer::new();
    let mut p1 = vec![0u8; 52];
    p1[0..2].copy_from_slice(&52u16.to_le_bytes());
    p1[4..6].copy_from_slice(&0x036Cu16.to_le_bytes());
    let _ = enc_sender.queue_message(&mut p1, 5, 1000);
    let mut p2 = vec![0u8; 16];
    p2[0..2].copy_from_slice(&16u16.to_le_bytes());
    p2[4..6].copy_from_slice(&0x03A0u16.to_le_bytes());
    let _ = enc_sender.queue_message(&mut p2, 9, 1050);
    let mut enc = init.to_vec();
    enc.extend_from_slice(enc_sender.pending_send());
    out.push(("encrypted-two".to_owned(), enc));

    out
}

/// Writes `default_sock_seeds()` into `dir`.
pub fn write_sock_seeds(dir: &Path) -> Result<usize, String> {
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let seeds = default_sock_seeds();
    for (name, bytes) in &seeds {
        fs::write(dir.join(name), bytes).map_err(|e| format!("write {name}: {e}"))?;
    }
    Ok(seeds.len())
}
