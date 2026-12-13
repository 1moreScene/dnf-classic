# 城镇区域、门和地下城选择

## 实际入口

正式客户端和服务端已通过[首次进图的脚本、地图和协议](dungeon-entry.md)接入[单人洛兰首房](dungeon-session.md)。

按 [README](../../README.md) 准备原有的角色、房间和 HUD 资源后，在仓库根目录执行 `python tools/town_area_resources.py`。本机读取 `dnf-client/Script.pvf` 中 514 份关联脚本和登记表，从已有的 Citris-60 目录按需重打包 254 个 IMG 到 34 个 NPK。清单为 `dnf-client/town-area-resources.json`、`dnf-client/town-guide-resources.json` 和 [组队头像](party.md)所用的 `dnf-client/party-resources.json`，另校验 `worldmap.txt`、`dungeon.txt`、`town.txt`、`stackable.txt`。派生资源保存在本机，原始 NPK 不改写。其他机器需用同一版本的来源客户端重新生成。

通过原有角色服务进入赛利亚房间，向下出门，走到艾尔文防线街道中间后持续向右，经过地下城门到达洛兰选图。悬停查看说明，点击切换地下城，点击“返回城镇”或按 Esc 退出。站在原门内不会重复触发。新角色可选择洛兰，洛兰深处需要 2 级。

| 检查范围 | 当前登记或处理结果 |
| --- | --- |
| `town/town.lst` | 8 个城镇编号，50 个有独立 MAP 的区域，含公会基地、势力战。未登记的 TWN 不会自动成为城镇 |
| 地图绘制 | 39 个区域有背景动画，12 个区域使用扩展图块，14 个区域登记了被动对象 |
| `[town movable area]` | 共 130 条。92 条有反向落点，19 条指向选图，18 条为公会入口，另有一条公会返回记录缺反向门 |
| 反向落点 | 92 条中有 39 条的网络中心需要修正。计数包括通过进度检查后才可走的路径和独立区域内部的门 |
| `worldmap/worldmap.lst` | 15 张选图底图声明，58 组条件，共 57 个不同地下城。选图按角色等级和现有任务记录过滤 |

## 固定版本证据

本地清理候选 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，映像基址为 `0x00400000`。运行 `python tools/town_area_evidence.py --check` 可重算[代码区间摘要、虚表项、命令和通知分派地址及资源路径](evidence/town-area-exe.json)。区间采用左闭右开，区间结束地址不代表函数结尾。相关文件包括[已有入场指令记录](evidence/town-exe.txt)、[城镇脚本](../pvf-script/town-map-tile.md)和 [WDM 字段](../pvf-script/wdm.md)。

### 场景加载与生命周期

- `0x9203B0` 和 `0x8EE0E0` 读取 TWN 与 MAP。`0x4910B0` 建立层滚动与背景动画，`0x4911EC` 使用首帧画布宽和缩放确定周期。`0x48FC50` 与 `0x48F660/0x48F6C0` 对应分层的平铺和滚动，保留 `[below]`、`[upper]` 顺序。
- `0x491680` 与 `0x43A220` 在普通图块下接扩展行。横向步长 224，纵向从首块通行行数乘 12 再加 120 起算，扩展行步长 120。`0x48F8D0` 用横向 270 至 370、纵向 160 至 240 跟随角色，纵向滚动上限为扩展行数乘 120。
- `0x610710` 分派对象种类。`0x610580`、`0x61DB00`、`0x61DCD0` 的公会入口只显示初始关闭附件。`0x6107BA`、`0x5EF130`、`0x622030` 对应粒子生成，使用已有的 `ParticleScene` 和默认质量。按当前默认质量，部分 PTL 的生成率为零。普通外观沿用 OBJ、ACT 及初始帧 `[SUB ANI]`。不在城镇推进战斗行为。
- 切换区域时重建地图、被动对象、ANI 和门状态。携带当前角色外观与按键快照，HP/MP 保持会话时钟。地图动态对照只覆盖已有房间的参考像素及本次离屏检查，未做全版本逐帧比较。

### 门与网络

1. `0x48FDA0` 读取角色原点，按 `MAP+0x154` 中每条 24 字节的顺序调用 `0x92AD50`，左上包含、右下排除。`0xB20920` 与 `0xB1E4A0` 记住当前门，进入新矩形才分派。`0xB1E4D0` 检查目标 TWN 的通关条件，`0x493B20` 查询记录。赫顿玛尔要求地下城 2，阿法利亚要求 26。未通关时，`0xB20F28` 先调用 `0xA79610`。赫顿玛尔触发教程 19，阿法利亚按角色等级 ≤30 或 >30 触发 21 或 22。`0xA785C0` 通过窗口 107 的模式 2 显示林纳斯对话。仅未被接管的目标才走词条 `0x216`。这里只接入城镇门对话，没有扩展教程系统。
2. `0xB1F630` 调用 `0x4902D0`，目标区域先找回指来源的门，再查 `+0x174` 的公会入口。向服务端提交原始整数中心和方向 5。`8/4 → 2/2` 没有可用的反向记录，保留受限状态。`-2` 经 `0x577300`、`0xB205C0`、`0xB1EBE0` 进入公会相关分支，缺少公会状态时不开门。
3. 命令分派使用 `0x4202B8[opcode-1]` 和 `0x41FFF0` 的跳转表。`SET_USER_AREA` 为 38，正文依次为城镇 u8、区域 u8、X 和 Y 各 u16、方向 u8。`references/Citris60-Server/src/Citris60.Server/Handlers/Core/TownAndTutorialHandlers.cs` 的 `Handle_SET_USER_AREA` 使用 `00 00` 确认。项目服务端依据会话最近一次上报位置复查门、目标、准入及落点，随后发送本人通知 23 和区域列表 24。该校验没有在服务端重放运动轨迹。区域写入 `character_area`，下次选角仍走既有登录入口。
4. 通知表 `0x438438` 的 23、24 指向 `0x42914B`、`0x429427`。`0x4295AB` 调用 `0xB213C0`。虚表基址 `0xD0A8C4`，偏移 `+0xB8/+0xBC` 指向 `0x4B3B20/0x4A61A0`。`0x4296BF` 检查落点，不可通行时 `0x4296EF` 用半径 100、步长 3 搜索，`0x42982C` 记住落点门。例如返回房间的网络中心为 `(474,336)`，实际脚底修正为 `(474,333)`。

