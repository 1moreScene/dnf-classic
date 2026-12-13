# 城镇内其他玩家的显示与移动

使用同一服务端和两个不同角色。两人各自在赛利亚房间时只能看到自己。向下出门进入艾尔文防线同一街道后可以互相看到。回房、换区、返回选角和断开连接都会将该角色从其他人的场景移除。

## 区域与会话

- `Town::login_area` 和客户端、服务端的私有区域判断共用 TWN 的 `Area::is_gate`。`[gate]` 是私人房间，`[dungeon gate]` 仍是公共区域。依据见[房间与入场](seria-room.md)及[城镇脚本](../pvf-script/town-map-tile.md)。一个角色同时只有一个租约，私人房间不进入公共区域成员表。
- [TownPresence](../../references/Citris60-Server/src/Citris60.Server/Session/Town/TownPresence.cs) 的 `SameArea` 检查 Visible、Channel、Town、Area 和 PrivateOwner。当前 Rust 服务每个实例一个频道。[服务端](../../crates/server/src/town_presence.rs)在更新位置或切换区域时持有同一把 Store 锁。本人入场和原有成员的增量通知按这次变更排序。写 TLS 前释放所有成员与队列锁。断线、返回选角、切换区域均释放原区域的队列。
- [位置命令](../../references/Citris60-Server/src/Citris60.Server/Handlers/Core/TownAndTutorialHandlers.cs)继续走频道。37 的首次入场使用登录区域，后续更新位置。38 仍须通过[门及落点校验](town-areas.md)。每次选角复用 `BuildCurrentCharacterInfo` 对应的本人身份包，后续等级变化刷新该身份。背包、进度和详情不向其他玩家转发。
- 参考服务的 `Enter` 还向同频道分发身份和活动信息，`LeaveLocked` 向频道分发离线信息。城镇场景只显示同一公共区域的角色，跨区邀请和队伍状态另由[组队服务](party.md)投递。取消组队选图时，客户端先按同区域的本人通知 23 更新位置，再核对通知 24 中的本人记录。单人进图时，服务端在移出街道前清理组队请求，同街道由城镇服务通知离场，跨区待处理邀请由组队服务通知。
- 参考队列上限为 8192 帧、4 MiB，满时优先移除旧移动。公共区域的频道读取采用项目网络线程已有的 20 毫秒轮询间隔，单次读取内部保留半包，仍执行原有 120 秒空闲超时。客户端每 20 秒检查并发送频道保活，持续有对等动作待发送时也会检查计时。间隔是项目调度选择。

## 固定版本证据

