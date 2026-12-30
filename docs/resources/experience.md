# 角色经验、升级和 SP

在仓库目录运行 `cargo run -p dnf-server -- --console`。角色进入城镇后，在服务端终端输入 `exp 升级甲 1000`。第二个参数为角色名，最后一项为增加的经验量。结果中的 `gained` 为实际获得量，`experience` 为累计经验，`level` 为新等级，`sp_gained` 和 `sp` 分别是本次增加量和可用余额。`queued` 表示通知入队结果。满级没有新增量时不发包。

这是本项目的本地管理入口。玩家聊天和频道请求不能指定经验或等级。控制台通过当前角色的连接队列投递，空闲时由原收包循环消费。退回选角释放队列，选图与地下城期间拒绝控制台发放。击杀和[任务奖励](quest.md)在各自的事务中使用相同的结算函数。

## 角色经验书

城镇右键和物品快捷键共用 [INCREASE_STATUS](experience-books.md)。服务端按槽内注册物品核定面值，扣书、升级、SP 和体力同事务提交。经验书不受通关经验倍率影响。即使达到等级上限，使用仍消耗一本并回报实际增量 0。

## 服务端结算

对照用户磁盘的完整 Citris60-Server。下列源文件相对于 `src/Citris60.Server`，版本见[逐文件 SHA-256 与原地址](evidence/experience-exe.json)。参考服务端的规则与客户端原指令分开记录。

1. `Services/GameServices.cs` 读取[两张表](../pvf-script/experience.md)。`Rules/World/ExperienceAndFatigueRules.cs` 的 `CappedExperienceGain` 限制增量，`ExperienceLevel` 计算已达到的阈值数量加一，至多 60 级。满级不再增长，旧存档的高等级或多余经验不被扣除。
2. `Handlers/Core/CharacterHandlers.cs` 在选角时调用 `AddExperience(0)`。`Data/Character/CharacterStore.Experience.cs` 取原等级和累计经验所达等级的较大值。本项目在[入场事务](../../crates/server/src/player_store.rs)中完成校正。项目数据库新增的 `character_progress.sp_awarded_level` 与等级、余额一起提交。迁移时以角色现有等级为起点，之后只给出高于当前等级且超过历史已发等级的奖励。单独回退等级再选角不会重复发点。旧库迁移前如果已经发生回退，原记录没有足够信息还原此前的发点情况。
3. **本项目只在升级时整笔发放该级 SP。** 击杀、通关、任务和管理端增加经验都使用[同一结算函数](../../crates/server/src/experience.rs)。[SkillPointTable::award](../../crates/game/src/character/experience.rs) 逐级累加新达到且未发放的等级。1 级累计 999 经验时获得 0 SP，达到 1000 经验升至 2 级时一次获得 30 SP，升至 3 级累计获得 61 SP，升至 60 级累计获得 3481 SP。[转职重置](../../crates/server/src/quest/career.rs)按任务经验结算后的角色等级累计，未满一级的经验不计入 SP。普通升级保留已消费后的余额，旧存档缺少发放和消费明细，不追扣此前按比例发放的部分。参考服务端 `Rules/World/CharacterGrowthAndSkills.cs` 的 `SkillPointsAtExperience` 和 `CharacterStore.Experience.cs` 139..156 按经验比例取整后发放差额，本项目按上述升级规则执行。
4. [在线事务](../../crates/server/src/experience.rs)写入累计经验、等级、SP、升级恢复的体力，并用同一事务和原职业 CHR 生成属性详情。SP 超出 16 位或构造资料失败均回滚。服务端下发成长后的属性记录，当前 HP、MP 由客户端在安装本人详情后更新。外部直接修改等级属于资料替换，仍走原身份优先的同步流程，不产生奖励。职业 CHR 在频道内按职业首次选角解析并复用。未升级时只更新队伍快照中的累计经验，进图详情在选图提交前统一编码。

## 频道与队伍

