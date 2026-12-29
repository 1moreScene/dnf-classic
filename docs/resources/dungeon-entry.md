# 洛兰首次进图的脚本、地图和协议

本文记录普通单人首次进图的共用声明、房间校验和双向报文。从[选图](town-areas.md)到服务端创建房间、角色加载与操作的接入见[单人洛兰首房](dungeon-session.md)。

## 来源与复查

- 本地 `raw-exe/DNF.exe`，映像基址 `0x400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。
- `dnf-client/Script.pvf` 的 SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。脚本读取和通行记录直接使用此归档。
- 本地 `references/Citris60-Server` 中 `src/Citris60.Server/Proto/PacketIds.cs` 提供编号，`Proto/Core/CitrisCompat.cs` 的 `AdaptCitrisStartMap` 处理客户端的房间格式。`tests/test_citris60_e2e.py` 第 585 至 613、822 至 840 行给出拒绝、成功、加载完成及非空怪物记录的检查。
- [分派表、日志和代码区间摘要](evidence/dungeon-exe.json)由 `tools/dungeon_evidence.py` 从本机文件重新计算，区间包含起点、不包含终点。[REA 取证记录](evidence/dungeon-rea.json)保存本次分析的证据 ID。以下为主要函数的索引。

| 地址 | 检查内容 | Evidence ID |
| --- | --- | --- |
| `0xB23760` | 选图命令 | `ev_637b6b863cd66f1c83153df6c262aebcb3dc588fa5d033ac8060c6c557b43490` |
| `0x4053C0` | 按迷宫坐标取房间记录 | `ev_ad64800f33a5b802b374269fab26e4f3ee364dd4d716d5f5a28aa07be5717cdb` |
| `0xB22880` | 首次进图 | `ev_378e7fc13880888621428156e5e2d2dd8b3d4af1b45193ff5036f87102351caa` |
| `0xB26150` | 加载房间与发出加载完成 | `ev_4e6df27fdac0bda1ef6db6a91704c1730df20b21e3e075c49a0e6598b6a3329d` |
| `0x494520` | 地图创建、复用及通道对象 | `ev_fe86de16443adbac48fea6f0da573116e9ce0868c5db2994c0673a325fc27a83` |
| `0x48FB40` | 方向位 | `ev_7368c3fcf6ecb5aa99a0c7683577dc061b01ace3486cab1bd06c275bcc6f25b8` |

## 房间与通道

`dungeon/dungeon.lst` 的 1 指向 `Act1/Lorien.dgn`。[DGN](../pvf-script/dgn.md) 在 `0x49624F`、`0x4963B3` 分别将通道对象表和迷宫图形复制到运行对象。`0x4053C0` 用 `x + y × width` 查找每项 40 字节的房间记录，`0x497480` 读取格子图形。

`0x494520` 按记录状态选择加载、复用或重建，`0xB3FAD0` 查询地图。经 `0x4947B7/0x49C630 → 0x491630 → 0x4910B0`，`0x49138B` 将图形写入地图对象 `+0x238`。`0x48FB40` 依左、右、上、下测试位 `4、1、2、8`。`0x494A45…0x494D12` 在左右封闭处选择墙壁，开放时依本格或邻格是否为首领房选择对应通道。上下方向没有墙壁编号。编号 `-1` 不生成对象。后续对象路径经过 `0x6106B0`、`0x6223F0`，坐标取自 [MAP](../pvf-script/dungeon-map.md) 的 `[pathgate pos]`。Rust 已接入开关状态的图层和通行表，换图报文见[普通地下城](dungeon-maps.md)。

`MapCatalog` 从 `map/map.lst` 建立索引。脚本有同坐标显式表时先检查首领表或普通表，否则根据 `[dungeon]`、`[type]` 和 `[greed]` 每组第一列筛选。无图形限制的声明保留为候选。首图还要求 `[start map]` 包含该格、`[dungeon start area]` 宽高为正。这里得到的是脚本约束下的候选集合，实际编号由通知 29 给出。服务端如何抽取迷宫、首领、房间及矩形内落点仍待验证。

洛兰共有 15 份登记 MAP 声明归属地下城 1。同目录的 16 没有这项归属。当前迷宫宽 2、高 3，起点和首领各二选一。

| 格子 | 字形与值 | 普通 MAP 编号 | 首领 MAP 编号 | 可作为首图的编号及矩形 |
| --- | --- | --- | --- | --- |
| (0,0) | J 9 | 3 | — | 3，`(787,330,123,46)` |
| (1,0) | E 4 | 4、12 | — | 4，`(775,314,119,50)`。12 没有起始矩形 |
| (0,1) | L 11 | 8 | — | — |
| (1,1) | M 12 | 9 | — | — |
| (0,2) | D 3 | 10 | 14 | — |
| (1,2) | G 6 | 11 | 15 | — |

## 普通单人进图报文

命令应答取 `0x4202B8[opcode - 1]` 再查 `0x41FFF0`，通知查 `0x438438`。下表为小端正文。公共帧负责上行序号、AES 对齐和下行通知的四字节尾部。死亡之塔通知 155 在 `0x429EB0` 单独处理。

| 方向及编号 | 正文 | 原地址和后续处理 |
| --- | --- | --- |
| 命令 16 `SELECT_DUNGEON` | 地下城编号 `u16`、难度 `u8`、选图对象 `+0x1BC` 的 `u8` | `0xB23884…0xB238D3` 经过 `0xB3CA20` 和 `0xB3CB00` 写入 |
| 命令 16 应答 | 成功为 `01`。拒绝为 `00` 加一字节错误码。`0x11、0xAB、0xAC、0xBB、0xB2` 另带一字节 | `0x41229A…0x41270B`，成功分支本身不切图 |
| 通知 28 `DUNGEON_INFO` | 地下城编号 `u16`，依次六个 `u8` 为难度、迷宫编号、首领 X、Y 和另一对坐标 | `0x429CC4…0x429EAB`，经 `0x496C90 → 0x494280 → 0x493760` 建立迷宫。后两字节另存，`0x9F6849` 在小地图比较，按封印门坐标保留，未验证封印门事件 |
| 通知 29 `START_MAP` | X、Y 各 `u8`，随机种子 `u32`、写入 `0x108C651` 的 `u8`、`IsSendMapInfo u8`，按状态追加记录 | `0x42A34B…0x42A941`，首次由 `0x42A915 → 0xB22880 → 0xB26150 → 0xB26459 → 0x494520`，副本内换图转 `0xB18730` |
| 命令 40 `FINISH_LOADING` | 两个 `u32`，依次为 `0x936050` 和 `0x936560` 的返回值 | `0xB2667D…0xB266CF` 和 `0xB18C49`，初始角色的取值和验证范围见[加载确认](dungeon-session.md#加载确认) |
| 通知 30 `FINISH_LOADING` | 无正文 | `0x42B2A3…0x42B3B1`，首次进图进入 `0xB22600`，副本内换图进入 `0xB18EE0` |

参考服务端测试在命令 16 后另给两个零，并将命令 40 发为空。这里采用 EXE 实际写入的 4 字节与 8 字节。加密对齐允许 16 字节块的全零填充，不把填充算作新字段。

### 组队选图时的等级提示

命令 16 的拒绝码 `0x15` 在 `4122D6` 使用词条 726，表示地下城不存在。`4124D2..412513` 对 `0xAB` 另读一字节，调用 `403CD0` 按队伍席位查角色。`41252F..41255D` 取角色名并代入词条 27006，随后经 `4126EE..412706` 调用 `A5BD20`。词条来自 Citris.dll 的中文编号表。未取得原服务端在多个队员不满足条件时的选择顺序。

本项目先校验队长的选择，再用同一份 DGN 的 `[minimum required level]` 按席位检查全队。首个等级不足的席位随 `00 AB` 返回，不抽图、不扣费。为让队长在选图页看到原因，沿用该页的公告框展示词条，无法取得成员时使用通用词条 6505。关闭后可直接改选。`tests/test_party.py` 的 `test_dungeon_member_level` 用两名角色验证洛兰深处被拒绝、队员姓名和改选洛兰后的共同入场。

### 通知 29 的附加记录

`IsSendMapInfo` 为 0 时只复用已有房间，8 字节头后结束。1 和 2 分别携带创建和重建数据。依次读取地图编号 `u16`、怪物数量 `u8`、怪物行、物品数量 `u8`、物品行、`0x42A88F` 写入 `0x108C72A` 的末字节。两个数组都可为空。

| 每行长度 | 各字段依次为 |
| --- | --- |
| 怪物 11 字节 | 前缀 `u16`、ListIndex `u8`、MonsterUniqueId `u16`、MonsterIndex `u16`、MonsterLevel、MonsterType、isBoxMonster、boxIndex 各 `u8` |
| 物品 16 字节 | ScriptLineNum `u8`、ItemUniqueId `u16`、ItemIndex `u32`、Data `u32`、Durability `u16`、amplify type `u8`、amplify value `u16` |

`0x42A58E` 在 ListIndex 前取出两字节。`0x42A617` 的日志省略了这一项，后续 `0x42A694` 的调用路径把它传给 `0x404F60`。该值的业务含义未证实，按原值读写。生成实例、击杀和掉落见[普通地下城战斗](dungeon-battle.md)。

## 状态与验证范围

`DungeonEntry` 检查 WDM、等级、难度和模式，频道复核进度和账号已开放的难度。[任务迷宫与远古地下城门票](quest.md#任务迷宫难度和入场物品)由频道按照队伍记录选择与扣除。尚未启用塔。收到一次成功应答后等待通知 28，也允许像参考测试一样直接以通知 28 确认成功。拒绝终止会话。通知 28 核对选择、迷宫与首领位置，通知 29 核对首图并加载 `CNRDMap` 和通道。失败保留原状态，允许重发合法通知。首次不能复用不存在的地图。命令 40 只确认本端加载，直到通知 30 才进入 `Ready`。之后的相邻房间继续使用 29、40、30，复用和重建由同一实例处理。

在仓库根目录执行以下命令。Python 环境需要项目的 PVF、加密和 Unicorn 测试依赖。

```powershell
cargo build --locked --workspace
cargo build --locked -p dnf-game --example dungeon_probe
python tools/dungeon_evidence.py --check
target/debug/pvf-tool dungeon-verify dnf-client/Script.pvf
python -m unittest discover -s tests -p test_dungeon.py -v
```

- `tests/reference_dungeon_exe.py` 在 Unicorn 私有映像里截取原命令写入，替换底层缓冲区追加操作，给两个加载函数注入可区分的返回值。对通知 28 和 29 分段执行 `0xBC8210/0xBC8250/0xBC82A0` 读取路径，检查实际取值、日志栈参数和剩余字节。另对普通地下城的 16 种图形逐方向执行 `0x48FB40`。跳过实际对象分配与渲染。
- `tests/test_dungeon.py` 使用独立 PVF 读取和 Python 组帧，对照 Rust 探针。覆盖 57 个不同的 WDM 地下城投影、洛兰 15 张地图的怪物与通行记录、27 份场景 ANI 路径、两个首领位置的通道、两个起点的进图、拒绝与异常重试。负例含错误编号、非起始地图、重复应答、错序、截断、尾字节和畸形脚本。测试用的怪物、物品与随机值只用来区分字段。
- 这些协议用例未运行原版客户端或原版服务端。正式 Rust 客户端和服务端在 `tests/test_dungeon_session.py` 中另行验证。

## 全部登记副本的首房检查

用本地 Citris-60 运行 `python tools/breakable_resources.py` 后，再运行 `python tools/dungeon_entry_resources.py`。后者按已有场景、怪物和物件资源清单去重，补齐首房地图和怪物动作所需的 IMG。角色绘制和怪物身高计算均读取 dungeon-entry-resources.json。兰蒂卢斯的鹰犬 61415 的 fireman/action/shoot.act 在帧 1 关闭目标转向并切换攻击 1。FrameTriggers 按原触发器执行朝向设置，地图怪物的位移程序保留同一行为的换招指令及编号。见 fireman_shoot_facing_and_attack。

运行 `python -m unittest discover -s tests -p test_dungeon_entry_all.py -v`。Python 独立读取 dungeon.lst 校验编号，dungeon_catalog --entries 按普通难度展开非任务连接迷宫的起点，在同一副本内按 MAP 去重。测试使用 60 级鬼剑士，装入真实首房、怪物和静态 APC，完成加载确认并检查 Ready，分别在 0、16 和 32 毫秒更新和离屏绘制。每次运行写入独立的 artifacts/dungeon-entry-all 子目录，保留逐项 JSON 和末帧 PNG。

50325 版登记 64 个编号，共 98 组副本与首图组合，涉及 95 张 MAP。54 个走普通选图，含[异界 62、63、64](dimension-dungeon.md)。10000 走教程。100 由测试装入特殊副本声明后重放迷宫和首房通知。2000 至 2002 的战场及 11000、11001 的塔首层没有普通迷宫，测试取 MAP 第一组出生矩形，分别更新陷阱、角色与战斗。3000 至 3002 未登记在 WDM，普通布局无法在 [0,0] 找到首领候选，只核对起始格和 MAP 4801。后两类不验证完整迷宫或专用入场流程。

测试不连接频道，不校验账号解锁、材料扣除或组队条件，不修改正式入场规则。未覆盖任务连接迷宫、后续过门、塔的后续楼层和通关结算。

## 任务开放的地下城资源

`dungeon_catalog --all-quests` 让离线工具展开 WDM 全部任务条件，通过普通入场规则、迷宫布局、首领位置和任务房间规则确定 MAP 候选。角色的任务记录及准入条件保持不变。`tools/dungeon_entry_resources.py` 将这些房间与 `--entries` 的首房合并。现有普通地图基础包继续复用，增量包按实际引用从本机 Citris-60 重新选择 IMG、WAV 和 OGG。角色绘制和怪物首帧测量共用 `dungeon-entry-resources.json`。混音器按 `dungeon-entry-audio.json` 挂载场景和 ACT 音频。

例如 WDM 7 的任务 66 开放迷乱之村哈穆林（DGN 51）。首房 6401 与后续房间 6402 使用 `M_HAMELN`，6416 使用 `M_HAMELN_BOSS`。6402、6417 的鼠头人西乌（50092）从 `monster/thief/mouseheadsue.mob` 的待机动作读取 `monster/thief/mouseheadsueanimation/stay.ani`，首帧指向 `sprite/monster/mouseheadsue/mouseheadsue.img`。只展开首房会漏掉该怪物和后续房间的墙体。

本版 MAP 11118 引用的 `M_TEMP_MCGEE` 在原始 audio.xml 中无定义。场景预检与播放共用[原音频查表失败分支](audio.md)。增量清单 `missing_roots` 记录 10 个 XML 未定义项和 7 个缺样本的叶子。其中 5 个 ESIL 标签指向原版 `sounds/mon/act5/empty_sound`，另有 `DIRE_MOUTH_ATK` 和 `DIRE_SPIN` 的 WAV 缺失。唯一的 EFFECT 或 AMBIENT 叶子经来源确认缺样本时走空样本分支，普通漏挂载仍报错。

MAP 7105 的 MOB 56803 引用的 `priest2_angry.act` 声明了 PVF 中不存在的 `../animation/priest2_Angry.ani`。MAP 11123 的 MOB 61708 在 `rocketman.mob` 的 `[attack info]` 中引用缺失的 `AttackInfo/LShoot1.atk`。普通和任务地图的战斗模板构造测试已通过，未用近似文件代替，未据此认定缺失动作能够完整播放。

在已有基础资源上执行 `python tools/dungeon_entry_resources.py --check` 复查重建结果。按[地图验证命令](dungeon-maps.md)构建探针后，`test_dungeon_maps` 对比逐项传入 WDM 任务号和全部展开的结果，使用真实音频处理器混音，逐房构造普通和任务地图的怪物，另对任务条件开放的 12 个入口重放选图、过门与离屏绘制。按本版 `dungeon_catalog --all-quests` 的普通迷宫房间候选汇总，这 12 个入口共 151 张地图、298 种坐标组合，包含哈穆林的 19 张地图、80 种组合和兰蒂卢斯的鹰犬的 6 张地图、6 种组合。特殊入口仅覆盖首房，不涵盖塔的更高楼层或任务连接迷宫。

### 地图物件与怪物登记表的资源检查

使用本机 Citris-60 1.1.0，Script.pvf 50325 的 SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`，raw-exe/DNF.exe 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。已对照[版本记录](../versions/citris60-1.1.0.json)核验 703 个 ImagePacks2 原包的摘要。

