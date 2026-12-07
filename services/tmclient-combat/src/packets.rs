//! Wire-exact combat and movement packet serializers (`MSG_Attack*`, `MSG_Action`, `MSG_MOVESTOP`).

use tmclient_inventory::wire_packets::write_msg_header;

/// `MSG_MOVESTOP` opcode (`0x2CB`).
pub const OPCODE_MOVESTOP: u16 = 0x2CB;
/// `MSG_Action_Stop_Opcode` (`0x366`).
pub const OPCODE_ACTION_STOP: u16 = 0x366;
/// `MSG_Attack_Multi_Opcode` (`0x367`, `168` bytes).
pub const OPCODE_ATTACK_MULTI: u16 = 0x367;
/// `MSG_Action2_Opcode` (`0x368`, Skill 73 dash).
pub const OPCODE_ACTION2: u16 = 0x368;
/// `MSG_Action_Opcode` (`0x36C`).
pub const OPCODE_ACTION: u16 = 0x36C;
/// `MSG_Attack_One_Opcode` (`0x39D`, `72` bytes).
pub const OPCODE_ATTACK_ONE: u16 = 0x39D;
/// `MSG_Attack_Two_Opcode` (`0x39E`, `80` bytes).
pub const OPCODE_ATTACK_TWO: u16 = 0x39E;

/// Single 8-byte target damage slot (`STRUCT_DAM`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamEntry {
    /// Target entity ID (`u16` at `+0`, 2 padding bytes at `+2..+4`).
    pub target_id: u16,
    /// Damage code (`-1` skill, `-2` physical, at `+4..+8`).
    pub damage: i32,
}

/// Logical representation of `MSG_Attack` / `MSG_AttackTwo` / `MSG_AttackOne`.
#[derive(Clone, Copy, Debug)]
pub struct AttackPacket {
    /// Packet opcode (`0x367`, `0x39E`, or `0x39D`).
    pub opcode: u16,
    /// Header sender ID (`Header.ID`).
    pub header_id: u16,
    /// Attacker entity ID (`AttackerID` at `+42`).
    pub attacker_id: u16,
    /// Origin X (`PosX` at `+34`).
    pub pos_x: u16,
    /// Origin Y (`PosY` at `+36`).
    pub pos_y: u16,
    /// Target X (`TargetX` at `+38`).
    pub target_x: u16,
    /// Target Y (`TargetY` at `+40`).
    pub target_y: u16,
    /// Hit-rate progress counter (`Progress` at `+44`).
    pub progress: u16,
    /// Animation motion (`Motion` at `+46`).
    pub motion: i8,
    /// Local loopback flag (`FlagLocal` at `+47`).
    pub flag_local: i8,
    /// Double/critical bitfield (`DoubleCritical` at `+48`).
    pub double_critical: i8,
    /// Weapon projectile parameter (`SkillParm` at `+49`).
    pub skill_parm: i8,
    /// Current MP (`-1` on client request, at `+52`).
    pub current_mp: i32,
    /// Skill index (`-1` for basic melee, at `+56`).
    pub skill_index: i16,
    /// Up to 13 target damage slots (`Dam[13]` starting at `+60`).
    pub dam: [DamEntry; 13],
}

impl AttackPacket {
    /// Creates a baseline skill/melee `AttackPacket` matching `MSG_Attack stAttack{}` defaults.
    #[must_use]
    pub const fn new(opcode: u16, my_id: u16, pos_x: i32, pos_y: i32, skill_index: i16) -> Self {
        Self {
            opcode,
            header_id: my_id,
            attacker_id: my_id,
            pos_x: pos_x as u16,
            pos_y: pos_y as u16,
            target_x: pos_x as u16,
            target_y: pos_y as u16,
            progress: 0,
            motion: -1,
            flag_local: 0,
            double_critical: 0,
            skill_parm: 0,
            current_mp: -1,
            skill_index,
            dam: [DamEntry {
                target_id: 0,
                damage: 0,
            }; 13],
        }
    }

    /// Selects opcode and wire byte length (`72`, `80`, or `168`) based on `max_target`.
    pub fn apply_max_target(&mut self, max_target: i32) -> usize {
        if max_target == 1 {
            self.opcode = OPCODE_ATTACK_ONE;
            72
        } else if max_target == 2 {
            self.opcode = OPCODE_ATTACK_TWO;
            80
        } else {
            168
        }
    }

