# Citris 60 聊天框命令及作用

要直接在本项目里操作，请查[聊天框 GM 命令使用手册](../gm-commands-guide.md)。本文保留参考服和原版客户端的证据。

## Citris60-Server 的 GM 命令

下表按本机 Citris60-Server-src-20261206 的文本解析和执行分支整理。服务端要求账号开启 `gm_enabled`。可写成 `//命令`、`/gm 命令` 或 `!gm 命令`。按表中大小写输入，数字用十进制。方括号内为可选参数，唯独 `//clear [all]` 的方括号是原文。未识别的命令和单独的 `//` 会触发用法提示。下表不代表原版 EXE 一定会把相同文字交给该服务端，也不代表 Rust 项目已实现这些指令。

| 命令及别名 | 作用和限制 |
| --- | --- |
| `//level N`、`//levelto N` | 设为 1～60 级，经验移到该级起点。 |
| `//level up`、`//up`、`//level down`、`//down` | 升一级或降一级，受等级上下限约束。 |
| `//grow G`、`//job G` | 设本职业转职分支 0～4 并重建技能。grow 也接受两个参数，取末项为 G。 |
| `//career G A` | 设转职分支和觉醒阶段，重建技能。G 为 0～4，A 为 0～2，未转职不能觉醒，且须有对应的职业技能表。 |
| `//clear`、`//clear skill`、`//clear [all]`、`//reset` | 按当前转职重置技能。 |
| `//add skill ID 等级`、`//skill ID 等级` | 设本职业技能等级。执行时要求 ID 小于 200，等级取输入值与脚本上限中较小者。 |
| `//gold N`、`//coin N`、`//pvp N`、`//cera N` | 分别增加角色金币、复活币、胜点、账号点券。N 为正数。 |
| `//pvprank N` | 设段位编号 0～34，决斗经验取该段起点。 |
| `//add item ID [数量]`、`//item ID [数量]` | 发放物品，ID 大于 2，默认 1 个，受物品规则和背包容量约束。 |
| `//add avatar ID [选项] [天数]`、`//avatar ID [选项] [天数]` | 发放时装。选项默认 0，天数 1～254，省略或 0 为永久。 |
| `//quest ID [选择项]`、`//questclear ID [选择项]` | 提交任务完成请求，奖励选择项默认 0。 |
| `//fatigue [N]`、`//stamina [N]` | 设置剩余疲劳并把体力恢复到 100%。省略 N 或超过上限时回满。 |
| `//move area 城镇 区域`、`//move 城镇 区域` | 在城镇中请求传送到指定城镇和区域。 |
| `//kill monster`、`//killall`、`//allkill` | 清理当前战斗房间活动怪物，跳过尚未激活的条件怪物，最后结算 Boss。 |
| `//revive` | 地下城加载完成后免费复活本人。 |
| `//hell` | 下次进入支持深渊的地下城时强制触发一次，成功触发才清除。 |
| `//luckpoint N` | 设置额外深渊触发概率 0～100%。普通深渊已触发时不重复处理。 |
| `//upgrade success`、`//next reinforce` | 下一次符合条件的强化成功。前者还清除强制失败标志。费用照扣。 |
| `//upgrade fail` | 清除待生效的必成效果，下一次符合条件的普通强化失败。 |
| `//upgrade random` | 取消强制失败，同时清除强化、增幅、稀有合成的待生效效果。 |
| `//next amplify`、`//next rare` | 分别让下一次增幅成功、下一次时装合成产出稀有时装。 |
| `//creature exp N`、`//creature fill N` | 给已装备宠物增加经验、设置饱食度 0～100。 |
| `//creature evolution`、`//creature evo` | UpdateGmEquippedCreature 的 evolveToMax 把出战宠物升到当前形态满级，经验改为该级起点。不会更换物品。 |
| `//expert exp N` | 增加已学习的副职业经验。 |
| `//guild level up`、`//guild level down` | 所在公会升一级或降一级。 |
| `//premium blackdiamond 天数`、`//premium monarch 天数`、`//premium expert 天数` | 分别延长账号黑钻、霸王契约、达人契约，1～3650 天。 |
| `//setgm add 账号ID`、`//setgm remove 账号ID` | 授予、撤销目标账号的 GM 权限。 |