- `Handlers/Dungeon/MonsterExperienceHandler.cs`、`Handlers/Core/CharacterHandlers.cs` 及 `Session/Town/ServerSession.Stamina.cs` 给出顺序。本人先收通知 37，升级且体力不足时恢复到 100 并发通知 4，随后刷新身份和详情。合并重复的同一份身份。`Rules/World/WorldAndPvpPackets.cs` 中 26 字节进度经 `Proto/Core/CitrisCompat.cs` 删除第二棵技能树 SP 和末尾扩展，实际发送 23 字节。本机进度、技能树余额和详情共用最新值。
- `Session/Town/TownPresence.cs::Refresh` 比较身份正文。同频道处于城镇的其他角色收到 USERINFO 子类型 0 和 USER_STATE，跨街道也接收。身份更新不生成跨区场景对象。普通经验增长不对他人发送，升级也不广播 SP、本人进度或属性详情。选图和副本角色不参加这次城镇广播。
- 客户端还会向已连接的队员发送类型 2、编号 0x0F 的可靠 NUDP 消息。接收端按发送者、对象类型和 UID 校验，在城镇将新旧等级与频道身份变化配对后显示一次提示。两路消息可以先后到达，队员退出就丢弃未配对记录。配对是本项目防止对等消息代替服务端改级的处理。自身的提示直接由 37 触发。没有加入全频道聊天公告。

## 固定客户端

`raw-exe/DNF.exe` 的 SHA-256 是 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。参见[本次反汇编](evidence/experience-exe.txt)、[既有成长虚表](evidence/character-growth-session-exe.json)和[NUDP 传输](character-session-attributes.md)。

| 地址 | 核对结果 |
| --- | --- |
| `42C484..42C5CD`、`42C708..42C94B` | 读取通知 37，以新旧累计经验差和分项构造 0xA4C7 至 0xA4CB 或 0x28B，送入类别 17。 |
| `42C950..42C9D4`、`4DF050` | 虚表 +5D8 安装本级进度、跨度、总量。新 SP 大于旧值时显示 0x28C，类别 19，调用 `4498C0` 播放 `SP_GET`，随后更新余额。 |
| `A53B29..A53C9A`、`43F720` | 普通经验条读 +0x30 和 +0x38，按 497 像素截断，在 (72, 474) 绘制 MainHUD 第 4 帧。满级仍按实际区间显示，不补满。 |
| `42C5EE..42C69D`、`40FA20`、`D1CB34` | 等级变化时以 +0x24 写两个 u16 对象标识，以 +0x20 写旧、新两个 u8 等级。+0x44 指向 `93FD00`，类型二在 `93FE8A`、`93FF00` 保留本机接收。 |
| `9425F8`、`946AF4[15]`、`944006..9441D9` | 读取六字节正文，`51CC50` 查找对象，`56E250` 查找角色。升级时由 0x1F6 和类别 31 显示角色名及等级。 |

## 升级后的属性与通知

[原指令](evidence/experience-exe.txt)与[通知跳转表、虚表及服务端文件摘要](evidence/experience-exe.json)按上面的版本复核。服务端顺序来自 Citris60-Server 的实现，客户端分支来自本地 DNF.exe。

