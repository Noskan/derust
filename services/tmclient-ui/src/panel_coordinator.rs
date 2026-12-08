//! Declarative mutual-exclusion visibility rules and `ESC` close cascade for `TMFieldScene`
//! panels (`Inventory`, `CharInfo`, `Cargo`, `Shop`, `Trade`, `AutoTrade`, `Mix`, `Combine4`,
//! `HellGate`, `Gamble`, `MrMix`, `Mission`, `Skill`, `SkillMaster`, `Portal`) (**Wave 11**).
//!
//! Eliminates dereference-before-null-check bugs on `m_pGambleStore`, `m_pMixPanel`, and
//! `m_pMissionPanel` (`TMFieldScene_Panels.cpp:79-112`) and replaces 5 copy-pasted 45-line
//! crafting/store panel toggles with one pure bitmask transition coordinator.

pub const PNL_INVEN: u32 = 1 << 0;
pub const PNL_CHAR: u32 = 1 << 1;
pub const PNL_SKILL: u32 = 1 << 2;
pub const PNL_SKILLM: u32 = 1 << 3;
pub const PNL_SHOP: u32 = 1 << 4;
pub const PNL_CARGO: u32 = 1 << 5;
pub const PNL_CARGO1: u32 = 1 << 6;
pub const PNL_TRADE: u32 = 1 << 7;
pub const PNL_AUTOTRADE: u32 = 1 << 8;
pub const PNL_ITEMMIX: u32 = 1 << 9;
pub const PNL_ITEMMIX4: u32 = 1 << 10;
pub const PNL_HELLGATE: u32 = 1 << 11;
pub const PNL_GAMBLE: u32 = 1 << 12;
pub const PNL_MRMIX: u32 = 1 << 13;
pub const PNL_MISSION: u32 = 1 << 14;
pub const PNL_PORTAL: u32 = 1 << 15;
pub const PNL_PARTY: u32 = 1 << 16;
pub const PNL_SYSTEM: u32 = 1 << 17;
pub const PNL_INPUTGOLD: u32 = 1 << 18;
pub const PNL_HELP: u32 = 1 << 19;
pub const PNL_QUEST: u32 = 1 << 20;
pub const PNL_PGT: u32 = 1 << 21;
pub const PNL_FIREWORK: u32 = 1 << 22;
pub const PNL_TOTO: u32 = 1 << 23;
pub const PNL_MSG: u32 = 1 << 24;
pub const PNL_SERVER: u32 = 1 << 25;
pub const PNL_MSGBOX: u32 = 1 << 26;
pub const PNL_QOL: u32 = 1 << 27;
pub const PNL_WEB: u32 = 1 << 28;

/// Inventory grid `TMEGRIDTYPE` constants matching `client/src/ui/SGrid.h`.
pub const GRID_MODE_DEFAULT: i32 = 0;
pub const GRID_MODE_SELL: i32 = 3;
pub const GRID_MODE_TRADEINV: i32 = 7;
pub const GRID_MODE_TRADEINV2: i32 = 10;
pub const GRID_MODE_TRADEINV3: i32 = 13;
pub const GRID_MODE_TRADEINV6: i32 = 15;
pub const GRID_MODE_TRADEINV8: i32 = 16;

/// Side-effect flags returned to the C++ humble shell after a panel transition.
pub const ACT_CLEAR_COMBINE: u32 = 1 << 0;
pub const ACT_CLEAR_COMBINE4: u32 = 1 << 1;
pub const ACT_CLEAR_MRMIX: u32 = 1 << 2;
pub const ACT_CLEAR_MISSION: u32 = 1 << 3;
pub const ACT_DETACH_CURSOR: u32 = 1 << 4;
pub const ACT_CLOSE_INPUT_COIN: u32 = 1 << 5;
pub const ACT_CLOSE_AUTOTRADE: u32 = 1 << 6;
pub const ACT_CLOSE_TRADE: u32 = 1 << 7;
pub const ACT_CLOSE_GAMBLE: u32 = 1 << 8;
pub const ACT_CLOSE_SHOP: u32 = 1 << 9;
pub const ACT_PLAY_SFX_51: u32 = 1 << 10;
pub const ACT_SEND_CLOSE_TRADE: u32 = 1 << 11;
pub const ACT_POS_INVEN_RIGHT: u32 = 1 << 12;

