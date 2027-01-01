# EQU 装备脚本标签

由 `tools/item_script_research.py` 从来源 PVF 重建。版本、边界和计数规则见 [调研说明](README.md)。

正文 25260 份，注册正文 24332 份；标签原拼写 259 个（包含结束标签）。

下列参数是下一标签之前的观测词法形状，不是已经验证的参数语法。同名标签可出现在基础属性、套装、附魔、条件等不同作用域；表格没有将其合并为常驻效果。

| 原标签 | 中文含义与边界 | 含义证据 | 次数 / 文件 | 最常见直接参数 | 首例 | EXE 指令定位 |
| --- | --- | --- | ---: | --- | --- | --- |
| [/attack motion] | 结束 [attack motion] 段；有序攻击动作 ANI 路径列表 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 词法结束标记；开始项：已有动作和外观声明证据 | 328 / 306 | 无直接参数 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:136 | 本次区间无同名直接引用 |
| [/avatar select ability] | 结束 [avatar select ability] 段；可选属性：属性名、运算符、数值；或 SKILL_LEVEL、职业、技能编号、等级，保留浮点 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 12417 / 12417 | 无直接参数 | character/gunner/at_avatar/belt/105530728.equ:28 | 本次区间无同名直接引用 |
| [/avatar type select] | 结束 [avatar type select] 段；装扮销售/孔位方案，显式行五整数再按第五项读取孔位字符串；价格/默认构造另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 12807 / 12807 | 无直接参数 | character/gunner/at_avatar/belt/105530728.equ:15 | 本次区间无同名直接引用 |
| [/change status on change hp] | 结束 [change status on change hp] 段；每行属性名和两组 HP 百分比、属性增幅百分比。低于首端点时插值，当前注册声明作用于攻速、施放速度和移速 来源：docs/pvf-script/equipment-fields.md | 词法结束标记；开始项：8DE200、4C3F8C、5A9DE0、45A2F0、5B0D33 | 5 / 5 | 无直接参数 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:72 | equipment:0x8de268 |
| [/custom animation] | 结束 [custom animation] 段；相对 EQU 目录加载 ANI 列表。称号取首项，按第一帧图像尺寸在角色名上方定位 来源：docs/pvf-script/equipment-fields.md | 词法结束标记；开始项：8DB8E1、466400、4C6E60、4B4D9C、4B52D6 | 195 / 195 | 无直接参数 | equipment/character/common/title/attain_master.equ:28 | 本次区间无同名直接引用 |
| [/custom wav] | 结束 [custom wav] 段；显示武器按槽选择根段或展开动画的声音表。空项和缺项回退到对应职业武器声音 来源：docs/pvf-script/equipment-fields.md；docs/pvf-script/equipment.md | 词法结束标记；开始项：8DD95B、46A24F、4E3E70 | 4 / 4 | 无直接参数 | equipment/character/mage/avatar/belt/aweapon_redcloak.equ:73 | 本次区间无同名直接引用 |
| [/etc motion] | 结束 [etc motion] 段；代码按下标使用的附加动作列表，空字符串也占位，不能重排 来源：PVF:sample/equipmentsample.equ | 词法结束标记；开始项：原 EQU 样例注释；当前支持须另核 | 168 / 158 | 无直接参数 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:179 | 本次区间无同名直接引用 |
| [/expand ani] | 结束 [expand ani] 段；展开动画段，四整数起始，含独立 variation、层、可选子类型/声音 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 25 / 25 | 无直接参数 | equipment/character/fighter/avatar/belt/abelt_45556.equ:74 | equipment:0x8dc2fc |
| [/hide equipment] | 结束 [hide equipment] 段；需隐藏的装备类型列表，消费者再以 hide layer 匹配部位中的层 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 265 / 265 | 无直接参数 | equipment/character/fighter/avatar/cap/102551560.equ:20 | equipment:0x8dbb71 |
| [/hide growtype avatar] | 结束 [hide growtype avatar] 段；转职外观隐藏编号列表；实际显隐消费者另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 3 / 3 | 无直接参数 | equipment/character/mage/avatar/coat/acoat_52783.equ:60 | 本次区间无同名直接引用 |
| [/hide layer] | 结束 [hide layer] 段；隐藏层号列表，不是隐藏所有装备中的同号层 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 266 / 266 | 无直接参数 | equipment/character/fighter/avatar/cap/102551560.equ:27 | 本次区间无同名直接引用 |
| [/if] | 结束 [if] 段；条件段，后接 then；既有读取未证明条件调度执行 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 1322 / 1030 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:74 | equipment_ability:0x8d363b |
| [/int data] | 结束 [int data] 段；按序保存专用整数。枪械按列覆盖射击表，−1 保留原列。派生装备按各自布局读取技能、队伍速度、召唤或预警参数 来源：docs/pvf-script/equipment-fields.md | 词法结束标记；开始项：8DDCD5、705710、5A8670、5A89B0、5A9780、5A98C0、5A9A90 | 64 / 64 | 无直接参数 | equipment/character/common/amulet/neck_crazycore.equ:52 | 本次区间无同名直接引用 |
| [/module] | 结束 [module] 段；原模块名称列表，决斗场 4、地下城 3、死亡之塔 10。war room 与 warroom 拼写不同 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 词法结束标记；开始项：原 8D4089、89BB00 | 51 / 28 | 无直接参数 | equipment/character/common/amulet/neck_protectsoul.equ:49 | 本次区间无同名直接引用 |
| [/passive object] | 结束 [passive object] 段；每行依次为 OBJ 编号、三轴偏移、等级、模式和 PTL 路径。独立攻击对象创建时从直接父对象复制攻击资料 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/equipment-combat.md | 词法结束标记；开始项：46DB19..46DEED、4AA360、4FD7BA | 95 / 78 | 无直接参数 | equipment/character/common/amulet/neck_shinesoul.equ:68 | 本次区间无同名直接引用 |
| [/piece set ability] | 结束 [piece set ability] 段；计件套装段：门槛件数后接属性；达标档按原机制累计 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 342 / 114 | 无直接参数 | equipment/character/common/amulet/neck_furioussharp.equ:64 | equipment:0x8ddc89 |
| [/set ability] | 结束 [set ability] 段；整套属性作用域，独立于基础属性和计件属性 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 379 / 379 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_fate.equ:73 | equipment:0x8ddc66 |
| [/set item] | 结束 [set item] 段；套装成员编号列表；实例计件要求真实编号、成员资格和耐久。没有键零时从承担实例的部位向后匹配，不能用说明窗口总件数替代 来源：docs/pvf-script/equipment-sets.md；docs/pvf-script/evidence/equipment-sets-exe.json | 词法结束标记；开始项：已有普通套装实例、常驻属性及技能资料消费证据；条件和对象机制另核 | 426 / 426 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_fate.equ:59 | 本次区间无同名直接引用 |
| [/skill data up] | 结束 [skill data up] 段；七项记录为职业、技能编号、模式、资料来源、下标、运算符及数值；查询时按23部位依次消费本件与附加资料，不覆盖SKL注册表。静态、等级和消耗物品保留下标，其余来源使用零；套装查询门独立于常驻属性生效标志 来源：docs/pvf-script/equipment-sets.md；docs/pvf-script/evidence/equipment-sets-exe.json | 词法结束标记；开始项：已有普通套装实例、常驻属性及技能资料消费证据；条件和对象机制另核 | 4984 / 4837 | 无直接参数 | equipment/character/common/amulet/n_neck_waveamp.equ:64 | 本次区间无同名直接引用 |
| [/skill levelup] | 结束 [skill levelup] 段；职业、技能编号和等级增量。普通装备条件使用动作临时表，已学技能在穿戴等级上重算 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 词法结束标记；开始项：原 46EA38、4E7980、4E2F70、4E9A43 | 1582 / 1460 | 无直接参数 | equipment/character/common/amulet/n_neck_paloman.equ:50 | 本次区间无同名直接引用 |
| [/skill] | 结束 [skill] 段；职业和技能号列表，与拥有者当前技能编号匹配 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 词法结束标记；开始项：原 461A73、461A81、4E9DD1 | 10 / 5 | 无直接参数 | equipment/character/fighter/weapon/gauntlet/gunt_horobi.equ:76 | 本次区间无同名直接引用 |
| [/string data] | 结束 [string data] 段；供具体代码读取的有序字符串资料；路径/声音/类型等须追各消费者 来源：PVF:sample/equipmentsample.equ | 词法结束标记；开始项：原 EQU 样例注释；当前支持须另核 | 27 / 27 | 无直接参数 | equipment/character/fighter/avatar/belt/abelt_45556.equ:105 | 本次区间无同名直接引用 |
| [/then] | 结束 [then] 段；条件满足后的效果段，不能将其中属性当作常驻效果 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 1322 / 1030 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:87 | equipment_ability:0x8d418c |
| [/usable job] | 结束 [usable job] 段；允许使用/穿戴的职业列表；反引号职业名是参数 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 24897 / 24897 | 无直接参数 | character/gunner/at_avatar/belt/105530728.equ:6 | 本次区间无同名直接引用 |
| [HP MAX] | HP 上限变化值；基础、附魔、套装等作用域分别处理 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3497 / 3461 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:40 | equipment_ability:0x8d3395、equipment_ability:0x8d33a9 |
| [HP drain] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | sample/equipmentsample-gunnerweapon.equ:100 | equipment_ability:0x8d7812 |
| [HP regen speed] | HP 恢复速度字段；每分钟显示量需应用原系数 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 266 / 266 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:49 | equipment_ability:0x8d5fda |
| [LAYER] | 内嵌新图层的起始层号，后续动作资料属于该层 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 330 / 306 | 整数×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:91 | equipment:0x8dc3a0 |
| [MP MAX rate] | MP 上限变化比例；原宠物装备样例注明百分比 来源：PVF:sample/creaturesample.equ | 原宠物 EQU 样例注释；当前支持须另核 | 70 / 70 | 整数×1 | equipment/creature/amy.equ:31 | equipment_ability:0x8d3491、equipment_ability:0x8d34a2 |
| [MP MAX] | MP 上限变化值；基础、附魔、套装等作用域分别处理 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3485 / 3462 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_lui.equ:63 | equipment_ability:0x8d344d、equipment_ability:0x8d345e |
| [MP drain] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | sample/equipmentsample-gunnerweapon.equ:101 | equipment_ability:0x8d7841 |
| [MP regen speed rate] | MP 恢复倍率；属性安装按百分单位，独立于千分速度值 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 4 / 4 | 整数×1 | equipment/character/fighter/weapon/boxglove/bglove_illstepper.equ:53 | equipment_ability:0x8d6046 |
| [MP regen speed] | MP 恢复速度字段；每分钟显示量需应用原系数 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2622 / 2619 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:65 | equipment_ability:0x8d6010 |
| [active status control info] | 按异常名读取装备条件概率、施加等级、持续时间百分比及专有参数。中毒、感电、石化、灼伤、出血的第一参数在安装状态实例时修正 来源：docs/pvf-script/equipment-fields.md | 8D7E14、45C53D、464316、4BFA57、525189 | 13 / 3 | 反引号×1，整数×4 | equipment/character/common/amulet/neck_astrayblood.equ:46 | equipment_ability:0x8d7e14 |
| [active status] | 条件段的异常名、等级及专属参数。any 按表随机选取并构造参数。根段含义另核 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46CF01..46D0F2、9388C0 | 544 / 523 | 反引号×1，整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:82 | equipment_ability:0x8d477a、equipment_ability:0x8d6235 |
| [add absolute damage] | 条件效果的种类、运算符、数值。按固定值或本击百分比创建即时攻击 48081 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46D338..46D4FF | 280 / 213 | 反引号×2，整数×1 | equipment/character/common/amulet/n_neck_skyshape.equ:55 | equipment_ability:0x8d4b07、equipment_ability:0x8d704c |
| [add absolute defense] | 受击前单独分派到当前防御属性，按物理、魔法或两者累加固定量或减伤百分比 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46C58D..46C696、46F2F0 | 25 / 19 | 反引号×2，整数×1 | equipment/character/common/jacket/harmor/amr_giantturtle.equ:59 | equipment_ability:0x8d4c25、equipment_ability:0x8d70eb |
| [all activestatus resistance] | 全部异常状态抗性变化值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 56 / 56 | 整数×1 | equipment/character/common/amulet/n_neck_apostlelotus.equ:44 | equipment_ability:0x8d5e60 |
| [all elemental resistance] | 全部元素属性抗性变化值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 156 / 153 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:47 | equipment_ability:0x8d5ba2 |
| [animation job] | 按职业声明装备动画层，主要见未注册脚本 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 1440 / 720 | 反引号×1 | equipment/character/gunner/growtype/launcher.equ:16 | equipment:0x8dda04 |
| [anti evil] | 抗魔；原消费者遍历装备部位求和 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 7083 / 7083 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:13 | equipment_ability:0x8d7b98 |
| [attach type] | 附着类型字符串；free、trade、trade delete、sealing 等分别保留，完整交易生命周期另核 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 24897 / 24897 | 反引号×1 | character/gunner/at_avatar/belt/105530728.equ:4 | equipment:0x8db71c |
| [attack condition] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 35 / 24 | 反引号×1 | equipment/character/common/jacket/harmor/amr_giantturtle.equ:51 | equipment_ability:0x8d39a0 |
| [attack info] | 相对本件目录的 ATK。启用武器伤害且本次攻击的 weakness 概率为零时，部位 9 补入概率和当前 HP 百分比 来源：docs/pvf-script/equipment-fields.md | 8DB590、46A853、463875、4FD35F | 6 / 6 | 反引号×1 | equipment/character/gunner/weapon/revolver/n_rev_sunsetrider.equ:82 | equipment:0x8db590 |
| [attack motion] | 有序攻击动作 ANI 路径列表 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 326 / 304 | 反引号×2 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:133 | equipment:0x8dd5b7 |
| [attack speed] | 攻击速度变化值，单位为千分之一。武器基础攻速只显示档位，其他部位的非零基础攻速显示百分比 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md；docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 9CB179、9CB21F、9CC1E7、9C4DE6、9BEE80 | 3867 / 3864 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:69 | equipment_ability:0x8d611e |
| [attack success] | 条件的攻击成功参数；事件调度及概率单位待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 954 / 798 | 整数×1 | equipment/character/common/amulet/n_neck_apostlelotus.equ:59 | equipment_ability:0x8d3af3 |
| [attack type] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 7 / 5 | 反引号×1 | equipment/character/common/amulet/neck_pellosglory.equ:51 | equipment_ability:0x8d39df |
| [attacker] | 匹配攻击者类型与编号，编号 -1 时仅比类型 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 461AA9..461AEB | 6 / 6 | 反引号×1，整数×1 | equipment/character/gunner/weapon/revolver/rev_inazma.equ:92 | equipment_ability:0x8d3f30 |
| [aura active] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 7 / 5 | 反引号×2，整数×2 | equipment/character/common/jacket/larmor/coat_nameless.equ:65 | equipment_ability:0x8d4d4c |
| [avatar func filter] | 装扮筛选整数字段；已有读取，具体位语义待证 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 1293 / 1293 | 整数×1 | equipment/character/fighter/avatar/belt/102531447.equ:16 | equipment:0x8de102 |
| [avatar select ability] | 可选属性：属性名、运算符、数值；或 SKILL_LEVEL、职业、技能编号、等级，保留浮点 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 12417 / 12417 | 反引号×2，整数×1，反引号×2，整数×1，反引号×2，整数×1，反引号×2，整数×1 | character/gunner/at_avatar/belt/105530728.equ:21 | equipment_ability:0x8d7973 |
| [avatar type select] | 装扮销售/孔位方案，显式行五整数再按第五项读取孔位字符串；价格/默认构造另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 12807 / 12807 | 整数×20，反引号×2 | character/gunner/at_avatar/belt/105530728.equ:10 | equipment:0x8ddf6f |
| [basic explain] | 简要物品说明；与参数属性段说明分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5929 / 5929 | 文本引用×1 | equipment/character/common/amulet/n_neck_crazyivan.equ:5 | equipment:0x8db4a5、equipment:0x8db4b6 |
| [bleeding resistance] | 出血异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 35 / 35 | 整数×1 | equipment/character/common/amulet/lgcy_neck_red.equ:65 | equipment_ability:0x8d5e2a |
| [blind resistance] | 失明异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 20 / 20 | 整数×1 | equipment/character/common/amulet/lgcy_neck_lui.equ:67 | equipment_ability:0x8d5ce6 |
| [buff motion] | 增益动作 ANI 路径；旧样例该处引号畸形，原文保留 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 27 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:131 | equipment:0x8dd437 |
| [buff] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 37 / 33 | 反引号×1 | equipment/character/common/jacket/cloth/n_sht_himanstella.equ:63 | equipment_ability:0x8d4ab3 |
| [burn resistance] | 灼伤异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 13 / 13 | 整数×1 | equipment/character/common/amulet/loop_flame.equ:42 | equipment_ability:0x8d5dbe |
| [cash] | 样例注明现金价格；完整商城定价与交易待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 36 / 36 | 整数×1 | equipment/character/gunner/at_avatar/belt/abelt_default.equ:18 | equipment:0x8dc1cf |
| [cast speed] | 施放速度变化值；属性安装以千分单位处理 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 1931 / 1927 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:71 | equipment_ability:0x8d6154 |
| [casting] | 条件的施放参数；技能事件调度待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 102 / 96 | 整数×1 | equipment/character/common/title/bestman_maydanjin.equ:78 | equipment_ability:0x8d36eb |
| [change status on change hp] | 每行属性名和两组 HP 百分比、属性增幅百分比。低于首端点时插值，当前注册声明作用于攻速、施放速度和移速 来源：docs/pvf-script/equipment-fields.md | 8DE200、4C3F8C、5A9DE0、45A2F0、5B0D33 | 5 / 5 | 反引号×1，整数×4，反引号×1，整数×4，反引号×1，整数×4 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:56 | equipment:0x8de200 |
| [chat emoticon index] | 聊天表情编号。按零起始下标对应 EmoticonTypeTags.etc 的触发词组、动画和声音 来源：docs/pvf-script/title-effects.md；docs/pvf-script/equipment-fields.md | 8DE433、8DE449、8DE451、8BA561..8BA9FF | 158 / 158 | 整数×1 | equipment/character/common/title/radio_honorarybeliever.equ:93 | equipment:0x8de433 |
| [check damage] | 伤害检查事件 6，严格大于固定值或最大生命的百分比 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4C2570、461030 | 1 / 1 | 反引号×1，整数×1 | equipment/character/common/jacket/cloth/coat_nugolskin.equ:64 | equipment_ability:0x8d3c7a |
| [clear avatar] | 透明装扮标记；原消费者选指定槽 look 或默认外观 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 96 / 96 | 整数×1 | equipment/character/fighter/avatar/belt/awaist_cloneft.equ:16 | equipment:0x8db6ea |
| [confuse resistance] | 混乱异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 28 / 27 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_lui.equ:47 | equipment_ability:0x8d5f02 |
| [consume item] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 17 / 17 | 整数×2 | equipment/character/common/amulet/neck_terakotaproof.equ:52 | equipment_ability:0x8d41a9 |
| [control index] | 旧样例的使用所需控制指数限制；0～100，当前支持另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:106 | equipment:0x8dba6a |
| [cool time] | 副本穿入后按部位计时的冷却毫秒数，到期即可穿脱。鬼剑士武器按疾影手的等级数据修正 来源：docs/resources/item-drag.md | 8DBAB6、48795A、483F30、4F7AB0、48BEC0、77D3C0 | 11690 / 11690 | 整数×1 | equipment/character/common/amulet/brch_crcystal.equ:33 | equipment:0x8dbab6 |
| [cooltime] | 条件触发冷却参数，独立于物品 cool time；计时与结算待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 932 / 794 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:70 | equipment_ability:0x8d3654 |
| [creation rate] | 样例注明生成比例；不能当成最终掉落概率，归一化规则待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 2881 / 2881 | 整数×1 | equipment/character/common/amulet/chain_iron.equ:11 | equipment:0x8db7b5 |
| [creature experience amount rate] | 宠物经验获得量变化百分比，按 899E60(2) 读取，能力表第 6 项。频道依据参考服结算 来源：docs/pvf-script/creature-inventory.md | 8DBFFD、46A91D..46B3AF、532330 | 3 / 3 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:43 | equipment:0x8dbffd |
| [creature experience amount] | 旧样例的经验获得比例，百分比；拼写不带 rate，不能自动作为别名 来源：PVF:sample/creaturesample.equ | 原宠物 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/creaturesample.equ:28 | 本次区间无同名直接引用 |
| [creature magical attack] | 宠物魔法攻击增量，按整数读取，汇总到宠物能力表第 2 项 来源：docs/pvf-script/creature-inventory.md | 8DBF23、46A91D..46B3AF、532330 | 27 / 27 | 整数×1 | equipment/character/mage/weapon/pole/n_stick_greenbargalian.equ:75 | equipment:0x8dbf23 |
| [creature magical critical hit] | 宠物魔法暴击修正，按 899E60(1) 读取，能力表第 8 项 来源：docs/pvf-script/creature-inventory.md | 8DC06B、532862 | 9 / 9 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:47 | equipment:0x8dc06b |
| [creature minimum level] | 宠物装备要求的最低宠物等级。穿戴和切换宠物重算时与当前宠物比较 来源：docs/pvf-script/creature-inventory.md | 8DBEB9、5323E6..53242E | 53 / 53 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:18 | equipment:0x8dbeb9 |
| [creature physical attack] | 宠物物理攻击增量，按整数读取，汇总到宠物能力表第 1 项 来源：docs/pvf-script/creature-inventory.md | 8DBEEE、46A91D、532330 | 32 / 32 | 整数×1 | equipment/character/swordman/weapon/hsword/lswd_blazeblade.equ:91 | equipment:0x8dbeee |
| [creature physical critical hit] | 宠物物理暴击修正，按 899E60(1) 读取，能力表第 7 项 来源：docs/pvf-script/creature-inventory.md | 8DC034、53284A | 11 / 11 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:45 | equipment:0x8dc034 |
| [creature skill charge time rate] | 宠物普通技能蓄积时间变化百分比，按 899E60(2) 读取，能力表第 4 项 来源：docs/pvf-script/creature-inventory.md | 8DBF8F、532F50 | 8 / 8 | 整数×1 | equipment/character/mage/weapon/pole/n_stick_greenbargalian.equ:77 | equipment:0x8dbf8f |
| [creature skill consume mp rate] | 宠物技能 MP 消耗变化百分比，按 899E60(2) 读取，能力表第 3 项 来源：docs/pvf-script/creature-inventory.md | 8DBF58、53522E | 6 / 6 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:37 | equipment:0x8dbf58 |
| [creature skill over charge time rate] | 宠物终结技能蓄积时间变化百分比，按 899E60(2) 读取，能力表第 5 项 来源：docs/pvf-script/creature-inventory.md | 8DBFC6、532F84 | 4 / 4 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:41 | equipment:0x8dbfc6 |
| [creature species] | 宠物种类编号，查 creature/creature.lst。城镇公开身份查宠物装备以判定气球留高，说明窗口按种类查资料。孵化时核对蛋与 [output index] 指向的本体，出战时按种类读取 CRE 来源：docs/pvf-script/creature-inventory.md；docs/pvf-script/creature.md；docs/pvf-script/evidence/title-native.md；docs/pvf-script/item-info.md | 8DBE84..8DBEAC、58DB40、4B15D0、4B6A42 | 70 / 70 | 整数×1 | equipment/creature/amy.equ:25 | equipment:0x8dbe84 |
| [creature stuck] | 宠物攻击未命中修正，按 899E60(1) 读取，能力表第 9 项 来源：docs/pvf-script/creature-inventory.md | 8DC0A2、532828 | 4 / 4 | 整数×1 | equipment/creature/artifact_blue/artifact_blue.equ:49 | equipment:0x8dc0a2 |
| [critical hit] | 旧样例注明暴击概率增量，不能自动替换为物理/魔法暴击两项 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 2 / 2 | 浮点×1 | sample/equipmentsample-gunnerweapon.equ:98 | 本次区间无同名直接引用 |
| [curse resistance] | 诅咒异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 27 / 26 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_zeal.equ:49 | equipment_ability:0x8d5cb0 |
| [custom animation] | 相对 EQU 目录加载 ANI 列表。称号取首项，按第一帧图像尺寸在角色名上方定位 来源：docs/pvf-script/equipment-fields.md | 8DB8E1、466400、4C6E60、4B4D9C、4B52D6 | 195 / 195 | 反引号×1 | equipment/character/common/title/attain_master.equ:26 | equipment:0x8db8e1 |
| [custom wav] | 显示武器按槽选择根段或展开动画的声音表。空项和缺项回退到对应职业武器声音 来源：docs/pvf-script/equipment-fields.md；docs/pvf-script/equipment.md | 8DD95B、46A24F、4E3E70 | 4 / 4 | 反引号×2 | equipment/character/mage/avatar/belt/aweapon_redcloak.equ:70 | equipment:0x8dd95b |
| [damage motion 1] | 受击动作 1 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 309 / 299 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:99 | equipment:0x8dc6b7 |
| [damage motion 2] | 受击动作 2 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 306 / 296 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:101 | equipment:0x8dc777 |
| [dark attack] | 暗属性强化 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 6 / 6 | 整数×1 | equipment/character/common/amulet/neck_ceaveidea.equ:48 | equipment_ability:0x8d7c70 |
| [dark resistance] | 暗属性抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 124 / 122 | 整数×1 | equipment/character/common/amulet/lgcy_neck_red.equ:47 | equipment_ability:0x8d5b36 |
| [dash motion] | 前冲动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 29 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:125 | equipment:0x8dd1f7 |
| [dashattack motion] | 前冲攻击动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 29 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:127 | equipment:0x8dd2b7 |
| [deadlystrike resistance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | sample/equipmentsample-gunnerweapon.equ:71 | 本次区间无同名直接引用 |
| [deelement resistance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | sample/equipmentsample-gunnerweapon.equ:70 | 本次区间无同名直接引用 |
| [detail explain] | 详细物品说明；与简要说明共同存在时参与切换 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 541 / 541 | 文本引用×1 | equipment/character/common/amulet/n_neck_crazyivan.equ:7 | equipment:0x8db4e0 |
| [disable pvp] | 检查对战类模块和死亡之塔，禁用时条件不通过 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4613BE、441A70、43FBB0 | 3 / 3 | 整数×1 | equipment/character/common/title/beast_slayer.equ:44 | equipment_ability:0x8d3df8 |
| [disenchant] | 结束目标可解除的附加效果，判定取挂接时保存的标志 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46D18B、45FBB0、4712D0 | 6 / 6 | 整数×1 | equipment/character/fighter/weapon/tonfa/n_tonfa_goraconcentration.equ:75 | equipment_ability:0x8d4a76 |
| [distance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 3 / 3 | 反引号×1 | equipment/character/gunner/weapon/bowgun/n_bowg_spirrazzi.equ:132 | equipment_ability:0x8d372b |
| [down motion] | 倒地动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 284 / 274 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:103 | equipment:0x8dc837 |
| [durability] | 最大耐久；装扮实例的 durability 字段另为选择项序号 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 9285 / 9285 | 整数×1 | equipment/character/common/belt/cloth/band_araclotho.equ:33 | equipment:0x8dbe4f |
| [duration] | 效果持续时间；旧样例以 30000 表示 30 秒，不能推广所有同名字段 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 854 / 750 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:78 | equipment_ability:0x8d430e |
| [element] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 16 / 16 | 反引号×1 | equipment/character/common/amulet/neck_mecataubrplate.equ:47 | equipment_ability:0x8d394f、equipment_ability:0x8d6a67 |
| [elemental property] | 攻击元素属性。启用武器伤害时，部位 9 将火、冰、暗或光加入 ATK。命中逐元素附加动画，属性强化不赋予攻击属性 来源：docs/pvf-script/equipment-fields.md；docs/pvf-script/equipment-attack.md；docs/resources/elemental-hit.md | 8D61F6、463730、477040、4FBF3A、4A0FCE | 339 / 339 | 反引号×1 | equipment/character/fighter/weapon/boxglove/bglove_hellbringer.equ:55 | equipment_ability:0x8d61f6 |
| [elemental weapon] | 给穿戴者挂接限时 CNEnchantWeapon，延迟生效后为启用武器伤害的本体 ATK 追加元素 来源：docs/pvf-script/equipment-effects.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 8D0AD0、46E979、5B7D80 及装备层着色 | 2 / 2 | 反引号×1 | equipment/character/common/title/pen_burning.equ:58 | equipment_ability:0x8d55cb |
| [epic routing] | 分配相关整数字段；已有读取，具体分配策略待证 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 55 / 55 | 整数×1 | equipment/character/fighter/avatar/coat/acoat_44843.equ:47 | equipment:0x8de3c9 |
| [equipment magical attack] | 装备魔法攻击；保留原两项参数，实例变化顺序见属性证据 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3503 / 3503 | 整数×2 | equipment/character/common/ring/assistance_seria.equ:48 | equipment_ability:0x8d58ce |
| [equipment magical defense] | 装备魔法防御；保留原两项参数及所属作用域 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2392 / 2390 | 整数×2 | equipment/character/common/amulet/brch_crcystal.equ:35 | equipment_ability:0x8d592a |
| [equipment physical attack] | 装备物理攻击；保留原两项参数，实例变化顺序见属性证据 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3514 / 3514 | 整数×2 | equipment/character/common/jacket/harmor/brplate_beginwarrior.equ:63 | equipment_ability:0x8d5816 |
| [equipment physical defense] | 装备物理防御；保留原两项参数及所属作用域 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 6118 / 6081 | 整数×2 | equipment/character/common/amulet/n_neck_gladios.equ:39 | equipment_ability:0x8d5872 |
| [equipment type] | 装备类型和价格表参数。FECB70 的 23 项表决定装备槽位，其中 [creature] 对应 19，[artifact red]、[artifact blue]、[artifact green] 对应 20、21、22 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json；docs/pvf-script/equipment-fields.md；docs/pvf-script/creature-inventory.md | 8DBADC、8DBB00..8DBB1C、FECB70、483B40 | 25186 / 25186 | 反引号×1，整数×1 | character/gunner/at_avatar/belt/105530728.equ:9 | equipment:0x8dbadc |
| [etc motion] | 代码按下标使用的附加动作列表，空字符串也占位，不能重排 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 168 / 158 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:137 | equipment:0x8dd772 |
| [event attack success] | 命中消息之前的事件 4，闪避不触发 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4FB1E2、4BBC28、461BA0 | 18 / 18 | 整数×1 | equipment/character/common/amulet/neck_screamcave.equ:56 | equipment_ability:0x8d4046 |
| [event use skill] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 20 / 6 | 反引号×1，整数×1 | equipment/character/fighter/weapon/boxglove/bglove_smokingjoe.equ:92 | equipment_ability:0x8d3f96 |
| [expand ani] | 展开动画段，四整数起始，含独立 variation、层、可选子类型/声音 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 25 / 25 | 整数×4 | equipment/character/fighter/avatar/belt/abelt_45556.equ:54 | equipment:0x8dc2a9 |
| [expand path] | 展开动画资源路径，用于构造替换层 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 25 / 25 | 反引号×1 | equipment/character/fighter/avatar/belt/abelt_45556.equ:72 | equipment:0x8dc31a |
| [expiration date] | 绝对截止日期字段；与使用期限共同参与剩余时间查询 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 11 / 11 | 整数×1 | equipment/character/common/title/challenger.equ:47 | equipment:0x8dbdd0 |
| [explain] | 直接物品说明；与简要/详细说明有独立的显示选择关系 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1426 / 1426 | 文本引用×1 | equipment/character/common/title/beast_slayer.equ:5 | equipment:0x8db46d、equipment:0x8db47e |
| [extra icon] | 额外图标路径与帧号，可重复，保留顺序；实际覆盖消费者另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 192 / 96 | 反引号×1，整数×1 | equipment/character/fighter/avatar/belt/awaist_cloneft.equ:21 | equipment:0x8db862 |
| [field image] | 落地图像路径与帧号；完整落地渲染消费者另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 11745 / 11745 | 反引号×1，整数×1 | equipment/character/common/amulet/brch_crcystal.equ:23 | equipment:0x8db8ac |
| [finish point price] | FP 价格；非零影响金币售价显示和可售性检查 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:138 | equipment:0x8dc1a9 |
| [fire attack] | 火属性强化，独立于攻击元素属性 elemental property 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 6 / 6 | 整数×1 | equipment/character/common/ring/ring_fireelemental.equ:75 | equipment_ability:0x8d7c04 |
| [fire resistance] | 火属性抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 113 / 106 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:61 | equipment_ability:0x8d5aca |
| [flavor text] | 附加叙述文本，独立于功能说明 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1434 / 1434 | 文本引用×1 | equipment/character/common/amulet/n_neck_apostlelotus.equ:5 | equipment:0x8db567 |
| [fort damage rate] | 旧样例注明破坏比例，百分比；fort 分类及消费者待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/equipmentsample.equ:241 | equipment_ability:0x8d77a6 |
| [freeze resistance] | 冰冻异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 48 / 47 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_red.equ:49 | equipment_ability:0x8d5c0e |
| [fullset basic explain] | 套装简要说明文本 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 120 / 120 | 文本引用×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:88 | equipment:0x8db5e2 |
| [fullset detail explain] | 套装详细说明文本 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 43 / 43 | 文本引用×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:90 | equipment:0x8db60b |
| [fullset explain] | 整套满足时的说明文本 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 23 / 23 | 文本引用×1 | equipment/character/fighter/avatar/coat/acoat_44848.equ:122 | equipment:0x8db5b9 |
| [getitem motion] | 拾取动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 29 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:129 | equipment:0x8dd377 |
| [grade] | 脚本等级。强化读取此值，防具精通按部位加权使用此值与强化等级整除三之和。穿戴等级另读 minimum level 来源：docs/pvf-script/mastery.md；docs/pvf-script/equipment-stats.md | 8DB65D、45A8C0、5BC2C0 | 24803 / 24803 | 整数×1 | character/gunner/at_avatar/belt/105530728.equ:2 | equipment:0x8db65d |
| [hardcoding cooltime] | 装备实例的专用冷却毫秒数，截止时刻仍在冷却内。冰波按尝试计时，霸体落雷按成功计时 来源：docs/pvf-script/equipment-fields.md | 8DE139、45A270、45A2C0、5A8886、5A99DB | 2 / 2 | 整数×1 | equipment/character/common/wrist/amlet_freezesoul.equ:46 | equipment:0x8de139 |
| [hatch item id] | 蛋孵化后生成的宠物装备编号；完整孵化生命周期未核 来源：PVF:sample/creaturesample.equ | 原宠物 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/creaturesample.equ:39 | 本次区间无同名直接引用 |
| [hide equipment] | 需隐藏的装备类型列表，消费者再以 hide layer 匹配部位中的层 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 266 / 266 | 反引号×1 | equipment/character/fighter/avatar/cap/102551560.equ:18 | equipment:0x8dbb3a |
| [hide growtype avatar] | 转职外观隐藏编号列表；实际显隐消费者另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 3 / 3 | 整数×3 | equipment/character/mage/avatar/coat/acoat_52783.equ:56 | equipment:0x8dbd39 |
| [hide layer] | 隐藏层号列表，不是隐藏所有装备中的同号层 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 266 / 266 | 整数×5 | equipment/character/fighter/avatar/cap/102551560.equ:21 | equipment:0x8dbcd7 |
| [hit recovery] | 硬直恢复字段；item aura 的原词条分发另有差异，不能只按英文统一显示 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3375 / 3374 | 整数×1 | character/gunner/at_avatar/skin/105580403.equ:22 | equipment_ability:0x8d618a |
| [hit] | 被击事件 1，使用实际碰撞源与本次扣血前的生命值 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4C1B48、462430 | 191 / 170 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:72 | equipment_ability:0x8d3aad |
| [hold resistance] | 束缚异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 9 / 9 | 整数×1 | equipment/character/common/belt/larmor/belt_ace_advent.equ:50 | equipment_ability:0x8d5f38 |
| [human damage rate] | 旧样例注明 human 类目标伤害比例，百分比；分类与叠加待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/equipmentsample.equ:240 | equipment_ability:0x8d7770 |
| [icon mark] | 图标标记路径与帧号；覆盖绘制行为另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 573 / 573 | 反引号×1，整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:25 | equipment:0x8dddc3 |
| [icon] | 图标 IMG 相对路径与帧号 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 24878 / 24878 | 反引号×1，整数×1 | character/gunner/at_avatar/belt/105530728.equ:8 | equipment:0x8db833 |
| [if] | 条件段，后接 then；既有读取未证明条件调度执行 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 1322 / 1030 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:69 | equipment_ability:0x8d35a3 |
| [ignore defense] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | sample/equipmentsample-gunnerweapon.equ:102 | equipment_ability:0x8d7741 |
| [increase critical damage] | 百分数转为一加百分比，作为本击暴击伤害倍率 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46EB4E..46EBD7、936790 | 2 / 2 | 反引号×1，整数×1 | equipment/character/gunner/weapon/musket/musk_deathbymusket.equ:95 | equipment_ability:0x8d572a |
| [increase damage] | 本击的最终百分比或固定加数，同字段按来源顺序写入 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46EADB..46EB4E、4FE374 | 15 / 15 | 反引号×1，整数×1 | equipment/character/common/amulet/neck_screamcave.equ:62 | equipment_ability:0x8d56b0 |
| [int data] | 按序保存专用整数。枪械按列覆盖射击表，−1 保留原列。派生装备按各自布局读取技能、队伍速度、召唤或预警参数 来源：docs/pvf-script/equipment-fields.md | 8DDCD5、705710、5A8670、5A89B0、5A9780、5A98C0、5A9A90 | 64 / 64 | 整数×10 | equipment/character/common/amulet/neck_crazycore.equ:48 | equipment:0x8ddcd5 |
| [inventory limit] | 负重上限变化值；说明从克换算千克 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1269 / 1269 | 整数×1 | equipment/character/common/belt/cloth/band_araclotho.equ:50 | equipment_ability:0x8d5fa4 |
| [item aura] | 光环属性名、运算符、数值、半径；有说明消费证据，队伍距离结算未完整验证 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 53 / 53 | 反引号×2，整数×2 | equipment/character/common/amulet/n_neck_goontram.equ:46 | equipment_ability:0x8d718a |
| [item group name] | 物品组名。原装备按 ItemGroupName.tbl 查编号写入 +814，NPC 喜恶查同表。已核对分组编号，未接入喜好结算 来源：docs/pvf-script/equipment-fields.md | 44E008、8DE165、8FB7DC、8FB9B8 | 11496 / 11496 | 反引号×1 | equipment/character/common/amulet/brch_crcystal.equ:9 | equipment:0x8de165 |
| [jump motion] | 跳跃动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 35 / 25 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:107 | equipment:0x8dc9b7 |
| [jump power] | 跳跃力变化值；原数值按所属作用域保存 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 432 / 432 | 整数×1 | equipment/character/common/amulet/n_neck_skyshape.equ:44 | equipment_ability:0x8d61c0 |
| [jumpattack motion] | 跳跃攻击动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 30 / 18 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:109 | equipment:0x8dca77 |
| [knockback] | 构造目标的击退状态参数并请求状态 3，第六项为 1 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46E6A6..46E882 | 4 / 4 | 整数×1 | equipment/character/fighter/weapon/gauntlet/gunt_brselion.equ:70 | equipment_ability:0x8d5520 |
| [layer variation] | 有符号层号与目录，常配 include/LAY；少数皮肤无 include，专用消费另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 30227 / 15931 | 整数×1，反引号×1，其他原子×1，反引号×1 | character/gunner/at_avatar/belt/105530728.equ:17 | equipment:0x8dc348 |
| [lift up] | 有符号整数，逐来源加到本次攻击的浮空值，与击退一起进入倒地状态参数 来源：docs/pvf-script/equipment-fields.md | 8D7669、4638F0、4C20A6 | 3 / 3 | 整数×1 | equipment/character/fighter/weapon/gauntlet/gunt_antigravity.equ:77 | equipment_ability:0x8d7669 |
| [light attack] | 光属性强化 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 9 / 9 | 整数×1 | equipment/character/common/ring/ring_lightelemental.equ:75 | equipment_ability:0x8d7ca6 |
| [light resistance] | 光属性抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 87 / 86 | 整数×1 | equipment/character/common/amulet/lgcy_neck_lui.equ:47 | equipment_ability:0x8d5b6c |
| [lightning resistance] | 感电异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 16 / 16 | 整数×1 | equipment/character/common/amulet/lgcy_neck_zeal.equ:68 | equipment_ability:0x8d5d1c |
| [magical absolute damage] | 旧样例注明魔法绝对伤害；完整战斗公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:167 | equipment_ability:0x8d5a28 |
| [magical absolute defense] | 旧样例注明魔法绝对防御，百分比；完整公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/equipmentsample.equ:169 | equipment_ability:0x8d5a94 |
| [magical attack] | 角色智力；与装备魔法攻击 equipment magical attack 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 6556 / 6483 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:63 | equipment_ability:0x8d353d |
| [magical critical hit] | 魔法暴击字段；显示与计算单位沿既有消费者 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 667 / 667 | 整数×1 | equipment/character/common/amulet/neck_hidewise.equ:62 | equipment_ability:0x8d76d5 |
| [magical damage reduce] | 旧样例注明魔法伤害修正；减算、比例与作用阶段待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:168 | equipment_ability:0x8d5a5e |
| [magical defense] | 角色精神；与装备魔法防御 equipment magical defense 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3945 / 3916 | 整数×1 | equipment/character/common/amulet/brch_crystal.equ:35 | equipment_ability:0x8d3570 |
| [medal] | 样例注明奖章价格；币种及兑换待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 39 / 39 | 整数×1 | equipment/character/fighter/weapon/boxglove/bglove_martialart.equ:41 | equipment:0x8dc1f5 |
| [minimum level] | 角色使用或穿戴要求的最低等级，独立于 grade 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 18620 / 18620 | 整数×1 | character/gunner/at_avatar/belt/105530728.equ:7 | equipment:0x8dba44 |
| [module] | 原模块名称列表，决斗场 4、地下城 3、死亡之塔 10。war room 与 warroom 拼写不同 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 8D4089、89BB00 | 51 / 28 | 反引号×1 | equipment/character/common/amulet/neck_protectsoul.equ:45 | equipment_ability:0x8d4089 |
| [monster damage rate] | 旧样例注明对无 armor category 怪物的攻击比例；本版分类和默认值待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/equipmentsample.equ:242 | equipment_ability:0x8d77dc |
| [move motion] | 移动动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 311 / 299 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:95 | equipment:0x8dc537 |
| [move speed] | 装备/STK 的角色移动速度属性，千分单位；CRE/PET 同名字段为独立结构 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 1827 / 1823 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:67 | equipment_ability:0x8d607c |
| [move wav] | 物品移动声音标签；既有装扮移动会查询声音资源，不是直接音频路径 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 24877 / 24877 | 反引号×1 | character/gunner/at_avatar/belt/105530728.equ:19 | equipment:0x8dd932 |
| [my active status] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 5 / 5 | 反引号×1 | equipment/character/common/jacket/harmor/amr_maddragon.equ:73 | equipment_ability:0x8d37bd |
| [my death] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 3 / 3 | 整数×1 | equipment/character/common/jacket/cloth/n_sht_himanstella.equ:53 | equipment_ability:0x8d3c97 |
| [my state] | 按穿戴者当前动作状态判定。attack 对应普通攻击状态 8，连续进入同号动作也分别分派装备事件 来源：docs/pvf-script/equipment-conditions.md | 8D380E、8CFF2A、4E9927、4E994D、462DB5、462DD8、462E16 | 42 / 38 | 反引号×1 | equipment/character/common/amulet/n_neck_skyshape.equ:47 | equipment_ability:0x8d380e |
| [name2] | 副名称；与主名称分开保存 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 19811 / 19811 | 文本引用×1 | equipment/character/common/amulet/brch_crcystal.equ:3 | equipment:0x8db435、equipment:0x8db446 |
| [name] | 主名称；反引号文本或 &lt;表号::键&gt; 引用，内部键不能直接当最终界面文字 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 25181 / 25181 | 文本引用×1 | character/gunner/at_avatar/belt/105530728.equ:1 | equipment:0x8db3f2、equipment:0x8db403 |
| [need material] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1083 / 1083 | 整数×2 | equipment/character/common/amulet/neck_2choro104.equ:31 | equipment:0x8dc21b |
| [output index] | 产出的 EQU 编号。宠物蛋按该项找到同种宠物本体，部分宠物本体还声明下一形态 来源：docs/pvf-script/creature.md | 8DC10E..8DC129、CreatureSync | 40 / 40 | 整数×1 | equipment/creature/belz.equ:27 | equipment:0x8dc10e |
| [overkill] | 存活目标所受预计伤害达到最大 HP 乘 0.3f，独立于死亡记分 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 461D76..461DDC | 2 / 2 | 整数×1 | equipment/character/fighter/weapon/tonfa/n_tonfa_wyvernchisel.equ:65 | equipment_ability:0x8d3db8 |
| [overturn motion] | 翻转动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 287 / 277 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:105 | equipment:0x8dc8f7 |
| [packagable] | 样例注明是否允许包裹寄送，0 不允许；本版支持和默认值待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:7 | equipment:0x8ddd93 |
| [parameter basic explain] | 参数属性段简要说明，独立于 basic explain，实际可以为空 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 256 / 112 | 反引号×1 | equipment/character/common/amulet/neck_furioussharp.equ:106 | equipment:0x8db509 |
| [part set index] | etc/equipmentpartset.etc 的部位套装表索引 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 11191 / 11191 | 整数×1 | character/gunner/at_avatar/belt/105530728.equ:20 | equipment:0x8dddf8 |
| [passive object] | 每行依次为 OBJ 编号、三轴偏移、等级、模式和 PTL 路径。独立攻击对象创建时从直接父对象复制攻击资料 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/equipment-combat.md | 46DB19..46DEED、4AA360、4FD7BA | 95 / 78 | 整数×6，反引号×1 | equipment/character/common/amulet/neck_shinesoul.equ:60 | equipment_ability:0x8d50aa |
| [physical absolute damage] | 旧样例注明物理绝对伤害；完整战斗公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:164 | equipment_ability:0x8d5986 |
| [physical absolute defense] | 旧样例注明物理绝对防御，百分比；完整公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/equipmentsample.equ:166 | equipment_ability:0x8d59f2 |
| [physical attack] | 角色力量；与装备物理攻击 equipment physical attack 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 7921 / 7841 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:59 | equipment_ability:0x8d34d7 |
| [physical critical hit] | 物理暴击字段；显示与计算单位沿既有消费者 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1440 / 1440 | 整数×1 | equipment/character/common/amulet/neck_furioussharp.equ:62 | equipment_ability:0x8d769f |
| [physical damage reduce] | 旧样例注明物理伤害修正；减算、比例与作用阶段待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:165 | equipment_ability:0x8d59bc |
| [physical defense] | 角色体力；与装备物理防御 equipment physical defense 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3018 / 2997 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:61 | equipment_ability:0x8d350a |
| [piece set ability] | 计件套装段：门槛件数后接属性；达标档按原机制累计 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 342 / 114 | 整数×1 | equipment/character/common/amulet/neck_furioussharp.equ:58 | equipment:0x8ddb50 |
| [piercing resistance] | piercing 抵抗字段；中文词条及机制须按对应消费者核验 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 8 / 8 | 整数×1 | equipment/character/common/jacket/cloth/n_robe_nhendon.equ:69 | equipment_ability:0x8d5e96 |
| [poison resistance] | 中毒异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 29 / 29 | 整数×1 | equipment/character/common/belt/cloth/belt_ct_skillfulbehemoth2.equ:46 | equipment_ability:0x8d5c44 |
| [price] | 单件价格；value 缺失时参与价值回退，不能直接当最终出售价格 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 6002 / 6001 | 整数×1 | equipment/character/common/amulet/brch_crcystal.equ:29 | equipment:0x8dc137 |
| [probability] | 效果概率参数；分母、随机时机与结算端未核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 1065 / 892 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:80 | equipment_ability:0x8d4567 |
| [push aside] | 有符号整数，逐来源加到本次攻击的水平击退值，不受武器伤害应用开关限制 来源：docs/pvf-script/equipment-fields.md | 8D7633、4638DE、BD3B00 | 12 / 12 | 整数×1 | equipment/character/fighter/weapon/tonfa/n_tonfa_hellfirepheonix.equ:97 | equipment_ability:0x8d7633 |
| [rarity] | 稀有度编号；旧样例列出 0～4，不能据此限制当前版本全部取值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 12358 / 12358 | 整数×1 | equipment/character/common/amulet/brch_crcystal.equ:11 | equipment:0x8db7db |
| [reduce duration at pvp module] | 模式 4 的全体持续时间降低百分比。全体时长修正优先 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4642CF..4645A8、46CE17..46CF01 | 71 / 64 | 整数×1 | equipment/character/common/amulet/n_neck_apostlelotus.equ:84 | equipment_ability:0x8d43ac |
| [reduce duration to human armor at pvp module] | 模式 4 对人型护甲的时长修正。首次求得的非零时长由同次分派复用 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4642CF..4645A8、46CE17..46CF01 | 86 / 84 | 整数×1 | equipment/character/common/jacket/cloth/n_sht_araclotho.equ:123 | equipment_ability:0x8d44c2 |
| [reduce probability at pvp module] | 模式 4 的全体概率降低百分比。概率共用一次抽取 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4642CF..4645A8、46CE17..46CF01 | 12 / 12 | 整数×1 | equipment/character/common/jacket/cloth/n_tunic_iseal.equ:71 | equipment_ability:0x8d4605 |
| [reduce probability to human armor at pvp module] | 模式 4 的人型护甲概率降低百分比。概率共用一次抽取 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 4642CF..4645A8、46CE17..46CF01 | 46 / 46 | 整数×1 | equipment/character/common/jacket/cloth/n_sht_araclotho.equ:127 | equipment_ability:0x8d471b |
| [reduction] | 对来源武器的耐久消耗请求，需匹配部位和当前穿戴 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46E8B1..46E979 | 8 / 8 | 反引号×1，整数×1 | equipment/character/fighter/weapon/gauntlet/gunt_extremeone.equ:78 | equipment_ability:0x8d555c |
| [repair price] | 修理费基准价；旧注释称缺失回退 value、再 price；完整修理交易另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 6392 / 6392 | 整数×1 | equipment/character/common/amulet/lgcy_brooch_epereal.equ:36 | equipment:0x8dc183 |
| [required full set for chatting emoticon] | 聊天表情整套要求。非零写入整套要求标志，此版只见于 22 件装扮 来源：docs/pvf-script/title-effects.md；docs/pvf-script/equipment-fields.md | 8DE460、8DE475、8DE47D..8DE482 | 22 / 22 | 整数×1 | equipment/character/fighter/avatar/coat/acoat_44848.equ:95 | equipment:0x8de460 |
| [required skill] | 根作用域所需技能编号，缺省或 −1 无要求。申请穿入时查本机技能生效等级，缺失或零级拒绝。物品说明按职业及生效等级标色 来源：docs/pvf-script/equipment-wear.md；docs/pvf-script/evidence/equipment-wear-exe.json | 已有普通装备本机穿戴与物品说明证据 | 319 / 319 | 整数×1 | equipment/character/fighter/weapon/boxglove/art_of_devaking.equ:26 | equipment:0x8dba90 |
| [rest motion] | 休息动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 27 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:111 | equipment:0x8dcb37 |
| [restore] | HP 或 MP、运算符、数值和总持续毫秒。按累计插值的整数差量交付 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46D851..46D9B2、5AEEC6、5AFBE0 | 38 / 27 | 反引号×2，整数×2 | equipment/character/common/jacket/cloth/n_sht_himanstella.equ:88 | equipment_ability:0x8d5353 |
| [rigidity] | 原样例注明硬直度；与 hit recovery 分开，完整战斗消费另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/equipmentsample.equ:177 | equipment_ability:0x8d7bce |
| [room list move speed rate] | 城镇移动速度倍率；说明消费者乘 100，独立于战斗移动速度 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 12 / 12 | 浮点×1 | equipment/character/common/title/attain_master.equ:46 | equipment_ability:0x8d7b62 |
| [set ability] | 整套属性作用域，独立于基础属性和计件属性 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 381 / 381 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_fate.equ:60 | equipment:0x8ddbe6 |
| [set item master] | 套装主件编号，−1 表示无主件引用；供成员资格和说明查询使用，不给每个成员重复安装主件常驻能力 来源：docs/pvf-script/equipment-sets.md；docs/pvf-script/evidence/equipment-sets-exe.json | 已有普通套装实例、常驻属性及技能资料消费证据；条件和对象机制另核 | 1548 / 1548 | 整数×1 | equipment/character/common/belt/cloth/band_araclotho.equ:56 | equipment:0x8ddcac |
| [set item] | 套装成员编号列表；实例计件要求真实编号、成员资格和耐久。没有键零时从承担实例的部位向后匹配，不能用说明窗口总件数替代 来源：docs/pvf-script/equipment-sets.md；docs/pvf-script/evidence/equipment-sets-exe.json | 已有普通套装实例、常驻属性及技能资料消费证据；条件和对象机制另核 | 426 / 426 | 整数×5 | equipment/character/common/amulet/lgcy_bneck_fate.equ:55 | equipment:0x8ddaee |
| [set name] | 套装名称文本或引用 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 495 / 495 | 文本引用×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:53 | equipment:0x8db634 |
| [sit motion] | 坐下动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 288 / 276 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:97 | equipment:0x8dc5f7 |
| [skill data up] | 七项记录为职业、技能编号、模式、资料来源、下标、运算符及数值；查询时按23部位依次消费本件与附加资料，不覆盖SKL注册表。静态、等级和消耗物品保留下标，其余来源使用零；套装查询门独立于常驻属性生效标志 来源：docs/pvf-script/equipment-sets.md；docs/pvf-script/evidence/equipment-sets-exe.json | 已有普通套装实例、常驻属性及技能资料消费证据；条件和对象机制另核 | 4985 / 4838 | 反引号×1，整数×1，反引号×2，整数×1，反引号×1，整数×1，反引号×1，整数×1，反引号×2，整数×1，反引号×1，整数×1 | equipment/character/common/amulet/n_neck_waveamp.equ:56 | equipment_ability:0x8d760d |
| [skill levelup] | 职业、技能编号和等级增量。普通装备条件使用动作临时表，已学技能在穿戴等级上重算 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46EA38、4E7980、4E2F70、4E9A43 | 1602 / 1464 | 反引号×1，整数×2 | equipment/character/common/amulet/n_neck_paloman.equ:46 | equipment_ability:0x8d5623、equipment_ability:0x8d7870 |
| [skill] | 职业和技能号列表，与拥有者当前技能编号匹配 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 461A73、461A81、4E9DD1 | 10 / 5 | 反引号×1，整数×1 | equipment/character/fighter/weapon/gauntlet/gunt_horobi.equ:73 | equipment_ability:0x8d3ea2、equipment_ability:0x8d5449 |
| [sleep resistance] | 睡眠异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 10 / 10 | 整数×1 | equipment/character/common/belt/cloth/belt_ct_skillfulbehemoth1.equ:48 | equipment_ability:0x8d5d88 |
| [slow resistance] | 减速异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 21 / 21 | 整数×1 | equipment/character/common/belt/cloth/belt_ct_skillfulunderfoot1.equ:48 | equipment_ability:0x8d5bd8 |
| [special ability] | 特殊能力整数。此版 11 件称号和 147 件装扮均声明 1，并另列聊天表情编号 来源：docs/pvf-script/title-effects.md；docs/pvf-script/equipment-fields.md | 8DE407、8DE41D、8DE425 | 158 / 158 | 整数×1 | equipment/character/common/title/radio_honorarybeliever.equ:91 | equipment:0x8de407 |
| [spectrum] | 前四项各取低字节表示红绿蓝和透明度，第五项为寿命毫秒数。武器层按优先级和主体帧记录残影并线性淡出 来源：docs/pvf-script/equipment-fields.md | 8DB683、46B484、4C9B40、4C9D80、4CD0F0 | 270 / 270 | 整数×5 | equipment/character/fighter/weapon/boxglove/lgcy_eastern_nanai.equ:11 | equipment:0x8db683 |
| [stat change] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 8 / 8 | 反引号×3，整数×1 | equipment/character/common/amulet/n_neck_crazyivan.equ:53 | equipment_ability:0x8d3b5a |
| [stat] | 按目标实例临时增减属性。怪物支持装备物防、装备魔防和全部元素抗性，到期移除，装备减防不可驱散 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46D68F、46D79A、46D815、578F40 | 389 / 176 | 反引号×2，整数×1 | equipment/character/common/amulet/neck_pellosglory.equ:63 | equipment_ability:0x8d4e22 |
| [stone resistance] | 石化异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 14 / 14 | 整数×1 | equipment/character/common/amulet/n_neck_alex.equ:46 | equipment_ability:0x8d5d52 |
| [string data] | 供具体代码读取的有序字符串资料；路径/声音/类型等须追各消费者 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 27 / 27 | 反引号×1 | equipment/character/fighter/avatar/belt/abelt_45556.equ:103 | equipment:0x8ddd39 |
| [stuck resistance] | 回避字段，既有显示以千分值输入；独立于 stuck 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 787 / 787 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_fate.equ:63 | equipment_ability:0x8d5ecc |
| [stuck] | Miss 方向的命中相关字段；原显示存在方向变号规则 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2686 / 2686 | 整数×1 | equipment/character/common/amulet/lgcy_brooch_epereal.equ:75 | equipment_ability:0x8d770b |
| [stun resistance] | 眩晕异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 32 / 32 | 整数×1 | equipment/character/common/amulet/n_neck_taubone.equ:42 | equipment_ability:0x8d5c7a |
| [sub type] | 装备子类型。防具以 0 至 4 区分布、皮、轻、重、板甲并选择精通。武器按职业和子类型选择精通及 CHR 攻击、声音资料。宠物装备类型 [creature] 下，0 为本体，1 为蛋，2 为胶囊。称号另核 来源：docs/pvf-script/mastery.md；docs/pvf-script/equipment-stats.md；docs/pvf-script/creature-inventory.md | 8DBE05、4DCBD0、5BC2C0、5C13F0、InventoryHandlers.cs 1449～1504 | 11100 / 11098 | 整数×1 | equipment/character/common/belt/cloth/band_araclotho.equ:31 | equipment:0x8dbe05 |
| [summon apc] | AIC 编号、等级和同队同编号上限。使用角色域编号，按 AIC 职业、技能、装备和 AI 建立角色 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/equipment-combat.md | 8D52D4、46E154、4F8420、94524C | 2 / 2 | 整数×3 | equipment/character/common/title/invitation_drapyusblood.equ:76 | equipment_ability:0x8d52d4 |
| [summon monster] | MOB 编号、等级和同队同编号上限。等级为 -1 时取来源等级，召唤阵触发后登记独立战斗对象 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/equipment-combat.md | 8D5255、46DEED、6BE180、945597 | 56 / 49 | 整数×3 | equipment/character/common/amulet/n_neck_apostlelotus.equ:88 | equipment_ability:0x8d5255 |
| [target active status] | 查询受击目标当前的异常槽 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 461330、8D1040 | 24 / 24 | 反引号×1 | equipment/character/common/amulet/neck_ivyheartattack.equ:43 | equipment_ability:0x8d384d |
| [target death] | 本次预计伤害大于目标当前 HP 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 461DE9..461E2B | 7 / 7 | 整数×1 | equipment/character/common/shoulder/leather/n_shd_souleater.equ:55 | equipment_ability:0x8d3cd7 |
| [target type] | 在目标完整类别表中查种族 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 461832、470BD0 | 147 / 82 | 反引号×1 | equipment/character/common/amulet/neck_furioussharp.equ:79 | equipment_ability:0x8d3a6e |
| [target] | 重选自身、敌方、队友或范围内的敌方，距离取严格小于，指定敌方要求事件携带目标 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 8D0BC0、46C69B..46CD75 | 1347 / 1030 | 反引号×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:76 | equipment_ability:0x8d423d |
| [then] | 条件满足后的效果段，不能将其中属性当作常驻效果 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 1322 / 1030 | 无直接参数 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:75 | equipment_ability:0x8d412d |
| [thorn] | 按受击伤害百分比和元素集合生成即时反伤物件 来源：docs/pvf-script/equipment-conditions.md；docs/pvf-script/evidence/equipment-effects-exe.json | 原 46E489..46E6A6、D20514 | 12 / 12 | 整数×1 | equipment/character/common/amulet/neck_protectsoul.equ:65 | equipment_ability:0x8d54da |
| [throw motion 1-1] | 投掷动作组 1 的蓄势动作路径 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 27 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:113 | equipment:0x8dcbf7 |
| [throw motion 1-2] | 投掷动作组 1 的发射动作路径 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 27 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:115 | equipment:0x8dccb7 |
| [throw motion 2-1] | 投掷动作组 2 的蓄势动作路径 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 27 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:117 | equipment:0x8dcd77 |
| [throw motion 2-2] | 投掷动作组 2 的发射动作路径 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 27 / 17 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:119 | equipment:0x8dce37 |
| [throw motion 3-1] | 投掷动作组 3 的第 1 段路径；实际选组消费者另核 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 20 / 10 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:121 | equipment:0x8dcef7 |
| [throw motion 3-2] | 投掷动作组 3 的第 2 段路径；实际选组消费者另核 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 20 / 10 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:123 | equipment:0x8dcfb7 |
| [throw motion 4-1] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 6 / 3 | 反引号×1 | equipment/character/priest/weapon/axe/axe_temp.equ:72 | equipment:0x8dd077 |
| [throw motion 4-2] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 6 / 3 | 反引号×1 | equipment/character/priest/weapon/axe/axe_temp.equ:74 | equipment:0x8dd137 |
| [time] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 6 / 6 | 整数×2 | equipment/character/common/amulet/neck_terakotaproof.equ:47 | equipment_ability:0x8d3e38 |
| [usable job] | 允许使用/穿戴的职业列表；反引号职业名是参数 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 24897 / 24897 | 反引号×1 | character/gunner/at_avatar/belt/105530728.equ:5 | equipment:0x8db937 |
| [usable period] | 使用期限天数；客户端查询不能证明服务端起算和清理策略 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 464 / 464 | 整数×1 | equipment/character/common/title/bhero_myre.equ:31 | equipment:0x8dbd9b |
| [use skill] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 10 / 8 | 反引号×1，整数×1 | equipment/character/fighter/weapon/tonfa/n_tonfa_anatiavalkyrie.equ:67 | equipment_ability:0x8d3b39 |
| [user power war point] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | equipment/character/common/title/descendants_khazan.equ:31 | equipment:0x8de4b3 |
| [value] | 单件价值；出售时再应用倍率及装备耐久折价等规则 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 11513 / 11513 | 整数×1 | equipment/character/common/amulet/brch_crcystal.equ:31 | equipment:0x8dc15d |
| [variation] | 两个 ANI 图像变化参数；普通层、皮肤、展开动画分别写入 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 17132 / 16415 | 整数×2 | character/gunner/at_avatar/belt/105530728.equ:16 | equipment:0x8dda92 |
| [waiting motion] | 等待动作 ANI 路径 来源：docs/pvf-script/character-appearance.md；docs/pvf-script/equipment.md | 已有动作和外观声明证据 | 313 / 301 | 反引号×1 | equipment/character/gunner/avatar/coat/acoat_blbyuniform.equ:93 | equipment:0x8dc477 |
| [water attack] | 冰属性强化；保留原 water attack 拼写 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 4 / 4 | 整数×1 | equipment/character/common/ring/ring_waterelemental.equ:75 | equipment_ability:0x8d7c3a |
| [water resistance] | 冰属性抗性，保留原 water resistance 拼写 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 83 / 78 | 整数×1 | equipment/character/common/amulet/lgcy_bneck_hugh.equ:65 | equipment_ability:0x8d5b00 |
| [weight] | 单件重量。已有消费者按克换算 kg；旧样例称 10g，与消费证据冲突，不能照抄 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 11818 / 11818 | 整数×1 | equipment/character/common/amulet/brch_crcystal.equ:13 | equipment:0x8db801 |
| [y move dash speed] | 实际穿戴能力 +1C8 的单精度增量。按部位累加到 Y 轴倍率，供步行、奔跑和跳跃使用 来源：docs/pvf-script/equipment-fields.md | 8D60E8、4DC350、4CA1B5、4E9059、4CB2A6 | 1 / 1 | 浮点×1 | equipment/character/swordman/weapon/ssword/sswd_gwavewind.equ:85 | equipment_ability:0x8d60e8 |

## 反引号内的方括号字符串

以下是参数值，不能当成标签。上下文只表示最近的前置标签，不代替嵌套语法或运行时解释。

| 前置标签 | 原参数值 | 次数 / 文件 | 位置 |
| --- | --- | ---: | --- |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_ALL] | 1 / 1 | sample/equipmentsample.equ:52 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_BLEEDING] | 1 / 1 | sample/equipmentsample.equ:47 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_BLIND] | 1 / 1 | sample/equipmentsample.equ:41 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_CONFUSE] | 1 / 1 | sample/equipmentsample.equ:50 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_CURSE] | 1 / 1 | sample/equipmentsample.equ:40 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_DEADLYSTRIKE] | 1 / 1 | sample/equipmentsample.equ:46 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_DEELEMENT] | 1 / 1 | sample/equipmentsample.equ:45 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_FREEZE] | 1 / 1 | sample/equipmentsample.equ:37 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_HOLD] | 1 / 1 | sample/equipmentsample.equ:51 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_LIGHTNING] | 1 / 1 | sample/equipmentsample.equ:42 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_PIERCE] | 1 / 1 | sample/equipmentsample.equ:48 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_POISON] | 1 / 1 | sample/equipmentsample.equ:38 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_SLEEP] | 1 / 1 | sample/equipmentsample.equ:44 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_SLOW] | 1 / 1 | sample/equipmentsample.equ:36 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_STONE] | 1 / 1 | sample/equipmentsample.equ:43 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_STUCK] | 1 / 1 | sample/equipmentsample.equ:49 |
| [/avatar select ability] | [ACTIVESTATUS_TOLERANCE_STUN] | 1 / 1 | sample/equipmentsample.equ:39 |
| [/avatar select ability] | [ATTACK_SPEED] | 1 / 1 | sample/equipmentsample.equ:59 |
| [/avatar select ability] | [CAST_SPEED] | 1 / 1 | sample/equipmentsample.equ:60 |
| [/avatar select ability] | [CRITICAL] | 1 / 1 | sample/equipmentsample.equ:64 |
| [/avatar select ability] | [ELEMENT_TOLERANCE_ALL] | 1 / 1 | sample/equipmentsample.equ:34 |
| [/avatar select ability] | [ELEMENT_TOLERANCE_DARK] | 1 / 1 | sample/equipmentsample.equ:32 |
| [/avatar select ability] | [ELEMENT_TOLERANCE_FIRE] | 1 / 1 | sample/equipmentsample.equ:30 |
| [/avatar select ability] | [ELEMENT_TOLERANCE_LIGHT] | 1 / 1 | sample/equipmentsample.equ:33 |
| [/avatar select ability] | [ELEMENT_TOLERANCE_WATER] | 1 / 1 | sample/equipmentsample.equ:31 |
| [/avatar select ability] | [EQUIPMENT_MAGICAL_ATTACK] | 1 / 1 | sample/equipmentsample.equ:27 |
| [/avatar select ability] | [EQUIPMENT_MAGICAL_DEFENSE] | 1 / 1 | sample/equipmentsample.equ:28 |
| [/avatar select ability] | [EQUIPMENT_PHYSICAL_ATTACK] | 1 / 1 | sample/equipmentsample.equ:25 |
| [/avatar select ability] | [EQUIPMENT_PHYSICAL_DEFENSE] | 1 / 1 | sample/equipmentsample.equ:26 |
| [/avatar select ability] | [HIT_RECOVERY] | 1 / 1 | sample/equipmentsample.equ:61 |
| [/avatar select ability] | [HP MAX] | 1 / 1 | sample/equipmentsample.equ:18 |
| [/avatar select ability] | [HP_REGENRATE] | 1 / 1 | sample/equipmentsample.equ:55 |
| [/avatar select ability] | [INVENTORY_MAX_WEIGHT] | 1 / 1 | sample/equipmentsample.equ:54 |
| [/avatar select ability] | [JUMP_POWER] | 1 / 1 | sample/equipmentsample.equ:62 |
| [/avatar select ability] | [MAGICAL_ATTACK] | 1 / 1 | sample/equipmentsample.equ:23 |
| [/avatar select ability] | [MAGICAL_DEFENSE] | 1 / 1 | sample/equipmentsample.equ:24 |
| [/avatar select ability] | [MOVE_SPEED] | 1 / 1 | sample/equipmentsample.equ:58 |
| [/avatar select ability] | [MP MAX] | 1 / 1 | sample/equipmentsample.equ:19 |
| [/avatar select ability] | [MP_REGENRATE] | 1 / 1 | sample/equipmentsample.equ:56 |
| [/avatar select ability] | [MP_REGENRATE_PERCENT_UP] | 1 / 1 | sample/equipmentsample.equ:57 |
| [/avatar select ability] | [PHYSICAL_ATTACK] | 1 / 1 | sample/equipmentsample.equ:21 |
| [/avatar select ability] | [PHYSICAL_DEFENSE] | 1 / 1 | sample/equipmentsample.equ:22 |
| [/avatar select ability] | [SKILL_LEVEL] | 1 / 1 | sample/equipmentsample.equ:65 |
| [active status] | [curse] | 2 / 2 | sample/equipmentsample-gunnerweapon.equ:89 |
| [animation job] | [at gunner] | 720 / 720 | equipment/character/gunner/growtype/launcher.equ:27 |
| [animation job] | [gunner] | 720 / 720 | equipment/character/gunner/growtype/launcher.equ:17 |
| [attach type] | [free] | 14537 / 14537 | character/gunner/at_avatar/belt/105530728.equ:4 |
| [attach type] | [sealing] | 2383 / 2383 | equipment/character/common/amulet/lgcy_bneck_fate.equ:8 |
| [attach type] | [trade delete] | 40 / 40 | equipment/creature/amy.equ:6 |
| [attach type] | [trade] | 7936 / 7936 | equipment/character/common/amulet/loop_flame.equ:8 |
| [avatar select ability] | [ACTIVESTATUS_TOLERANCE_ALL] | 2644 / 2644 | character/gunner/at_avatar/face/105570764.equ:25 |
| [avatar select ability] | [ACTIVESTATUS_TOLERANCE_STUCK] | 1328 / 1328 | character/gunner/at_avatar/belt/105530728.equ:26 |
| [avatar select ability] | [ATTACK_SPEED] | 2695 / 2695 | character/gunner/at_avatar/face/105570764.equ:26 |
| [avatar select ability] | [CAST_SPEED] | 2992 / 2992 | character/gunner/at_avatar/cap/105550795.equ:28 |
| [avatar select ability] | [ELEMENT_TOLERANCE_DARK] | 1328 / 1328 | character/gunner/at_avatar/belt/105530728.equ:24 |
| [avatar select ability] | [ELEMENT_TOLERANCE_FIRE] | 1328 / 1328 | character/gunner/at_avatar/belt/105530728.equ:22 |
| [avatar select ability] | [ELEMENT_TOLERANCE_LIGHT] | 1328 / 1328 | character/gunner/at_avatar/belt/105530728.equ:25 |
| [avatar select ability] | [ELEMENT_TOLERANCE_WATER] | 1328 / 1328 | character/gunner/at_avatar/belt/105530728.equ:23 |
| [avatar select ability] | [EQUIPMENT_MAGICAL_DEFENSE] | 2644 / 2644 | character/gunner/at_avatar/face/105570764.equ:24 |
| [avatar select ability] | [EQUIPMENT_PHYSICAL_DEFENSE] | 1588 / 1588 | character/gunner/at_avatar/pants/105510791.equ:24 |
| [avatar select ability] | [HIT_RECOVERY] | 2644 / 2644 | character/gunner/at_avatar/face/105570764.equ:27 |
| [avatar select ability] | [HP MAX] | 1612 / 1612 | character/gunner/at_avatar/pants/105510791.equ:22 |
| [avatar select ability] | [HP_REGENRATE] | 2986 / 2986 | character/gunner/at_avatar/cap/105550795.equ:26 |
| [avatar select ability] | [INVENTORY_MAX_WEIGHT] | 1357 / 1357 | character/gunner/at_avatar/belt/105530728.equ:27 |
| [avatar select ability] | [JUMP_POWER] | 1546 / 1546 | character/gunner/at_avatar/shoes/105540774.equ:27 |
| [avatar select ability] | [MAGICAL ABSOLUTE DEFENSE] | 472 / 472 | character/gunner/at_avatar/skin/105580403.equ:20 |
| [avatar select ability] | [MAGICAL_ATTACK] | 3024 / 3024 | character/gunner/at_avatar/cap/105550795.equ:24 |
| [avatar select ability] | [MAGICAL_DEFENSE] | 2989 / 2989 | character/gunner/at_avatar/cap/105550795.equ:25 |
| [avatar select ability] | [MOVE_SPEED] | 1555 / 1555 | character/gunner/at_avatar/shoes/105540774.equ:26 |
| [avatar select ability] | [MP MAX] | 1588 / 1588 | character/gunner/at_avatar/pants/105510791.equ:23 |
| [avatar select ability] | [MP_REGENRATE] | 3004 / 3004 | character/gunner/at_avatar/cap/105550795.equ:27 |
| [avatar select ability] | [PHYSICAL ABSOLUTE DEFENSE] | 478 / 478 | character/gunner/at_avatar/skin/105580403.equ:19 |
| [avatar select ability] | [PHYSICAL_ATTACK] | 1566 / 1566 | character/gunner/at_avatar/shoes/105540774.equ:24 |
| [avatar select ability] | [PHYSICAL_DEFENSE] | 1547 / 1547 | character/gunner/at_avatar/shoes/105540774.equ:25 |
| [avatar select ability] | [SKILL_LEVEL] | 73599 / 1681 | character/gunner/at_avatar/coat/105500790.equ:25 |
| [avatar select ability] | [STUCK ON ATTACK] | 5 / 5 | equipment/character/fighter/avatar/pants/asapants_wraith.equ:72 |
| [avatar select ability] | [at gunner] | 6929 / 158 | character/gunner/at_avatar/coat/105500790.equ:25 |
| [avatar select ability] | [common] | 1617 / 324 | equipment/character/fighter/avatar/coat/acoat_blgrboxt.equ:75 |
| [avatar select ability] | [fighter] | 12920 / 342 | equipment/character/fighter/avatar/coat/102500013.equ:25 |
| [avatar select ability] | [gunner] | 12854 / 334 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/gunner/avatar/coat/104500936.equ:27 |
| [avatar select ability] | [mage] | 17474 / 294 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/mage/avatar/coat/106500797.equ:29 |
| [avatar select ability] | [priest] | 10828 / 220 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/priest/avatar/coat/108500773.equ:27 |
| [avatar select ability] | [swordman] | 10977 / 333 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/swordman/avatar/coat/101500943.equ:27 |
| [avatar type select] | [A socket] | 6012 / 3006 | character/gunner/at_avatar/cap/105550795.equ:14 |
| [avatar type select] | [B socket] | 5270 / 2635 | character/gunner/at_avatar/face/105570764.equ:14 |
| [avatar type select] | [C socket] | 6370 / 3185 | character/gunner/at_avatar/coat/105500790.equ:14 |
| [avatar type select] | [D socket] | 5716 / 2858 | character/gunner/at_avatar/belt/105530728.equ:14 |
| [avatar type select] | [S socket] | 385 / 385 | equipment/character/fighter/avatar/coat/102500674.equ:14 |
| [change status on change hp] | [attack speed] | 5 / 5 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:57 |
| [change status on change hp] | [cast speed] | 5 / 5 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:62 |
| [change status on change hp] | [move speed] | 5 / 5 | equipment/character/common/shoulder/cloth/shd_noirpera_cl.equ:67 |
| [elemental property] | [dark element] | 112 / 112 | equipment/character/fighter/weapon/boxglove/bglove_hwakeye.equ:56 |
| [elemental property] | [fire element] | 86 / 86 | equipment/character/fighter/weapon/boxglove/bglove_hellbringer.equ:56 |
| [elemental property] | [light element] | 94 / 94 | equipment/character/fighter/weapon/boxglove/lgcy_eastern_nanai.equ:65 |
| [elemental property] | [water element] | 47 / 47 | equipment/character/fighter/weapon/boxglove/saraiva.equ:60 |
| [equipment type] | [amulet] | 762 / 762 | equipment/character/common/amulet/brch_crcystal.equ:27 |
| [equipment type] | [artifact blue] | 20 / 20 | equipment/creature/artifact_blue/artifact_blue.equ:27 |
| [equipment type] | [artifact green] | 5 / 5 | equipment/creature/artifact_green/artifact_green.equ:27 |
| [equipment type] | [artifact red] | 27 / 27 | equipment/creature/artifact_red/artifact_red.equ:27 |
| [equipment type] | [breast avatar] | 1427 / 1427 | character/gunner/at_avatar/neck/105520776.equ:9 |
| [equipment type] | [coat avatar] | 1774 / 1774 | character/gunner/at_avatar/coat/105500790.equ:9 |
| [equipment type] | [coat] | 1202 / 1202 | equipment/character/common/jacket/cloth/coat_air_vatage.equ:31 |
| [equipment type] | [creature] | 72 / 72 | equipment/creature/amy.equ:21 |
| [equipment type] | [face avatar] | 1388 / 1388 | character/gunner/at_avatar/face/105570764.equ:9 |
| [equipment type] | [hair avatar] | 1669 / 1669 | character/gunner/at_avatar/hair/105560788.equ:9 |
| [equipment type] | [hat avatar] | 1668 / 1668 | character/gunner/at_avatar/cap/105550795.equ:9 |
| [equipment type] | [pants avatar] | 1719 / 1719 | character/gunner/at_avatar/pants/105510791.equ:9 |
| [equipment type] | [pants] | 1195 / 1195 | equipment/character/common/pants/cloth/dhoti_holy.equ:27 |
| [equipment type] | [ring] | 768 / 768 | equipment/character/common/ring/assistance_seria.equ:29 |
| [equipment type] | [shoes avatar] | 1650 / 1650 | character/gunner/at_avatar/shoes/105540774.equ:9 |
| [equipment type] | [shoes] | 1175 / 1175 | equipment/character/common/shoes/cloth/boot_apascetic.equ:29 |
| [equipment type] | [shoulder] | 1144 / 1144 | equipment/character/common/shoulder/cloth/amc_air_vatage.equ:31 |
| [equipment type] | [skin avatar] | 484 / 484 | character/gunner/at_avatar/skin/105580403.equ:9 |
| [equipment type] | [title name] | 203 / 203 | equipment/character/common/title/attain_master.equ:30 |
| [equipment type] | [waist avatar] | 1387 / 1387 | character/gunner/at_avatar/belt/105530728.equ:9 |
| [equipment type] | [waist] | 1112 / 1112 | equipment/character/common/belt/cloth/band_araclotho.equ:29 |
| [equipment type] | [weapon] | 3559 / 3559 | equipment/character/fighter/weapon/boxglove/art_of_devaking.equ:35 |
| [equipment type] | [wrist] | 776 / 776 | equipment/character/common/wrist/amlet_apostlelotus.equ:31 |
| [hide equipment] | [breast avatar] | 1 / 1 | equipment/character/mage/avatar/coat/106501309.equ:19 |
| [hide equipment] | [face avatar] | 2 / 2 | equipment/character/priest/avatar/coat/aavatar_death.equ:48 |
| [hide equipment] | [hair avatar] | 232 / 232 | equipment/character/fighter/avatar/cap/102551560.equ:19 |
| [hide equipment] | [hat avatar] | 1 / 1 | sample/equipmentsample.equ:120 |
| [hide equipment] | [pants avatar] | 35 / 35 | equipment/character/fighter/avatar/coat/acoat_44832.equ:45 |
| [hide equipment] | [shoes avatar] | 5 / 5 | equipment/character/mage/avatar/coat/106501309.equ:19 |
| [hide equipment] | [waist avatar] | 1 / 1 | equipment/character/mage/avatar/coat/106501309.equ:19 |
| [module] | [dead tower] | 16 / 10 | equipment/character/common/amulet/neck_protectsoul.equ:47 |
| [module] | [dungeon] | 43 / 24 | equipment/character/common/amulet/neck_protectsoul.equ:46 |
| [module] | [pvp] | 8 / 4 | equipment/character/common/title/defender_school.equ:42 |
| [module] | [warroom] | 16 / 10 | equipment/character/common/amulet/neck_protectsoul.equ:48 |
| [skill data up] | [all] | 319 / 140 | equipment/character/common/amulet/n_neck_waveamp.equ:59 |
| [skill data up] | [at gunner] | 1789 / 991 | equipment/character/common/amulet/neck_2choro225.equ:61 |
| [skill data up] | [cooltime] | 1915 / 1408 | equipment/character/common/amulet/neck_2choro1.equ:50 |
| [skill data up] | [dungeon] | 11969 / 4690 | equipment/character/common/amulet/neck_2choro1.equ:49 |
| [skill data up] | [fighter] | 2217 / 957 | equipment/character/common/amulet/neck_2choro193.equ:47 |
| [skill data up] | [gt unner] | 1 / 1 | equipment/character/gunner/weapon/hcannon/cann_2choro10.equ:58 |
| [skill data up] | [gunner] | 1804 / 993 | equipment/character/common/amulet/neck_2choro225.equ:47 |
| [skill data up] | [level] | 6886 / 2843 | equipment/character/common/amulet/n_neck_waveamp.equ:60 |
| [skill data up] | [mage] | 2954 / 1130 | equipment/character/common/amulet/neck_2choro100.equ:47 |
| [skill data up] | [mp] | 1644 / 1344 | equipment/character/common/amulet/neck_2choro1.equ:57 |
| [skill data up] | [priest] | 1173 / 579 | equipment/character/common/amulet/neck_2choro132.equ:47 |
| [skill data up] | [skill consume item] | 1 / 1 | equipment/character/partset/2choroset13.equ:72 |
| [skill data up] | [static] | 1843 / 902 | equipment/character/common/amulet/neck_2choro10.equ:50 |
| [skill data up] | [swordman] | 2351 / 1172 | equipment/character/common/amulet/n_neck_waveamp.equ:57 |
| [skill levelup] | [at gunner] | 497 / 287 | equipment/character/common/belt/leather/belt_dragonhide.equ:54 |
| [skill levelup] | [common] | 106 / 87 | equipment/character/common/jacket/cloth/coat_heavens.equ:51 |
| [skill levelup] | [fighter] | 566 / 324 | equipment/character/common/amulet/n_neck_paloman.equ:47 |
| [skill levelup] | [gunner] | 527 / 308 | equipment/character/common/belt/leather/belt_dragonhide.equ:51 |
| [skill levelup] | [mage] | 573 / 286 | equipment/character/common/amulet/neck_sixdragonball.equ:49 |
| [skill levelup] | [priest] | 505 / 259 | equipment/character/common/jacket/cloth/coat_apascetic.equ:49 |
| [skill levelup] | [swordman] | 584 / 325 | equipment/character/common/amulet/n_neck_waveamp.equ:43 |
| [usable job] | [all] | 8377 / 8377 | equipment/character/common/amulet/brch_crcystal.equ:16 |
| [usable job] | [at gunner] | 2061 / 2061 | character/gunner/at_avatar/belt/105530728.equ:6 |
| [usable job] | [fighter] | 3289 / 3289 | equipment/character/fighter/avatar/belt/102530009.equ:6 |
| [usable job] | [gunner] | 3211 / 3211 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/gunner/avatar/belt/104530687.equ:6 |
| [usable job] | [mage] | 2915 / 2915 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/mage/avatar/belt/106530662.equ:6 |
| [usable job] | [priest] | 2367 / 2367 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/priest/avatar/belt/108530753.equ:6 |
| [usable job] | [swordman] | 3398 / 3398 | equipment/character/gunner/at_avatar/belt/전직의서 eqip/equipment/character/swordman/avatar/belt/101530710.equ:6 |
