use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::{MAX_DBACCOUNT, MAX_SERVER, MAX_USER, ProtocolError};
use dbsrv_core::sessions::{
    AccountSession, CharacterSlot, SessionIdx, SessionRegistry, contains_forbidden_word, is_account_banned,
    is_reserved_dos_name, validate_character_name,
};

fn make_session(conn: usize, id: usize, name: &str, mac: [i32; 4]) -> AccountSession {
    let idx = SessionIdx::from_conn_user(conn, id).unwrap();
    let mut file = AccountFile::default();
    file.info.account_name[..name.len()].copy_from_slice(name.as_bytes());
    AccountSession {
        idx,
        account_key: AccountSession::normalize_name(name.as_bytes()),
        slot: CharacterSlot::new(0).ok(),
        secure_pass: true,
        mac,
        file,
    }
}

#[test]
fn session_idx_and_character_slot_fix_legacy_bugs() {
    // Bug #1: Negative or >= 4 character slot rejected before array indexing.
    assert!(matches!(
        CharacterSlot::new(-1),
        Err(ProtocolError::InvalidField {
            field: "CharacterSlot",
            ..
        })
    ));
    assert!(CharacterSlot::new(4).is_err());
    assert_eq!(CharacterSlot::new(2).unwrap().get(), 2);

    // Bug #6: server_and_user preserves conn=0, id=42 and raw bounds.
    let idx0 = SessionIdx::from_conn_user(0, 0).unwrap();
    assert_eq!(idx0.get(), 0);
    assert_eq!(idx0.server_and_user(), (0, 0));

    let idx = SessionIdx::from_conn_user(2, 345).unwrap();
    assert_eq!(idx.server_and_user(), (2, 345));
    assert!(SessionIdx::from_conn_user(MAX_SERVER, 1).is_err());
    assert!(SessionIdx::from_conn_user(0, MAX_USER).is_err());
    assert!(SessionIdx::from_raw(MAX_DBACCOUNT).is_err());
}

#[test]
fn registry_slot_zero_not_found_distinction_and_lifecycle() {
    let mut reg = SessionRegistry::default();
    let idx0 = SessionIdx::from_conn_user(0, 0).unwrap();
    let idx1 = SessionIdx::from_conn_user(0, 1).unwrap();
    let idx2 = SessionIdx::from_conn_user(1, 5).unwrap();

    reg.insert(make_session(0, 0, "PLAYERZERO", [10, 20, 30, 40]));
    reg.insert(make_session(0, 1, "PLAYERONE", [10, 20, 30, 40]));
    reg.insert(make_session(1, 5, "PLAYERTWO", [1, 2, 3, 4]));
    assert_eq!(reg.online_count(), 3);

    // Bug #4: Slot 0 is distinguishable from None.
    assert_eq!(reg.find_by_account(b"PLAYERZERO"), Some(idx0));
    assert_eq!(reg.find_by_account(b"MISSING"), None);
    assert_eq!(reg.count_by_mac([10, 20, 30, 40]), 2);
    assert_eq!(reg.count_by_mac([9, 9, 9, 9]), 0);

    // Replace existing slot updates mac counts and file cleanly.
    reg.insert(make_session(0, 1, "PLAYERONE_NEW", [5, 5, 5, 5]));
    assert_eq!(reg.count_by_mac([10, 20, 30, 40]), 1);
    assert_eq!(reg.find_by_account(b"PLAYERONE_NEW"), Some(idx1));
    assert!(reg.get_mut(idx0).is_some());

    // Remove middle swapped element and verify lookup remains valid.
    assert!(reg.remove(idx0));
    assert!(!reg.remove(idx0));
    assert_eq!(reg.find_by_account(b"PLAYERTWO"), Some(idx2));
    reg.clear();
    assert_eq!(reg.online_count(), 0);
}

#[test]
fn ban_dates_dos_names_and_forbidden_substrings_fix_legacy_bugs() {
    // Bug #2: Unbanned if Year == now_year and YearDay < now_yday.
    assert!(!is_account_banned(0, 0, 126, 200));
    assert!(!is_account_banned(126, 100, 126, 200));
    assert!(is_account_banned(126, 200, 126, 200));
    assert!(is_account_banned(127, 1, 126, 360));
    assert!(!is_account_banned(125, 365, 126, 1));

    // Bug #3: Safe slice scan handles short, spaces, and near-limit strings without OOB.
    let banned = [&b"ADMIN"[..], &b"GM"[..]];
    assert!(contains_forbidden_word(b"A D M I N", &banned));
    assert!(contains_forbidden_word(b"012345678901ADMIN", &banned));
    assert!(!contains_forbidden_word(b"Warrior12345678", &banned));
    assert!(!contains_forbidden_word(b"short", &[b""]));

    assert!(is_reserved_dos_name(b"com1"));
    assert!(is_reserved_dos_name(b"Lpt9"));
    assert!(!is_reserved_dos_name(b"COM99"));
    assert!(!validate_character_name(b""));
    assert!(!validate_character_name(b"KING"));
    assert!(!validate_character_name(b"COM2"));
    assert!(!validate_character_name(b"Bad\xed\xedName"));
    assert!(validate_character_name(b"DerustHero"));
}