1. 参考服务端的 `MonsterExperienceHandler.cs` 先发 37。只有新等级大于旧等级时才依次调用 `recoverStaminaOnLevelUp`、`sendUpdatedStats`。前者在体力不足时更新存档并调用 `syncStamina(false)`，发通知 4、刷新城镇身份，城镇本人也收身份。后者在城镇再发身份，然后向本人发详情和可接任务列表。副本省略发给本人的两次城镇身份。本项目城镇合并重复身份。
2. `423620 → 438438[37] → 42C484` 读取进度。`42C5D2..42C687` 比较旧、新等级，等级有变化时发送 SET_LEVEL，随后写入本机等级。仅在变高时 `42C68C..42C69D` 将 `[108C6BC]+30` 置 1。经验条和 SP 另行更新。NUDP 的 `94409A..9440AC` 在对象上通过 +368 取记录，写等级并调 +36C 重算。此处不直接给本人恢复 HP、MP。
3. `438438[4] → 4257B1` 读取一字节体力，+5F4 指向 `7A8090`。模式 1 还调用 +5EC(1)。`425816..42582C` 在体力为 100 时播放 `STAMINA_RECOVER`。项目用这条通知更新本机队伍体力和声音，升级的最终数值统一在完整详情到达后写入。体力已满时无需通知 4 也能恢复 HP、MP。普通城镇队伍两槽显示体力，房间内使用各角色的实际 HP、MP。
4. `438438[2] → 423C7C` 按子类型和对象分派。子类型 0 刷新身份和街道表现。子类型 1 的 `423DF9..423E95` 依次调用 +5E0、+5D8、+5E4、+5EC，安装身份、经验、属性记录并重算。详见[成长记录](character-growth-session.md)和[公共属性](character-common-attributes.md)。当前值读取 +240、+41C，上限读取 +244、+420，后两者从最终属性取基值和倍率。
5. 城镇模式 1 由 `445EBF..445ED0 → 449030` 的 CNRoomListModule 和 `42573B..425767` 对应。`440420` 在模式 1 返回 0，故 +5EC 收到 1。`4DE697` 调 +36C(0)，`4DE6AE..4DE765` 普通分支依次按最大 MP、HP 和百分比经 +418、+410 直接写入，重置待同步标记。此处不依赖上面的升级标记。普通完整属性记录和体力通知共用[虚弱重算](return-town.md)，其他特殊上下文仍未核验。
6. 模式 3、10 在 `440478` 都跳到 `440463`，+5EC 的参数为 0。随后 `423E9B..423EFD` 检查升级标记，仅这两个模式经 +40C(最大 HP,1,0)、+414(最大 MP,1) 请求立即同步，再清标记。其他模式有标记也会清除。`4BE060` 和 `4BEC30` 检查控制权及死亡状态，走[原 HP、MP 通知](character-regeneration.md) 0x0C 和 0x0D。城镇直接写入无需发送这两包。
7. 参考服务端最后的 `ACCEPTABLE_QUEST_LIST` 是通知 21。`BuildAcceptableQuests` 写等级、u16 数量和各 u16 任务 ID。`428E71..428F65` 读出列表、逐项调用 `5553F0` 并刷新任务界面。项目已在交付和放弃时发送 21，单独升级时 NPC 列表由共享规则读取当前等级。

## 完整属性生效时刷新当前值

[活动角色](../../crates/client/src/active_character.rs)在本机 USERINFO1 合并基础记录、装扮、徽章、套装和技能后调用 [PlayerCharacter::on_attributes_changed](../../crates/game/src/jobs/player.rs)。首次入场记下最终上限并沿用入场初始化。后续先更新公共消费者，再比较上次和本次完整属性的最终整数上限。成长通知期间先把穿戴加成合进成长记录，避免临时按裸装上限扣血。临时成长不覆盖上一次完整上限。