/// Crafting/merchant station variants sharing the inventory-docked mutual-exclusion rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StationPanelKind {
    AilynMix = 0,
    TinyCombine4 = 1,
    HellGateStore = 2,
    MrItemMix = 3,
    MissionCombine = 4,
}

/// Snapshot of active field panels and null-presence bitmask (`present_mask`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelTransitionOutcome {
    pub visible_mask: u32,
    pub actions: u32,
    pub inv_grid_mode: i32,
    pub equip_grid_default: u8,
    pub esc_action_code: u8,
    pub pad: [u8; 2],
}

const fn mk_outcome(
    visible_mask: u32,
    actions: u32,
    inv_grid_mode: i32,
    equip_grid_default: u8,
) -> PanelTransitionOutcome {
    PanelTransitionOutcome {
        visible_mask,
        actions,
        inv_grid_mode,
        equip_grid_default,
        esc_action_code: 0,
        pad: [0; 2],
    }
}

/// Priority action resolved by `TMFieldScene::OnESC()` (`TMFieldScene_Input.cpp:1166-1287`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EscCascadeAction {
    SwitchWebBrowserOff = 1,
    CloseQolHub = 2,
    CloseAutoTrade = 3,
    ClosePgt = 4,
    CloseQuest = 5,
    CloseFireWork = 6,
    CloseToto = 7,
    CloseInventory = 8,
    CloseSkill = 9,
    CloseCharInfo = 10,
    CloseTrade = 11,
    ToggleParty = 12,
    CloseShop = 13,
    CloseCargo = 14,
    CloseGamble = 15,
    CloseInputGold = 16,
    CloseMsgPanel = 17,
    CloseHelp = 18,
    CloseServerPanel = 19,
    ClosePortal = 20,
    CloseMessageBox = 21,
    OpenSystemPanel = 22,
    CloseSystemPanel = 23,
}

/// Evaluates `TMFieldScene::SetVisibleInventory()` safely even when `m_pGambleStore`,
/// `m_pMixPanel`, or `m_pMissionPanel` are null (`!(present_mask & bit)`).
///
/// ```
/// use tmclient_ui::panel_coordinator::{
///     ACT_CLEAR_MISSION, ACT_CLEAR_MRMIX, PNL_GAMBLE, PNL_INVEN, PNL_MISSION, PNL_MRMIX,
///     eval_toggle_inventory,
/// };
/// let open = eval_toggle_inventory(PNL_INVEN | PNL_GAMBLE, PNL_INVEN | PNL_GAMBLE);
/// assert_ne!(open.visible_mask & PNL_INVEN, 0);
/// assert_eq!(open.visible_mask & PNL_GAMBLE, 0);
/// let close = eval_toggle_inventory(PNL_INVEN | PNL_MRMIX | PNL_MISSION, PNL_INVEN);
/// assert_eq!(close.visible_mask & PNL_INVEN, 0);
/// assert_ne!(close.actions & (ACT_CLEAR_MRMIX | ACT_CLEAR_MISSION), 0);
/// ```
#[must_use]
pub const fn eval_toggle_inventory(visible_mask: u32, present_mask: u32) -> PanelTransitionOutcome {
    let mut vis = visible_mask & present_mask;
    let mut actions = ACT_PLAY_SFX_51;
    let had_gamble = (vis & PNL_GAMBLE) != 0;
    if had_gamble {
        vis &= !(PNL_INVEN | PNL_CHAR | PNL_GAMBLE);
        actions |= ACT_CLOSE_GAMBLE;
    }
    let opening = (vis & PNL_INVEN) == 0;
    if (vis & PNL_AUTOTRADE) != 0 {
        vis &= !PNL_AUTOTRADE;
        actions |= ACT_CLOSE_AUTOTRADE;
    }
    if opening {
        return mk_outcome(vis | (PNL_INVEN & present_mask), actions, GRID_MODE_DEFAULT, 1);
    }
    if (vis & PNL_TRADE) != 0 {
        vis &= !PNL_TRADE;
        actions |= ACT_CLOSE_TRADE;
    }
    vis &= !(PNL_INVEN
        | PNL_MRMIX
        | PNL_MISSION
        | PNL_SHOP
        | PNL_CARGO
        | PNL_ITEMMIX
        | PNL_ITEMMIX4
        | PNL_HELLGATE
        | PNL_INPUTGOLD);
    actions |= ACT_CLEAR_COMBINE
        | ACT_CLEAR_COMBINE4
        | ACT_CLEAR_MRMIX
        | ACT_CLEAR_MISSION
        | ACT_CLOSE_SHOP
        | ACT_DETACH_CURSOR;
    mk_outcome(vis, actions, GRID_MODE_DEFAULT, 1)
}