    /// Serializes this attack packet into `size` (`72`, `80`, or `168`) exact wire bytes.
    ///
    /// # Examples
    /// ```
    /// use tmclient_combat::packets::{AttackPacket, OPCODE_ATTACK_ONE};
    ///
    /// let mut pkt = AttackPacket::new(OPCODE_ATTACK_ONE, 100, 2100, 2100, -1);
    /// pkt.dam[0].target_id = 1105;
    /// pkt.dam[0].damage = -2;
    /// let bytes = pkt.to_wire_bytes(72);
    /// assert_eq!(bytes.len(), 72);
    /// assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), OPCODE_ATTACK_ONE);
    /// assert_eq!(u16::from_le_bytes([bytes[60], bytes[61]]), 1105);
    /// assert_eq!(i32::from_le_bytes([bytes[64], bytes[65], bytes[66], bytes[67]]), -2);
    /// ```
    #[must_use]
    pub fn to_wire_bytes(&self, size: usize) -> Vec<u8> {
        let len = size.clamp(72, 168);
        let mut b = vec![0u8; len];
        write_msg_header(&mut b, 0, self.opcode, self.header_id);
        b[34..36].copy_from_slice(&self.pos_x.to_le_bytes());
        b[36..38].copy_from_slice(&self.pos_y.to_le_bytes());
        b[38..40].copy_from_slice(&self.target_x.to_le_bytes());
        b[40..42].copy_from_slice(&self.target_y.to_le_bytes());
        b[42..44].copy_from_slice(&self.attacker_id.to_le_bytes());
        b[44..46].copy_from_slice(&self.progress.to_le_bytes());
        b[46] = self.motion as u8;
        b[47] = self.flag_local as u8;
        b[48] = self.double_critical as u8;
        b[49] = self.skill_parm as u8;
        b[52..56].copy_from_slice(&self.current_mp.to_le_bytes());
        b[56..58].copy_from_slice(&self.skill_index.to_le_bytes());
        let dam_count = match len {
            72 => 1,
            80 => 2,
            _ => 13,
        };
        for (i, d) in self.dam.iter().take(dam_count).enumerate() {
            let off = 60 + i * 8;
            b[off..off + 2].copy_from_slice(&d.target_id.to_le_bytes());
            b[off + 4..off + 8].copy_from_slice(&d.damage.to_le_bytes());
        }
        b
    }
}

/// Encodes a 52-byte `MSG_Action` (`0x366`, `0x368`, or `0x36C`) packet.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn encode_msg_action(
    sender_id: u16,
    opcode: u16,
    pos_x: i16,
    pos_y: i16,
    effect: i32,
    speed: i32,
    route: &[u8; 24],
    target_x: u16,
    target_y: u16,
) -> [u8; 52] {
    let mut b = [0u8; 52];
    write_msg_header(&mut b, 0, opcode, sender_id);
    b[12..14].copy_from_slice(&pos_x.to_le_bytes());
    b[14..16].copy_from_slice(&pos_y.to_le_bytes());
    b[16..20].copy_from_slice(&effect.to_le_bytes());
    b[20..24].copy_from_slice(&speed.to_le_bytes());
    b[24..48].copy_from_slice(route);
    b[48..50].copy_from_slice(&target_x.to_le_bytes());
    b[50..52].copy_from_slice(&target_y.to_le_bytes());
    b
}

/// Client `MSG_MOVESTOP` tracker (`m_stMoveStop`, `36` wire bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveStopState {
    pub next_x: i32,
    pub next_y: i32,
    pub current_x: i32,
    pub current_y: i32,
    pub last_x: i32,
    pub last_y: i32,
}

impl MoveStopState {
    /// Encodes `MSG_MOVESTOP` (`0x2CB`, `36` bytes) when attacking while moving (`TMFieldScene_Combat.cpp:1929-1933`).
    #[must_use]
    pub fn encode_wire(&self, sender_id: u16) -> [u8; 36] {
        let mut b = [0u8; 36];
        write_msg_header(&mut b, 0, OPCODE_MOVESTOP, sender_id);
        b[12..16].copy_from_slice(&self.next_x.to_le_bytes());
        b[16..20].copy_from_slice(&self.next_y.to_le_bytes());
        b[20..24].copy_from_slice(&self.current_x.to_le_bytes());
        b[24..28].copy_from_slice(&self.current_y.to_le_bytes());
        b[28..32].copy_from_slice(&self.last_x.to_le_bytes());
        b[32..36].copy_from_slice(&self.last_y.to_le_bytes());
        b
    }
}