`raw-exe/DNF.exe` 基址 `0x00400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。通知表在 `0x438438`，虚表在 `0xD0A8C4`。[区间摘要及表项](evidence/town-area-exe.json)可由 `python tools/town_area_evidence.py --check` 复核。地址均为映像虚拟地址。

| 消费入口 | 固定版本观察与本次范围 |
| --- | --- |
| USERINFO 2，`0x423C7C` | `0x423D12/0x423D31` 按两字节 ActorId 查找或建立记录。子类型 0 在 `0x424771` 后读取姓名、职业、成长、等级和外观，`0x4249E5..0x424A17` 读取外观行。沿用[身份布局](character-growth-session.md)和 [AdaptUserInfo](../../references/Citris60-Server/src/Citris60.Server/Proto/Core/CitrisCompat.cs)。身份本身不创建可见角色。 |
| USER_STATE 3，`0x42566A` | u8 数量，每人 u16 ActorId 和 u8 活动状态。`0x42572B..0x425767` 在城镇模式对 0、5、6、7 之外的状态调用 `0x51DAA0` 移出场景。本项目使用状态 0 表示普通城镇状态，组队服务在选图时发送状态 1。 |
| 通知 6，`0x425954` | `0x4259C5` 调用 `0x56E290`，按 ActorId 解除引用并删除角色记录。 |
| USER_MOVE 22，`0x428FBD` | 两字节 ActorId 后跟位置命令的七字节。`0x429066` 排除本人，`0x4290E2` 检查对象在当前场景，`0x429111` 调用虚表 +1B4。未知角色和已离场角色不能由移动复活。 |
| USER_AREA 23，`0x42914B` | `0x429261` 取虚拟角色，`0x429286/0x42929B` 比较城镇和区域。同区调用 `0x51F090` 添加，异区调用 `0x51DAA0` 移除。同区按 +B8/+BC 检查和修正落点，再由 +90 定位、+1B4 以速度字零处理方向。 |
| AREA_USERS 24，`0x429427` | u8 城镇、u8 区域、u16 人数。每行 u16 ActorId、u16 X、u16 Y、u8 方向、u8 显示状态。`0x4295AB` 切换地图，`0x42966B..0x429708` 查找身份、取对象、入场并定位。其他玩家经 `0x42973B..0x429793` 再设坐标和初始朝向，方向 3、6、9 向右，2、8 经 `0x521C80` 被忽略，其他值向左。新对象的初始朝向向右。当前服务按参考 `TownPresence.Enter` 发送显示状态 3。 |

`0x56DED0` 首次取对象时在用户记录 +284 建立虚拟角色，虚表 +1A4 指向 `0x4B9F20`。+1D8 的 `0x4B3CA0` 安装职业动作。`0x460E90` 选择外观槽 0 至 10 和 19，+1A8 的 `0x4B1490` 跳过 19。原客户端空槽函数 `0x4DABF0` 与参考服务端 `AppendDefaultRosterAppearance` 有差异，例如鬼剑士槽 9 分别为 27900、27000。为与项目本人当前显示一致，其他玩家也使用已有选角外观补足空槽，已下发的外观按槽优先。完整装备换装和空槽原版像素一致性未验证。

+8C 的 `0x4B17A0` 同步当前坐标、目标和前帧坐标。+1B4 的 `0x4B1170` 进入[公共移动预测](character-actions.md)，`0x4B6FF0` 经 +1D4 选择静止或移动，其他玩家经 `0x4B72E2` 的 +1F0 调用 `0x4B1CC0` 追赶目标，再保存上帧位置。场景复用普通物件层的地面 Y 排序，各角色有独立 ANI 时钟。姓名、等级走 `0x4B52D6..0x4B5880` 对应的现有绘制，光圈按 `0x4B2931` 只给本人。其他玩家没有本机输入、镜头、门触发、HUD 或战斗结算权。

本机 REA 静态记录保存在 `artifacts/town-presence/rea.json`，Ghidra 12.2。以下记录配合上述原始地址复核，未运行原客户端做双端逐帧比较。

| 记录 ID | 函数范围 |
| --- | --- |
| `ev_cb96f780bde5d8cd9cc478cb89a977eb3f07998f34a4ca6884f666e026a2031a` | 对象创建、删除、移动目标、帧更新和光圈 |
| `ev_4a688af7f72150651ebe974d5754b0ab1e73abe1cd2b5d3ba1e738e975fba418` | 定位、朝向、动作、外观分派 |
| `ev_3a15318d480efd4350370568900af073ebf7b76f3c59ab76ac104e9d7251233c` | 外观槽筛选、穿戴和职业动作 |
| `ev_4990a7fdf277ce96ceebec1b2b1906676bc4148c92dffc8da162a65aa2767003` | 按职业和槽号查询默认物品 |

## 自动化测试

按[城镇区域构建步骤](town-areas.md)准备后运行 `python -X utf8 -m unittest discover -s tests -p "test_town*.py" -v`。可通过 `DNF_TEST_CLIENT`、`DNF_TEST_SERVER`、`PEER_PROBE` 指向独立构建目录的程序。设置 `DNF_TOWN_CAPTURE` 可保存离屏图和检查点。

- [协议测试](../../tests/test_town_movement_protocol.py)独立构造名单，包括低字节相同的 ActorId、重复行、缺少本人、截断和区域不符。
- [城镇视野测试](../../tests/test_town_presence.py)使用临时 TLS、SQLite 和真实 Rust 服务端。两台离屏客户端按键走出房间，分别验证既有玩家和新人的视角。独立 Python 连接检查三人跨区、半包期间推送、离场、断线、换角和等级更新。六职业用例由一台离屏客户端和五条 Python 连接检查脚底排序、朝向和房间往返。未做高并发压测。
