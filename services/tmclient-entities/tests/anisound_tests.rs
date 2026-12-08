//! Unit, EUC-KR overlong token safety, malformed `AniSound4.txt` rejection,
//! `proptest` fuzzing, and frame-trigger lookup tests for `anisound_table`.

use std::path::Path;

use proptest::prelude::*;
use tmclient_entities::anisound_table::{
    AniFrameSoundInput, AniSoundError, AniSoundTable, MAX_ANI_MOTION, lookup_frame_sound, resolve_zone_walk_sound,
};
use tmclient_entities::motion_fsm::{MOTION_ATTACK02, MOTION_DIE, MOTION_RUN, MOTION_STRIKE};
use tmclient_entities::workload::build_synthetic_anisound_bytes;

#[test]
fn anisound_parser_handles_synthetic_euckr_long_tokens_and_rejects_corrupt_blocks() {
    let raw = if Path::new("data/global/AniSound4.txt").is_file() {
        std::fs::read("data/global/AniSound4.txt").unwrap()
    } else {
        build_synthetic_anisound_bytes()
    };
    let (tbl, count) = AniSoundTable::parse_bytes(&raw).unwrap();
    assert_eq!(count, 60);
    assert!(tbl.speed(0, 0) > 0);
    assert_eq!(tbl.ani(-1, 0), 0);
    assert_eq!(tbl.speed(-1, 0), 0);
    assert_eq!(tbl.sound(60, 0), 0);
    assert_eq!(tbl.ext_ani(9, 0, 0), 0);
    assert_eq!(tbl.ext_speed(9, 0, 0), 0);

    // Overlong 300-byte non-UTF-8 EUC-KR dummy label (would overflow legacy char szDummy[128])
    let mut euckr = vec![0xB1_u8; 300];
    euckr.extend_from_slice(b" 5\n");
    for m in 0..MAX_ANI_MOTION {
        euckr.extend_from_slice(&[0xC7; 200]);
        euckr.extend_from_slice(format!(" {} 24 {}\n", m + 1, 150 + m).as_bytes());
    }
    let (t2, c2) = AniSoundTable::parse_bytes(&euckr).unwrap();
    assert_eq!((c2, t2.ani(5, 3), t2.sound(5, 3)), (1, 4, 153));

    assert_eq!(
        AniSoundTable::parse_bytes(b"Bad -1\n").unwrap_err(),
        AniSoundError::OutOfBoundsObjType(-1)
    );
    assert_eq!(
        AniSoundTable::parse_bytes(b"Bad 60\n").unwrap_err(),
        AniSoundError::OutOfBoundsObjType(60)
    );
    assert_eq!(
        AniSoundTable::parse_bytes(b"Trunc 2\nM0 1 20 100\n").unwrap_err(),
        AniSoundError::UnexpectedEof {
            obj_type: 2,
            motion_slot: 1,
        }
    );
    assert_eq!(
        AniSoundTable::parse_bytes(b"OnlyLabel").unwrap_err(),
        AniSoundError::UnexpectedEof {
            obj_type: 0,
            motion_slot: 0,
        }
    );
    assert_eq!(
        AniSoundTable::parse_bytes(b"Human 0\nM0 1 2 3\n").unwrap_err(),
        AniSoundError::UnexpectedEof {
            obj_type: 0,
            motion_slot: 0,
        }
    );
    assert_eq!(
        AniSoundTable::parse_bytes(b"BadNum abc\n").unwrap_err(),
        AniSoundError::InvalidNumber
    );
}