入口清单覆盖 984 张 MAP 的 476 种摆放物件。复用 `audit_death_actions.placements` 读取普通行与特殊行，`monster_act_objects.script_dependencies` 从物件展开附加动作、破坏动作、粒子、攻击信息以及 CREATE PASSIVEOBJECT 和 SUMMON MONSTER 的编号。固定值、随机区间、随机列表均检查所有候选，IS INDEX 只比较已有实例。通道由 494CA9、622838 和客户端 `pathgate_object` 的变化参数处理。例如 OBJ 471 的 04LeftGate.ani 引用 `04ExitLeft%d%d.img`，参数 0、5 选择 `04exitleft05.img`。

本次补入 20 份 IMG，包括天帷巨兽 16 份云层图集、motorfandestroy.img、bigjar_particle.img、stone_destroy.img 和 stone_particle.img。另补入 41 份 WAV。已由机关、死亡效果和其他清单提供的正文按实际挂载范围复用。核验以 NPK 的 entries 为准，仅有 image_candidates 记录不能通过。

[全登记表缺项](../pvf-script/evidence/monster-missing-assets.tsv)共 16 处声明，涉及 7 个 OBJ 编号、3 个 MOB 编号及 2 个 IMG 路径。61006、61329、61804、61118 在 map.lst 的 1354 份 MAP 中没有直接摆放。61328 的 HitOrder.act 和 Order.act 用 IS INDEX 检查 61329。上述结论不能排除其他原生创建入口。校验先追踪地图及其召唤、投掷和物件依赖，再检查其余登记项。仅对同版 PVF、同一声明文件、目录和引用值都一致的全表缺项单列报告。进入实际依赖或新增缺失仍会报错。没有为原包缺项合成资源或改写登记号。

