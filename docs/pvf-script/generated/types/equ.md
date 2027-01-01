# .equ 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：26917；解密后总字节数：22658068；带词法诊断文件：0。

次数涵盖所有 EQU 文件。标为普通装备条件的释义限于 [if] 和 [then] 及套装对应区段，不能外推到同名根标签。依据和验证边界见[普通装备条件](../../equipment-conditions.md)和[普通装备字段](../../equipment-fields.md)。

内容分类 `text_lexed`：26917 个文件。示例：

- equipment/character/priest/avatar/shoes/108540488.equ
- equipment/character/fighter/avatar/belt/atrinketry_gbtfly.equ
- equipment/character/common/pants/leather/pant_lt_2choro92.equ

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/attack motion] | 328 | 306 | equipment/monster/headlessknight/headlessknight.equ:26 | 词法识别；语义待验证 |
| [/avatar select ability] | 12417 | 12417 | equipment/character/priest/avatar/shoes/108540488.equ:28 | 词法识别；语义待验证 |
| [/avatar type select] | 12807 | 12807 | equipment/character/priest/avatar/shoes/108540488.equ:15 | 词法识别；语义待验证 |
| [/change status on change hp] | 5 | 5 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:72 | 词法识别；语义待验证 |
| [/custom animation] | 195 | 195 | equipment/character/common/title/tcg_guarder30.equ:27 | 词法识别；语义待验证 |
| [/custom wav] | 4 | 4 | equipment/character/mage/avatar/belt/aweapon_redcloak.equ:73 | 词法识别；语义待验证 |
| [/etc motion] | 168 | 158 | equipment/monster/headlessknight/headlessknight.equ:37 | 词法识别；语义待验证 |
| [/expand ani] | 25 | 25 | equipment/character/priest/avatar/belt/aweapon_beastearl.equ:74 | 词法识别；语义待验证 |
| [/hide equipment] | 265 | 265 | equipment/character/swordman/avatar/cap/amask_rdarrogantprince.equ:50 | 词法识别；语义待验证 |
| [/hide growtype avatar] | 3 | 3 | equipment/character/mage/avatar/coat/acoat_52783.equ:60 | 结束隐藏转职外观的编号列表 |
| [/hide layer] | 266 | 266 | equipment/character/swordman/avatar/cap/amask_rdarrogantprince.equ:57 | 结束 [hide layer] 的整数层号列表。 |
| [/if] | 1322 | 1030 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:60 | 词法识别；语义待验证 |
| [/int data] | 1721 | 1721 | stackable/recipe/nrcp_coat_lt_2choro64.equ:47 | 词法识别；语义待验证 |
| [/module] | 51 | 28 | equipment/character/common/title/bestman_maydanjin.equ:144 | 词法识别；语义待验证 |
| [/passive object] | 95 | 78 | equipment/character/gunner/weapon/hcannon/n_cann_gwfuzo.equ:73 | 普通装备条件 · 结束本次被动对象列表 |
| [/piece set ability] | 342 | 114 | equipment/character/partset/2choroset42.equ:37 | 词法识别；语义待验证 |
| [/set ability] | 379 | 379 | equipment/character/common/amulet/n_neck_waveamp.equ:78 | 词法识别；语义待验证 |
| [/set item] | 426 | 426 | equipment/character/common/amulet/n_neck_waveamp.equ:54 | 词法识别；语义待验证 |
| [/skill data up] | 4984 | 4837 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:75 | 词法识别；语义待验证 |
| [/skill levelup] | 1582 | 1460 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:78 | 词法识别；语义待验证 |
| [/skill] | 10 | 5 | equipment/character/swordman/weapon/katana/kat_nugolbone.equ:82 | 词法识别；语义待验证 |
| [/string data] | 1684 | 1684 | stackable/recipe/nrcp_coat_lt_2choro64.equ:50 | 词法识别；语义待验证 |
| [/then] | 1322 | 1030 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:71 | 词法识别；语义待验证 |
| [/usable job] | 26554 | 26554 | equipment/character/priest/avatar/shoes/108540488.equ:6 | 词法识别；语义待验证 |
| [HP MAX] | 3497 | 3461 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:41 | 词法识别；语义待验证 |
| [HP drain] | 2 | 2 | sample/equipmentsample-gunnerweapon.equ:100 | 词法识别；语义待验证 |
| [HP regen speed] | 266 | 266 | equipment/character/mage/avatar/cap/apumpkin_emhalloweenmg2007.equ:48 | 词法识别；语义待验证 |
| [LAYER] | 330 | 306 | equipment/monster/headlessknight/headlessknight.equ:6 | 词法识别；语义待验证 |
| [MP MAX rate] | 70 | 70 | equipment/creature/egg_faras.equ:33 | 词法识别；语义待验证 |
| [MP MAX] | 3485 | 3462 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:43 | 词法识别；语义待验证 |
| [MP drain] | 2 | 2 | sample/equipmentsample-gunnerweapon.equ:101 | 词法识别；语义待验证 |
| [MP regen speed rate] | 4 | 4 | equipment/character/fighter/weapon/claw/bclaw_lugaru.equ:51 | 词法识别；语义待验证 |
| [MP regen speed] | 2622 | 2619 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:54 | 词法识别；语义待验证 |
| [active status control info] | 13 | 3 | equipment/character/common/wrist/amlet_loubloodjade.equ:48 | 普通装备 · 按异常名读取装备条件概率、施加等级、持续时间百分比及专有参数。中毒、感电、石化、灼伤、出血的第一参数在安装状态实例时修正 |
| [active status] | 544 | 523 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:68 | 普通装备条件 · 条件段的异常名、等级及专属参数。any 按表随机选取并构造参数。根段含义另核 |
| [add absolute damage] | 280 | 213 | equipment/character/fighter/weapon/boxglove/lgcy_eastern_nanai.equ:92 | 普通装备条件 · 条件效果的种类、运算符、数值。按固定值或本击百分比创建即时攻击 48081 |
| [add absolute defense] | 25 | 19 | equipment/character/common/shoulder/larmor/shd_darkskull.equ:61 | 普通装备条件 · 受击前单独分派到当前防御属性，按物理、魔法或两者累加固定量或减伤百分比 |
| [all activestatus resistance] | 56 | 56 | equipment/character/common/shoulder/larmor/shd_darkskull.equ:50 | 词法识别；语义待验证 |
| [all elemental resistance] | 156 | 153 | equipment/creature/egg_faras.equ:35 | 词法识别；语义待验证 |
| [animation job] | 1440 | 720 | equipment/character/gunner/weapon/automatic/auto_faith.equ:64 | 词法识别；语义待验证 |
| [anti evil] | 7083 | 7083 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:15 | 词法识别；语义待验证 |
| [attach type] | 26554 | 26554 | equipment/character/priest/avatar/shoes/108540488.equ:4 | 词法识别；语义待验证 |
| [attack condition] | 35 | 24 | equipment/character/common/shoulder/larmor/shd_darkskull.equ:53 | 词法识别；语义待验证 |
| [attack info] | 6 | 6 | equipment/character/swordman/weapon/katana/kat_tenlet_sha.equ:80 | 普通装备 · 相对本件目录的 ATK。启用武器伤害且本次攻击的 weakness 概率为零时，部位 9 补入概率和当前 HP 百分比 |
| [attack motion] | 326 | 304 | equipment/monster/headlessknight/headlessknight.equ:18 | 词法识别；语义待验证 |
| [attack speed] | 3867 | 3864 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:56 | 物品说明 · 攻击速度变化值，单位为千分之一。武器基础攻速只显示档位，其他部位的非零基础攻速显示百分比 |
| [attack success] | 954 | 798 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:58 | 词法识别；语义待验证 |
| [attack type] | 7 | 5 | equipment/character/priest/weapon/rosary/n_rosary_blooddawnstar.equ:64 | 词法识别；语义待验证 |
| [attacker] | 6 | 6 | equipment/character/mage/weapon/pole/stick_manpasikjuk.equ:73 | 普通装备条件 · 匹配攻击者类型与编号，编号 -1 时仅比类型 |
| [aura active] | 7 | 5 | equipment/character/common/title/radio_honorarybeliever.equ:60 | 词法识别；语义待验证 |
| [avatar func filter] | 1293 | 1293 | equipment/character/gunner/avatar/hair/goldacut_vlshaggy.equ:34 | 词法识别；语义待验证 |
| [avatar select ability] | 12417 | 12417 | equipment/character/priest/avatar/shoes/108540488.equ:23 | 词法识别；语义待验证 |
| [avatar type select] | 12807 | 12807 | equipment/character/priest/avatar/shoes/108540488.equ:10 | 词法识别；语义待验证 |
| [basic explain] | 5929 | 5929 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:5 | 词法识别；语义待验证 |
| [bleeding resistance] | 35 | 35 | equipment/character/gunner/weapon/bowgun/bowg_littlezoe.equ:52 | 词法识别；语义待验证 |
| [blind resistance] | 20 | 20 | equipment/character/swordman/weapon/hsword/n_lswd_azuremoonlight.equ:51 | 词法识别；语义待验证 |
| [buff motion] | 27 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:76 | 词法识别；语义待验证 |
| [buff] | 37 | 33 | equipment/character/common/title/bestman_maydanjin.equ:155 | 词法识别；语义待验证 |
| [burn resistance] | 13 | 13 | equipment/character/common/jacket/harmor/amr_gerradflameupper.equ:83 | 词法识别；语义待验证 |
| [cash] | 36 | 36 | equipment/creature/egg_faras.equ:23 | 词法识别；语义待验证 |
| [cast speed] | 1931 | 1927 | equipment/character/common/pants/cloth/pant_cl_2choro151.equ:54 | 词法识别；语义待验证 |
| [casting] | 102 | 96 | equipment/character/mage/weapon/pole/stick_boneclue.equ:58 | 词法识别；语义待验证 |
| [change status on change hp] | 5 | 5 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:56 | 普通装备 · 每行属性名和两组 HP 百分比、属性增幅百分比。低于首端点时插值，当前注册声明作用于攻速、施放速度和移速 |
| [chat emoticon index] | 158 | 158 | equipment/character/fighter/avatar/belt/atrinketry_gbtfly.equ:63 | 普通装备 · 聊天表情编号。按零起始下标对应 EmoticonTypeTags.etc 的触发词组、动画和声音 |
| [check damage] | 1 | 1 | equipment/character/common/jacket/cloth/coat_nugolskin.equ:64 | 普通装备条件 · 伤害检查事件 6，严格大于固定值或最大生命的百分比 |
| [clear avatar] | 96 | 96 | equipment/character/gunner/avatar/belt/awaist_rareclonegn.equ:18 | 词法识别；语义待验证 |
| [confuse resistance] | 28 | 27 | equipment/character/common/shoulder/harmor/amc_ha_skillfulbehemoth2.equ:48 | 词法识别；语义待验证 |
| [consume item] | 17 | 17 | equipment/character/mage/weapon/rod/n_rod_augeiohu.equ:104 | 词法识别；语义待验证 |
| [control index] | 1 | 1 | sample/equipmentsample.equ:106 | 词法识别；语义待验证 |
| [cool time] | 11690 | 11690 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:39 | 普通装备 · 副本穿入后按部位计时的冷却毫秒数，到期即可穿脱。鬼剑士武器按疾影手的等级数据修正 |
| [cooltime] | 932 | 794 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:56 | 词法识别；语义待验证 |
| [creation rate] | 2881 | 2881 | equipment/creature/artifact_green/tiara_wind.equ:9 | 符合物品类型、等级区间及稀有度的生成池内权重。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [creature experience amount rate] | 3 | 3 | equipment/creature/artifact_blue/artifact_blue.equ:43 | 宠物装备 · 宠物经验获得量变化百分比，按 899E60(2) 读取，能力表第 6 项。频道依据参考服结算 |
| [creature experience amount] | 1 | 1 | sample/creaturesample.equ:28 | 词法识别；语义待验证 |
| [creature magical attack] | 27 | 27 | equipment/creature/artifact_blue/artifact_blue.equ:35 | 宠物装备 · 宠物魔法攻击增量，按整数读取，汇总到宠物能力表第 2 项 |
| [creature magical critical hit] | 9 | 9 | equipment/creature/artifact_blue/artifact_blue.equ:47 | 宠物装备 · 宠物魔法暴击修正，按 899E60(1) 读取，能力表第 8 项 |
| [creature minimum level] | 53 | 53 | equipment/creature/artifact_green/tiara_wind.equ:29 | 宠物装备 · 宠物装备要求的最低宠物等级。穿戴和切换宠物重算时与当前宠物比较 |
| [creature physical attack] | 32 | 32 | equipment/creature/artifact_blue/artifact_blue.equ:33 | 宠物装备 · 宠物物理攻击增量，按整数读取，汇总到宠物能力表第 1 项 |
| [creature physical critical hit] | 11 | 11 | equipment/creature/artifact_blue/artifact_blue.equ:45 | 宠物装备 · 宠物物理暴击修正，按 899E60(1) 读取，能力表第 7 项 |
| [creature skill charge time rate] | 8 | 8 | equipment/creature/artifact_green/tiara_wind.equ:31 | 宠物装备 · 宠物普通技能蓄积时间变化百分比，按 899E60(2) 读取，能力表第 4 项 |
| [creature skill consume mp rate] | 6 | 6 | equipment/creature/artifact_blue/artifact_blue.equ:37 | 宠物装备 · 宠物技能 MP 消耗变化百分比，按 899E60(2) 读取，能力表第 3 项 |
| [creature skill over charge time rate] | 4 | 4 | equipment/creature/artifact_blue/artifact_blue.equ:41 | 宠物装备 · 宠物终结技能蓄积时间变化百分比，按 899E60(2) 读取，能力表第 5 项 |
| [creature species] | 70 | 70 | equipment/creature/egg_faras.equ:27 | 宠物装备 · 宠物种类编号，查 creature/creature.lst。城镇公开身份查宠物装备以判定气球留高，说明窗口按种类查资料。孵化时核对蛋与 [output index] 指向的本体，出战时按种类读取 CRE |
| [creature stuck] | 4 | 4 | equipment/creature/artifact_blue/artifact_blue.equ:49 | 宠物装备 · 宠物攻击未命中修正，按 899E60(1) 读取，能力表第 9 项 |
| [critical hit] | 2 | 2 | sample/equipmentsample-gunnerweapon.equ:98 | 词法识别；语义待验证 |
| [curse resistance] | 27 | 26 | equipment/character/common/jacket/larmor/coat_bfluch.equ:66 | 词法识别；语义待验证 |
| [custom animation] | 195 | 195 | equipment/character/common/title/tcg_guarder30.equ:25 | 普通装备 · 相对 EQU 目录加载 ANI 列表。称号取首项，按第一帧图像尺寸在角色名上方定位 |
| [custom wav] | 4 | 4 | equipment/character/mage/avatar/belt/aweapon_redcloak.equ:70 | 普通装备 · 显示武器按槽选择根段或展开动画的声音表。空项和缺项回退到对应职业武器声音 |
| [damage motion 1] | 309 | 299 | equipment/monster/headlessknight/headlessknight.equ:12 | 词法识别；语义待验证 |
| [damage motion 2] | 306 | 296 | equipment/monster/headlessknight/headlessknight.equ:14 | 词法识别；语义待验证 |
| [dark attack] | 6 | 6 | equipment/character/mage/weapon/staff/staff_elementalharmony.equ:81 | 词法识别；语义待验证 |
| [dark resistance] | 124 | 122 | equipment/character/common/shoulder/larmor/shd_darkskull.equ:48 | 词法识别；语义待验证 |
| [dash motion] | 29 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:70 | 词法识别；语义待验证 |
| [dashattack motion] | 29 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:72 | 词法识别；语义待验证 |
| [deadlystrike resistance] | 2 | 2 | sample/equipmentsample-gunnerweapon.equ:71 | 词法识别；语义待验证 |
| [deelement resistance] | 2 | 2 | sample/equipmentsample-gunnerweapon.equ:70 | 词法识别；语义待验证 |
| [detail explain] | 541 | 541 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:7 | 词法识别；语义待验证 |
| [disable pvp] | 3 | 3 | equipment/character/common/title/invitation_drapyussoul.equ:64 | 普通装备条件 · 检查对战类模块和死亡之塔，禁用时条件不通过 |
| [disenchant] | 6 | 6 | equipment/character/mage/weapon/spear/n_spr_vairavanapure.equ:70 | 普通装备条件 · 结束目标可解除的附加效果，判定取挂接时保存的标志 |
| [distance] | 3 | 3 | equipment/character/gunner/weapon/bowgun/n_bowg_spirrazzi.equ:132 | 词法识别；语义待验证 |
| [down motion] | 284 | 274 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:48 | 词法识别；语义待验证 |
| [durability] | 9285 | 9285 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:33 | 词法识别；语义待验证 |
| [duration] | 854 | 750 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:64 | 词法识别；语义待验证 |
| [element] | 16 | 16 | equipment/character/common/amulet/neck_mecataubrplate.equ:47 | 词法识别；语义待验证 |
| [elemental property] | 339 | 339 | equipment/character/fighter/weapon/claw/claw_light.equ:49 | 普通装备 · 攻击元素属性。启用武器伤害时，部位 9 将火、冰、暗或光加入 ATK。命中逐元素附加动画，属性强化不赋予攻击属性 |
| [elemental weapon] | 2 | 2 | equipment/character/common/wrist/amlet_mithrilprotec.equ:63 | 词法识别；语义待验证 |
| [epic routing] | 55 | 55 | equipment/character/swordman/avatar/face/aface_39954.equ:58 | 值为 1 或稀有度为 4、5 时进入 CNRDItemRoutingConfirmWindow。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [equipment magical attack] | 3503 | 3503 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:50 | 词法识别；语义待验证 |
| [equipment magical defense] | 2392 | 2390 | equipment/character/common/amulet/neck_2choro557.equ:37 | 词法识别；语义待验证 |
| [equipment physical attack] | 3514 | 3514 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:47 | 词法识别；语义待验证 |
| [equipment physical defense] | 6118 | 6081 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:51 | 词法识别；语义待验证 |
| [equipment type] | 25186 | 25186 | equipment/character/priest/avatar/shoes/108540488.equ:9 | 普通装备 · 装备类型和价格表参数。FECB70 的 23 项表决定装备槽位，其中 [creature] 对应 19，[artifact red]、[artifact blue]、[artifact green] 对应 20、21、22 |
| [etc motion] | 168 | 158 | equipment/monster/headlessknight/headlessknight.equ:27 | 词法识别；语义待验证 |
| [event attack success] | 18 | 18 | equipment/character/mage/weapon/spear/spr_nugol.equ:91 | 普通装备条件 · 命中消息之前的事件 4，闪避不触发 |
| [event use skill] | 20 | 6 | equipment/character/gunner/weapon/musket/musk_daybreakeye.equ:87 | 词法识别；语义待验证 |
| [expand ani] | 25 | 25 | equipment/character/priest/avatar/belt/aweapon_beastearl.equ:54 | 词法识别；语义待验证 |
| [expand path] | 25 | 25 | equipment/character/priest/avatar/belt/aweapon_beastearl.equ:72 | 词法识别；语义待验证 |
| [expiration date] | 11 | 11 | equipment/character/fighter/avatar/cap/ahat_hallowpk.equ:50 | 词法识别；语义待验证 |
| [explain] | 1426 | 1426 | equipment/character/fighter/avatar/belt/atrinketry_gbtfly.equ:5 | 词法识别；语义待验证 |
| [extra icon] | 192 | 96 | equipment/character/gunner/avatar/belt/awaist_rareclonegn.equ:23 | 词法识别；语义待验证 |
| [field image] | 13402 | 13402 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:25 | 地面图像 IMG 路径和帧号，抛落时按画布中心旋转。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [finish point price] | 1 | 1 | sample/equipmentsample.equ:138 | 词法识别；语义待验证 |
| [fire attack] | 6 | 6 | equipment/character/mage/weapon/staff/staff_elementalharmony.equ:75 | 词法识别；语义待验证 |
| [fire resistance] | 113 | 106 | equipment/character/common/wrist/brac_ceavebeauty.equ:44 | 词法识别；语义待验证 |
| [flavor text] | 1434 | 1434 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:9 | 词法识别；语义待验证 |
| [fort damage rate] | 1 | 1 | sample/equipmentsample.equ:241 | 词法识别；语义待验证 |
| [freeze resistance] | 48 | 47 | equipment/character/common/shoulder/harmor/amc_ha_skillfulbehemoth1.equ:46 | 词法识别；语义待验证 |
| [fullset basic explain] | 120 | 120 | equipment/character/common/amulet/n_neck_waveamp.equ:76 | 词法识别；语义待验证 |
| [fullset detail explain] | 43 | 43 | equipment/character/common/jacket/cloth/n_sht_araclotho.equ:158 | 词法识别；语义待验证 |
| [fullset explain] | 23 | 23 | equipment/character/swordman/avatar/coat/acoat_40841.equ:108 | 词法识别；语义待验证 |
| [getitem motion] | 29 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:74 | 角色拾取状态 13 的装备图层动作声明。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [grade] | 26460 | 26460 | equipment/character/priest/avatar/shoes/108540488.equ:2 | 职业精通 · 脚本等级。强化读取此值，防具精通按部位加权使用此值与强化等级整除三之和。穿戴等级另读 minimum level |
| [hardcoding cooltime] | 2 | 2 | equipment/character/priest/weapon/axe/axe_mecatau.equ:68 | 普通装备 · 装备实例的专用冷却毫秒数，截止时刻仍在冷却内。冰波按尝试计时，霸体落雷按成功计时 |
| [hatch item id] | 1 | 1 | sample/creaturesample.equ:39 | 词法识别；语义待验证 |
| [hide equipment] | 266 | 266 | equipment/character/swordman/avatar/cap/amask_rdarrogantprince.equ:48 | 词法识别；语义待验证 |
| [hide growtype avatar] | 3 | 3 | equipment/character/mage/avatar/coat/acoat_52783.equ:56 | 隐藏转职外观的编号列表，按成长字节低四位与当前穿戴逐项匹配 |
| [hide layer] | 266 | 266 | equipment/character/swordman/avatar/cap/amask_rdarrogantprince.equ:51 | 原整数层号列表：8DBCD4 存入脚本 +7BC，46B460 复制到实例 +104。4C7E30 扫前十一穿戴槽按 ID 隐藏运行时装备层；预览 4B43B0 与指定部位取交集。 |
| [hit recovery] | 3375 | 3374 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:58 | 词法识别；语义待验证 |
| [hit] | 191 | 170 | equipment/character/common/title/tcg_guarder30.equ:52 | 普通装备条件 · 被击事件 1，使用实际碰撞源与本次扣血前的生命值 |
| [hold resistance] | 9 | 9 | equipment/character/common/belt/larmor/belt_grizzled_suit.equ:44 | 词法识别；语义待验证 |
| [human damage rate] | 1 | 1 | sample/equipmentsample.equ:240 | 词法识别；语义待验证 |
| [icon mark] | 573 | 573 | equipment/character/common/shoes/plate/lgcy_titansaba_keres.equ:25 | 词法识别；语义待验证 |
| [icon] | 26535 | 26535 | equipment/character/priest/avatar/shoes/108540488.equ:8 | 词法识别；语义待验证 |
| [if] | 1322 | 1030 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:55 | 词法识别；语义待验证 |
| [ignore defense] | 2 | 2 | sample/equipmentsample-gunnerweapon.equ:102 | 词法识别；语义待验证 |
| [increase critical damage] | 2 | 2 | equipment/character/gunner/weapon/musket/musk_deathbymusket.equ:95 | 普通装备条件 · 百分数转为一加百分比，作为本击暴击伤害倍率 |
| [increase damage] | 15 | 15 | equipment/character/mage/weapon/spear/spr_nugol.equ:97 | 普通装备条件 · 本击的最终百分比或固定加数，同字段按来源顺序写入 |
| [int data] | 1721 | 1721 | stackable/recipe/nrcp_coat_lt_2choro64.equ:29 | 普通装备 · 按序保存专用整数。枪械按列覆盖射击表，−1 保留原列。派生装备按各自布局读取技能、队伍速度、召唤或预警参数 |
| [inventory limit] | 1269 | 1269 | equipment/character/common/belt/larmor/belt_la_2choro107.equ:44 | 穿戴后经公共属性计算增加的负重上限（克）。 |
| [item aura] | 53 | 53 | equipment/character/gunner/weapon/revolver/rev_coltpmaker.equ:50 | 词法识别；语义待验证 |
| [item group name] | 11496 | 11496 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:11 | 普通装备 · 物品组名。原装备按 ItemGroupName.tbl 查编号写入 +814，NPC 喜恶查同表。已核对分组编号，未接入喜好结算 |
| [jump motion] | 35 | 25 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:52 | 词法识别；语义待验证 |
| [jump power] | 432 | 432 | equipment/character/common/shoes/cloth/shoes_cl_2choro27.equ:56 | 词法识别；语义待验证 |
| [jumpattack motion] | 30 | 18 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:54 | 词法识别；语义待验证 |
| [knockback] | 4 | 4 | equipment/character/fighter/weapon/gauntlet/gunt_brselion.equ:70 | 普通装备条件 · 构造目标的击退状态参数并请求状态 3，第六项为 1 |
| [layer variation] | 30227 | 15931 | equipment/character/priest/avatar/shoes/108540488.equ:17 | 词法识别；语义待验证 |
| [lift up] | 3 | 3 | sample/equipmentsample-gunnerweapon.equ:97 | 普通装备 · 有符号整数，逐来源加到本次攻击的浮空值，与击退一起进入倒地状态参数 |
| [light attack] | 9 | 9 | equipment/character/common/ring/ring_lightelemental.equ:75 | 词法识别；语义待验证 |
| [light resistance] | 87 | 86 | equipment/character/common/pants/cloth/pant_ct_behemoth2.equ:48 | 词法识别；语义待验证 |
| [lightning resistance] | 16 | 16 | equipment/character/common/belt/harmor/belt_slorica.equ:46 | 词法识别；语义待验证 |
| [magical absolute damage] | 1 | 1 | sample/equipmentsample.equ:167 | 词法识别；语义待验证 |
| [magical absolute defense] | 1 | 1 | sample/equipmentsample.equ:169 | 词法识别；语义待验证 |
| [magical attack] | 6556 | 6483 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:47 | 词法识别；语义待验证 |
| [magical critical hit] | 667 | 667 | equipment/character/common/pants/cloth/pant_cl_2choro151.equ:58 | 词法识别；语义待验证 |
| [magical damage reduce] | 1 | 1 | sample/equipmentsample.equ:168 | 词法识别；语义待验证 |
| [magical defense] | 3945 | 3916 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:49 | 词法识别；语义待验证 |
| [medal] | 39 | 39 | equipment/character/swordman/weapon/club/mace_baron.equ:39 | 词法识别；语义待验证 |
| [minimum level] | 18620 | 18620 | equipment/character/priest/avatar/shoes/108540488.equ:7 | 词法识别；语义待验证 |
| [module] | 51 | 28 | equipment/character/common/title/bestman_maydanjin.equ:140 | 普通装备条件 · 原模块名称列表，决斗场 4、地下城 3、死亡之塔 10。war room 与 warroom 拼写不同 |
| [monster damage rate] | 1 | 1 | sample/equipmentsample.equ:242 | 词法识别；语义待验证 |
| [move motion] | 311 | 299 | equipment/monster/headlessknight/headlessknight.equ:10 | 词法识别；语义待验证 |
| [move speed] | 1827 | 1823 | equipment/character/common/shoes/cloth/shoes_cl_2choro27.equ:52 | 词法识别；语义待验证 |
| [move wav] | 26534 | 26534 | equipment/character/priest/avatar/shoes/108540488.equ:21 | 词法识别；语义待验证 |
| [my active status] | 5 | 5 | equipment/character/swordman/weapon/club/n_club_veriesthell.equ:77 | 词法识别；语义待验证 |
| [my death] | 3 | 3 | equipment/character/common/jacket/cloth/n_sht_himanstella.equ:53 | 词法识别；语义待验证 |
| [my state] | 42 | 38 | equipment/character/common/jacket/cloth/n_sht_araclotho.equ:136 | 普通装备条件 · 按穿戴者当前动作状态判定。attack 对应普通攻击状态 8，连续进入同号动作也分别分派装备事件 |
| [name2] | 21468 | 21468 | equipment/character/fighter/avatar/belt/atrinketry_gbtfly.equ:3 | 词法识别；语义待验证 |
| [name] | 26838 | 26838 | equipment/character/priest/avatar/shoes/108540488.equ:1 | 词法识别；语义待验证 |
| [need material] | 1083 | 1083 | equipment/character/mage/weapon/staff/staff_2choro37.equ:35 | 词法识别；语义待验证 |
| [output index] | 40 | 40 | equipment/creature/egg_faras.equ:29 | 宠物装备 · 产出的 EQU 编号。宠物蛋按该项找到同种宠物本体，部分宠物本体还声明下一形态 |
| [overkill] | 2 | 2 | equipment/character/fighter/weapon/tonfa/n_tonfa_wyvernchisel.equ:65 | 普通装备条件 · 存活目标所受预计伤害达到最大 HP 乘 0.3f，独立于死亡记分 |
| [overturn motion] | 287 | 277 | equipment/monster/headlessknight/headlessknight.equ:16 | 词法识别；语义待验证 |
| [packagable] | 1 | 1 | sample/equipmentsample.equ:7 | 词法识别；语义待验证 |
| [parameter basic explain] | 256 | 112 | equipment/character/partset/2choroset42.equ:35 | 词法识别；语义待验证 |
| [part set index] | 11191 | 11191 | equipment/character/priest/avatar/shoes/108540488.equ:22 | 词法识别；语义待验证 |
| [passive object] | 95 | 78 | equipment/character/gunner/weapon/hcannon/n_cann_gwfuzo.equ:65 | 普通装备条件 · 每行依次为 OBJ 编号、三轴偏移、等级、模式和 PTL 路径。独立攻击对象创建时从直接父对象复制攻击资料 |
| [physical absolute damage] | 1 | 1 | sample/equipmentsample.equ:164 | 词法识别；语义待验证 |
| [physical absolute defense] | 1 | 1 | sample/equipmentsample.equ:166 | 词法识别；语义待验证 |
| [physical attack] | 7921 | 7841 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:45 | 词法识别；语义待验证 |
| [physical critical hit] | 1440 | 1440 | equipment/character/common/jacket/harmor/coat_ha_2choro34.equ:58 | 词法识别；语义待验证 |
| [physical damage reduce] | 1 | 1 | sample/equipmentsample.equ:165 | 词法识别；语义待验证 |
| [physical defense] | 3018 | 2997 | equipment/character/common/jacket/harmor/coat_ha_2choro34.equ:47 | 词法识别；语义待验证 |
| [piece set ability] | 342 | 114 | equipment/character/partset/2choroset42.equ:3 | 词法识别；语义待验证 |
| [piercing resistance] | 8 | 8 | equipment/character/common/shoes/leather/shoe_millionddshot.equ:48 | 词法识别；语义待验证 |
| [poison resistance] | 29 | 29 | equipment/character/common/belt/larmor/belt_alexi_spine.equ:48 | 词法识别；语义待验证 |
| [price] | 7659 | 7658 | equipment/character/gunner/avatar/hair/goldacut_vlshaggy.equ:36 | 词法识别；语义待验证 |
| [probability] | 1065 | 892 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:66 | 词法识别；语义待验证 |
| [push aside] | 12 | 12 | equipment/character/fighter/weapon/tonfa/tonfa_hellfirepheonix.equ:97 | 普通装备 · 有符号整数，逐来源加到本次攻击的水平击退值，不受武器伤害应用开关限制 |
| [rarity] | 14015 | 14015 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:13 | 词法识别；语义待验证 |
| [reduce duration at pvp module] | 71 | 64 | equipment/character/priest/weapon/axe/n_axe_shauta.equ:75 | 普通装备条件 · 模式 4 的全体持续时间降低百分比。全体时长修正优先 |
| [reduce duration to human armor at pvp module] | 86 | 84 | equipment/character/gunner/weapon/musket/lgcy_varders_lauvi.equ:76 | 普通装备条件 · 模式 4 对人型护甲的时长修正。首次求得的非零时长由同次分派复用 |
| [reduce probability at pvp module] | 12 | 12 | equipment/character/common/jacket/cloth/n_tunic_iseal.equ:71 | 普通装备条件 · 模式 4 的全体概率降低百分比。概率共用一次抽取 |
| [reduce probability to human armor at pvp module] | 46 | 46 | equipment/character/fighter/weapon/gauntlet/arm_madeinheaven.equ:70 | 普通装备条件 · 模式 4 的人型护甲概率降低百分比。概率共用一次抽取 |
| [reduction] | 8 | 8 | equipment/character/swordman/weapon/hsword/lswd_extremeone.equ:80 | 普通装备条件 · 对来源武器的耐久消耗请求，需匹配部位和当前穿戴 |
| [repair price] | 6392 | 6392 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:35 | 装备修理基价整数。与品级、损失耐久比例和强化倍率共同用于 459C30 的单件报价，缺省策略见 [NPC](../../npc.md)。 |
| [required full set for chatting emoticon] | 22 | 22 | equipment/character/swordman/avatar/coat/acoat_40841.equ:81 | 普通装备 · 聊天表情整套要求。非零写入整套要求标志，此版只见于 22 件装扮 |
| [required skill] | 319 | 319 | equipment/character/swordman/weapon/beamsword/beamswd_2choro27.equ:20 | 词法识别；语义待验证 |
| [rest motion] | 27 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:56 | 词法识别；语义待验证 |
| [restore] | 38 | 27 | equipment/character/common/title/tcg_guarder30.equ:60 | 普通装备条件 · HP 或 MP、运算符、数值和总持续毫秒。按累计插值的整数差量交付 |
| [rigidity] | 1 | 1 | sample/equipmentsample.equ:177 | 词法识别；语义待验证 |
| [room list move speed rate] | 12 | 12 | equipment/character/common/title/attain_master.equ:46 | 词法识别；语义待验证 |
| [set ability] | 381 | 381 | equipment/character/common/amulet/n_neck_waveamp.equ:55 | 词法识别；语义待验证 |
| [set item master] | 1548 | 1548 | equipment/creature/artifact_green/tiara_wind.equ:39 | 词法识别；语义待验证 |
| [set item] | 426 | 426 | equipment/character/common/amulet/n_neck_waveamp.equ:51 | 词法识别；语义待验证 |
| [set name] | 495 | 495 | equipment/character/common/amulet/n_neck_waveamp.equ:49 | 词法识别；语义待验证 |
| [sit motion] | 288 | 276 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:42 | 词法识别；语义待验证 |
| [skill data up] | 4985 | 4838 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:60 | 装备与套装 · 七项记录为职业、技能编号、模式、资料来源、下标、运算符及数值；查询时按23部位依次消费本件与附加资料，不覆盖SKL注册表。静态、等级和消耗物品保留下标，其余来源使用零；套装查询门独立于常驻属性生效标志 |
| [skill levelup] | 1602 | 1464 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:74 | 普通装备条件 · 职业、技能编号和等级增量。普通装备条件使用动作临时表，已学技能在穿戴等级上重算 |
| [skill] | 10 | 5 | equipment/character/swordman/weapon/katana/kat_nugolbone.equ:79 | 普通装备条件 · 职业和技能号列表，与拥有者当前技能编号匹配 |
| [sleep resistance] | 10 | 10 | equipment/character/common/belt/plate/belt_mt_skillfulbehemoth.equ:48 | 词法识别；语义待验证 |
| [slow resistance] | 21 | 21 | equipment/character/common/belt/leather/n_belt_bhmsleather.equ:48 | 词法识别；语义待验证 |
| [special ability] | 158 | 158 | equipment/character/fighter/avatar/belt/atrinketry_gbtfly.equ:61 | 普通装备 · 特殊能力整数。此版 11 件称号和 147 件装扮均声明 1，并另列聊天表情编号 |
| [spectrum] | 270 | 270 | equipment/character/gunner/weapon/automatic/lgcy_automag_nitras.equ:9 | 普通装备 · 前四项各取低字节表示红绿蓝和透明度，第五项为寿命毫秒数。武器层按优先级和主体帧记录残影并线性淡出 |
| [stackable type] | 1657 | 1657 | stackable/recipe/nrcp_coat_lt_2choro64.equ:22 | 词法识别；语义待验证 |
| [stat change] | 8 | 8 | equipment/character/common/pants/harmor/gat_golidentank.equ:53 | 词法识别；语义待验证 |
| [stat] | 389 | 176 | equipment/character/common/title/tcg_guarder30.equ:79 | 普通装备条件 · 按目标实例临时增减属性。怪物支持装备物防、装备魔防和全部元素抗性，到期移除，装备减防不可驱散 |
| [stone resistance] | 14 | 14 | equipment/character/common/wrist/n_brac_ivytrunk.equ:46 | 词法识别；语义待验证 |
| [string data] | 1684 | 1684 | stackable/recipe/nrcp_coat_lt_2choro64.equ:48 | 词法识别；语义待验证 |
| [stuck resistance] | 787 | 787 | equipment/character/common/belt/plate/belt_mt_2choro12.equ:56 | 词法识别；语义待验证 |
| [stuck] | 2686 | 2686 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:72 | 词法识别；语义待验证 |
| [stun resistance] | 32 | 32 | equipment/character/common/belt/plate/n_belt_ugoratus.equ:46 | 词法识别；语义待验证 |
| [sub type] | 11100 | 11098 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:31 | 职业精通 · 装备子类型。防具以 0 至 4 区分布、皮、轻、重、板甲并选择精通。武器按职业和子类型选择精通及 CHR 攻击、声音资料。宠物装备类型 [creature] 下，0 为本体，1 为蛋，2 为胶囊。称号另核 |
| [summon apc] | 2 | 2 | equipment/character/common/title/invitation_drapyussoul.equ:76 | 普通装备条件 · AIC 编号、等级和同队同编号上限。使用角色域编号，按 AIC 职业、技能、装备和 AI 建立角色 |
| [summon monster] | 56 | 49 | equipment/character/priest/weapon/axe/n_axe_shauta.equ:79 | 普通装备条件 · MOB 编号、等级和同队同编号上限。等级为 -1 时取来源等级，召唤阵触发后登记独立战斗对象 |
| [target active status] | 24 | 24 | equipment/character/priest/weapon/scythe/scythe_spirazzi.equ:81 | 普通装备条件 · 查询受击目标当前的异常槽 |
| [target death] | 7 | 7 | equipment/character/priest/weapon/axe/n_axe_shauta.equ:67 | 普通装备条件 · 本次预计伤害大于目标当前 HP |
| [target type] | 147 | 82 | equipment/character/swordman/weapon/ssword/sswd_sadfate.equ:52 | 普通装备条件 · 在目标完整类别表中查种族 |
| [target] | 1347 | 1030 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:62 | 普通装备条件 · 重选自身、敌方、队友或范围内的敌方，距离取严格小于，指定敌方要求事件携带目标 |
| [then] | 1322 | 1030 | equipment/character/swordman/weapon/club/n_club_axshauta.equ:61 | 词法识别；语义待验证 |
| [thorn] | 12 | 12 | equipment/character/common/jacket/harmor/n_amr_maddragon.equ:107 | 普通装备条件 · 按受击伤害百分比和元素集合生成即时反伤物件 |
| [throw motion 1-1] | 27 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:58 | 词法识别；语义待验证 |
| [throw motion 1-2] | 27 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:60 | 词法识别；语义待验证 |
| [throw motion 2-1] | 27 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:62 | 词法识别；语义待验证 |
| [throw motion 2-2] | 27 | 17 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:64 | 词法识别；语义待验证 |
| [throw motion 3-1] | 20 | 10 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:66 | 词法识别；语义待验证 |
| [throw motion 3-2] | 20 | 10 | equipment/character/gunner/avatar/pants/apants_blbyhembelt.equ:68 | 词法识别；语义待验证 |
| [throw motion 4-1] | 6 | 3 | equipment/character/priest/weapon/scythe/scythe_temp.equ:72 | 词法识别；语义待验证 |
| [throw motion 4-2] | 6 | 3 | equipment/character/priest/weapon/scythe/scythe_temp.equ:74 | 词法识别；语义待验证 |
| [time] | 6 | 6 | equipment/character/mage/weapon/rod/n_rod_augeiohu.equ:99 | 词法识别；语义待验证 |
| [usable job] | 26554 | 26554 | equipment/character/priest/avatar/shoes/108540488.equ:5 | 词法识别；语义待验证 |
| [usable period] | 464 | 464 | equipment/character/common/title/tcg_guarder30.equ:31 | 词法识别；语义待验证 |
| [use skill] | 10 | 8 | equipment/character/fighter/weapon/tonfa/n_tonfa_anatiavalkyrie.equ:67 | 词法识别；语义待验证 |
| [user power war point] | 2 | 2 | equipment/character/common/title/descendants_khazan.equ:31 | 词法识别；语义待验证 |
| [value] | 11513 | 11513 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:37 | 词法识别；语义待验证 |
| [variation] | 17132 | 16415 | equipment/character/priest/avatar/shoes/108540488.equ:16 | 词法识别；语义待验证 |
| [waiting motion] | 313 | 301 | equipment/monster/headlessknight/headlessknight.equ:8 | 词法识别；语义待验证 |
| [water attack] | 4 | 4 | equipment/character/mage/weapon/staff/staff_elementalharmony.equ:77 | 词法识别；语义待验证 |
| [water resistance] | 83 | 78 | equipment/character/mage/weapon/broom/sweeper_bantusnow.equ:53 | 词法识别；语义待验证 |
| [weight] | 13475 | 13475 | equipment/character/common/pants/leather/pant_lt_2choro92.equ:17 | 每件装备重量（克）。在主背包、宠物栏或实际穿戴时计一次，装备品质种子不参与重量计算。 |
| [y move dash speed] | 1 | 1 | equipment/character/swordman/weapon/ssword/sswd_gwavewind.equ:85 | 普通装备 · 实际穿戴能力 +1C8 的单精度增量。按部位累加到 Y 轴倍率，供步行、奔跑和跳跃使用 |