- 城镇中，本人存活且有控制权时，上限发生变化的项目跟随新上限。本人确实升级时两项一起恢复。保持不变的项目在普通通知时保留当前值，避免重复详情或单项变化给另一项补给。这是项目的去重选择，原城镇 +5EC(1) 的普通分支会连续写入两项。
- 副本升级仍按通知 37 的目标等级判断是否立即同步，完整详情消费标记一次。重复进度、同级身份和他人详情不会提前消费。当前控制台只在城镇发经验，副本请求用隔离活动角色验证，未跑击杀结算或副本队友升级回放。
- [天籁之音与天堂谐音](../pvf-script/priest-crusader.md#天籁之音天堂谐音与当前-hpmp)的上限附加有独立的启动、解除回调。受体以旧比例和新上限换算当前值后，与副本升级共用即时请求。普通装备变化不触发此换算。
- 原通用重算尾部 `4BFF24..4BFF8B` 仅在超限时传入原当前值，不能代替城镇详情写入。另一条 +5F0 路径 `4DA080..4DA134` 保存旧比例、调用 +5EC(0) 再换算。未发现本次城镇详情分支调用它，未把这套比例算法套用到装扮上。
- [装扮会话测试](../../tests/test_equipment.py)通过真实背包操作检查穿戴前、穿上和卸下三次状态。以最终上限为输入，隔离执行 `440420` 和 `4DE3C0`，保留原上限读取器，截取 +418 和 +410 参数。装扮测试使用普通城镇和体力 100，另有[虚弱计算测试](return-town.md)覆盖非满值。未模拟原程序完整装扮加成求值。

## 左下角切换决斗等级

* `A4C7DE…A4C82B` 在 (60,468) 创建 7×11 按钮。`A52354…A523AB` 点击后切换 +6F4，`A42450` 同步 MainHUD 的普通、悬停、按下三帧，角色模式为 30…32，决斗模式为 33…35。`443F94` 的场景分派中，场景 4 在 `44462B` 选决斗模式，回城 `444058` 复位。手动切换独立于头顶显示选项。
* `A54759…A548BD` 以 x=20、宽 37 显示角色等级，决斗模式在 y=465 各自居中显示 `56D680 / 56D6D0` 返回的等级和光效。等级编号与排名标志来自[结算通知 48](../pvf-script/pvp.md)。`A53B62…A53CE0` 按 (累计经验 − 下限) / (上限 − 下限) 裁剪 MainHUD 第 28 帧，长度 497。
* `56E170 → 8B7C00` 读取 `etc/pvp_ref.etc`，`8B7DCA / 8B7DE4` 将 `[pvp experience loss]` 两个值放在表 +14、+18。`56E390` 在等级编号达到首值 29 时改用满条叠加第 29 帧。`A5549C…A5563E` 将决斗提示底边中心固定于 (185,417)，一般用词条 192，满条用 6425、1207 加等级编号及第二个值 7000。此处只显示原提示，未实现服务器每日扣除。
* **项目指定的提示调整**　原版等级编号 0 取词条 191，固定写一胜晋级。参考服同级一对一首胜为 1000/2000，其他人数和等级会产生不同增量。10 级仍读取 191，通过[项目中文词条覆盖表](message-dialog.md#项目中文词条覆盖表)按 192 的数值格式显示实际进度。离屏测试 `test_pvp_experience.py` 及 `test_pvp.py` 覆盖真实指针点击、经验条悬停、切回、首胜及重登。

## 经验条、HP、MP 与 SP

原版 `A54F20` 通过 `BCF120`、`BCF130` 取得指针位置。下表坐标均含两端。多个范围重合时按表中顺序取第一个命中。沿用[公共文字提示](../../crates/client/src/help.rs)和 Popup.img 第 63 至 71 帧，提示不占用输入焦点。鼠标移出、窗口失焦或光标隐藏时不显示。

| 原地址 | 范围 | 显示方式 |
| --- | --- | --- |
| `A55173..A5523B` | x 12 至 80，y 407 至 475 | `EBB6CC` 的 `HP:%d/%d` 读取实时 HP 与上限。模式 1，提示左下角在 (0, 402)。 |
| `A5523C..A552F9` | x 572 至 640，y 407 至 475 | `EBB6B8` 的 `MP:%d/%d` 读取实时 MP 与上限。模式 3，提示右下角在 (640, 402)。 |
| `A552FA..A5549B` | x 72 至 569，y 469 至 482 | 普通经验模式读取 +30 和 +38，词条 190 显示当前级经验、跨度和两位小数百分比。模式 2，在指针上方 20 像素居中，未填充的部分也可悬停。 |
| `A559C7..A55AA3` | x 590 至 615，y 465 至 480 | 使用词条 194，模式 2，锚点为指针左上各 20 像素。在普通 HUD 与 MP 重叠处先显示 MP，SP 提示可在数字框下缘触发。 |

`428A6F` 和 `42C9D4` 调用 `404710` 写入同一份可用 SP，HUD 与提示读取 `10DC0D8` 对应的余额。`440526`、`A4BDC1` 和 `A4C129..A4C1EB` 选用 Base.img 和两个四位数字组。公共 `BB69F0`、`BB6AC0`、`BB6D10` 将非负数字映射到起始帧加 1 至 10，按图片宽度累加。普通帧为 26 至 35，亮帧为 73 至 82。`A5420B` 在 x=588 起的 30 像素内居中，y=467。SP 增加时 `42C98F → 40FD00` 启动 1000 毫秒计时，`A54076..A5412C` 每 200 毫秒交替，载入已有余额不触发。

项目中文词条覆盖表把 194 第二行的“获得经验值时获得”显示为“升级时获得”，原始语言文件和聊天词条 652 保持不变。未接入 `56D5E0` 条件成立时附加的成长祝福词条 42182，或独立标志 `1162890` 触发的高亮。

## 城镇升级特效

| 地址 | 核对结果 |
| --- | --- |
| `424E64..424EBA`、`56D570` | USERINFO 子类型 0 更新已存在的用户。活动值为 0 或 7、旧等级非零、新等级较大、虚拟角色存在时调用 `4B9740`。本人以入场后的等级为起点，通知 37 不提前改写这里的比较值。 |
| `4B97A6..4B9A29`、`51CC50` | 核对场景中已登记对象，取三个坐标。由 `ADE260` 和 `4A1690` 创建 LevelUp、Blast1、Blast2，虚表为 `D248F4`，+58 设为 2。三个路径见 `D254B0`、`D25458`、`D25400`。 |
| `4B9891`、`4B994A`、`4B9A03`、`51F18F..51F1FB` | 以角色为参照，依次在后、前、后插入。[城镇绘制](../../crates/client/src/town/effects.rs)按 Blast1、角色、Blast2、LevelUp 排列，使用角色在普通层的脚底坐标。 |
| `4083D0`、`521B70`、`522D96` | +4C 取得运动对象，以 +90 保存父对象、+94 至 +9C 保存相对位置。更新时取父坐标加偏移，三段动画都从角色原点开始。 |
| `4A791D`、`4A8A67..4A8B07`、`609D20`、`4A6E70` | 构造参数 1 写入 +159，更新检查动画 +168 的 0x20 结束位和附属对象，满足条件时清除 +158。+18 是普通绘制入口。实际帧、加法混合、延迟、插值从原 ANI 读取。LevelUp 首帧空白 630 毫秒，Blast2 在 1080 毫秒结束，另外两段在 1350 毫秒结束。 |

城镇只对当前已显示的角色播放。首次见面、跨区身份、同级更新和队伍 NUDP 消息都不会额外触发。原 `4B9A2A` 之后另有条件分支，本次只覆盖普通升级。未将本机 `9440F6` 附近的 +2CC 对象分支、`6B599A` 的 `LEVEL_UP` 声音移植为城镇额外效果。未覆盖副本结算、经验条临时动画或教学事件。

## 复验

在已配置本地来源的项目根目录执行下列命令。首次准备声音时用 `python tools/audio_resources.py`，从原声音包选择 `sounds/ui/spget.wav` 和 `sounds/ui/stamina_recover.wav` 到独立增量包。验证使用本项目客户端离屏回放，未启动原客户端整机联机。

```powershell
python tools/town_resources.py
python tools/experience_evidence.py D:/BaiduNetdiskDownload/60Citris/Citris60-Server --check
cargo build --locked -p dnf-client -p dnf-server -p dnf-tools
cargo build --locked -p dnf-client --example session_review_probe
python tests/test_session_review.py ActorReview -v
python tests/test_experience.py -v
python tests/test_growth_session.py -v
python tests/test_session_status.py -v
python tests/test_equipment.py EquipmentSession.test_avatar_window EquipmentSession.test_sets_and_expand -v
python tests/test_town_presence.py TownPresence.test_public_area_lifecycle -v
```
