# 固定版本游戏窗口类型清单

来源为 `game-window-rtti.json` 的 PE32 RTTI、完整对象定位器、继承表、虚函数表、构造写入和工厂跳转表。
EXE SHA-256：`93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。仅对这个文件中的静态类型集合完整，不代表每类在当前流程可达，亦不代表这些业务均已实现。

## 常驻窗口数组

`0x009555B0` 构造，管理器 `+0x70..+0xCC` 共 24 槽。空槽或间接初始化不凭名称补齐。

| 编号 | 原 RTTI 类 | 写入地址 |
| --- | --- | --- |
| 0 | `CNRDItemInventoryWindow` | 0x00955A41 |
| 1 | `CNRDAvatarInventoryWindow` | 0x00955A6E |
| 2 | `CNRDCreatureInventoryWindow` | 0x00955A9B |
| 3 | `CNRDItemTradeWindow` | 0x00955AC8 |
| 4 | `CNRDSkillBuyWindow` | 0x00955AF5 |
| 5 | `CNRDSkillInventoryWindow` | 0x00955B41 |
| 6 | `CNRDStatusWindow` | 0x00955B71 |
| 7 | `CNRDItemShopWindow` | 0x00955BA1 |
| 8 | 入口未直接写入类型 | — |
| 9 | `CNRDQuestInfoWindowEx` | 0x00955BD1 |
| 10 | 入口未直接写入类型 | — |
| 11 | `CNRDItemToolWindow` | 0x00955C01 |
| 12 | `CNRDItemProductWindowEx` | 0x00955C31 |
| 13 | `CNRDCokeVendingMachineWindow` | 0x00955C61 |
| 14 | `CNRDQuestListWindowEx` | 0x00955C91 |
| 15 | `CNRDNpcQuestListWindow` | 0x00955CC1 |
| 16 | `CNRDEpicQuestWindow` | 0x00955CF1 |
| 17 | `CNRDEpisodeStory` | 0x00955D19 |
| 18 | `CNRDAuctionWindow` | 0x00955E8F |
| 19 | `CNRDCoinVendingMachineWindow` | 0x00955EBF |
| 20 | `CNRDUIExpertProduceWindow` | 0x00955EEF |
| 21 | `CNRDTutorialBook` | 0x00955F4F |
| 22 | `CNRDTutorialBookExplain` | 0x00955F7F |
| 23 | `CNRDUIEnchanterListWindow` | 0x00955FAC |

## 弹窗工厂

`0x00991E10` 使用 `0x009946D8` 的 191 项跳转表，容量来自 `0x00EAF280`。185 个分支有构造类型，6 个跳到空分支 `0x009946C6`。

| 编号 | 原 RTTI 类 | 同类活动容量 | 工厂分支 |
| --- | --- | --- | --- |
| 0 | `CNRDQuestGuideWindow` | 1 | 0x009943F6 |
| 1 | `CNRDTutorialWindow` | 1 | 0x00992817 |
| 2 | `CNRDTodayPartner` | 1 | 0x00991E3D |
| 3 | `CNRDPVPRoomListWindow` | 1 | 0x00991E75 |
| 4 | `CNRDPVPRoomInfoWindow` | 1 | 0x00991EAD |
| 5 | `CNRDPVPRoomCreateWindow` | 1 | 0x00991EE5 |
| 6 | `CNRDPartyListWindow` | 1 | 0x00991F1D |
| 7 | `CNRDPartyInfoWindow` | 1 | 0x00991F55 |
| 8 | `CNRDPartyCreateWindow` | 1 | 0x00991F8D |
| 9 | `CNRDFriendListWindow` | 1 | 0x00991FC5 |
| 10 | `CNRDFriendAddRemoveWindow` | 1 | 0x00991FFD |
| 11 | `CNRDMemberAddRemoveWindow` | 1 | 0x00992035 |
| 12 | `CNRDGuildListWindow` | 1 | 0x0099206D |
| 13 | `CNRDBlackListAddRemoveWindow` | 1 | 0x009934C7 |
| 14 | `CNRDMessengerListWindow` | 1 | 0x00992A7F |
| 15 | `CNRDMessengerWindow` | 10 | 0x00992AB7 |
| 16 | `CNRDCommunityWindow` | 1 | 0x00992D1F |
| 17 | `CNRDSecurityCardWindow_AuthInTrade` | 1 | 0x0099403E |
| 18 | `CNRDGuildMessageWindow` | 1 | 0x009939CF |
| 19 | `CNRDGuildCreateWindow` | 1 | 0x00993A07 |
| 20 | `compound_avatar::CNRDCompoundAvatarWindow` | 1 | 0x0099299F |
| 21 | `mail::CNRDMailWindow` | 1 | 0x00992A0F |
| 22 | `CNRDMailPopupWindow` | 1 | 0x00992A47 |
| 23 | `CNRDItemBoxWindow` | 1 | 0x00992EA7 |
| 24 | `CNRDStorageWindow` | 1 | 0x00992AEF |
| 25 | `CNRDStorageWindow` | 1 | 0x00992B27 |
| 26 | `CNRDAnotherUserPopUpWindow` | 1 | 0x0099341F |
| 27 | `CNRDNewMyInfoPopUpWindow` | 1 | 0x00993457 |
| 28 | `CNRDGoblinPadWindow` | 1 | 0x00993EA9 |
| 29 | `CNRDGoblinPadRestingUser` | 1 | 0x00993F19 |
| 30 | `CNRDGuildNameChangeWindow` | 1 | 0x0099465E |
| 31 | `compound_avatar::SelectAvatarWindow` | 1 | 0x009929D7 |
| 32 | `CNRDSkillBuyConfirmWindow` | 1 | 0x009920A5 |
| 33 | `CNRDSkillInfoWindow` | 1 | 0x009920DD |
| 34 | `CNRDItemBuyConfirmWindow` | 1 | 0x00992115 |
| 35 | `CNRDItemSellConfirmWindow` | 1 | 0x0099214D |
| 36 | `CNRDItemDeleteConfirmWindow` | 1 | 0x00992185 |
| 37 | `CNRDItemRepairConfirmWindow` | 1 | 0x009921BD |
| 38 | `CNRDItemDisjointConfirmWindow` | 1 | 0x009921F5 |
| 39 | `CNRDItemDisjointResultWindow` | 1 | 0x0099222D |
| 40 | `CNRDItemSealRemoveConfirmWindow` | 1 | 0x009923ED |
| 41 | `CNRDItemPresentConfirmWindow` | 1 | 0x00992265 |
| 42 | `CNRDItemInfoWindow` | 1 | 0x00992425 |
| 43 | `CNRDPopupMessageWindow` | 5 | 0x0099245D |
| 44 | `CNRDPopupTextBoxOnly` | 1 | 0x00992497 |
| 45 | `CNRDResponsePeerWindow` | 5 | 0x009924CF |
| 46 | `CNRDCharacterDeleteConfirmWindow` | 1 | 0x00992507 |
| 47 | `CNRDPlayDungeonResultWindow` | 1 | 0x0099253F |
| 48 | `CNRDItemTradeResultWindow` | 1 | 0x00992577 |
| 49 | `CNRDCompoundItemWindow` | 1 | 0x009925AF |
| 50 | `CNRDCompoundResultWindow` | 1 | 0x009925E7 |
| 51 | `CNRDLotteryItemWindow` | 1 | 0x0099261F |
| 52 | `CNRDNoticeMessageWindow` | 5 | 0x00992657 |
| 53 | `CNRDDialogueWindow` | 1 | 0x0099268F |
| 54 | `CNRDQuestGiveupConfirmWindow` | 1 | 0x009926C7 |
| 55 | `CNRDQuestRewardWindow` | 1 | 0x009926FF |
| 56 | `CNRDPresentRewardWindow` | 1 | 0x00992737 |
| 57 | `CNRDWalkoutConfirmWindow` | 1 | 0x0099276F |
| 58 | `CNRDClassChangeWindow` | 1 | 0x009927A7 |
| 59 | `CNRDPVPWarRoomInviteWindow` | 1 | 0x009927DF |
| 60 | `CNRDOptionWindow` | 1 | 0x0099284F |
| 61 | `CNRDPartyLeaveSuggestWindow` | 1 | 0x00992887 |
| 62 | `CNRDFriendRemoveConfirmWindow` | 1 | 0x009928BF |
| 63 | `CNRDStaminaRecoverConfirmWindow` | 1 | 0x009928F7 |
| 64 | `CNRDCashShopBuyConfirmWindow` | 1 | 0x0099292F |
| 65 | `CNRDInformCashShopWindow` | 1 | 0x00992967 |
| 66 | `CNRDImportantItemUseConfirmWindow` | 1 | 0x00992B5F |
| 67 | `CNRDCashShopLevelLimitConfirmWindow` | 1 | 0x00992B97 |
| 68 | `CNRDPayWebWindow` | 1 | 0x00992BCF |
| 69 | `CNRDGuildWindow` | 1 | 0x00992C07 |
| 70 | `CNRDGuildConfirmWindow` | 1 | 0x00992C3F |
| 71 | `CNRDGuildSecedeConfirmWindow` | 1 | 0x00992C77 |
| 72 | `CNRDGuildForceOutConfirmWindow` | 1 | 0x00992CAF |
| 73 | `CNRDGuildMandateConfirmWindow` | 1 | 0x00992CE7 |
| 74 | `CNRDAuctionBidWindow` | 1 | 0x00993DC9 |
| 75 | `CNRDAuctionRegistryItemWindow` | 1 | 0x00993E01 |
| 76 | `CNRDAuctionConfirmWindow` | 1 | 0x00993E39 |
| 77 | `CNRDAuctionOverPriceConfirmWindow` | 1 | 0x00993E71 |
| 78 | `CNRDGoblinPadConfirmWindow` | 1 | 0x00993EE1 |
| 79 | `CNRDPVPChannelListWindow` | 1 | 0x00992D57 |
| 80 | `CNRDDungeonInfoWindow` | 1 | 0x00992D8F |
| 81 | `CNRDMemberRemoveConfirmWindow` | 1 | 0x00992DC7 |
| 82 | `CNRDResetOrResealConfirmWindow` | 1 | 0x00992EDF |
| 83 | `CNRDResponseMemberWindow` | 1 | 0x00992DFF |
| 84 | `CNRDUpgradeConfirmWindow` | 1 | 0x00992E37 |
| 85 | `CNRDUpgradeResultWindow` | 1 | 0x00992E6F |
| 86 | `CNRDWarRoomDifficultListWindow` | 1 | 0x00992F4F |
| 87 | `CNRDWarRoomListWindow` | 1 | 0x00992F87 |
| 88 | `CNRDWarRoomInfoWindow` | 1 | 0x00992FBF |
| 89 | `CNRDMoveToHomeConfirmWindow` | 1 | 0x00992FF7 |
| 90 | `CNRDPrivateStoreItemBuyConfirmWindow` | 1 | 0x0099302F |
| 91 | `CNRDTradeLastConfirmWindow` | 1 | 0x00993067 |
| 92 | `CNRDDungeonMap` | 1 | 0x00992F17 |
| 93 | `CNRDSeriasPresentListWindow` | 1 | 0x0099309F |
| 94 | `CNRDCashShopNoDoubleEventConfirmWindow` | 1 | 0x009930D7 |
| 95 | `CNRDCashShopDoubleEventWindow` | 1 | 0x0099310F |
| 96 | `CNRDChaosRoomListWindow` | 1 | 0x00993147 |
| 97 | `CNRDChaosRoomInfoWindow` | 1 | 0x0099317F |
| 98 | `CNRDRenameCard` | 1 | 0x009931B7 |
| 99 | `CNRDAutochangeIDInfoWindow` | 3 | 0x00993227 |
| 100 | `CNRDCokeCoinUseConfirmWindow` | 1 | 0x00993297 |
| 101 | `CNRDCokeRewardResultWindow` | 1 | 0x009932CF |
| 102 | `CNRDGuildRankingListWindow` | 1 | 0x00993307 |
| 103 | `CNRDInputRoomPasswordWindow` | 1 | 0x0099333F |
| 104 | `CNRDKeyRemapConfirmWindow` | 1 | 0x009931EF |
| 105 | `CNRDQuestRepeatCountWindow` | 1 | 0x0099325F |
| 106 | `CNRDNewLotteryItemWindow` | 1 | 0x00993377 |
| 107 | `CNRDNewNPCDialogWindow` | 2 | 0x009933E7 |
| 108 | `CNRDHellDungeonConditionWindow` | 1 | 0x009933AF |
| 109 | `CNRDMissionAlarmWindow` | 1 | 0x0099348F |
| 110 | `CNRDBlackListRemoveConfirmWindow` | 1 | 0x009934FF |
| 111 | `CNRDGuildCallNameWindow` | 1 | 0x00993537 |
| 112 | 空工厂分支 | 1 | 0x009946C6 |
| 113 | 空工厂分支 | 1 | 0x009946C6 |
| 114 | `CNRDItemRoutingConfirmWindow` | 1 | 0x0099356F |
| 115 | `CNRDMailConfirmWindow` | 1 | 0x009935A7 |
| 116 | `CNRDSelectCharacterWarningWindow` | 1 | 0x009935DF |
| 117 | `CNRDMakingNameConfirmWindow` | 1 | 0x00993617 |
| 118 | `CNRDPasspadFailedWindow` | 1 | 0x0099364F |
| 119 | `CNRDSetItemInfoWindow` | 1 | 0x00993687 |
| 120 | `CNRDItemBonusResultWindow` | 1 | 0x009936BF |
| 121 | `CNRDReportConfirmWindow` | 1 | 0x009936F7 |
| 122 | `CNRDGotoTownConfirmWindow` | 1 | 0x0099372F |
| 123 | `CNRDGoldOverNoticePopupWindow` | 1 | 0x00993767 |
| 124 | `CNRDComicCutWindow` | 1 | 0x0099379F |
| 125 | `CNRDComicCutConfirmWindow` | 1 | 0x009937D7 |
| 126 | `CNRDSummerEventAvatarPopupWindow` | 1 | 0x0099380F |
| 127 | `CNRDAvatarPackagePreviewPopupWindow` | 1 | 0x00993847 |
| 128 | `CNRDActiveStatusPopupWindow` | 1 | 0x0099387F |
| 129 | `CNRDTutorialSkipConfirmWindow` | 1 | 0x009938B7 |
| 130 | `CNRDAvatarAbilitySettingPopupWindow` | 1 | 0x009938EF |
| 131 | `CNRDAvatarAbilitySettingConfirmWindow` | 1 | 0x00993927 |
| 132 | `CNRDEventConfirmWindow` | 5 | 0x00993997 |
| 133 | `CNRDIDConfirmWindow` | 1 | 0x0099395F |
| 134 | `CNRDSecurityCardWindow_START_TO_USE` | 1 | 0x00993A3F |
| 135 | `CNRDSecurityWarningWindow` | 1 | 0x00993A77 |
| 136 | `CNRDSecurityCardWindow_Confirm_Cancel` | 1 | 0x00993AAF |
| 137 | `CNRDSecurityCardWindow_Confirm_Retransfer` | 1 | 0x00993AE7 |
| 138 | `CNRDSecurityWarningCertCntWindow` | 1 | 0x00993B1F |
| 139 | `CNRDUseCoinConfirmWindow` | 1 | 0x00993B57 |
| 140 | `CNRDUINewEnchantTool_mutual` | 1 | 0x00993B8F |
| 141 | `CNRDUINewEnchantTool_self` | 1 | 0x00993BC7 |
| 142 | `CNRDQuickConfirmWindow` | 5 | 0x00993BFF |
| 143 | 空工厂分支 | 1 | 0x009946C6 |
| 144 | `CNRDEventPopupWindow` | 1 | 0x00993C37 |
| 145 | `CNRDEventFailPopupWindow` | 1 | 0x00993C74 |
| 146 | `CNRDPartyConfirmWindow` | 1 | 0x00993CAC |
| 147 | `CNRDMemberConfirmWindow` | 1 | 0x00993CE4 |
| 148 | `CNRDUIJoinPower` | 1 | 0x00993D1C |
| 149 | `CNRDLimitPowerWarWindow` | 1 | 0x00993D54 |
| 150 | `CNRDSecedePowerConfirmWindow` | 1 | 0x00993D91 |
| 151 | `CNRDUIRapidParty` | 1 | 0x00993F51 |
| 152 | `CNRDSaveOptionConfirmWindow` | 1 | 0x00993F89 |
| 153 | `CNRDHotkeyChangeConfirmWindow` | 1 | 0x00993FC1 |
| 154 | `CNRDCashShopBuyWindow` | 1 | 0x00993FF9 |
| 155 | `CNRDAvatarConvertConfirmWindow` | 1 | 0x0099229D |
| 156 | `CNRDAvatarConvertResultWindow` | 1 | 0x009922D5 |
| 157 | `CNRDUseEmblemWindow` | 1 | 0x0099230D |
| 158 | `CNRDUseEmblemConfirmWindow` | 1 | 0x00992345 |
| 159 | `CNRDAddAvatarSocketConfirmWindow` | 1 | 0x0099237D |
| 160 | `CNRDAddAvatarSocketResultWindow` | 1 | 0x009923B5 |
| 161 | `CNRDReinforcementSeason2ConfirmWindow` | 1 | 0x00994076 |
| 162 | `CNRDSelectServerWindow` | 1 | 0x009940AE |
| 163 | `CNRDRetryConnectChannelConfirmWindow` | 1 | 0x009940E6 |
| 164 | `CNRDDonatePowerWarPointConfirmWindow` | 1 | 0x0099411E |
| 165 | `CNRDCreateGuildAgitConfirmWindow` | 1 | 0x00994156 |
| 166 | `CNRDDeleteGuildAgitConfirmWindow` | 1 | 0x0099418E |
| 167 | `CNRDCommonDeleteConfirmWindow` | 1 | 0x009941C6 |
| 168 | `CNRDUpgradeGuildAgitConfirmWindow` | 1 | 0x009941FE |
| 169 | `CNRDHousingGuildAgitWindow` | 1 | 0x00994236 |
| 170 | `CNRDHousingGuildAgitConfirmWindow` | 1 | 0x0099426E |
| 171 | 空工厂分支 | 1 | 0x009946C6 |
| 172 | 空工厂分支 | 1 | 0x009946C6 |
| 173 | 空工厂分支 | 1 | 0x009946C6 |
| 174 | `CNRDOneDayLetheConfirmWindow` | 1 | 0x009942A6 |
| 175 | `CNRDTowerResumeConfirmWindow` | 1 | 0x009942DE |
| 176 | `CNRDTowerPauseResponseWindow` | 1 | 0x00994316 |
| 177 | `CNRDTowerResumeResponseWindow` | 1 | 0x0099434E |
| 178 | `CNRDTowerResponseWaitingWindow` | 1 | 0x00994386 |
| 179 | `CNRDTutorialRewardWindow` | 1 | 0x009943BE |
| 180 | `CNRDPackageItemSelectionWindow` | 1 | 0x0099442E |
| 181 | `CNRDEventMessageInputWindow` | 1 | 0x00994466 |
| 182 | `CNRDGuildMemoInputWindow` | 1 | 0x0099449E |
| 183 | `CNRDDisjointShopPreparingWindow` | 1 | 0x009944D6 |
| 184 | `CNRDDisjointshopCloseConfirmWindow` | 1 | 0x0099450E |
| 185 | `CNRDDisjointerRepairConfirmWindow` | 1 | 0x00994546 |
| 186 | `CNRDDisjointerUpgradeConfirmWindow` | 1 | 0x0099457E |
| 187 | `CNRDExpertjobAbandonConfirmWindow` | 1 | 0x009945B6 |
| 188 | `CNRDExpertProduceProgressWindow` | 1 | 0x009945EE |
| 189 | `CNRDTeleportDestinationSelectWindow` | 1 | 0x00994626 |
| 190 | `CNRDSelectCardProviderWindow` | 1 | 0x00994692 |

## 其余命名候选

完整 RTTI 附表还记录名称含 Window/Interface/Menu/Frame 的候选。Botan 等第三方类型不因名字含 Window 被归为游戏窗口；无 RTTI 的非多态对象不能由本扫描证明不存在。

当前运行客户端的 M 键窗口已通过截图与类型池 27 的虚表对应，类名为 `CNRDNewMyInfoPopUpWindow`；常驻槽 6 的 `CNRDStatusWindow` 作为保留类型记录，不代替当前个人信息窗口。
