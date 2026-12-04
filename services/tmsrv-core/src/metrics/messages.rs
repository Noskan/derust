//! Lookup table for `_NN_` message IDs to Prometheus `motivo` names (`server/tmsrv/core/Rejects.cpp`).

const MESSAGE_TABLE_LEN: usize = 538;

#[rustfmt::skip]
const MESSAGE_NAME_ENTRIES: &[(usize, &str)] = &[
    (1, "Get_Skill_Point"), (2, "Weapon_Enchanted"), (3, "Get_Watching_Town_Mission"),
    (4, "Watching_Town_Success"), (5, "Watching_Town_Awarded"), (6, "Qest06Complete"), (7, "Qest07Complete"),
    (8, "Qest08Complete"), (9, "Qest09Complete"), (10, "Qest10Complete"), (11, "Qest11Complete"),
    (12, "Qest12Complete"), (13, "Qest13Complete"), (14, "Qest14Complete"), (15, "Qest15Complete"),
    (16, "Qest16Complete"), (17, "ServerRebootAfter_1minute"), (18, "Rerun_Game_For_Auto_Patch"),
    (19, "ServerReboot_After_30Sec"), (20, "ServerReboot_Takes_10min"), (21, "ServerReboot_After_10Sec"),
    (22, "ServerReboot_Now"), (23, "Bad_Network_Packets"), (24, "Only_Guild_Master_can"),
    (25, "Champions_Cant_Challange"), (26, "Last_Challange_Cant"), (27, "Allready_Challanged"),
    (28, "Cant_Get_More_Challanger"), (29, "Need_Sign_Of_Challanger"), (30, "Challanged"),
    (31, "Cant_Create_More_Summons"), (32, "1_Kind_Summon_in_1_Party"), (33, "Party_Full_Cant_Summon"),
    (34, "SelectCharacter"), (35, "ServerReboot_Cant_Connect"), (36, "Version_Not_Match_Rerun"),
    (37, "3_Tims_Wrong_Pass"), (38, "Wait_Checking_Billing"), (40, "Using_Other_Server_Group"),
    (41, "Wait_Checking_Billing_t"), (42, "Not_Allowed_Account_t"), (43, "Using_Other_Server_Group_t"),
    (44, "Cant_Deposit_That_Much"), (45, "Cant_Withdraw_That_Much"), (46, "Newbie_zone"),
    (47, "Only_Guild_Members"), (48, "Cant_Summon_Dead_Person"), (49, "Summon_Not_Allowed_Here"),
    (50, "Too_High_Level_To_Summon"), (51, "Not_Enough_Mana"), (53, "Level_Up"), (54, "3_Quarters_Bonus"),
    (55, "2_Quarters_Bonus"), (56, "1_Quarters_Bonus"), (60, "Teleport_Gate_Requir"),
    (62, "Gather_7_Clistals"), (63, "Equip_Weapon_To_Enchant"), (64, "Only_Nomal_Weapons"),
    (67, "Give_You_Some_Reward"), (68, "Guard_This_Village"), (69, "Monster_Attaking_Us_Help"),
    (70, "Thanks_for_Helping_us"), (71, "Youve_Done_It_Already"), (72, "Cant_Drop_Here"),
    (73, "Guild_Medal_Cant_Be_Droped"), (74, "Only_To_Equips"), (75, "Cant_Refine_More"),
    (76, "Fail_To_Refine"), (77, "Fail_To_Level_Up"), (78, "No_Return_Point"), (79, "No_Key"),
    (80, "Wrong_Trade_Packet1"), (81, "Only_With_Guild_Master"), (82, "Already_Trading"),
    (83, "Havent_Money_So_Much"), (84, "Opponent_Havent_Money"), (85, "Each_Of_You_Havent_Space"),
    (86, "You_Have_No_Space_To_Trade"), (87, "Opponent_Have_No_Space_To"), (88, "Wrong_Trade_Packet2"),
    (89, "Summon"), (90, "Cant_Use_Killed"), (91, "Not_Connected"), (92, "Cant_Use_To_Yourself"),
    (93, "Cant_Use_To_Killed"), (94, "Only_To_Party_Or_Guild"), (95, "Didnt_Learn_Summon_Skill"),
    (96, "Cant_Use_That_Here"), (97, "Too_High_Level"), (99, "Relocate"), (101, "Reply"),
    (102, "No_One_To_Reply"), (104, "Only_Guild_Member_Can"), (105, "Maximum_Point_Now"),
    (106, "Maximum_Point_200_Now"), (107, "Cant_Learn_Other_Class_Skill"), (108, "Not_Enough_Skill_Point"),
    (109, "Already_Learned_It"), (110, "Need_More_Level_To_Learn"), (111, "Need_More_Mastery_To_Learn"),
    (112, "Only_Merchant_Sells"), (113, "Not_Enough_Money"), (114, "Only_Guild_Master_Can_Buy_It"),
    (115, "He_Is_Not_Merchant"), (116, "Only_Merchant_Buy_Yours"), (117, "Dropped_Current_Party_First2"),
    (118, "Not_Connected2"), (119, "Other_Partys_Member"), (120, "Have_Own_Party_Already"),
    (121, "Dropped_Current_Party_First"), (122, "Partys_Full"), (126, "Billing_Notice3"),
    (127, "Billing_Notice4"), (128, "Billing_Notice5"), (129, "Billing_Notice6"), (130, "Try_Reconnect"),
    (131, "No_Account_With_That_Name"), (133, "Wrong_Password"), (134, "Your_Account_From_Others"),
    (135, "Guild_Battle_Notice1"), (136, "Guild_Battle_Notice2"), (137, "Guild_Battle_Notice3"),
    (138, "Guild_Battle_Notice4"), (139, "Guild_Battle_Notice5"), (140, "Guild_Battle_Notice6"),
    (141, "Below_lv20_No_Exp_Loss"), (143, "In_Arena_No_Exp_Loss"), (144, "Only_Guild_Master_Can"),
    (145, "Disqualified_By_Guild_Master"), (146, "Disqualify"), (147, "Haven_Guild_Medal"),
    (148, "Deprivate"), (149, "CarryFull"), (150, "Equip_Particle"), (151, "Purify_Particle"),
    (152, "Need_1000000_Gold"), (153, "Hurry_Helping_them"), (154, "Party_Only"), (155, "Need_Pure_Divine"),
    (156, "Initialize_Skill"), (157, "Need_10_Particle"), (158, "Processing_Complete"),
    (161, "Disabled_Account"), (162, "No_Guild_Members"), (164, "CastleQuest_Initialize"),
    (165, "Deny_Whisper"), (166, "Need_5000000_Gold"), (167, "Cant_Sell_Potion"), (168, "Guild_Tax_0_to_30"),
    (170, "CantWhenAutoTrade"), (171, "ItemSold"), (172, "OnlyVillage"), (173, "Only_Named_Guild"),
    (174, "Only_Once_Per_Day"), (176, "Refine_Success"), (178, "My_King_Bless1"), (179, "My_King_Bless2"),
    (180, "Need_Level"), (181, "King1_Killed"), (182, "King2_Killed"), (184, "Kingdom"), (185, "King"),
    (186, "Set_Warp"), (188, "Need_Master"), (190, "Need_Guild_Medal"), (191, "Reconnect"),
    (193, "Battle_In_Progress"), (194, "Battle_Started"), (199, "Leaving_kingdom"), (200, "Next_Chance"),
    (201, "Congratulations"), (202, "Stat_Initialized"), (205, "Cant_with_armor"), (206, "Child_Pay"),
    (213, "War_Stop"), (214, "Cant_Declare_War"), (215, "Party_Level_Limit"), (216, "Summon_Guild"),
    (217, "Only_Village"), (223, "Zakum_Quest_empty"), (224, "Only_Level1_Armor"), (225, "Only_Level2_Armor"),
    (226, "Only_Level3_Armor"), (227, "Only_Level4_Armor"), (228, "Only_By_Water_Scroll"),
    (229, "Party_Leader_Only"), (230, "NewbieQuest_Already1"), (231, "NewbieQuest_Cheerup1"),
    (232, "NewbieQuest_Complete1"), (233, "NewbieQuest_Reward1"), (234, "NewbieQuest_Already2"),
    (235, "NewbieQuest_Cheerup2"), (236, "NewbieQuest_Complete2"), (237, "NewbieQuest_Reward2"),
    (238, "NewbieQuest_Already3"), (239, "NewbieQuest_Cheerup3"), (240, "NewbieQuest_Complete3"),
    (241, "NewbieQuest_Reward3"), (242, "NewbieQuest_Already4"), (243, "NewbieQuest_Cheerup4"),
    (244, "NewbieQuest_Complete4"), (245, "NewbieQuest_Reward4"), (246, "BR_Start1"), (247, "BR_Start2"),
    (248, "BR_Start3"), (249, "BR_Rewarded"), (250, "BR_Ready1"), (251, "BR_Ready2"), (252, "BR_Ready3"),
    (253, "INCUBATED"), (254, "Cant_Upgrade_More"), (255, "Mount_Growth"), (256, "Mount_Not_Match"),
    (257, "Cure_animals"), (259, "Cured"), (260, "Cure_failed"), (261, "Incu_Wait_More"),
    (262, "Incu_Proceed"), (263, "Mount_Level"), (264, "Mount_died"), (265, "3rd_village_limit"),
    (266, "Only_Sunday"), (267, "Treasure_Map"), (268, "TicketUsed"), (269, "CombineFailed"),
    (271, "Wrong_Combination"), (272, "Item_Arrived"), (273, "Cant_get_more_than_2G"),
    (279, "Only_when_castle_war"), (282, "Only_same_kingdom"), (285, "Ally_Stop"), (289, "Cant_Declare_Ally"),
    (291, "Need_5_materials"), (292, "snowimp_create_success"), (293, "snowimp_need_2MGold"),
    (295, "Someone_is_on_quest"), (296, "Only_at_tor_alter"), (297, "Only_quiz_time"), (298, "Level_limit"),
    (299, "Message_Sent"), (300, "New_Class_quest"), (301, "New_Class_quest_Lv"), (302, "Set_Soul"),
    (303, "Soul_Merged"), (304, "Go_to_skill_master"), (305, "Sepherot_created"), (306, "VS_Server"),
    (307, "NoEmptySlot"), (308, "NewCharacter"), (309, "Soul_n_8_Sephera"), (310, "Congratulations_Trans"),
    (311, "Need_8_Sephera"), (312, "Cant_in_castle_war"), (313, "SameCharAlready"), (314, "NeedMoreExp"),
    (315, "BelongToS"), (316, "You_get_the_Apple"), (317, "Already_you_have"), (320, "YouNeedTicket"),
    (321, "Incorrect_kicked"), (322, "Quiz_Cleared"), (323, "Only_By_Quiz_Scroll"), (324, "Only_at_south_of"),
    (325, "VS_Battle"), (326, "Party_Battle1"), (327, "Party_Battle2"), (328, "Party_Battle3"),
    (329, "Guild_Battle"), (330, "You_need_feeding_mount"), (331, "Cant_trade_pkmode"),
    (332, "No_Lotto_Result_Yet"), (333, "Lotto_No_0"), (334, "Lotto_No_1"), (335, "Lotto_No_2"),
    (336, "Lotto_No_3"), (338, "Lotto_No_5"), (339, "FromMonday"), (340, "Level_Limit2"), (342, "HitNumber"),
    (343, "SelectedNumber"), (345, "CantEatMore"), (346, "SameLevelOnly"), (347, "Need_Elixer"),
    (348, "Quiz2_Cleared"), (349, "Night_Limited"), (350, "Night_Already"), (351, "Water_Cleared"),
    (352, "Chat_Prohibition"), (353, "No_Speak"), (354, "Chat_Free"), (356, "Event_Stop"),
    (357, "Hell_Clear"), (358, "Not_KillBoss"), (359, "Not_Teleport"), (360, "Not_NeedUp"),
    (361, "Killed_Boss"), (362, "Used_Chao"), (364, "Not_StatInit"), (365, "Another_Server"),
    (366, "Not_SellItem"), (369, "End_Service"), (370, "Name_Khepra"), (371, "CantGetItem"),
    (372, "CantAdultUsed"), (374, "Only_when_castle_start"), (375, "Castle_Can_charge"),
    (376, "Stop_Service"), (379, "Cant_MoveItem"), (380, "Need_ExpMore"), (381, "Need_Trans"),
    (382, "Need_BeforeQuest"), (384, "NoHave_Quest"), (385, "SND_MESSAGE"), (387, "NOT_TRANSITEM"),
    (388, "ITEM_DESTROY"), (390, "NotEquip_Saturday"), (392, "Need_Kingdom"), (394, "NeedOverSapp"),
    (395, "Complete_Quest"), (398, "GAMEROOM_ITEM"), (399, "PLUS_POINT"), (402, "Only_OneSkillLearn"),
    (403, "Befor_LearnSkill"), (404, "Cash_ChargeOk"), (405, "Cash_ChargeErr"), (406, "NOTUSE_TRANS"),
    (407, "NOTUSE_YET"), (408, "Maximum_Point_255_Now"), (409, "EquipArmor_Refine"), (412, "Crack_Block"),
    (417, "GIVE_TOWN_TAX"), (418, "CANT_USE_NIGHTMARE"), (419, "CHANGE_PASSWORD"), (429, "GSTRING_ERR"),
    (430, "CANT_USE_ID"), (431, "OPEN_HELLGATE"), (435, "Check_User_Info"), (436, "LockSetMessage"),
    (437, "CanelMessage"), (438, "LockCheckMessage"), (439, "LockPsSetMessage"), (440, "LockPsChangeMessage"),
    (443, "LockPsWrongPassMessage"), (445, "Refine_Down"), (446, "CantCreateGOD2"), (447, "CantUseIt"),
    (448, "AlreadyClosing"), (449, "NotMatchMission"), (450, "ClearMission"), (451, "NOT_TRANS3ITEM"),
    (452, "FUll_CARRY"), (453, "APPLY_EVENT"), (454, "CANT_APPLY_EVENT"), (455, "KINGDOM_BLUE"),
    (456, "KINGDOM_RED"), (457, "SWAR_AHEAD"), (458, "SWAR_TRUCE"), (459, "GIVEUP_SERVERWAR"),
    (461, "Charm_Stone"), (464, "PARTY_TEL"), (469, "WAITFORDELCHAR"), (470, "WAITFORLOGIN"),
    (471, "PASSWORDERROR"), (472, "ISNOTALLOWEDACCOUNT"), (474, "GETJEWALITEM"), (476, "FAILURE"),
    (482, "Maximum_Point_320_Now"), (483, "NOT_SUBJECT_TO_EVENT"), (485, "LIMITDURING_OVER"),
    (487, "AUCTION_END"), (491, "AUCTION_PLACE"), (492, "NEWBIEEVENTSERVER"), (493, "LIMIT_FAME"),
    (498, "GOD2CHARONLY_"), (499, "MOREKILLPOINT"), (502, "CHANNELWAR_ZONE"), (522, "MAC_Block"),
    (525, "MAX_ACCOUNTMAC"), (526, "ONLYTRADE"), (527, "NOSTOCK"), (530, "PINCODE_3TIMES"), (531, "MAX_BAG"),
    (535, "GUILDCREATECLAN"), (537, "ENCAMPMENTBORN"),
];

const fn build_name_lut() -> [Option<&'static str>; MESSAGE_TABLE_LEN] {
    let mut lut: [Option<&'static str>; MESSAGE_TABLE_LEN] = [None; MESSAGE_TABLE_LEN];
    let mut i = 0;
    while i < MESSAGE_NAME_ENTRIES.len() {
        let (id, name) = MESSAGE_NAME_ENTRIES[i];
        if id < MESSAGE_TABLE_LEN && lut[id].is_none() {
            lut[id] = Some(name);
        }
        i += 1;
    }
    lut
}

static NAME_LUT: [Option<&'static str>; MESSAGE_TABLE_LEN] = build_name_lut();

/// Returns the `_NN_` message label (without the `_NN_` prefix) in O(1), or `None` if unmapped.
///
/// ```rust
/// use tmsrv_core::metrics::messages::tm_message_name;
/// assert_eq!(tm_message_name(113), Some("Not_Enough_Money"));
/// assert_eq!(tm_message_name(9999), None);
/// ```
#[must_use]
pub fn tm_message_name(id: i32) -> Option<&'static str> {
    if id < 0 {
        return None;
    }
    NAME_LUT.get(id as usize).copied().flatten()
}
