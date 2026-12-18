# 技能快捷栏

城镇和地下城共用两排快捷栏。左键把技能拖到空格即可移动，拖到另一技能上会互换。放回原格、放到栏外或失焦时取消。服务端按角色保存位置，换位后的槽号参与[地下城加载确认](dungeon-session.md#加载确认)。施放沿用地下城中的职业动作与公共技能入口。

| 自左向右 | 槽号 | Citris 原默认键位 | 项目默认键位 |
| --- | --- | --- | --- |
| 上排 | 216 至 221 | F1 F2 F3 F4 F5 F6 | Q W E R T Y |
| 下排 | 0 至 5 | A S D F G H | A S D F G H |

**右键点击有操作指令的技能可切换指令封印。** 封印后图标出现锁，仍可按该槽快捷键施放。移动技能会保留封印和冷却。再次右键解除封印。城镇和地下城均可调整。没有操作指令的技能不响应这个开关。

在地下城内，按 Z 使用职业初始 Z 技能，按住 ↓ 再按 C 后跳。技能按 SKL 的 `[command]` 施放，操作指令不依赖快捷栏位置。当前动作、MP 和冷却由角色执行器检查。

上排键位按用户要求变更，保留原槽号和图形索引规则。六职业的 18 个初始槽位均可施放，清单见[初始技能核查](initial-skills.md)。

## 技能学习与技能管理

- 955AE4..955AF5 创建 CNRDSkillBuyWindow，管理器 +80 对应左侧常驻 4。常驻 12 为 CNRDItemProductWindowEx。955B13..955B41 创建右侧常驻 5 CNRDSkillInventoryWindow，管理器 +84，构造 98CA50，虚表 EACF34。98D021..98D034 为 19×24 单元，逻辑位置 (342,80)。98D22A..98D2AC 调 B47940 取动作 10，标题用 523D，备用 336。
- 98D075..98D1DF 按职业依次从 5226、522B、522F、5233、5237、522F 取四个连续词条，再取通用 522A。页签从 (−1,17) 起，字宽超过图宽减二使用 WindowCommon 86 至 89，否则使用 82 至 85。
- 98BC20..98BCDE 槽号为 6 + 页号 × 42 + 页内序号，每页六列七行。起点 (16,45)，列距 33，行距 30，命中宽 28。98C7CB..98C8DF 在左上各减一画 57 帧，通用页最后 12 格画 SkillShop 5。56AB50 调 561AB0 查技能实例。
- 98C0A9..98C12E 检查技能分类 +70 与编号小于 200。56AF40..56B05C 检查 +68，被动技能不可移入快捷栏，204 至 215 为保留槽。命令 30 写两个槽号字节，4159D9 调 56AB70 消费回复。98CE60..98D016 的两个按钮用 523B、523C，98C595、98C5B7、98C255..98C2AD 切换模式 10、11 后调用 561DE0。98C9A0..98CA36 处理右键释放。
- 同机 Citris60-Server 的 SkillHandlers.cs SHA-256 为 1C95E8935230CDFC3835C1961709DBF9D63EABE50060CED6C78FBD921D506D39，CharacterStore.Skills.cs 为 02CB44A358FC9B5BF636B2B50D5F02F2858C6F85640F0B32E1F8662459D5EF9C。tests/test_npc.py 和 tests/test_skill_quickslot.py 验证导师与 K 窗共存、换页、拖回面板、错误分类拒绝及重登。
- 98ABC4..98AD8A 为技能学习栏创建与 K 窗口同源的职业页签。98B804..98B878 根据技能 +70 分组，98B906..98B961 当前页为空时按顺序选择第一张非空页。换页重置滚动位置，98A214..98A26B 绘制五个底格和悬停发光。98ADD6 调 953440(5,0)，已经打开的技能栏保持原状态。98A86A..98A8A5 检查公会技能所需金币，使用词条 7003。
- 98CC40..98CC97 的 NewItemInventory 第 3 至 6 帧位于 (24,263)。98C663..98C721 调 A93EA0、A928F0 与 A8AD30，传给 A928F0 的是分类 5 与物品 194 或 195。A92945..A92976 匹配可用商品 +14，Etc/NewCashShop.etc 对应货号 100166、100167。当前接入物品 194 的商城定位。test_skill_contract 验证打开、退出和保留页签。频道尚不发放 premium 权益，禁止对该商品提交订单。98C5BE..98C663 的状态检查、另一项契约、契约内两棵技能树及提交后的生命周期尚未完整验证。

## 版本与原始证据

本机 Citris-60 1.1.0，PVF 50325。原始 `raw-exe/DNF.exe` SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。[地址及摘要](evidence/skill-quickslot-rea.json)记录原映像虚拟地址、区间字节摘要、REA 反编译记录号和 Citris60-Server-src-20261206 的文件摘要。区间右端不包含在摘要中。下列地址均为十六进制。

### 输入与技能实例

- `44F4EB–44F593` 连续调用 `B47D50` 写入设置 20 至 31，键盘内部编号与参考服 [DefaultKeyMap](../../references/Citris60-Server/src/Citris60.Server/Rules/World/WorldAndPvpPackets.cs) 相符。`449AC0` 通过 `B47940` 写入 `FB5A90` 和 `FB5AF0` 两组绑定，每项 16 字节。物理键沿用 [BCE900 扫描码表](../../crates/game/src/input.rs)，两排键帽和输入读取同一份 [SHORTCUT_KEYS](../../crates/game/src/skill/slots.rs)。
- `436F41` 处理游戏设置，`B2D01D` 读取 `USE EXTENDED SKILL SLOT`。参考服 DefaultGameSettings 偏移 `38` 默认开启。通知 19 末段 `428D22–428D52` 针对非空扩展槽调用 `A42F50`。项目在角色资料到达后默认显示两排，尚未接入自定义设置的读写。
- `56A810` 以管理器 `+21/+2D` 记住按住状态，`+27/+33` 记录按下沿。两排共享同帧首个新按键，普通槽优先。长按不会在冷却结束时自动再次施放。`56B360` 在技能被当前状态允许后先查普通指令，再按所在槽查快捷键。快捷栏不自行发技能或追加指令优惠。
- [玩家执行器](../../crates/game/src/jobs/player.rs)继续调用公共后跳和职业技能入口，沿用 [技能查询](../../crates/game/src/skill/input.rs)、[技能消耗](../../crates/game/src/character/skill_use.rs) 和现有技能通知接收流程。原 `4EE9E0` 使用入口与 `5613A0` 接收后的冷却仍使用角色上的同一份技能实例。移动只改引用，计时不随格子转移给另一个技能。未扩展技能命中、伤害、组队或联机结算。

### 操作指令与指令封印

- `91E4C7` 解析 [SKL 指令](../pvf-script/skl.md)，`563D60` 初次装载时安装方向变体。正式地下城和离屏动作回放使用同一个 [CharacterInputBindings::sample](../../crates/game/src/character/input.rs)，从同一份设备快照取逻辑键和快捷键按下沿。失焦或输入被窗口截断时清除未完成的组合。公共检查器按 `B476C0/B47350` 注册并仲裁，`561800/56B360` 处理方向、指令优惠与快捷键回退。封印改变该技能的指令启用位，其它技能和公共动作仍参加仲裁。命中后继续走原职业入口、MP 消耗、冷却、动作、命中及已有控制端通知流程。
- `BCF843` 记录右键释放，`BC9C04` 把命中控件编号写到 `107F0A4`。`954CF5–954DA5` 识别释放沿，`953D70` 先分派给窗口，再调用 `A46A20`。有拖动捕获时跳过，普通、扩展槽分别用 0 和 216 起算，`56AB50` 返回技能。两排分别在 `A46B0B/A46BCC` 对 `+330` 取反后调用 `561DE0`。空指令表和相同值不产生反馈。音效来自 `561EC6–561EDF` 的 `SEAL_ON/SEAL_OFF`，图标来自 `560FB9–560FDD` 的 Base 第 156 帧，`561D19` 在冷却前绘制。另一路 `561320` 受 `+274` 限制，使用 `+338` 和独立的 `SKILL FUNCTION SEAL`，本次只实现指令封印。
- `40DD43` 使用 `./DNF.cfg` 创建 CNRDConfigFile。`424856–4248AA` 读取角色名和职业，`425471–42548A` 传给 `B2DB10`。角色段格式为 `CH %s %s %d %d`，依次取账号、方括号替换成尖括号的角色名、原名校验和职业编号。`B2DB22/B2DB29` 将宽字符数作为字节数传给 [B3C7F0](../../crates/protocol/src/nudp.rs)，校验先于替换。
- `561EFA → B2DDC0` 用技能编号 0 至 221 调 `5612A0`，将 `+330` 写入 `11643C0` 起的 222 字节。键名指针 `1076C78` 指向 `ECC304` 的 `SKILL COMMAND SEAL`。`B2A320/B2A3E0` 分别调用 WritePrivateProfileStructW 和 GetPrivateProfileStructW。原通知 19 在 `428CF8 → B2C610` 静默恢复。项目的[配置读写](../../crates/client/src/characters/config.rs)默认使用 `dnf-client/DNF.cfg`，测试用 `DNF_CONFIG_DIR` 指定独立目录。新写文件采用带 BOM 的 UTF-16LE，保留其它段和配置项。校验失败不应用该项。保存失败会输出错误，当前会话的封印仍生效。
- 参考服 `Handlers/Items/SkillHandlers.cs` 调用 MoveSkillSlot，`Handlers/Core/AccountHandlers.cs` 的 SAVE_GAME_OPTION_2 调用 SaveKeyBindings，保存账号键位。上述指令封印调用链只写客户端配置，未发现把封印加入换位命令、SKILL_INFO 或账号键位的依据。此处没有新增网络字段或接入账号改键功能。
- 本项目的多个客户端可共用一个目录。保存时先取得同目录 `DNF.cfg.lock` 的独占锁，再读取、合并当前角色段并原子替换 `DNF.cfg`。保存结束时释放锁，保留空的锁文件，避免并发保存时丢失其他角色的改动。

### 入场与换位

1. 参考服 `Rules/World/CharacterGrowthAndSkills.cs` 第 616 行起的 ParseInitialSkills 按 CHR 初始段的声明顺序，查职业 LST 和 SKL 的 `[type]`、`[skill class]`。主动技能依次占用下排 0 至 5，其余按分类从 6、48、90、132、174 起分配，最后截止 203。缺少分类时技能号至少 170 归类 4，其余归类 0。扩展栏初始为空。[服务端](../../crates/server/src/player_store.rs)首次选择时补齐缺失的槽号，保留旧库的技能等级和已存在的位置。
2. 参考服 BuildSkillInfo 经 [CitrisCompat.cs](../../references/Citris60-Server/src/Citris60.Server/Proto/Core/CitrisCompat.cs) 第 1064 行起的 AdaptCitrisSkillInfo 转为单树。原通知表 `438438 + 4 × 19` 指向 `428A3C`。在 USERINFO 详情后发送 [SKILL_INFO](../../crates/protocol/src/skill.rs)，正文依次为 SP（u16）、数量（u8）、各项的槽号/技能号/等级（各 u8）、附加 SP 项数量（u8）和各项的编号（u8）与点数（u16）。`56AC90` 按槽装入。USERINFO 详情只提供等级，不能拿其排序覆盖槽号。
3. `A4D8E0` 在 `A4DAC0/A4DB1C` 附近查槽。`94F3A0` 建立类型 1 的捕获，在 `+19A8/+19AC/+19B0` 保存技能号、槽号和普通图标，播放 ICON_PICK。`A6C1A3–A6C1DE` 令图标中心跟随鼠标。释放经 `953579 → A45AE0`，`A45FFC–A4607F` 比较当前技能和目标槽，提交并播放 ICON_DROP，`954840` 所在流程清理捕获。场景重建只续接同一地图、同一来源技能的拖动。
4. `56AF40` 检查在途请求、技能类型和目标范围，调用 `B3CA20/B3CB00/B3DB10` 发命令 30。项目仅接受两排 12 个槽。按 [SkillHandlers.cs](../../references/Citris60-Server/src/Citris60.Server/Handlers/Items/SkillHandlers.cs) 第 197 行和 CitrisCompat 第 404、571 行的版本转换，线上正文为源槽、目标槽，成功返回 `01 目标槽 源槽`，失败返回 `00 15`。命令与同号地下城通知按帧类型分开。
5. `Data/Character/CharacterStore.Skills.cs` 第 143 行起的 MoveSkillSlot 在写事务内经临时槽 -1 交换，允许一端为空。Rust 端的 `character_skill_slots` 用角色号和技能号关联已有等级表，角色内槽号唯一。仅处理当前租约角色。命令分发表 `41FFF0 + 4 × byte[4202B8 + 29]` 指向 `4159D9`，成功分支经 `56AB70` 交换引用。客户端等成功回执再改槽，等待期间继续推进角色时钟。

### 绘制与剩余冷却时间

- `A4BD90–A4C060` 以 640 × 480 为基准，横向起点 378，间隔 30，上排纵坐标 405、下排 441，命中区域 28 × 28。上排每格绘制 ExSkillQuickSlot 第 0 帧。`A53E8F–A5406C` 从 `56AB50` 取实例，经 `563840` 判断资源后交给 `561AB0`。SKL 的普通、禁用图标对应 `+220/+224`。当前初始技能使用与施放共用的 MP 消耗查询，尚未接入其它道具和特殊状态限制。
- `4405B6`、`560DC2–561045` 对应 SkillBuyWindow 等级标签和数字。普通主动起始帧 60，被动 71，生效等级比学习等级高时为 107，禁用优先取 83。标签横向偏移 9，数字右齐到 27。详见[装扮与技能等级](avatar-skill-level.md)。`4839E0` 悬停采用 ItemInventoryWindow 第 6 帧加法混合。`A42F90` 使用键盘内部编号选择 Option/ShortCut 帧。
- `561DA9–561DD5` 读取技能持续时间和 `560C40` 返回的有符号剩余毫秒，持续时间与截止时间位于 `+378/+380`。`483A20–483AEC` 对持续时间 0 不绘制，对 -1 保持全遮罩。正常冷却期间从顶部保留 `trunc(28 × 剩余 / 持续)` 像素，绘制 Base 第 84 帧，Alpha 128。到期至到期后 449 毫秒，按每 50 毫秒一帧加法绘制 CoolTimeEnd 第 0 至 8 帧。从第 450 毫秒起停止。资源对应 `484C63–484C96`、`440526` 和 `440716`。
- 该版本快捷栏的剩余时间由遮罩高度表示，右上角数字为技能等级。在上述绘制分支没有看到独立秒数文本。悬停图标打开[技能详情窗口](skill-info.md)，F6 切换简要和详细说明，F7 切换类别，R 仍施放上排第四格。

## 复核

准备基础资源后，用 `python tools/skill_quickslot_resources.py` 和 `python tools/audio_resources.py` 从配置的 Citris-60 选取所需 IMG 与声音并重新封包。更新客户端和服务端后共同使用。

新目录中拖动与封印音效合并封包。已有 `SoundPacks/quickslot_sounds_ui.npk` 若与仅含 ICON_PICK 和 ICON_DROP 的重建结果逐字节相同，则保留该包，将两项封印音效另存为 `SoundPacks/seal_sounds_ui.npk`。已有清单只有与对应的旧版清单完全一致时才能升级。`--check` 只核对现有文件。

- `python tools/skill_quickslot_evidence.py` 复核原始代码、消息分发表、配置字符串、导入项及仓内参考服节选。附加 `--server <Citris60-Server 根目录>` 可核对完整参考服六个文件。
- [指令封印回放](../../tests/test_skill_quickslot.py)覆盖右键释放、拖动与遮挡、空指令、跨排换位、客户端和服务端重启、角色隔离、封印中快捷键施放和解封后指令施放。隔离执行 `B2DB10` 至 `B2DBCE` 比对角色段参数，Windows 上另用系统 GetPrivateProfileStructW 读取 Rust 写出的封印记录。
- [Python 测试](../../tests/test_skill_quickslot.py)通过临时 SQLite 和回环 TCP 检查六职业入场、换位、旧库补槽、重启与角色隔离。离屏回放检查拖动、失焦、窗口遮挡、上排逐键施放、下排技能和后跳。可用 `python -m unittest discover -s tests -p test_skill_quickslot.py -v` 运行，另需使 `tools` 位于 PYTHONPATH。
- [隔离执行](../../tests/reference_skill_quickslot.py)用 Unicorn 调用原 `56A810` 和 `483A20`，设备查询与绘图末端分别提供刺激和参数记录。独立 IMG 读取器以黑白底排除透出地下城背景的角点，对照使用、换位、到期和再施放时的实际像素。另由 [城镇整帧测试](../../tests/test_town.py) 核对默认布局。未运行原客户端和参考服做端到端对照。
