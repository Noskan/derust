//! Static timer constants, coordinates, dungeon loot, and hazard rectangles for Slice 11.

/// Session lifecycle modes (`server/tmsrv/entities/CUser.h`).
pub const USER_EMPTY: i32 = 0;
pub const USER_ACCEPT: i32 = 1;
pub const USER_LOGIN: i32 = 2;
pub const USER_SAVING4QUIT: i32 = 24;

/// Kingdom clan IDs (`Basedef.h`).
pub const REINO_BLUE: i32 = 7;
pub const REINO_RED: i32 = 8;

/// Wire opcodes for quest/RvR area counters (`Basedef.h`).
pub const MSG_MOB_LEFT_OPCODE: i16 = 176 | 0x0300;
pub const MSG_MOB_COUNT_OPCODE: i16 = 187 | 0x0300;

/// Child billing limit message (`Language.h::_NN_Child_Pay`).
pub const NN_CHILD_PAY: i32 = 206;

/// `W2LoopSetTimer` ID for shutdown tick acceleration (`Basedef.h`).
pub const TIMER_SEC: i32 = 0;

/// Billing channel constant (`CPSock.h::NET_READBILL`).
pub const NET_READBILL: i32 = 104;

/// Single portal rule for Rune Quest +5 Balrog rooms (`ScheduledEventSystem.cpp:55-291`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalrogPortalRule {
    pub px: i32,
    pub py: i32,
    pub stay_room: usize,
    pub next_room: usize,
    pub back_room: usize,
    pub ge2_branch: bool,
    pub spawns_boss: bool,
}

/// All 10 Balrog portal transitions mapped in exact C++ check order.
pub const BALROG_PORTALS: [BalrogPortalRule; 10] = [
    BalrogPortalRule {
        px: 3428,
        py: 1196,
        stay_room: 1,
        next_room: 0,
        back_room: 0,
        ge2_branch: false,
        spawns_boss: false,
    },
    BalrogPortalRule {
        px: 3380,
        py: 1176,
        stay_room: 1,
        next_room: 2,
        back_room: 0,
        ge2_branch: false,
        spawns_boss: false,
    },
    BalrogPortalRule {
        px: 3380,
        py: 1164,
        stay_room: 1,
        next_room: 2,
        back_room: 0,
        ge2_branch: true,
        spawns_boss: false,
    },
    BalrogPortalRule {
        px: 3360,
        py: 1224,
        stay_room: 2,
        next_room: 3,
        back_room: 1,
        ge2_branch: false,
        spawns_boss: false,
    },
    BalrogPortalRule {
        px: 3352,
        py: 1224,
        stay_room: 2,
        next_room: 3,
        back_room: 1,
        ge2_branch: true,
        spawns_boss: false,
    },
    BalrogPortalRule {
        px: 3340,
        py: 1224,
        stay_room: 2,
        next_room: 3,
        back_room: 1,
        ge2_branch: false,
        spawns_boss: false,
    },
    BalrogPortalRule {
        px: 3400,
        py: 1236,
        stay_room: 3,
        next_room: 4,
        back_room: 2,
        ge2_branch: false,
        spawns_boss: true,
    },
    BalrogPortalRule {
        px: 3392,
        py: 1236,
        stay_room: 3,
        next_room: 4,
        back_room: 2,
        ge2_branch: true,
        spawns_boss: true,
    },
    BalrogPortalRule {
        px: 3384,
        py: 1236,
        stay_room: 3,
        next_room: 4,
        back_room: 2,
        ge2_branch: false,
        spawns_boss: true,
    },
    BalrogPortalRule {
        px: 3376,
        py: 1236,
        stay_room: 3,
        next_room: 4,
        back_room: 2,
        ge2_branch: false,
        spawns_boss: true,
    },
];

/// Balrog room destination coordinates (`Server.cpp::PistaBalrogPos`).
pub const PISTA_BALROG_POS: [[i32; 2]; 5] = [[3421, 1217], [3428, 1180], [3357, 1186], [3393, 1255], [3385, 1204]];

/// Rune quest room entry destinations `[room][party][xy]` (`Server.cpp::PistaPos`).
pub const PISTA_POS: [[[i32; 2]; 3]; 7] = [
    [[3350, 1622], [3431, 1634], [0, 0]],
    [[3362, 1574], [3385, 1555], [3414, 1575]],
    [[3410, 1453], [3419, 1426], [3358, 1436]],
    [[3376, 1096], [3400, 1089], [3392, 1073]],
    [[3342, 1394], [3444, 1394], [3442, 1293]],
    [[3421, 1217], [3426, 1211], [3424, 1226]],
    [[3404, 1517], [3392, 1479], [3383, 1501]],
];