/// Evaluates opening/closing one of the 5 crafting/HellGate panels (`SetVisibleMixItem`,
/// `SetVisibleMixItemTiini`, `SetVisibleHellGateStore`, `SetVisibleMixPanel`, `SetVisibleMissionPanel`).
#[must_use]
pub const fn eval_set_station_panel(
    visible_mask: u32,
    present_mask: u32,
    kind: StationPanelKind,
    show: bool,
) -> PanelTransitionOutcome {
    let mut vis = visible_mask & present_mask;
    let mut actions = 0;
    if (vis & PNL_INPUTGOLD) != 0 {
        vis &= !PNL_INPUTGOLD;
        actions |= ACT_CLOSE_INPUT_COIN;
    }
    let (panel_bit, grid_mode, clear_flag, dock_right) = match kind {
        StationPanelKind::AilynMix => (PNL_ITEMMIX, GRID_MODE_TRADEINV3, ACT_CLEAR_COMBINE, false),
        StationPanelKind::TinyCombine4 => (PNL_ITEMMIX4, GRID_MODE_TRADEINV6, ACT_CLEAR_COMBINE4, false),
        StationPanelKind::HellGateStore => (PNL_HELLGATE, GRID_MODE_SELL, 0, false),
        StationPanelKind::MrItemMix => (PNL_MRMIX, GRID_MODE_TRADEINV8, ACT_CLEAR_MRMIX, true),
        StationPanelKind::MissionCombine => (PNL_MISSION, GRID_MODE_TRADEINV3, ACT_CLEAR_MISSION, true),
    };
    if show {
        vis &= !(PNL_SKILL | PNL_CHAR);
        if (vis & PNL_AUTOTRADE) != 0 {
            vis &= !PNL_AUTOTRADE;
            actions |= ACT_CLOSE_AUTOTRADE;
        }
        vis |= (PNL_INVEN | panel_bit) & present_mask;
        if kind as u8 != StationPanelKind::HellGateStore as u8 {
            actions |= ACT_DETACH_CURSOR;
        }
        if dock_right {
            actions |= ACT_POS_INVEN_RIGHT;
        }
        mk_outcome(vis, actions, grid_mode, 0)
    } else {
        mk_outcome(
            vis & !(PNL_INVEN | panel_bit),
            actions | clear_flag,
            GRID_MODE_DEFAULT,
            1,
        )
    }
}

