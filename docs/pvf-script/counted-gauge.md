# CustomUI 装填数量与技能余次

依据 [散打与武神所用本机 Citris-60](striker.md) 的 raw-exe/DNF.exe，PE32 基址 00400000，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。本文的地址是虚拟地址。该界面由职业每帧通过角色虚表 +6AC 调用 4DB8E0，不是新脚本标签。

## 调用与所有权

[游戏侧 CountedGauge 和 PlayerCharacter::counted_gauges](../../crates/game/src/jobs/common.rs) 提供本帧的槽位序列。[副本场景](../../crates/client/src/dungeon.rs) 只提交当前角色的序列。[客户端 counted_gauge::draw](../../crates/client/src/dungeon/counted_gauge.rs) 按提交顺序绘制。槽号来自调用者，空槽不压缩。装填、扣除、到期、切换弹种、接收网络通知和换房保留条件都由所属职业维护。界面不持有余量，不创建 OBJ，不发送消息。取消提交即可在下一帧撤去该槽。

|+6AC 参数顺序|Rust 字段|4DB8E0 读取方式|
|---|---|---|
|1|slot|每行 5 槽，左上锚点为 (75 + 58 × (slot % 5), 380 − 33 × (slot / 5))，界面坐标由公共画布转换到屏幕|
|2|icon|icon.img 的原始帧号，灰色时取下一帧|
|3|elapsed|表盘已过毫秒|
|4|duration|表盘期限毫秒，为 0 时四段均取第 16 帧|
|5|stock|−1 省略次数底框和数字，0 仍画 ×00，职业可在耗尽时撤去整个槽|
|6|highlight_ms|亮框独立计时，负数使用灰色图标及数字并跳过亮框|
|7|fade|真时在 500 ms 内将亮框透明度从 255 降至 0，假时每 250 ms 在 0 和 255 之间往返|
|8|red|真时四段表盘取 redgauge.img，假时取 gauge.img|

6D9FF0 → 6DA062 的柔化肌肉与 72DFD0 → 72E01E 的幸运棒棒糖分别提交图标 14、6。二者使用各自附加的剩余次数和期限，亮框参数为 10000、1、0。复用 CommonSkills::counted_gauge 可过滤已消耗和已到期的这类附加。神枪手的 705092、7051A6、7052E1、705334、7053F0 也调用 +6AC，其中 705060 分支把表盘已过时间和期限都置零。

男女神枪手的手雷 56、57、58 经 `704FC0…70509C`、`728FD0` 检查已学习和剩余装填量。依次取 0、4、2 号图标，表盘两项为零。`7013D8` 初始化时间，`718201…71822C` 以当前时钟加静态列 5 设置下一次投掷时间。[grenade_gauge](../../crates/game/src/jobs/gunner/common/ordnance/mod.rs) 从实际装填记录提交剩余量与亮框，投尽后撤槽，后续各项前移。与[属性及异常图标](../resources/status-icons.md)共用布局时保留各自图集。

`7050AF…7051AC` 在最后一个有库存的手雷之后、G 系列之前提交 [C4远程炸弹 77](at_spitfire_catalog.md) 的图标 12。使用准备时取到的期限和当前附加计时，库存为零仍显示。亮框参数为 10000、1、0。见[C4 原版指令抽样](evidence/at_spitfire_hud.json)和[两职业状态回放](../../crates/game/src/jobs/at_gunner/spitfire/catalog_test.rs)。

## 原版绘制与验证

4E38D4…4E3983 登记六个图集。4DB921 按次数决定是否追加 frame.img 的第 3 帧。4DB942 决定表盘图集。4DBA39 经 BC7400 取已过的 60 格，依次从四段各 15 格扣除，BCBC60 以 (0,11) 为锚点顺次旋转。4DBB86 和 BCBAF0 画图标及数字。4DBC28…4DBCEE 通过 BC7400 或 4A2510 计算亮框透明度，大于零时由 BCBBE0 叠加第 1 帧，有数字时再叠第 4 帧。

[独立清单生成器](../../tools/counted_gauge_resources.py) 从用户的 sprite_character_common_customui.NPK 仅重包这六个 IMG，写入 counted-gauge-resources.json，副本场景单独挂载。[Python 测试](../../tests/test_fighter_striker_status.py) 执行本机原指令，在查帧与绘制处记录参数。`fighter_striker_gauge_slots` 仅挂载公共清单，在 854×480 桌面画布依次提交三槽、一槽、空槽，比对原指令的坐标、图集、帧号、透明度与局部重绘。其[三槽样本](../../artifacts/striker/gauges.png) 是接口验证数据，不表示具体职业同时具备这些装填状态。
