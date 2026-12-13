# 被动对象与本地角色相遇时的透明度

## 两个入口写入同一标志

Citris-60 的 OBJ 标签 `[transparent on meet player]` 和创建对象时的编号分派都写实例的 `+0x7E5`。脚本先赋值，随后部分编号会强制开启。后续相交判断、计时、颜色和绘制共用一条路径。

| passiveobject.lst 编号 | 原始脚本 | 声明 | 工厂强制开启 | 主体来源 |
| --- | --- | --- | --- | --- |
| 273 | `MapObject/Obstacle/BurntTree0.obj` | 缺省 | 是 | `[basic motion]` → `Map/Lorien/Animation/BurntTree0.ani` |
| 5000 | `MapObject/Obstacle/Barrels.obj` | 1 | 否 | `[basic motion]` → `Map/HendonMyre/Animation/Barrels.ani` |
| 8814 | `ActionObject/BreakableObject/PvP_Totem.obj` | 1 | 否 | `[basic action]` → `Action/PvP_Totem.act` → `[BASE ANI]` |

洛兰 `map/lorien/s3.map` 的 `[passive object]` 中两条记录为 `273 513 194 0` 和 `273 669 289 0`。它们使用同一 ANI，分开保存状态。该 OBJ 的 `[width] 80 15` 和 `[pass type]` 不参与这里的相交计算。地图装饰动画也不因使用树木图像而自动开启。

## 同版本证据与字段

`raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。`dnf-client/Script.pvf` 的 SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。下列地址均为该 EXE 的虚拟地址。可在 [REA 记录](evidence/meet-player-rea.json) 中按 `parameters.procedure` 定位，在[分段摘要](evidence/dungeon-exe.json) 中按 `transparent_on_meet_player` 和 `cutscene` 复核字节范围。

1. `0x90DD53` 将脚本字段 `+0x17A` 初始化为 `0xFF`。`0x901819…0x901869` 用 `0xE9B1B4` 的标签文本匹配，读取一个整数，零写 0，非零写 1。项目中 `PassiveObjectDocument.transparent` 用 `Option<bool>` 保留未声明、显式关闭和显式开启三种情况。
2. `0x610710` 的 273 分派经 `0x6108FB`、`0x61A194` 字节表、`0x61A16C` 跳转表到 `0x6123A8`，构造路径为 `0x5EDFF0 → 0x49C040 → 0x4AC130`。类型 `+0xB4` 为 `0x21`，`+0x7E5` 初始为 0。`+0x7E8` 保存状态 3，`+0x7EC` 保存起始时间 0，`+0x7F0` 保存 alpha 255。
3. `0x49C132 → 0x4ADF60 → 0x4AC6E0` 安装声明。`0x4ACEEA…0x4ACF26` 读取虚表 `+0x35C` 返回结构的 `+0xB8`，值为 `0xFF` 时跳过，其他值写入实例。273 在构造返回后再经 `0x6123D3 → 0x61086D` 写 1。5000 走普通构造，保留脚本赋值。测试在私有映像内逐笔捕获两者的写入顺序。
4. `0x610855`、`0x61086D` 的赋值覆盖多个构造分支。对 0 至 65535 的整数逐一运行原工厂分派并检查分配后的指令，共有 420 个编号走这两处赋值。这个数量描述工厂分派范围，不表示 PVF 实际登记了同样数量的可见物件。通道构造 `0x6106B0` 也设置标志，当前洛兰通道仅有模式附件，缺少目标主体时跳过。
5. `0x5EE005` 安装虚表 `0xD4CB04`。其 `+0x14` 经 `0x4ABD50` 进入 `0x4AB760`。`+0x60` 由 `0x4083F0` 取得列表持有者。首项遍历 `+0x90…+0x94` 的对象，依次检查类型 `0x4A5CA0`、开启标志与当前主体动画 `0x4A6B90`。`+0x258` 调用 `0x4F8790` 与 `0x10DC134` 指向的本地玩家比较。相交总数写入 `0x1091F8C`。

## 帧边界、计时与颜色

`0xAD61F0` 从当前 ANI 帧位移加 IMG 裁剪原点计算各边到锚点的距离，结合图像尺寸和轴缩放。翻转轴两端取两者较大值。树桩 `Map/01obj107.img` 第 0 帧的位移为 (−40, −90)，裁剪原点为 (2, 18)，尺寸为 97 × 104。在 (669, 289) 处，左右各向内 15、顶部向内 15 后，横向边界为 (646, 713)，纵向为 (232, 321)。

`0x4F8790` 要求角色的 `Y + Z + 下沿距离` 严格处于纵向范围内。横向要求角色左端或右端严格落在范围内，或角色两端在物件两边之外且严格覆盖整个范围。恰好相等时保留这三条分支各自的比较条件。

`0x4AB8D9…0x4ABA00` 在相交时由状态 3 转入 0，淡出完成进入 2。离开时从 2 转入 1，恢复完成回到 3。过渡期间改变方向不会打断当前段。每次过渡计算使用当帧的 `max(5, 100 − 15 × 相交数)`，由 `0xBC7400` 在 200 毫秒内与 255 线性插值，`0xC5C294` 截断为整数。单棵树遮住角色时 0、100、200 毫秒的 alpha 为 255、170、85。离开后相交数变为零，恢复段对应 100、177、255。

`0x4ABA00…0x4ABA32 → 0xAD79D0` 使用 `0xFF000000` 掩码更新当前动画 `+0x88`，递归处理附加动画，保留 RGB。`0xAD9230` 内的 `0xAD95A4` 传入当前帧，`0xAD5C70` 在 `0xAD5D31` 读帧内颜色并传给 `0x54A6C0`。这是本地画面更新，已核对的调用路径中没有相应的网络收发或伤害结算。

## 项目接入与复核

- [公共逻辑](../../crates/game/src/passive_object/visibility.rs) 处理编号、帧边界和透明度状态。[场景更新](../../crates/client/src/map_objects.rs) 在继承动画时钟后取本地角色与物件主体，先统计全部相交实例，再更新每个实例的动画层。地图对象持有各自状态。角色生成的对象按角色槽和实例号保存，回收后清除。相机移动与控件重建都不重置过渡。
- [绘制](../../crates/client/src/controls.rs) 在当前帧副本上写入 alpha，随后应用控件已有透明度。共享 ANI、IMG、通行表和角色碰撞保持独立。
- `python tools/dungeon_evidence.py --check` 核对版本及指令片段。`python -m unittest discover -s tests -p "test_meet_player.py" -v` 运行[原指令对照](../../tests/reference_meet_player.py)及[客户端像素测试](../../crates/client/src/action_test_visibility.rs)。资源准备见[洛兰首房](dungeon-session.md)。
- 原指令实验在独立内存里提供已解码帧、坐标、时钟和非观察者条件，隔离文件加载和其他初始化。逐帧比对相交数量、颜色高字节及原 RGB，覆盖翻转、缩放、计时回绕、边界、反向和 1 至 8 个物件。客户端测试以真实树桩、木桶、图腾绘制，额外在内存中移除木桶标签或改为 0，对比同一时刻不透明与隐藏物件时的画布，逐像素复核各通道。动作生成对象测试另外添加一个负层附件，验证主体选择、共享计数与回收。
- `cargo build --locked --workspace` 后运行 `python tools/verify_meet_player.py`。脚本使用临时数据库启动项目服务端，由正式客户端选图，等待服务端给出 MAP 4 后检查行走中的透明度。`artifacts/dungeon/meet-player/walk.json` 每行依次是采样序号、角色世界坐标、两棵树的 alpha，同目录保存 `walk-before.png`、`walk-behind.png` 和 `walk-after.png`。
- 两份显式声明的 OBJ 同时写有 `[pvp room transparent value for observer] 100`，对应 `0x4AB760` 开头的独立分支。本次只接入普通本地玩家。没有验证原版完整进程中的逐帧画面、旁观模式或其他尚未接入的专用对象生命周期。