#[test]
fn frame_trigger_sounds_cover_gallop_water_strike_die_and_mob_attacks() {
    assert_eq!(resolve_zone_walk_sound(9, 3600.0, 2800.0, false), 82);
    for (off, expected) in [
        (0, Some(350)),
        (6, Some(351)),
        (12, Some(352)),
        (14, Some(353)),
        (9, None),
    ] {
        let snd = lookup_frame_sound(&AniFrameSoundInput {
            motion: MOTION_RUN,
            frame_offset: off,
            skin_mesh_type: 31,
            walk_snd_index: 8,
            pos_x: 3600.0,
            pos_y: 2800.0,
            is_focused: 1,
            ..AniFrameSoundInput::default()
        });
        assert_eq!(snd, expected);
    }

    assert_eq!(
        lookup_frame_sound(&AniFrameSoundInput {
            motion: MOTION_STRIKE,
            frame_offset: 1,
            class_id: 4,
            face_mesh: 15,
            table_base_sound: 100,
            ..AniFrameSoundInput::default()
        }),
        Some(312)
    );
    assert_eq!(
        lookup_frame_sound(&AniFrameSoundInput {
            motion: MOTION_DIE,
            frame_offset: 5,
            skin_mesh_type: 20,
            face_mesh: 4,
            scale: 0.5,
            table_base_sound: 100,
            ..AniFrameSoundInput::default()
        }),
        Some(209)
    );
    assert_eq!(
        lookup_frame_sound(&AniFrameSoundInput {
            motion: MOTION_ATTACK02,
            frame_offset: 7,
            skin_mesh_type: 1,
            class_id: 60,
            ..AniFrameSoundInput::default()
        }),
        Some(363)
    );
}

#[test]
fn frame_trigger_all_override_branches() {
    for (walk_idx, exp0, exp5, exp11, exp13) in [
        (1, 184, 185, 196, 197),
        (82, 354, 355, 356, 357),
        (2, 192, 193, 194, 195),
    ] {
        for (off, exp) in [(0, exp0), (5, exp5), (11, exp11), (13, exp13)] {
            assert_eq!(
                lookup_frame_sound(&AniFrameSoundInput {
                    motion: MOTION_RUN,
                    frame_offset: off,
                    skin_mesh_type: 31,
                    walk_snd_index: walk_idx,
                    is_focused: 1,
                    ..AniFrameSoundInput::default()
                }),
                Some(exp)
            );
        }
    }
    for (mot, off, skin, cls, face, exp) in [
        (MOTION_STRIKE, 0, 2, 25, 0, 110),
        (MOTION_STRIKE, 0, 2, 0, 5, 223),
        (MOTION_STRIKE, 0, 4, 0, 3, 104),
        (MOTION_STRIKE, 0, 21, 0, 2, 271),
        (MOTION_STRIKE, 0, 2, 0, 8, 261),
        (MOTION_STRIKE, 0, 5, 35, 0, 11),
        (MOTION_STRIKE, 0, 5, 34, 0, 258),
        (MOTION_STRIKE, 0, 5, 30, 4, 265),
        (MOTION_STRIKE, 0, 5, 60, 0, 364),
        (MOTION_DIE, 6, 2, 25, 0, 110),
        (MOTION_DIE, 6, 2, 0, 6, 224),
        (MOTION_DIE, 6, 3, 0, 1, 104),
        (MOTION_DIE, 6, 21, 0, 3, 271),
        (MOTION_DIE, 6, 2, 0, 7, 262),
        (MOTION_DIE, 6, 2, 0, 8, 263),
        (MOTION_DIE, 6, 5, 34, 0, 259),
        (MOTION_DIE, 6, 5, 35, 0, 11),
        (MOTION_DIE, 6, 5, 36, 0, 264),
        (MOTION_DIE, 6, 5, 39, 0, 268),
        (MOTION_DIE, 6, 5, 60, 0, 365),
        (MOTION_DIE, 6, 0, 4, 15, 299),
        (MOTION_ATTACK02, 6, 2, 25, 0, 110),
        (MOTION_ATTACK02, 6, 2, 0, 4, 226),
        (MOTION_ATTACK02, 6, 2, 0, 5, 222),
        (MOTION_ATTACK02, 6, 4, 0, 3, 104),
        (MOTION_ATTACK02, 6, 21, 0, 2, 271),
        (MOTION_ATTACK02, 6, 2, 0, 9, 201),
        (MOTION_ATTACK02, 6, 5, 35, 0, 11),
        (MOTION_ATTACK02, 6, 5, 33, 1, 265),
    ] {
        assert_eq!(
            lookup_frame_sound(&AniFrameSoundInput {
                motion: mot,
                frame_offset: off,
                skin_mesh_type: skin,
                class_id: cls,
                face_mesh: face,
                scale: 1.0,
                table_base_sound: 100,
                ..AniFrameSoundInput::default()
            }),
            Some(exp)
        );
    }
}

proptest! {
    #[test]
    fn prop_anisound_parser_never_panics_on_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = AniSoundTable::parse_bytes(&bytes);
    }
}