另有 16 条 PTL 引用的 ANI 在 [PVF 原路径核对表](../pvf-script/evidence/ptl-missing-ani.json)中缺失。fruitsack_night.obj 直接引用的 fruitsacknight_particle.ptl 也不在本版 PVF 内。重建时保留来源与缺失路径，新增断链会中止构建。测试对丢失的云层、破坏效果、通道变化、音效、全表已有的工程师主体和进入入口清单的缺项分别验证。

### 投掷物和额外动作的资源检查

魔笛使者（MOB 1077）的投掷动作由 `monster/peterthepiper/peterthepiper.mob` 声明。投掷 OBJ 的 `[basic motion]` 只提供主体。`ObjectDefinition::build` 将 `[add object effect]` 指定的动画加入首帧附层，战斗绘制再逐个读取 `object_layers()`。未触发投掷的场景播放和怪物模板构造无法检查这些图集。

| 攻击序号 | OBJ | 附层 ANI | 附层 IMG |
| ---: | ---: | --- | --- |
| 4 | 30530 | MothAround_light.ani | b-fly.img |
| 5 | 30531 | MothStraight_light.ani | b-fly.img |
| 8 | 30534 | RatTower_Nornal.ani、RatTower_Dodge.ani | mtop-no.img、mtop-dg.img |

