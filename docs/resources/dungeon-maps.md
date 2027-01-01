# 普通难度的地下城入口与房间加载

在艾尔文防线右侧的选图门，1 级角色能进入洛兰，2 级角色还能选择洛兰深处。组队由队长提交，等级检查取全队最低值。洛兰深处首房的两个起点都使用 MAP 101。客户端离屏输入与临时频道已验证这两个地下城的单人和组队首房。

赫顿玛尔仍要求地下城 2 的通关记录，阿法利亚要求 26。通关记录按账号合并，选角时由通知 5 下发。下表列出脚本和场景加载范围。角色仍需到达相应的城镇选图门。单人洛兰和洛兰深处已验证[战斗、过门和结算](dungeon-battle.md)，[任务迷宫与远古地下城门票](quest.md#任务迷宫难度和入场物品)已接入，特殊模式仍受限制。

## 选图表

以下统计来源为修订前的本地 Citris-60 原版 `Script.pvf`，当前宽屏修订见[房间复查](../../tools/wide_audit/ROOMS.md)，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。`worldmap/worldmap.lst` 的 15 份 WDM 有 58 行，引用 57 个不同的地下城。地下城 9 有两个任务条件。`dungeon/dungeon.lst` 另有 2000、2001、2002、3000、3001、3002、10000，未从 WDM 选图。

| WDM | 普通难度首房候选 | 需额外条件或特殊模式 |
| --- | --- | --- |
| 1 | 1、2 | 1500、1501 |
| 2 | 3、4、5、6、7、8 | 9、1000 |
| 3 | 11、12、13、14、15 | 17 |
| 4 | 21、22、23、24、25、26 | 27 |
| 5 | 31、32、35 | 1502 |
| 6 | 40、41、42、43、44、45、141 | — |
| 7 | 50 | 51 |
| 8 | 140 | — |
| 9 | 110、111、112 | — |
| 10 | — | 60、61 |
| 11 | 34、36、37 | 33 |
| 12 | 80、81、82 | — |
| 13 | 62、63 | 64（任务 5155） |
| 14 | — | 100 |
| 100 | — | 11000、11001 |

`DungeonScript::normal_entry` 供选图和建房共用。选图表的 -1 表示无任务要求，其余按任务记录过滤。普通模式要求有插图、通道表和普通迷宫，频道另行决定是否选用任务迷宫。62、63、64 声明 `[dimension dungeon]` 和 `[necessary party]`，100 声明 `[powerwar dungeon]` 和 `[dungeon type]`，11000、11001 声明 `[required item]` 和 `[dungeon type]`。其余带任务号的 WDM 条目检查进行中与完成记录。不会因缺少记录而默认通过。

### 阿法利亚的异界入口

城镇 4 的 `town/alfhlyra.twn` 要求通关 26。区域 4 指向 `map/alfhlyra/d_alfhlyra3.map`，`[town movable area]` 中的 `165 210 35 46 -1 -1` 按该区域的 `[dungeon gate]` 参数 13 选择 `worldmap/outerworld1.wdm`。三张图均要求 60 级，`[coin limit]` 为 8。各组的[抗魔值](../pvf-script/dgn.md#抗魔值)要求相同。

| DGN | 选图条件 | 次数组、每日上限 | 首房至首领房 |
| --- | --- | --- | --- |
| 62 哥布林王国 | -1 | 1、3 | 16100 至 16110，共 11 房 |
| 63 蠕动之城 | -1 | 2、3 | 16200 至 16209，共 10 房 |
| 64 兰蒂卢斯的鹰犬 | 5155 | 3、3 | 16300 至 16305，共 6 房 |

三份 DGN 的 `[necessary party]` 都是 4。参考服 `Citris60-Server-src-20261206.zip` 中 `DungeonAdmissionAndMonsters.cs` 296…331 读取人数和次数，`DungeonEntryHandler.cs` 195…204 仅在配置要求时校验人数，255…260 检查次数。随附 `dungeon_tickets.ini` 第 6 行为 `RequirePartySize=0`。任务 5155 原文件为 `quest/blackhall/blackhall5.qst`，前置 5154，目标 64。

`dungeon_maps_probe --world 13 5155` 按选图、通知 28 和 29、命令 40、通知 30 和回溯复用流程检查三条路线。`tests/test_dungeon_maps.py` 的 `test_dimension_gate` 检查 27 房的逐格宽屏绘制、出生区、首领坐标、场景音轨与混音解码。该探针用空怪物行隔离场景装载。另用 `dungeon_catalog <PVF> --battle --all-quests` 加载 1004 张候选 MAP 的战斗模板，包含异界 27 房和[迷乱之村](../pvf-script/hameln.md)的三张假领主候选图。两项都不等同于实际联机通关。

### 16303 的怪物预警

第 4 行 MOB 61813 的攻击槽 9 是 `monster/newmonsters/ranjerus/jeff/action/oder_comeon.act`。第 5 帧创建六个 8247，`[WARNING MARK] 0 0 [RANDOM] -95 105 1` 令预警速度逐次取值。原 `AEB8D9`、`AEB8ED`、`AEB910` 取固定偏移和模式，`AEB8FC → AE34A0 → AE351C…AE3542` 在位置之后抽速度，范围为 −95 至 104。预读按模式一绑定 48012 的 `MagicTargetWarning.ani`，控制席在创建时取值。接收席按声明核对 15h 头中的有符号速度及完整报文，不重抽。预警结束后的对象创建沿用[预警和子对象](../pvf-script/passive-playback.md)。

`6CC058` 从 24 字节头的 +0Eh 取有符号短整数，`ADE176…ADE192` 只把零改为 1。`ADA33B…ADA355` 按速度换算单帧结束时间。对这个不循环的 ANI，负速在同一次更新中进入全部帧并到达结束状态。项目拒绝无限循环 ANI 的负速以免无法退出更新。原指令对照 `test_dimension_warning_speed` 按实际 20 帧延迟遍历 200 种速度。`status_icon_dimension_warning` 验证两个席位的六个标记、越界速度、重复报文、时间倒退和结束状态，以第 1 帧朝向已同步为前提。

## 迷宫和房间

1. [选图和通知 28](dungeon-entry.md)确定副本、难度、迷宫及首领坐标。`MapCatalog::layout` 从一个起点遍历可达区域，按 `0x48FB40` 的方向位检查相邻格返回位、所有起点和首领坐标。每个可达格都要存在 MAP 候选和通道坐标。首图还要求宽高为正的 `[dungeon start area]`。
2. `0x8AC0F6` 与 `0x8AC149` 分别保存两类指定表。项目按当前首领位置选用 `[boss map specification]` 或 `[map specification]`，显式指定的编号必须已登记。没有对应指定时，按 MAP 归属、类型和 `[greed]` 每组第一列匹配。没有有效通路声明的地图不作为任意格的候选。任务地图由 [QST 的指定规则](quest.md#任务迷宫难度和入场物品) 单独选择。地下城 4 的 (0,0) 作为普通格时指定 415、413，作为首领格时另查首领候选。地下城 15 的 (1,3) 显式表包含标记为 `[boss]` 的 2411，按显式表保留。**指定表优先级和等概率抽取是本项目对脚本的处理，原服务端实际选图分布尚未证实。**
3. 单人和组队服务端都持有同一套 `DungeonEntry`。组队只生成一份地图和种子，每人按各自库存和技能快照提交命令 40。所有在线席位均确认后发布一次通知 30。成员离线只移除自己的待确认项。角色加载校验见[单人会话](dungeon-session.md)和[组队](party.md)。
4. 副本内的通知 29 由 `0x42A34B` 转 `0xB18730`，保存坐标并进入加载状态。`0xB18C34` 调用 `0x494520`，`0x494579…0x4945BD` 按格子区分复用与重建。`0xB18C44` 调用 `0x5504B0`，随后写入加载值，通知 30 经 `0xB18EE0` 恢复。公共会话仅在上次加载完成后接受相邻通道目的格。状态 0 使用已缓存的 MAP、通行表与创建记录，更新种子和标志。状态 1 新建，2 重新装入。无效目标或异常报文不会清除原房间。单人已接入过门、换房位置和场景更新。队伍共享同一张图的加载确认。洛兰已用双人及四人客户端验证[门口等待](dungeon-transition.md#普通房间过门前的等待和绘制)和整队通关。

### MOVE_MAP

`references/Citris60-Server/src/Citris60.Server/Proto/PacketIds.cs` 登记命令 48。`tests/test_citris60_e2e.py` 过门测试只送两个坐标，成功后读取 29 并等待 40、30。Citris-60 客户端 `0x48FE10` 在方向判断后按下表生成 38 字节正文。

| 写入位置 | 取值与宽度 |
| --- | --- |
| `0x48FF5B、0x48FF6F` | 当前迷宫坐标经 `0x490248` 方向表变更，X、Y 各 `u8` |
| `0x48FF99…0x48FFE2` | `0x10DC134` 对象虚表 `+98、+9C` 的返回值各四字节，空指针时各写零 |
| `0x490033` | `0xBD3C60` 与导入调用返回值之和的低字，`0x108C980` 读取为零时先扣除低字除以 7 的余数 |
| `0x490077…0x49015E` | 普通分支由 `0x52C320` 按每项 `0x70` 字节取四项 `+54` 浮点值，转整数后各写两字节。另一分支写四次 `0xFFFF` |
| `0x4901CE…0x49020D` | 同四项 `+6C` 浮点值转整数，每项四字节 |
| `0x490228` | `0xBD3C60` 返回值低字 |

`0x49022D` 提交后设置地图 `+284`。应答入口 `0x417D07`，拒绝时读取一字节、调用 `0x40FB70` 清除标志。日志区分状态不允许、仍有怪物和重复目标。`MoveMap` 保留字段原始宽度。正式客户端发送命令 48。四项数值的业务含义尚未核实，当前值和 `0x490033` 处的值填零。测试只在私有映像运行方向与报文构造，外部数值由夹具提供。

### 怪物与通关条件

`dungeon_catalog` 分别按 MAP 原顺序输出 `[monster]` 与 `[monster condition]` 两张表的编号。836 张地图有 6692 条常规声明，30 张有 96 条条件声明。通过 `monster/monster.lst` 复查了 269 个编号及其 MOB 原文件。另有 `--battle` 检查普通行和全部条件行的 MOB、基础动作、攻击资料及投掷声明装入。

73 张首图全部有 `[monster]` 记录。洛兰 MAP 3 和 4 各有四行，洛兰深处 MAP 101 有五行。`0x42A58E…0x42A694` 读取通知 29 的怪物行并交给 `0x404F60`，参考服务端 `CitrisCompat.AdaptCitrisStartMap` 将 placement 收窄为一字节。频道按摆放序号和人数展开实例。每次挑战共用一组递增 UID，已清空房间重访时使用状态 0。

地下城 35、37 另有 `[boss room entrance condition]` 指定击杀对象。110、140 的 `[clear condition]` 分别包含破坏对象和通过指定 MAP，所在迷宫有 `[quest connection]`，普通入口跳过。指定击杀由频道按符合条件的房间抽取目标，AI 角色、特殊模式及部分事件仍缺执行器。

## 场景与素材

固定名基础包保持原范围。异界由 `tools/dungeon_entry_resources.py` 基于全部任务和首房一并收集，`dungeon-entry-resources.json`、`dungeon-entry-audio.json` 沿用已有挂载顺序。此次补入四个 IMG、三个本地首领音轨及怪物动作引用的音效。原 `audio.xml` 的 `MEGAIRA_ATK_02` 只有 ITEM 引用，无对应 ID，缺项记录保留。可运行 `python tools/dungeon_entry_resources.py --check` 在临时目录重建并逐文件校验。

`python tools/dungeon_resources.py --refresh-manifests` 在已有城镇、角色及音频资源上生成[原首房素材](dungeon-session.md)与普通地下城增量。该工具用本地 Cargo 离线运行 `dungeon_catalog`，按实际候选引用 PVF。生成文件位于 `dnf-client`，不纳入 Git。生成地图后工具还会打包怪物和结算图集，详见[素材复查](dungeon-battle.md#复查)。`dungeon-maps-resources.json` 记录 3137 个脚本摘要，以及 `ImagePacks2/dungeon_maps_v3.npk` 内的 726 个原 IMG 和来源。地图 OBJ 的 `[add object effect]` 附加动画也参与依赖收集。`dungeon-maps-audio.json` 包含 122 个标签、51 个 WAV 和 51 条音乐记录。原客户端与 PVF 不改写。

制作固定名基础包时运行 `dungeon_catalog <PVF> --base-pack 116 203`，保留格兰之森 WDM 的任务号 116、203，额外包含冰霜幽暗密林、暗黑雷鸣废墟和各普通迷宫的任务房间。共 42 个地下城、875 张 MAP、236 种怪物。未传任务号的普通地图回归仍只统计无需任务的入口和普通房间。离屏探针 `dungeon_maps_probe 116 203` 单独检查两张隐藏图的 47 张 MAP 和 107 种位置组合，包含两种领主坐标下的 2828 号房间。暗黑雷鸣废墟的 M_DARK_SUNDERLAND 在本版 audio.xml 指向 Music/secret.ogg。

- 地图动画可经父目录引用同一归档中的 CommonAnimation 和 PassiveObject。`0x610BA5…0x610BC7 → 0x6123D8 → 0x5EEBB0 → 0x622650` 对应通道对象。MAP 直接摆放和迷宫通道共用附件初始化，迷宫通道另按 `0x6223F0` 合入 TIL。空路径占用原参数对，项目跳过该附件。ACT 初始外观共用 MOTION 解析，未执行地图机关的行为、延迟触发或整数参数控制的天气。
- `icepalace_amb.wav` 与 `skasa_amb.wav` 为单声道 PCM16，播放按小端有符号采样点推进。`audio.xml` 的 `R_HORROR_AMB` 包含未定义的 `HORROR_AMB_10`。`0xBECDD0 → 0xBEB950` 按原权重选项，`0xBEA139 → 0xBEA420` 查不到记录时返回空。保留该项概率，抽中时不生成声音。已在 XML 声明却漏打包的子项仍报错。

## 证据与验证

`raw-exe/DNF.exe` 映像基址 `0x400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。可重算的入口、日志、原指令区间和版本见[地下城证据](evidence/dungeon-exe.json)。本机 REA 记录在 `artifacts/dungeon/ordinary-rea.json`。

| 函数 | REA 记录 |
| --- | --- |
| `0x48FE10` | `ev_e46a4d9fcf76300c73751ece0f571632838e742b8f162c9057bfdf11382fc556` |
| `0x52C320` | `ev_4c3891aed9a4f96ae6033302da204763af4738f23dad3542d6af82fa680127ef` |
| `0xB18730` | `ev_65c123e8e00c86a58f2b327dbe3de10feb1f380a4ece154f727f86ef36d6414f` |
| `0xB18EE0` | `ev_5914ac327a202e9aff8aa955545a4c0c123ec503650e9609d3d4ba5d73fd7567` |
| `0x404F60` | `ev_760c531ebdc3403a61a12f3dbb710281defd9118ac91a613b990c0f725c0a8a6` |
| `0x610710` | `ev_d69d627a8cc5074fbd62c220064a1d4e5db892616c90e06a27bcfee0b2c5bd13` |
| `0x622650` | `ev_38affcb622666ce2e60e462b92aba066681cd40a5bb52abb8495fe12af9e9d1c` |
| `0xBEB950` | `ev_8aa2f5fa1b63d863a2399bf3c302d665fc99c61561615dc133d1ab1fea498c2e` |
| `0xBEA420` | `ev_9eb0289b0b627838715f2c33cd04a8abff39a76980588959040910f788ece6d4` |

```powershell
cargo build --locked --offline --workspace
cargo build --locked --offline -p dnf-game --example dungeon_probe --example dungeon_catalog
cargo build --locked --offline -p dnf-client --example dungeon_maps_probe --example town_area_probe
python tools/dungeon_evidence.py --check
$env:PYTHONPATH='tests;tools'
python -X utf8 -m unittest -v test_dungeon test_dungeon_maps test_dungeon_session test_party test_entry_review test_town_areas
```

`test_dungeon_maps` 独立从 PVF 还原选图、候选、双向通路与起点，核对源包偏移处的每个正文及 Rust 目录。42 个地下城含 45 个无任务迷宫，组合成 71 种迷宫与首领位置，共 936 格。对每种布局从一个起点逐格重放创建和回溯复用，对全部 842 张 MAP 的 2154 种坐标组合装入场景、绘制首帧并设置声音。157 种首图组合覆盖 73 张 MAP，分别检查六个职业声明的足迹与五个角色编号。离屏检查不包含实际怪物战斗和原客户端逐帧对照。
