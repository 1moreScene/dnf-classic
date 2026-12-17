# 游戏开始后进入赛利亚房间

本文记录首次入场。房间出口、跨区、选图及后续版本范围见[城镇区域、门和地下城选择](town-areas.md)。

角色选择由服务端确认后，客户端读取响应中的城镇编号，通过 `town/town.lst`、TWN 的 `[gate]` 区域和 MAP 原始引用创建场景，再发送 `SET_USER_POSITION`。收到服务端自身 `USER_AREA` 和 `AREA_USERS` 确认后进入房间。按 Esc 释放当前角色会话并返回角色列表，可以再次进入。

实际入场会绘制当前所选角色，使用该角色记录中的主体、衣服、头发、鞋、裤和武器外观。TWN 入场位置 `(474,234)` 经过公共地图坐标变换和相机 `(104,0)` 后，脚底锚点为 `(370,354)`。角色整体进入 normal 层的纵坐标排序，前景柱子仍在角色上方绘制。单独的 `--town` 是纯场景检查入口；实际玩家外观通过角色选择和服务端入场流程验证。

本阶段按用户要求只实现场景：没有 NPC、玩家移动、HUD、声音输出、教学关卡、公会入口交互及组队同步。公会入口保留初始关闭图像。没有添加“选择成功”或“进入成功”提示。

## 运行与素材

已经迁移完整 `dnf-client/` 时，直接构建并启动服务端和客户端。首次准备新增场景素材时执行：

```text
python tools/town_resources.py
cargo run -p dnf-server
cargo run -p dnf-client
```

来源仍是本机配置的 Citris-60。素材通过仓库 [dnf-npk-maintenance 技能](../../.agents/skills/dnf-npk-maintenance/SKILL.md)重打包为三个按需新 NPK，合计七个 IMG，保存在 `dnf-client/`；没有复制完整来源 NPK。`town-resources.json`、`town-object-resources.json` 与 `town-player-resources.json` 分开记录地图、被动对象及自身脚底光圈的来源、候选包、正文摘要和 PVF 引用；[town-assets.json](town-assets.json)保存合并清单。现有完整 PVF 保持可编辑，不提取脚本镜像。

参考服务端默认角色城镇为 1。当前 PVF 对应 `town/elvengard.twn` 的 gate 区域 1、`map/elvengard/gate.map`，入场位置 `(474,234)` 从 TWN 读取。该地图 NPC 2 对应 `npc/seria.npc`。`SeriaRoom_*.ani` 名称指向圣诞活动装饰，本地图没有引用，未凭文件名加入场景。

### 重选角色时的城镇

每次选角按角色编号读取 `character_area.town`，没有位置记录时使用初始城镇 1。切换区域和移动仍保存城镇、区域、坐标和方向。重选时只沿用城镇，角色进入该城镇的赛利亚房间。例如在赫顿玛尔街道（城镇 2、区域 1）退出，重选后进入 `map/hendonmyre/gate_hendon.map`（城镇 2、区域 5）。具体区域和坐标由 TWN 的 `[gate]` 决定。