入口增量按 MOB 和投掷 OBJ 中的 ANI、ACT 路径选取图集，包括额外动作、准备动作和附层。声音同时收集投掷声明、ACT 和 ANI 帧。这里核对的是脚本依赖，不推断每个动作在战斗中都能触发。原版 PVF 的另外三处空引用为 `looseserianimation/specialattack.ani`、`dawnani/repair.ani` 及 `vulcherspecialforce/animation/motorcycle/die.ani`。抽取时单列，未借用同名动画。

入口 NPK 文件名包含重封正文的 SHA-256。抽取、迁移和发布检查都从入口清单列出的 MAP 重新读取普通和条件怪物表，按 monster.lst、passiveobject.lst 解析模板及投掷对象，再核对动画引用和清单内实际打包条目。原包与重封包的独立目录和正文对比见 `test_packages`。重建仍依赖已经迁移的基础清单。

`test_projectile_layers` 从已挂载清单内的怪物脚本读取投掷编号，用客户端创建 OBJ 并逐帧绘制主体和附层。当前版本覆盖 24 种 OBJ、32 条动画、171 帧。`cargo test --locked --offline -p dnf-game --lib hameln_projectile_layers` 另从三个攻击序号加载真实 PTL 并发射，核对投掷帧和附层数量。两项测试均未验证整场首领 AI 和联机时序。
