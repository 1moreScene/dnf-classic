# 六职业通用技能和副职业

本次取证使用本地 Citris-60 1.1.0 的 Script.pvf 50325 和 raw-exe/DNF.exe。EXE 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文数字地址是该文件的十六进制 VA。频道行为另以本机 Citris60-Server/src/Citris60.Server 源码为依据。该参考服不能证明原运营服务器的全部规则。

## 登记和施放

从 skill/skilllist.lst 展开六个职业的 LST，逐项比较 SKL 文件名。169 到 194、200、201 共 28 个编号。NPC 不按编号范围出售。Linus 的 [common] 行含 169、171，Seria 和 Seria_tutorial 的行含 169、170、171、175、176、177、180、186、178、188、189、183、190，Birken 的行含 200、201。169、170 复用已有后跳，172、173、174、185、187 复用防具精通。

- 4EE464..4EE5F0 在状态 0、11 从 FCD974 依次取 176、175、180。56B360 匹配指令或快捷格。虚表 +78C 经 4D12B0、4EE9E0 校验并扣费。4EEFE4 的 USE_SKILL 对应 945BA6，4FD040 的 SET_STATE 对应 942C54。技能请求的状态为 14，参数仅一个技能编号，优先级 1。接收端不再扣费。
- 4E940B..4E95AD 经 +618 取 [buff motion]。DF087C 对应 7A7D80 的 +24C0，DF304C 对应 7AA390，其中法师存在 72C270 的额外分支。先停止移动，再按 562520 的施放时间和 AD8630 的动作长度设置 +4BC 的速率来源 0、4。+57C 登记原动作长度。4BC249 每次按当前倍率换算，4BAD20 和 4C2910 处理蓝条与 EndOfCasting。复用既有角色与装备同步、读条暂停和完成通知。
- 4E9509、4E9544..4E9588 在高度加 30 处放 selfbuff_start.ani，播放 MOON_CURTAIN_LIGHT。4EE90F..4EE96A 在首段结束后换 selfbuff_loop.ani。4EDAB1 由控制端检测主体结束并请求站立。4E8976..4E89FB 仅在下一状态为 0 时调用 +7B4 成功分支，其他状态走 +7B8 取消。
- 4E7290 进入技能效果，579650、579D00 按来源移除相同效果。175 在 4E72C6..4E7417 读取等级列 0 作为期限，静态列 0 作为跳跃力，属性编号 8，图像帧 4，声音 BUFF_LEAP。176 在 4E741A..4E7590 读取等级列 0、1 作为期限与智力，属性编号 1，帧 5，声音 BUFF_INTUP。180 在 4E7593..4E76DA 读取等级列 1 作为期限，列 0 乘 0.1 作为概率百分数，帧 21。三项附加的 +5C 分类均为零，+52 均可驱散，见[逐项核查](status-audit-swordman.md)。175 的 4770B0、176 的 4F5920 安装 D20144（CNChangeStatus），180 的 4725A0 安装 D1FDAC（IRDAppendage）；死亡入口 4CA0D0 → 4CD500 调用有效附加的 +40，这两张表均为 9A00B0 空返回，死亡本身不清除它们。三项按原期限、新副本或驱散清理，换房不重置时钟。基础列表与本次房间回调证据见 [CNSuperArmor](../pvf-script/fighter-melee.md#霸体-20-与-cnsuperarmor)，未以整个原客户端世界重建的运行代替静态调用链。

## 六份技能表的实现范围

| 编号 | SKL | 已接入的入口和限制 |
| --- | --- | --- |
| 169、170 | BackStep、CancelBackStep | 沿用后跳和取消动作 |
| 171、177 | CancelThrowItem、ThrowMastery | 物品使用、投掷出手和攻击加成。实际对端收发测试取 6001，未逐个测试所有道具 |
| 172、173、174、185、187 | ArmorMasteryLight、Heavy、Plate、Leather、Cloth | 沿用穿戴和精通计算 |
| 175、176、180 | JumpPowerUp、MagicalAttackUp、SuperArmorOnCast | 共用状态 14、头顶动画、到期和取消。常驻栏只显示前两项 |
| 178、186、188、189 | PhysicalBackAttackCritical、PhysicalCriticalHitUp、MagicalCriticalHitUp、MagicalBackAttackCritical | 物理、魔法和对应的背击判定 |
| 179、181 至 184 | DisjointItem、CompoundCraft、CompoundWeaving、CompoundMachine、CompoundChemistry | 普通分解和制作请求。未查到独立主动施放流程 |
| 190 | QuickStanding | 受击恢复、保持、松开和碰撞恢复。起身后 300 毫秒霸体 |
| 191 | Enchant | 沿用个人附魔，接入 EXJ 数据 |
| 192、193 | DollMaking、Alchemy | 学习配方、选次数、确认材料、等待进度、统计成功与失败 |
| 194 | OpenDisjointShop | 开关商店、使用分解机、修理与升级 |
| 200、201 | StatusUp、ExperienceUp | 两项可由公会购买，200 进入属性计算，201 在频道击杀与通关入账时计算 |

## 图标、光效和属性

5B5FC0 → 578F40 记录图标帧。5790D0 选择最低空位置。579160 用角色 X、Y、Z 和高度加 (位置 + 1) × 30 建立坐标。579202..5793E0 逐帧调用 AD8030，将 BuffStartIcon.ani 的图像改为 BuffIcon.img 中的指定帧。另两层 BuffStartIconGlow.ani、selfbuff_end.ani 沿用自身图像，播放 BUFF_ICON_SET。579380..5793CF 三次经 51F090 入场、+8C 定位、+4C → 521B70 挂接。521B70 保存父对象和三轴差，522D96..522DFA 逐帧读取父对象 +98、+9C、+A0 加回差值，三层跟随角色。此处没有锁定屏幕 Y 的分支。

57918C 把起始位置写入附加对象的 +58。578EA0 从生效计时，578ECA 检查 +54 有图像后按以下顺序处理。

- 578ED1..578EEF 在期限非零且已过时间达到「期限减 1200 毫秒」时，只检查 +58 是否已经为 −1。仅在已释放时调用 +90 → 579400，57942C 重新占位，播放 BuffEndIcon.ani 和 BuffEndIconGlow.ani。图标淡出不提前撤销数值。
- 其余更新才会进入 578EF1..578EF9，已过时间达到 1000 毫秒时将 +58 写为 −1。因此期限不超过 2200 毫秒、次数提前耗尽或更新跳过整个释放区间时，起始位置仍被占用，不能补播渐隐。期限为零时只释放位置。
- 578F40 重挂时重启时钟并经 5790AB 再次进入起始动画。项目将主图和光晕交给对应的附加实例管理，替换时旧渐隐层随旧实例退出，其他附加保留。[原指令测试](../../tests/test_buff_icon.py) 在空场景下验证起止入口和位置写回，未验证原版对已入场图形的回收时刻。续加时不叠画旧层由项目的宽屏离屏回放验证。

5B6005..5B61A8 汇总本机 CNChangeStatus，A42BD0 在物品快捷栏上方对跳跃和智力选 status_icon.img 的 56 和 2 帧。180 经 4725A0 的普通附加对象维护，未取得它独立登记常驻栏图标的证据。

4DAAA0..4DAB05 检查附加对象和施放门，93F9D0 使用 053A8C8A 与 10000 抽样，命中置 +2DE0。4DAB25 保留类别 3，其余按霸体反应。4EF2A4..4EF3A6 的 SuperArmorEffect.ani 使用高度乘 D29A18 的浮点值，取当时朝向与位置，无 521B70 挂接。受击控制端仍单独结算伤害。各受击回调第三参数和联机随机序列尚未逐例验证。

4E6EC1..4E7240 读取 186、188、178、189 的列 0 乘 0.1，对应类别 15、16、17、18。5B0470 与伤害消费者分别保留普通、背击的物理和魔法暴击。4E6F5C..4E706A 将 200 的四列映射到类别 0、3、1、2。201 的结算见下文，客户端不自行增加经验。

## 受身蹲伏和投掷

- 4EE246..4EE303 在受击恢复阶段匹配 190，将键组保存在 +2EA0，使用 +78C 请求状态 15。4E937E..4E9406 用 +1AFC 的坐姿动作，+2F4 关闭受击框。4F1F04、4EE31C 使用 QuickStandingEffect.ani。4EE3C5 按静态列 0、等级列 0 判断最短和最长保持时间。退出恢复受击框。4E8A23..4E8ACF 以静态列 1 选择命令 0 或 2，等级列 1 决定期限。B48BA0 → 7E52C0 → B48D40 向 B490D0 登记的对象投递事件。B48B70 → B48AA0 建立到期回调 B48B20，B48E50 推进时间。
- DF087C 的 +4 为 4BE230，经 4BE380 跳转表分发。静态列 1 等于 1 时发命令 0，4BE24D 反转参数后经 +2F4 的 7A7030 写 +49D。其余情况发命令 2，4BE2DA 经 +300、+304 的 43E4C0、43E4D0 查 +49E、+4A0，4BE373 经 +2FC 的 4F8D60 设置类别 1。已为 1 时不重复设置，到期只清除仍为 1 的状态。受击判定见 4C1B7B、4BE4A3、4FB866，轮廓见 4BAF30、4BC3A0。六职业地下城和决斗场 SKL 的静态列 1 均为 0，起身后恢复受击框，获得 300 毫秒霸体。动作帧自带的受击属性独立保留。
- 4DC7D0..4DC83E 对状态 8 额外要求 +2CEC 取消标志和技能 171。58B66A..58B754 写入十个状态参数，4E8BA4、4E8BC4 分别使用准备和出手倍率。784317、6DD00A、707E66、735D85、75D898 给出职业投掷原点及出手帧。准备后被打断不会提交消耗。STK 编号 6049 的 OBJ 为零，不产生对象。
- 4E231B..4E2382 按 STK 的 OBJ、PTL 和朝向创建，4E238A..4E2456 查询 177，经 +78C 成功后 562760 读等级列 0，发送 11h。942550 的表 946AF4 第 17 项为 94427E，依次读取两个 u16 和一个有符号短整数。51CC50 定位对象，虚表 +1A8 返回 +234 攻击资料，+10 经 40FF90 加入 damage bonus。参考 677AB2 的同一 +244 消费者。对端限本席位的 18h 后跟 15h 生成的实例，校验增量并只应用一次。

## 制作、分解和公会

56EF50 从 character/expertjob.lst 取四份 EXJ。8CC2CA..8CCD83 的字段包括技能、追加组、分解表、任务、耐久及药剂。56F3B0 按经验上界取档。字段表见 [EXJ](../pvf-script/generated/types/exj.md)。179 和 181 至 184 的 SKL 不提供产物表，普通生产依现有 27、28 和 STK 中的技能条件。未证实它们另有主动入口。

- 437D81..437F09 的 219 先读放弃次数和职业号。3 携带机器等级及耐久，其余非零职业带已学列表。489A16..489A4E 的 265 传配方和槽号，9F81B1..9F81EF 的 252 传配方和次数。参考 Handlers/Items/ExpertJobHandlers.cs。学习扣一份图纸，制作按尝试次数扣材料，成功次数决定经验和产物。制作成功提交事务后，按 syncTradeInventory 和 syncExpertProgress 先同步库存，再发 USERINFO、219 和升阶时的 19。副职业任务另经通知 21 与选角任务表同步。频道在同一事务内处理，失败可回滚。9A4986、9A4BD6、9A5A66 对应空载荷的 250、254、253。参考 Rules/Items/DisjointShopAndExpertRules.cs 的 PlanExpertMachine 和 Data/Inventory/CharacterStore.Expert.cs。放弃后清除职业技能、配方、机器和 EXJ 指定的已完成任务。
- A49F10 取 CNKeyMapper 动作 64。KeyMap 默认未绑定，需先在键位设置中分配。95415F → 953C80 → 953CAC 的跳转表 953D58 将炼金术师和控偶师分派到常驻窗 20。955EEF、95B7A0 对应 CNRDUIExpertProduceWindow。A33F90..A341EC 读取 EXJ 已学项目的产品、词条 44043 或 44044 和初始位置 (78, 153)。当前客户端复用已有列表控件，点击产品后进入数量与材料确认，不需再持有图纸。
- 8CF191 起读 etc/guild.etc。9E6486、9E74E3、9E7577、9E7390 和 9E655B 分别对应 168、166、167、71、76。频道按 Handlers/Social/ServerSession.Guild.cs 和 Data/Social/CharacterStore.Guild.cs 处理建会、疲劳暂存、通关结算与等级。结算资格见 Handlers/Dungeon/SettlementHandler.cs。9B22F1..9B231A 取 GSP 与词条 7002。Rules/World/SocialAndGuildRules.cs 的 PrepareGuildSkill 使用等级和觉醒上限。频道扣会长金币和 GSP，个人 SP 不变，回应槽为 255。通知 70 同步公会资料，通知 19 的公会槽从 204 开始。

### 副职业任务与制作

- 任务索引来自四份 EXJ 指向的八份 QST。915668、91570E 查前置和冲突。915A38 读取收集目标，915AC4 读取拜访对象。915C9A、915D6C 解析奖励类型 20。986E2A..986E90 按 40003..40006 取按钮文字。555885、552811、5528F4、5529E1、552AA9 分别涉及 33 接受、34 放弃、35 触发、36 交付。416EDA..417193 分发回执，4171A9 读职业。4115A7 的选角任务槽和 55BBF1 的位映射分别保留。参考 QuestRules.cs、QuestsHandler.cs 和 RequestPackets.cs。交付事务合并材料、金钱、经验、职业、机器、技能和完成记录。
- 9F82A0 把配方与次数存到 +E8 和 +108。9F83E7、9F83F4 播放 DOLL_PRODUCTION、POTION_PRODUCTION。9F8443..9F8466 重置计时并传入 0xFA0 毫秒，窗口为 19 列 9 行。9F80EE、9F8127、9F8154 使用 popup.img 104、宽 161 的裁剪区及 105。9F81A7..9F81EA 到期发送 252，次数为一字节。数量输入复用 CNRDStackNumberSet，预览按重复材料合并后的可用数量和金币取上限，结果取回包中的成功及失败次数，读词条 44096。确认窗、数量输入与进度窗的顺序见[窗口调研](common-skill-windows.md)。

### 玩家分解商店

- 4BA7DC 构造 CNRDDisjointShop，49E0B7..49E0D6 设置位置。49E2D1 检查 +1D0，49E304..49E32C 仅在 +1D8 为空时装入 Character/expertjob/DisjointShop.ani，并交给 +FC。49E594..49E5AE 释放动画。49E803..49E867 用 Store.img 第 4 帧、透明度 0x78、横向半宽和纵向三倍图高定位招牌。49E8C4 选中时另绘第 1 帧。招牌底图和悬停光分层绘制，参见[窗口调研](common-skill-windows.md)。
- 49E4C7、49E4EF、49E506、49E523 写入标题、费用和坐标。489548、48955F、489576、489588 发送店主、装备槽和空间。9A4E2B、9A4E85 涉及进店和关闭，432967 读店主余额和耐久。9A4986、9A4BD6、9A5A66 涉及修理、升级、放弃。
- 参考 DisjointStoreHandlers、DisjointServiceHandlers、DisjointShops、DisjointShopAndExpertRules。248 开店后以 220 向同区域公告，255 进入，249 按 EXJ 产出。店主自用免手续费，跨角色分别检查余额、锁定、耐久、容量，在同一数据库事务中提交。217 更新店主，256 和 230 分别为关店请求和广播。初次接近宽限十秒，移动时横纵各容许 24。换区、离线、耐久耗尽及超额均关闭。

### 公会

- 572127、9A611C、9A6392、9A65E2、9A66D2、9E3156、A6DED2、A6E007 对应成员请求、答复、退出或开除、移交、公告、邀请、等级管理。按 ServerSession.Guild、GuildRegistry、CharacterStore.Guild 校验成员关系和权限。70 的请求响应按包类型与同号资料通知区分。150、151 读取全体成员分页。139 更新个人等级，159、160 分发邀请及结果。
- 未在该客户端找到自行按 201 增加经验的调用。结算依据为配套参考服 Session/Social/GuildSkillEffects.cs 第 8 至 56 行、Handlers/Dungeon/MonsterExperienceHandler.cs 第 78 至 98 行和 SettlementHandler.cs 第 426 至 437 行。按职业读取 201 的单列等级表。数据库当前成员等级为 0 或未学习时加成为零。击杀按个人分得的经验计算，通关按基础经验计算，使用 64 位乘法后除以 100 截断。加入总入账，不重复乘组队、频道、物品和装扮分项。另一个独立的公会成长入口按疲劳与通关资格结算。

## 复核

测试 test_common_skill_guild_settlement 在真实频道副本内对照同种同级怪物的两次击杀，临时写入和撤销公会成员及技能，再以不同等级的 201 检查通关基础经验与计入数据库的总额。副本中该测试直接写入临时库，没有经过 NPC 购买。test_guild_members 另以两条 TLS 连接核对成员操作。

使用 tools/exe_disasm.py 对以上 VA 反汇编。tools/common_skill_resources.py 只重包原 ANI、OBJ、PTL 依赖的图像和音频。tests/test_common_skills.py 独立核对六表、EXE 顺序、精简 NPK 及真实频道临时库。Rust 测试筛选 common_skill、ai_map_throw、casting_gauge。公会回环测试直接植入升级经验。另以 common_skill_guild_experience 对本地 PVF 与内存库核对消耗、入场重置、资格判定、重复结算与经验封顶，未覆盖真实队伍全程副本累积。common_skill_effects 在同一时刻逐轴改变六职业的位置，核对三层动画的屏幕锚点以及属性栏移入、常驻和到期。