- 本机 Citris60-Server 的 `Data/Character/CharacterStore.DungeonState.cs` 中 `UpdateArea` 按角色编号更新位置。`CharacterStore.Records.cs` 读取这些字段，[BuildSelectCharacterOk](../../references/Citris60-Server/src/Citris60.Server/Proto/Core/RequestPackets.cs#L566) 在任务分组之后写入一字节 `character.Town`，随后才是教学标志与模块。
- [原版选角指令](evidence/town-exe.txt#L11) 在 `0x411637..0x411641` 把 7（势力战）和 8（公会基地）改为 2（赫顿玛尔）。`0x411644..0x411686` 查找首个类型为 1 的区域并调用 `0xB213C0`。该转换仅用于登录，普通过门仍取目标地图的反向门。
- [参考服务端](../../references/Citris60-Server/src/Citris60.Server/Handlers/Core/TownAndTutorialHandlers.cs#L19) 首次处理命令 37 时以 `TownLoginArea` 选取房间，坐标和方向来自客户端。该分支未见 7、8 的转换。Rust 选角应答保留原始编号，双方共用 [login_entry](../../crates/game/src/town.rs) 执行 EXE 的转换，使通知 23、24 与客户端场景一致。收到首个位置包才写入新位置，退回选角时清除尚未使用的入口。

[Python 回归](../../tests/test_town_areas.py) 使用临时服务端和数据库，覆盖真实跨城、同账号切换角色、服务重启、全部八个城镇编号和离屏客户端的地图加载。特殊城镇通过预置位置记录验证登录，不涉及势力战或公会基地玩法。

只检查场景可使用：

```text
cargo run -p dnf-client -- --town
cargo run -p dnf-client -- --town --elapsed 500 --screenshot artifacts/new-room.png
python tools/verify_town.py
```

截图输出禁止覆盖已有文件。`verify_town.py` 默认使用独立的 `target/town`，全部网络检查使用临时数据库和随机端口，仅回收自己启动的进程；不操作用户电脑输入，也不连接原服务。

## 固定 EXE 链路与公共消费者

对象是 `raw-exe/DNF.exe`，SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，基址 `0x00400000`。它是已清理本地候选文件，未独立证明等同于未经修改的发行版本。

| 入口与消费者 | 已核对范围 |
| --- | --- |
| `0x411616..0x41168B` → `0xB213C0` | 选角响应读取城镇编号，遍历 TWN 区域，选择类型 1 的 gate |
| `0x9203B0`、`0x8EE0E0`、`0x8EB890` | TWN、MAP、TIL 参数与存储；具体支持范围见[脚本文档](../pvf-script/town-map-tile.md) |
| `0xB1F630` → `0xB03C90` → `0x4910B0` | 按城镇/区域缓存地图实例，创建地图数据与图块；切换场景安装地图及对象所有者 |
| `0x51F380` → `0xADE330`、`0x4A6E70` → `0xAD9230` | 每条 MAP 动画创建独立公共对象，保留层、锚点及声明顺序，再经过公共 ANI 绘制 |
| `0x54ECF0`、`0x491680`、`0x51C590` | 按 distantback、middleback、closeback、bottom、normal、close、cover 依次绘制；每层的背景下方、图块、物件、背景上方分别消费 |
| `0x51BE10`、`0x51BE50`、`0x48F660`、`0x48F6C0` | 横向减去层滚动量，纵向 `Y-Z+120` 再减滚动量；比例从 MAP 读取 |
| `0x4915EC`、`0x48F8D0`、`0x4918C0` | 相机初始为零，横向跟随区间 270..370，受图块数量×224 与视口 640 约束；当前位置首次滚动为 `(104,0)` |
| `0x610710` → `0x610580` → `0x61DCD0` | MAP 的被动对象 690 创建 `CNGuildAgitEntrance`，读取 OBJ 字符串/整数列表并附加初始动画 |
| `0x4A8C30` → `0x4A6E70` | 对象动画附件按公共优先级绘制；首个公会入口图像在当前镜头的屏幕 X=630，不能丢弃整个被动对象层 |
| `0x51EA30`、`0x61DB10`、`0x610630` | 切换所有权、释放对象与独立动画实例 |
| `0x4B1170`、`0x4B3037..0x4B307F`、`0x4A85A0` | 方向 5 解码为水平和垂直均静止；普通静止分支选择角色 `+0x1EC` 的 Rest，并由公共动作 setter 设置和重启 |
| `0x4B41EE`、`0xAD61F0`、`0x4B1BA0` | 从主体 Rest 首帧的 ANI 偏移和 IMG 裁剪顶边计算姓名高度，当前为 109，不写死职业身高 |
| `0x4B52D6..0x4B5880`、`0x440150` | 姓名显示模式 1：等级和姓名相隔 3 像素，整组居中；普通城镇开启公共缓存描边。只有另一游戏模式值 7 才使用大字体与四向手工黑字；文字顶部为脚底减主体高度再减 24 |
| `0x440526`、`0x4A7513`、`0x4B2880`、`0x4A2510` | 预载索引 3 对应 `Base.img`；自身角色在影子阶段绘制第 101 帧，锚点偏移 `(-63,-21)`，加法混合，Alpha 150..255 每 400ms 往返 |

当前场景共九个动画实例：七条 MAP 动画记录（包含原始重复记录），以及公会入口初始启用的两个附件。灯光循环、插值、透明度和加法混合复用已有 ANI 时间轴与软件画布，没有新增房间专用绘图公式。

实际玩家另外包含九个独立装备动画实例，沿用 CHR `[rest motion]`、EQU、LAY 与公共附加层的已核对链路，不把战斗 Waiting 替换为城镇站姿。入场新建动画对象，不能继承选角预览或上一次入场的播放进度；同一房间内部重建仍保留已有时间轴。

角色名和等级从当前所选角色的服务端记录读取。按用户提供的官方截图接入模式 1 的头顶文字，普通城镇复用公共八邻域字形缓存；原参数 Alpha 200 在十六位缓存中量化为 12/15，重叠处覆盖写入，完成后每个像素只与背景合成一次。分支纠正、独立审阅的缓存修正与全局字体调用条件见[字体说明](ui-fonts.md#描边与阴影的调用条件)。没有把图中角色姓名或等级作为游戏数据。脚底光圈使用 `Base.img` 的原始帧，不使用选角页光圈，也不绘制自造的圆。其他姓名显示设置、公会和队伍颜色、排名特效、ANI 投影阴影尚未接入。

完整逐指令证据见 [town-exe.json](evidence/town-exe.json)、[town-exe.txt](evidence/town-exe.txt)，用 `python tools/town_evidence.py --check` 重建。参考网络资料来自本机 `Citris60-Server` 的 `RequestPackets.BuildSelectCharacterOk`、`TownAndTutorialHandlers.Handle_SET_USER_POSITION`、`TownPresence` 与 `WorldAndPvpPackets`；参考适配代码不作为未经修改的官方服务器证明。

## 会话与验证边界

选角成功响应的可变会员、任务位组和教学模块被完整越过后才读取城镇字段。修正原开发响应中无效的城镇 0，并按本阶段直接入城要求声明教学模块 30 已跳过；没有实现或运行教学关卡。已有账号角色记录保持原有结构。

入场与后续移动共用原生七字节 X、Y、方向、速度。服务端要求已认证、已选角且租约仍有效；按参考 `Handle_SET_USER_POSITION` 接受客户端坐标并持久化，首次响应使用原通知 3、23、24，后续移动不重复入场。各 gate 房间按角色编号隔离，当前仅返回自身，不广播其他玩家。2026-12-12 已接入方向按下/松开、实际城镇积分及 Rest/Move 装备层，详见[通用角色动作调研](character-actions.md)。

Python 自动化独立读取 PVF、IMG 和 ANI，在 0、500、1000、1500、2000、2500ms 比较整幅 640×480 像素，包括右侧公会入口图像；同时验证真实页面入场、返回、再次进入及租约，检查错误位置和未选角请求被拒绝。全量十份 TWN 通过，TIL 的一份原始截断诊断单独保留。

玩家回归使用服务端真实创建的角色入场，检查第二个槽位不会误用列表首位角色、九层外观可见且锚点一致、前景绘制顺序、实际等级姓名与脚底光圈像素。采样时刻直接从当前 PVF 的 Rest 帧延迟读取，当前是 0、600、750、900、1050ms，不能假定四帧等长。选角预先推进到第二帧、房间推进到第三帧后返回再进入，仍必须从新入场的第一帧开始。NPC 不创建；玩家站立外观的可见性不再被排除在场景检查之外。

这些验证证明上述输入和消费链。**尚未运行原客户端进行同场景动态逐帧比较，不能据此声称已验证与原版每一帧完全一致。** 镜头运动、玩家动作、HUD、声音、公会状态切换与联机玩法继续在本阶段范围之外。