另外有 6 个普通玩家快捷命令，在 GM 鉴权之前单独处理。[客户端修改](../../references/Citris60-Server/client_mod/citris_dll/citris_clean.c#L4681)在普通发言或普通地下城队伍发言识别这些命令，使用 CHAT 发送。

| 命令 | 作用 |
| --- | --- |
| `//pl N` | 设置剩余疲劳，0 到本角色上限。 |
| `//hirokun` | 城镇空闲时领取 DNF 管理员称号，不授予 GM 权限。 |
| `//mscp` | 城镇空闲时准备已接任务，包括补齐可发放的缺少物品，显示可交数量，仍需交任务。 |
| `//style [N]`、`//tech [N]`、`//technic [N]` | 第一条锁定风格分，后两条锁定技巧分。0～70，默认 70，只作用于当前地下城，排除塔和祭坛。 |

完整源码相对 `src/Citris60.Server` 的核对范围如下。仓库的 `references` 只收录部分文件。

| 文件和行号 | SHA-256 |
| --- | --- |
| Rules/World/PvpAndGmRules.cs 124～619 | `4f3d8d791fb3f33d4ddf57abed2b448ab257d1b1fd98488a1525c6a1e927ac11` |
| Handlers/Core/SocialAndMegaphoneHandlers.cs 252～410、677～1057 | `e04fb61286b75a2594ab5b00852bf74ae7e9055424b2132bf2ac910fcf5ceb97` |
| Handlers/Core/GmHandlers.cs 46～855 | `68a4197974150e0d2336e9acc00cd7093b5803b6362362eaab84abf1974e8420` |
| Data/Character/CharacterStore.GmEffect.cs 145～355 | `b751ad56db1351e07e31673c9ded0c3243168d84bcc0419714bcdd9bac08c6b2` |

## 原版 EXE 的命令

沿用[聊天框证据](chatting.md)的 Citris 60 映像及 SHA-256。运行 `.venv/Scripts/python.exe -X utf8 tools/chatting_evidence.py` 可重新导出指令。下表给出命令比较所在的地址或编号词条。仅核对静态分支，未在线逐条执行。标为“待核”的项目只记录了操作或测试对象，实际效果未证实。

### 聊天提交直接调用的分派

A63830 先将百分号改为空格。A63B6C 调用 A5D170，A5D19C 用 EBC438 检查正文开头的 `//`，A5D1D9 将 D180D0 的半角空格交给 401AD0 分词，跳过空项。A5D297 调用 A5C130，以首词完整比较。已处理时 A5D33F 返回 1，A63B73 跳到 A64416 清理编辑框。未命中时 A5C793 返回 1，A5D2A6…A5D2BC 发送 0xBA 和原文，再返回 0 继续后续分派。没有证据表明参考服对 0xBA 和 CHAT 的支持相同。

| 名称 | 可核对的行为 |
| --- | --- |
| `//ejsvkWkd` | A5C156，词条 13002，请求 GM 模式，写 DEBUG_COMMAND 子命令 0。权限由服务端判定。 |
| `//角色卡住`、`//装备卡住` | A5C21F、A5C25C，词条 13017、13018，分别调用 4DE7C0、4E3C90 处理脱困。 |
| `//full`、`//normal`、`//window`、`//memoryprofile` | A5C299～A5C32F，命中后直接结束，未见实际切换显示模式或采样。 |
| `//monitor` | A5C2F3，翻转监测标志，显示内容待核。 |
| `//wldhrdmlans` | A5C338，依据参数个数发送请求，服务端作用待核。 |
| `//laglog` | A5C457，调用 B77290 并显示指标检查提示，未见设置模拟延迟。 |
| `//隐藏`、`//显示`、`//踢出` | A5C491、A5C4FA、A5C615，词条 7672、7671、7670，分别请求隐藏、显形、踢出玩家。参考服有子命令 12 的踢人处理，未见 21、22 的显隐处理。 |
| `//ud` | A5C563，合并后续文字送 DEBUG_COMMAND 子命令 28，服务端效果待核。 |
| `//ting`、`//netting` | A5C697、A5C6CA，通过权限检查后分别清空全局指针、发送命令 0x1B，最终结果待核。 |
| `//itemeffecttest` | A5C6FE，切换物品效果触发率 100% 和装备脚本原值。 |

4DE7C7 和 4E3C97 先检查本机角色，4DE7F7 和 4E3CC7 排除决斗场。4DE81C、4E3CEC 分别读取角色 +3010、+3018。4DE84B 要求角色状态为零，4DE84F～4DE86D 将 +2F50、+2F54 的地图起点与高度零交给虚函数 +84。4E3D60 遍历当前场景，4E3DB5 用 FB4660 的 CNRDItemObject 类型过滤，4E3DD5 按同一起点调用 +8C。4DE892 与 4E3DE8 成功后各置一，跨房和重进的复位边界仍待核。

A5C722、A5C72F 切换 108DF94。4640E4～4641BE 读取覆盖值，非 -1 时写入局部概率并跳至 464377，绕过 EQU 的概率修正。464428～4645A4 沿用触发抽取。

### A5D530 调试分派

A6283B 调用 A5D530。未确认这组和下组在当前发行版能从 A63B6C 进入。命令按反汇编中出现的顺序列出，具体区别以分支为准。

| 指令 | 分支作用 |
| --- | --- |
| `//log`、`//mempool`、`//checkframe` | log 直接返回，mempool 调用 A58A20，checkframe 有 on、off、log 三种帧检查分支。 |
| `//book`、`//mc`、`//mcmong` | book 用 end 切换 5564C0 的参数，具体效果待核。mc 设置精神控制时间，mcmong 将数值交给 4DD390，效果待核。 |
| `//soundlog`、`//memoryprofile`、`//netlog` | 音频日志、内存分析入口、UDP 统计。netlog 有 on、off、reset、report，能导出按类型、对象和时间线统计的 CSV。 |
| `//repel`、`//mid` | 请求踢人、根据角色名查询账号 ID。参考服 DEBUG_COMMAND 子命令 12、23 分别处理。 |
| `//save` | iteminfo 保存物品资料，list 导出物品、怪物、AI 角色、被动对象、技能、NPC 名称表，ai 保存 AIC。 |
| `//hell`、`//level up`、`//level down`、`//levelto`、`//pvprank`、`//grow` | 请求深渊模式、升降级、指定等级、设置决斗段位、修改转职。 |
| `//clear [all] skill` | A5E118 同时比较第二词 [all] 和第三词 skill，请求清技能。与参考服文本解析的格式有区别。 |
| `//speedup`、`//searchNpc` | 写入速度调试值、查找 NPC，速度作用范围待核。 |
| `//add skill`、`//add item`、`//add avatar`、`//move area` | 设置技能等级、添加物品、添加时装、切换城镇区域。 |
| `//creature exp`、`//creature fill`、`//creature evolution` | 宠物经验、饱食度、进化。 |
| `//disguise`、`//assault` | 前者有 npc、monster、none 伪装分支，后者有 on、off、hold、load、p2p 测试分支，具体效果待核。 |
| `//fade`、`//white`、`//super` | 淡入淡出、白屏过渡。super 在此处分支只检查权限，未见属性修改。 |
| `//enchant`、`//expert` | 附魔测试，副职业 info 信息与 exp 经验。 |
| `//power`、`//guild level` | 势力战、据点、排名、加入势力与积分操作，公会升降级。 |
| `//amplify`、`//amplifyWindow` | 增幅操作测试、增幅窗口测试。 |
| `//maingame`、`//dungeon` | 共用 hold 比较后返回，未见切换场景。 |
| `//no random`、`//sethp` | 关闭打击随机值、按最大 HP 百分比设置生命。内置说明明确写 0 会死亡。 |
| `//allkill`、`//hellindex`、`//hi`、`//drop` | A5FFF2 切换 killer mode，和参考服直接清怪有区别。hellindex 和 hi 共用深渊索引设置。drop 写入 129E0E0 并显示数值，后续效果待核。 |
| `//kill` | 清除对象，有 monster、apc、passive 分支。 |
| `//quest`、`//questclear` | 前者提示接受任务，后者进入任务清理函数 55BA60。与参考服两者都提交任务完成有区别。 |
| `//gameoption`、`//optionsetting`、`//hotkeychange`、`//ow` | 游戏选项请求、设置、快捷键变更测试，按编号开窗口。 |
| `//style`、`//technic`、`//attacked` | 设置风格、技巧、被击评分。 |
| `//upgrade` | success、fail、random 分别请求强化成功、失败、恢复概率。 |
| `//update ai`、`//set action`、`//testai`、`//testnpc` | 更新 AI、指定动作、测试 AI 和 NPC。 |
| `//avatar convert`、`//setgm`、`//warroomtime` | 时装转换、请求增删 GM 权限、设置竞争地下城时间。 |
| `//newnpcdialog` | 测试 normal、quest、tutorial 三种 NPC 对话。 |
| `//megaphone`、`//echophone`、`//gmmegaphone` | 喇叭显示测试、发送请求、GM 喇叭显示测试。显示测试可见 testID 示例。 |
| `//5minute`、`//startSnow`、`//stopSnow` | 5minute 发送命令 15，后续效果待核。后两项启动、停止雪景。 |
| `//vm`、`//vendingMachine` | vm 取三个数并发送 0xE5，vendingMachine 进入自动售货机界面分支。 |
| `//tutorialConfig`、`//makeOldEquipmentStatInfoList` | 读写教学标志并构造数据，导出旧版装备属性表 OldEquipmentStatInfoList.dat。 |
| `//pvpTimeOut`、`//DeathTowerDialog`、`//boosterTest` | 决斗超时请求、死亡之塔开始/完成/死亡对话、礼包测试请求。 |
| `//luckpoint`、`//packet`、`//cleanpad` | 请求设置深渊幸运值、测试封包、两次调用 AB4CC0 清理，清理对象待核。 |

### A64500 调试分派

| 指令 | 分支作用 |
| --- | --- |
| `//interface`、`//revive`、`//printunload`、`//land` | interface 和 printunload 匹配后进入返回分支。revive 走角色复活操作，land 切换角色动作，落地表现待核。 |
| `//testmonster`、`//tm`、`//testpassive`、`//tp` | 前两项共用 A659D7 怪物测试，后两项共用 A658D0 被动对象测试。 |
| `//tpm`、`//tpm2`、`//rp` | 前两项从鼠标坐标开始处理，rp 读取编号后对对象调用虚方法，具体效果待核。 |
| `//test winpoint effect`、`//reloadscript`、`//rs` | 测试胜点特效，后两项共用 A657D8 重载脚本分支。 |
| `//mail`、`//ting`、`//minimap`、`//compound` | 邮件样例、ting 分支、小地图和合成测试。ting 在 A5C130 另有处理。 |
| `//coke`、`//stackable`、`//lottery`、`//hanase` | coke 和 noodle 两个分支、消耗品测试、抽奖测试。hanase 调用 951100 并传入 0x6B，窗口内容待核。 |
| `//questdialog`、`//blacklist`、`//partylist`、`//guildmembername` | 任务对话、黑名单、队伍列表和公会成员名测试。 |
| `//tutorialInfo`、`//tutorialMode` | 教学内容、帧号和位置测试，以及教学模式设置。 |
| `//spBlink`、`//minimapBlink`、`//hpmpbarBlink`、`//fatigueBlink` | SP、小地图、HP/MP 条、疲劳条的闪烁测试。 |
| `//heartbeat`、`//comicCutWindow`、`//AvatarAbility`、`//GuildMessage` | 心跳开关测试、漫画窗口、时装属性设置和公会消息测试。 |
| `//powerwar`、`//damageEffectTest` | 势力战开始、成功、失败表现和伤害特效测试。 |
| `//powerUpPartyEffect`、`//setPowerUpParty` | 队伍效果和房间列表测试、队伍状态开关。 |
| `//preload` | 技能预加载 on、off、make、load、clear，涉及 etc/SkillPreload.etc。 |

## 当前 Rust 项目

[输入和权限、用法、例子及未接入项](../gm-commands-guide.md)单独维护。语法在 [chat/gm.rs](../../crates/protocol/src/chat/gm.rs)，入口在 [chat_gm.rs](../../crates/server/src/chat_gm.rs)。发行版按登录账号逐条查询 `accounts.gm_enabled`。开发频道额外从 TCP 对端核对同机调试权限。macOS 项目启动器为本次局域网服务端进程设置 `DNF_DEV_LOCAL_GM`，须与私网监听地址及来源地址相同，且没有配置端口映射。

参考服 `PvpAndGmRules.cs:621–644` 的 `GmRoomKillTargets` 排除未激活的条件怪并将领主排在最后，`GmHandlers.cs:748–799` 在清房后返回 `Current room monsters cleared.`。本项目开发服将该系统回执按击杀通知顺序发给本房各席位，用于补齐频道无法从入场名单区分的在场敌人。这是开发服的处理方式，未据此推定原版 EXE 支持同一回执。

沿用本机 `raw-exe/DNF.exe`（SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）已有证据。[箱内怪物](../pvf-script/box-monsters.md)经 `493D30 → 61EC90` 释放后才进入战斗列表。复用 `4350A6 → 51D230` 的逐对象清场及 `51D2C7 → 51D46B` 的阵营和控制权检查，按[组队战斗](party-combat.md)的 06 分配控制权。地图登记怪物由控制端提交 42，等待频道 38。动态召唤物沿用 17h 移除，不创建地图掉落。GM 强制死亡与正常领主清场分开处理，后者保留脚本 HP 拦截。

[服务端控制台](../../crates/server/src/console.rs) 的 `exp` 发经验，`enchanter`、`expert` 给离线角色设置副职业，`player`、`party`、`party-of`、`channel`、`channel-id` 按范围发送系统消息，`help` 列出用法。

开发版聊天框新增自定义 `//ping 毫秒数`。例如 `//ping 40` 只给当前进程的决斗对战入站数据报追加 40 毫秒，`//ping 0` 取消。范围 0～600，详见[实机验证扯技](../pvf-script/pvp.md#实机验证扯技)。该命令不请求服务端 GM 权限，不更改账号或角色。未支持的双斜线指令和错误参数保留在输入框中，按 Esc 取消，均不经聊天发送。
