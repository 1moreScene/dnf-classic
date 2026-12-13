# 技能快捷栏

城镇和地下城共用两排快捷栏。左键把技能拖到空格即可移动，拖到另一技能上会互换。放回原格、放到栏外或失焦时取消。服务端按角色保存位置，换位后的槽号参与[地下城加载确认](dungeon-session.md#加载确认)。施放沿用地下城中的职业动作与公共技能入口。

| 自左向右 | 槽号 | Citris 原默认键位 | 项目默认键位 |
| --- | --- | --- | --- |
| 上排 | 216 至 221 | F1 F2 F3 F4 F5 F6 | Q W E R T Y |
| 下排 | 0 至 5 | A S D F G H | A S D F G H |

上排键位按用户要求变更，保留原槽号和图形索引规则。此次仅开放栏内移动与互换。K 技能窗口、学习和移除、改键界面不在本次范围内。六职业已学但缺少施放入口的主动技能仍可显示和移动，清单见[初始技能核查](initial-skills.md)。

## 版本与原始证据

本机 Citris-60 1.1.0，PVF 50325。原始 `raw-exe/DNF.exe` SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。[地址及摘要](evidence/skill-quickslot-rea.json)记录原映像虚拟地址、区间字节摘要、REA 反编译记录号和 Citris60-Server-src-20261206 的文件摘要。区间右端不包含在摘要中。下列地址均为十六进制。

### 输入与技能实例

- `44F4EB–44F593` 连续调用 `B47D50` 写入设置 20 至 31，键盘内部编号与参考服 [DefaultKeyMap](../../references/Citris60-Server/src/Citris60.Server/Rules/World/WorldAndPvpPackets.cs) 相符。`449AC0` 通过 `B47940` 写入 `FB5A90` 和 `FB5AF0` 两组绑定，每项 16 字节。物理键沿用 [BCE900 扫描码表](../../crates/game/src/input.rs)，两排键帽和输入读取同一份 [SHORTCUT_KEYS](../../crates/game/src/skill/slots.rs)。
- `436F41` 处理游戏设置，`B2D01D` 读取 `USE EXTENDED SKILL SLOT`。参考服 DefaultGameSettings 偏移 `38` 默认开启。通知 19 末段 `428D22–428D52` 针对非空扩展槽调用 `A42F50`。项目在角色资料到达后默认显示两排，尚未接入自定义设置的读写。
- `56A810` 以管理器 `+21/+2D` 记住按住状态，`+27/+33` 记录按下沿。两排共享同帧首个新按键，普通槽优先。长按不会在冷却结束时自动再次施放。`56B360` 在技能被当前状态允许后先查普通指令，再按所在槽查快捷键。快捷栏不自行发技能或追加指令优惠。
- [玩家执行器](../../crates/game/src/jobs/player.rs)继续调用公共后跳和职业技能入口，沿用 [技能查询](../../crates/game/src/skill/input.rs)、[技能消耗](../../crates/game/src/character/skill_use.rs) 和现有技能通知接收流程。原 `4EE9E0` 使用入口与 `5613A0` 接收后的冷却仍使用角色上的同一份技能实例。移动只改引用，计时不随格子转移给另一个技能。未扩展技能命中、伤害、组队或联机结算。

### 入场与换位

1. 参考服 `Rules/World/CharacterGrowthAndSkills.cs` 第 616 行起的 ParseInitialSkills 按 CHR 初始段的声明顺序，查职业 LST 和 SKL 的 `[type]`、`[skill class]`。主动技能依次占用下排 0 至 5，其余按分类从 6、48、90、132、174 起分配，最后截止 203。缺少分类时技能号至少 170 归类 4，其余归类 0。扩展栏初始为空。[服务端](../../crates/server/src/player_store.rs)首次选择时补齐缺失的槽号，保留旧库的技能等级和已存在的位置。
2. 参考服 BuildSkillInfo 经 [CitrisCompat.cs](../../references/Citris60-Server/src/Citris60.Server/Proto/Core/CitrisCompat.cs) 第 1064 行起的 AdaptCitrisSkillInfo 转为单树。原通知表 `438438 + 4 × 19` 指向 `428A3C`。在 USERINFO 详情后发送 [SKILL_INFO](../../crates/protocol/src/skill.rs)，正文依次为 SP（u16）、数量（u8）、各项的槽号/技能号/等级（各 u8）、附加 SP 项数量（u8）和各项的编号（u8）与点数（u16）。`56AC90` 按槽装入。USERINFO 详情只提供等级，不能拿其排序覆盖槽号。
3. `A4D8E0` 在 `A4DAC0/A4DB1C` 附近查槽。`94F3A0` 建立类型 1 的捕获，在 `+19A8/+19AC/+19B0` 保存技能号、槽号和普通图标，播放 ICON_PICK。`A6C1A3–A6C1DE` 令图标中心跟随鼠标。释放经 `953579 → A45AE0`，`A45FFC–A4607F` 比较当前技能和目标槽，提交并播放 ICON_DROP，`954840` 所在流程清理捕获。场景重建只续接同一地图、同一来源技能的拖动。
4. `56AF40` 检查在途请求、技能类型和目标范围，调用 `B3CA20/B3CB00/B3DB10` 发命令 30。项目仅接受两排 12 个槽。按 [SkillHandlers.cs](../../references/Citris60-Server/src/Citris60.Server/Handlers/Items/SkillHandlers.cs) 第 197 行和 CitrisCompat 第 404、571 行的版本转换，线上正文为源槽、目标槽，成功返回 `01 目标槽 源槽`，失败返回 `00 15`。命令与同号地下城通知按帧类型分开。
5. `Data/Character/CharacterStore.Skills.cs` 第 143 行起的 MoveSkillSlot 在写事务内经临时槽 -1 交换，允许一端为空。Rust 端的 `character_skill_slots` 用角色号和技能号关联已有等级表，角色内槽号唯一。仅处理当前租约角色。命令分发表 `41FFF0 + 4 × byte[4202B8 + 29]` 指向 `4159D9`，成功分支经 `56AB70` 交换引用。客户端等成功回执再改槽，等待期间继续推进角色时钟。

### 绘制与剩余冷却时间

- `A4BD90–A4C060` 以 640 × 480 为基准，横向起点 378，间隔 30，上排纵坐标 405、下排 441，命中区域 28 × 28。上排每格绘制 ExSkillQuickSlot 第 0 帧。`A53E8F–A5406C` 从 `56AB50` 取实例，经 `563840` 判断资源后交给 `561AB0`。SKL 的普通、禁用图标对应 `+220/+224`。当前初始技能使用与施放共用的 MP 消耗查询，尚未接入其它道具和特殊状态限制。
- `4405B6`、`560DC2–561045` 对应 SkillBuyWindow 等级标签和数字。普通起始帧 60，禁用 83，标签横向偏移 9，数字右齐到 27。`4839E0` 悬停采用 ItemInventoryWindow 第 6 帧加法混合。`A42F90` 使用键盘内部编号选择 Option/ShortCut 帧。
- `561DA9–561DD5` 读取技能持续时间和 `560C40` 返回的有符号剩余毫秒，持续时间与截止时间位于 `+378/+380`。`483A20–483AEC` 对持续时间 0 不绘制，对 -1 保持全遮罩。正常冷却期间从顶部保留 `trunc(28 × 剩余 / 持续)` 像素，绘制 Base 第 84 帧，Alpha 128。到期至到期后 449 毫秒，按每 50 毫秒一帧加法绘制 CoolTimeEnd 第 0 至 8 帧。从第 450 毫秒起停止。资源对应 `484C63–484C96`、`440526` 和 `440716`。
- 该版本快捷栏的剩余时间由遮罩高度表示，右上角数字为技能等级。在上述绘制分支没有看到独立秒数文本。未实现技能说明弹窗。

## 复核

准备基础资源后，用 `python tools/skill_quickslot_resources.py` 和 `python tools/audio_resources.py` 从配置的 Citris-60 选取所需 IMG 与声音并重新封包。更新客户端和服务端后共同使用。

- `python tools/skill_quickslot_evidence.py` 复核原始代码、消息分发表及仓内参考服节选。附加 `--server <Citris60-Server 根目录>` 可核对完整参考服五个文件。
- [Python 测试](../../tests/test_skill_quickslot.py)通过临时 SQLite 和回环 TCP 检查六职业入场、换位、旧库补槽、重启与角色隔离。离屏回放检查拖动、失焦、窗口遮挡、上排逐键施放、下排技能和后跳。可用 `python -m unittest discover -s tests -p test_skill_quickslot.py -v` 运行，另需使 `tools` 位于 PYTHONPATH。
- [隔离执行](../../tests/reference_skill_quickslot.py)用 Unicorn 调用原 `56A810` 和 `483A20`，设备查询与绘图末端分别提供刺激和参数记录。独立 IMG 读取器以黑白底排除透出地下城背景的角点，对照使用、换位、到期和再施放时的实际像素。另由 [城镇整帧测试](../../tests/test_town.py) 核对默认布局。未运行原客户端和参考服做端到端对照。