/// Evaluates `SetVisibleShop`, `SetVisibleCargo`, `SetVisibleTrade`, or `SetVisibleGamble`.
#[must_use]
pub const fn eval_set_commerce_panel(
    visible_mask: u32,
    present_mask: u32,
    target_bit: u32,
    mut show: bool,
    extra_guard_active: bool,
) -> PanelTransitionOutcome {
    let mut vis = visible_mask & present_mask;
    let mut actions = ACT_PLAY_SFX_51;
    if target_bit == PNL_GAMBLE && !show && (vis & PNL_GAMBLE) != 0 && extra_guard_active {
        return mk_outcome(vis, 0, GRID_MODE_DEFAULT, 0);
    }
    if (target_bit == PNL_CARGO || target_bit == PNL_CARGO1) && (vis & PNL_GAMBLE) != 0 {
        show = false;
    }
    if target_bit == PNL_SHOP {
        if show {
            if (vis & PNL_AUTOTRADE) != 0 {
                vis &= !PNL_AUTOTRADE;
                actions |= ACT_CLOSE_AUTOTRADE;
            }
            if (vis & PNL_TRADE) != 0 {
                vis &= !PNL_TRADE;
                actions |= ACT_CLOSE_TRADE;
            }
            vis = (vis & !(PNL_CHAR | PNL_CARGO | PNL_SKILL)) | ((PNL_SHOP | PNL_INVEN) & present_mask);
            return mk_outcome(
                vis,
                actions | ACT_DETACH_CURSOR | ACT_POS_INVEN_RIGHT,
                GRID_MODE_SELL,
                0,
            );
        }
        vis &= !(PNL_SHOP | PNL_INVEN);
    } else if target_bit == PNL_CARGO || target_bit == PNL_CARGO1 {
        if show {
            vis = (vis | ((PNL_CARGO | PNL_CARGO1 | PNL_INVEN) & present_mask)) & !(PNL_SKILL | PNL_SHOP);
            actions |= ACT_POS_INVEN_RIGHT;
        } else {
            vis = (vis & !(PNL_CARGO | PNL_CARGO1 | PNL_INVEN)) | ((PNL_SKILL | PNL_SHOP) & present_mask);
        }
    } else if target_bit == PNL_TRADE {
        let was_vis = (vis & PNL_TRADE) != 0;
        if show {
            if was_vis && (vis & PNL_AUTOTRADE) != 0 {
                vis &= !PNL_AUTOTRADE;
                actions |= ACT_CLOSE_AUTOTRADE;
            }
            vis &= !(PNL_GAMBLE | PNL_SYSTEM | PNL_CHAR | PNL_CARGO | PNL_SKILL | PNL_SKILLM | PNL_SHOP | PNL_HELLGATE);
            return mk_outcome(
                vis | ((PNL_TRADE | PNL_INVEN) & present_mask),
                actions | ACT_DETACH_CURSOR,
                GRID_MODE_TRADEINV,
                0,
            );
        }
        if was_vis && extra_guard_active {
            actions |= ACT_SEND_CLOSE_TRADE;
        }
        vis &= !(PNL_TRADE | PNL_INVEN | PNL_INPUTGOLD);
    } else if target_bit == PNL_GAMBLE {
        if (vis & PNL_INPUTGOLD) != 0 {
            vis &= !PNL_INPUTGOLD;
            actions |= ACT_CLOSE_INPUT_COIN;
        }
        actions &= !ACT_PLAY_SFX_51;
        if show {
            vis &= !(PNL_SKILL | PNL_CHAR | PNL_CARGO | PNL_CARGO1 | PNL_AUTOTRADE | PNL_INVEN | PNL_SHOP);
            return mk_outcome(vis | (PNL_GAMBLE & present_mask), actions, GRID_MODE_DEFAULT, 0);
        }
        vis &= !PNL_GAMBLE;
    }
    mk_outcome(vis, actions, GRID_MODE_DEFAULT, 1)
}

/// Evaluates the exact 23-stage `TMFieldScene::OnESC()` priority cascade (`TMFieldScene_Input.cpp:1166`).
#[must_use]
pub const fn eval_esc_cascade(visible_mask: u32) -> EscCascadeAction {
    const TABLE: &[(u32, EscCascadeAction)] = &[
        (PNL_WEB, EscCascadeAction::SwitchWebBrowserOff),
        (PNL_QOL, EscCascadeAction::CloseQolHub),
        (PNL_AUTOTRADE, EscCascadeAction::CloseAutoTrade),
        (PNL_PGT, EscCascadeAction::ClosePgt),
        (PNL_QUEST, EscCascadeAction::CloseQuest),
        (PNL_FIREWORK, EscCascadeAction::CloseFireWork),
        (PNL_TOTO, EscCascadeAction::CloseToto),
        (PNL_INVEN, EscCascadeAction::CloseInventory),
        (PNL_SKILL, EscCascadeAction::CloseSkill),
        (PNL_CHAR, EscCascadeAction::CloseCharInfo),
        (PNL_TRADE, EscCascadeAction::CloseTrade),
        (PNL_PARTY, EscCascadeAction::ToggleParty),
        (PNL_SHOP, EscCascadeAction::CloseShop),
        (PNL_CARGO, EscCascadeAction::CloseCargo),
        (PNL_GAMBLE, EscCascadeAction::CloseGamble),
        (PNL_INPUTGOLD, EscCascadeAction::CloseInputGold),
        (PNL_MSG, EscCascadeAction::CloseMsgPanel),
        (PNL_HELP, EscCascadeAction::CloseHelp),
        (PNL_SERVER, EscCascadeAction::CloseServerPanel),
        (PNL_PORTAL, EscCascadeAction::ClosePortal),
        (PNL_MSGBOX, EscCascadeAction::CloseMessageBox),
    ];
    let mut idx = 0;
    while idx < TABLE.len() {
        let (bit, act) = TABLE[idx];
        if (visible_mask & bit) != 0 {
            return act;
        }
        idx += 1;
    }
    if (visible_mask & PNL_SYSTEM) == 0 {
        EscCascadeAction::OpenSystemPanel
    } else {
        EscCascadeAction::CloseSystemPanel
    }
}