/// Water scroll room centers `[tier N/M/A][level 0..9][xy]` (`Server.cpp::WaterScrollPosition`).
pub const WATER_SCROLL_POS: [[[i32; 2]; 10]; 3] = [
    [
        [1121, 3554],
        [1085, 3554],
        [1049, 3554],
        [1049, 3518],
        [1049, 3482],
        [1085, 3482],
        [1121, 3482],
        [1121, 3518],
        [1085, 3518],
        [1085, 3518],
    ],
    [
        [1250, 3682],
        [1214, 3682],
        [1178, 3682],
        [1178, 3646],
        [1178, 3610],
        [1214, 3610],
        [1250, 3610],
        [1250, 3646],
        [1214, 3646],
        [1214, 3646],
    ],
    [
        [1379, 3554],
        [1340, 3554],
        [1305, 3554],
        [1305, 3518],
        [1305, 3482],
        [1341, 3482],
        [1377, 3482],
        [1377, 3518],
        [1343, 3518],
        [1343, 3518],
    ],
];

/// Dungeon drop coordinates (`Basedef.cpp::DungeonPos`).
pub const DUNGEON_POS: [[i32; 2]; 30] = [
    [244, 3822],
    [380, 3810],
    [352, 3780],
    [349, 3748],
    [456, 3736],
    [562, 3802],
    [592, 3770],
    [612, 3795],
    [748, 3732],
    [740, 3776],
    [424, 3892],
    [478, 3928],
    [432, 3944],
    [402, 3876],
    [492, 4076],
    [448, 4078],
    [996, 3988],
    [922, 4062],
    [802, 4000],
    [774, 4048],
    [710, 3988],
    [660, 4076],
    [788, 3860],
    [876, 3892],
    [964, 3821],
    [956, 3732],
    [1032, 3820],
    [1104, 3737],
    [1124, 3804],
    [1132, 3756],
];

/// Dungeon drop item IDs (`Basedef.cpp::DungeonItem`).
pub const DUNGEON_ITEM: [i16; 10] = [421, 422, 423, 419, 420, 685, 691, 696, 696, 696];

/// Periodic quest room clears (`ProcessSecMinTimer.cpp:262-270`).
pub const QUEST_CLEAR_RECTS: [[i32; 4]; 9] = [
    [2379, 2076, 2426, 2133],
    [2232, 1564, 2263, 1592],
    [2640, 1966, 2670, 2004],
    [2228, 1700, 2257, 1728],
    [1950, 1586, 1988, 1614],
    [459, 3887, 497, 3916],
    [658, 3728, 703, 3762],
    [1312, 4027, 1348, 4055],
    [793, 4046, 827, 4080],
];

/// Per-second QuestFlag trespass recall rectangles `(required_flag, x1, y1, x2, y2)`.
pub const QUEST_FLAG_GUARDS: [(i32, i32, i32, i32, i32); 5] = [
    (1, 2379, 2076, 2426, 2133),
    (2, 2228, 1700, 2257, 1728),
    (3, 459, 3887, 497, 3916),
    (4, 658, 3728, 703, 3762),
    (5, 1312, 4027, 1348, 4055),
];

/// All 44 Pista +4 maze hazard squares (`ProcessSecMinTimer.cpp:520-607`).
pub const PISTA4_HAZARD_RECTS: [[i32; 4]; 44] = [
    [3436, 1285, 3450, 1299],
    [3368, 1285, 3382, 1299],
    [3384, 1302, 3398, 1316],
    [3438, 1320, 3452, 1334],
    [3369, 1320, 3383, 1334],
    [3385, 1336, 3399, 1350],
    [3402, 1353, 3416, 1367],
    [3436, 1371, 3450, 1385],
    [3368, 1371, 3382, 1385],
    [3402, 1387, 3416, 1401],
    [3420, 1286, 3434, 1300],
    [3351, 1286, 3365, 1300],
    [3402, 1302, 3416, 1316],
    [3420, 1320, 3434, 1334],
    [3371, 1337, 3385, 1351],
    [3436, 1337, 3450, 1351],
    [3385, 1353, 3399, 1367],
    [3352, 1370, 3366, 1384],
    [3419, 1370, 3433, 1384],
    [3385, 1387, 3399, 1401],
    [3402, 1286, 3416, 1300],
    [3352, 1302, 3366, 1316],
    [3420, 1302, 3434, 1316],
    [3401, 1320, 3415, 1334],
    [3420, 1336, 3434, 1350],
    [3436, 1353, 3450, 1367],
    [3368, 1353, 3382, 1367],
    [3401, 1370, 3415, 1384],
    [3435, 1387, 3449, 1401],
    [3369, 1387, 3383, 1401],
    [3387, 1285, 3401, 1299],
    [3368, 1302, 3382, 1316],
    [3436, 1302, 3450, 1316],
    [3384, 1319, 3398, 1333],
    [3402, 1335, 3416, 1349],
    [3419, 1353, 3433, 1367],
    [3352, 1353, 3366, 1367],
    [3385, 1370, 3399, 1384],
    [3419, 1387, 3433, 1401],
    [3352, 1387, 3366, 1401],
    [3335, 1286, 3349, 1300],
    [3335, 1302, 3349, 1316],
    [3335, 1354, 3349, 1368],
    [3335, 1371, 3349, 1385],
];