### 地下城选择

- `-1` 读取 `[dungeon gate]` 所指 WDM。`0xB1EF60` 判断无任务条件记录中的最低等级。任务记录相关分支包含 `0x553750` 和 `0x4974D0`，本次没有建立任务状态。等级不足与无可用条目分别用 `0x217` 和 `0x32E5`。
- `START_GAME` 命令 15 无正文，成功后等通知 27。`0x42991B` 经 `0x445410 → 0x444450 → 0xB24310` 进入选图。`0x429965/0x4299AF/0x429A1A/0x429A41` 支持 u32、u8、计数 u8 和若干 u16 的读取边界。参考服务端提供编号，未找到该通知的完整发送逻辑。当前服务单人成功时返回 `01` 和六字节零值通知，字段业务含义及组队广播尚未与原服务器验证。选图期间冻结位置。`0xB22660` 返回时发送无正文命令 142，分派表落入默认处理，当前服务不发同步响应。
- `0xB23F40` 建表，`0xB269D0` 参与选择，`0xB22DF0` 和 `0xB22F50` 查询常态 118×53 或选中 168×63 的区域。`0xB23190` 建立按钮，`0xB26150` 分派，`0xB23520` 更新选择。`0xB24750` 分阶段显示底图、开场图、选项和加法光层。底图与地下城图集均直接读取原帧。
- 悬停时 `0x951100` 请求编号 80 的 `CNRDDungeonInfoWindow`。`0x992D8F → 0x999130` 构造，虚表 `0xEB108C`。`0x9F5DD0` 创建文字和数字，`0x9F5E90` 计算推荐范围和正文，`0x9F5C30` 决定上下翻转和贴边，`0x9F5CC0` 绘制，`0x9F5C20` 清理。`0x98FEC0` 类型 2 使用 `Community.img` 第 26 至 34 帧。标题和数字来自 `DungeonInfo.img`，标题的韩文字样已存在于原图。中文换行使用项目公共字体测量，未核对原窗口每个像素。

选图打开满 1100 毫秒后才分派悬停、点击与返回。地图声音、选图操作和林纳斯逐字显示的音效见[音效与背景音乐](audio.md)，窗口 107 的标题与正文见[NPC 对话框字体](ui-fonts.md#npc-对话框)。

`0xB23060` 对应难度边界，`0xB07940` 涉及塔类判断。无通关、任务及物品结算资料时仅显示初始难度，不开放难度切换和地狱模式。选中可进入的洛兰后，再次点击该气泡、点击“前往地下城”或按空格都发送 `0xB23760` 对应的 `SELECT_DUNGEON` 命令 16。按键依据和过渡流程见[选图输入与加载画面](dungeon-transition.md)。[洛兰首房](dungeon-session.md)已接入单人和组队角色动作，未接入怪物和通关结算。没有增加公会、势力战、活动或任务。场景未包含常驻 NPC 交互和绘制、入城过场或镜面阴影效果。当前普通新角色能走的路线受真实进度条件限制。

## 自动化核对

在项目的 Python 环境中运行，以下示例使用 PowerShell。`dnf-game/probe` 启用已有验证程序需要的序列化。

```powershell
cargo build --locked --workspace
cargo build --locked -p dnf-client --example town_area_probe
cargo build --locked -p dnf-protocol --example peer_probe
$env:PEER_PROBE = "$PWD/target/debug/examples/peer_probe.exe"
python -m unittest discover -s tests -p "test_town*.py" -v
python tools/town_area_evidence.py --check
cargo test --locked --workspace --features dnf-game/probe
cargo clippy --locked --workspace --all-targets --features dnf-game/probe -- -D warnings
```

- `tests/test_town_areas.py` 对照 Python 独立读取的原始登记表、目录、IMG 正文摘要和 Rust 工具结果。用 Unicorn 在隔离内存运行门查询、反向中心、通行与修正函数。对象坐标与容器由夹具提供，覆盖门四侧各一个边界样本，不代表已运行原客户端完整进程。
- 真实 TCP 验证使用临时账号、隔离数据库和实际 Rust 客户端离屏入口，覆盖往返、点击、等级限制、取消、门内去重和被拒绝的请求。2 级由夹具在登录前设置。没有改动玩家账号。
- `target/debug/dnf-client --town --town-id 2 --area 1 --screenshot artifacts/hendon.png` 可单独查看指定区域，`--position X,Y` 指定预览坐标。`target/debug/examples/town_area_probe artifacts/routes/verified` 会生成全部场景、选图和说明的截图。只有此验证入口假设通关及任务条件满足，生产角色没有相应解锁。
