# Citris-60 怪物与 APC 音效、台词和气泡

核对 [monster.lst 的 656 个 ID](../../artifacts/monster-audio/monsters.tsv) 和 [aicharacter.lst 的 202 个 ID](../../artifacts/monster-audio/apc/templates.tsv)。[离线检索页](../../artifacts/monster-audio/index.html) 可以按编号、名称、台词正文、声音标签和路径筛选。怪物与 APC 分别计数，同一对象可同时缺声音和气泡。

## 缺哪些声音

**100 个怪物 ID 关联 134 个项目未挂载的声音标签，缺 228 个不同 WAV 路径。** [逐标签清单](../../artifacts/monster-audio/monster-gaps.tsv) 保留每项的 ID 和来源。客户端逐项请求这 134 个标签，均返回 `unmounted audio tag`。只有部分动作或声音分支受影响，不能据此判断整只怪物无声。

| 纳入核对的来源 | 涉及缺挂载的怪物 ID | 未挂载标签 | 证据 |
| --- | ---: | ---: | --- |
| 怪物脚本及依赖 | 26 | 44 | [3,216 条声音声明](../../artifacts/monster-audio/script-sounds.tsv) 有 1,174 个不同标签。用游戏的 Motion 读取 874 份 ACT，读到 41 个缺项，其余 3 个来自 OBJ 创建 |
| 原生构造 | 73 | 80 | [构造器记录](../../artifacts/monster-audio/soundflow/native.tsv) 中 943 行为同一槽单次固定赋值或直接播放。多次覆盖与未确认用途的字段另列 |
| 项目已有播放调用 | 10 | 10 | [调用位置](../../artifacts/monster-audio/callers.tsv) 包括摩震的猎犬、魔笛使者皮特、普通型玩具士兵、罪恶布法罗安佩特等 |
| 原版同一分支请求台词和声音 | 3 | 2 | 犬使摩震 1072、55012 的 `MYOJIN_WHISTLE` 和魔笛使者皮特 1077 的 `R_PIPE_ATK` |

前两项合并为 99 个 ID、124 个标签。后两项与前两项重叠，合并去重后增加 1 个 ID 和 10 个标签。只有 `DIRE_THOUGHT` 和 `MOUSE_RUSH` 已有全部样本文件，仍缺声音标签。另有 55 个脚本标签在原 XML 或原包就存在缺项，其中 5 个仍有可用分支，均未计入项目缺口。

**另查到有资源却缺少调用的情况。** 1 号哥布林的构造链 `7B4B20 → 849F60` 为进场、受击、死亡写入 `R_GOBLIN_TALK`、`R_GOBLIN_DMG`、`R_GOBLIN_DIE`。样本已挂载，项目未给这个 ID 登记对应声音。原版 `4A8980 → AD8290` 处理主动画和附层的帧声。项目读到了 ANI 的 `[PLAY SOUND]`，怪物本体未见 `take_frame_sound` 消费。排除独立末动作后，[12 个 ID 的 36 处帧声](../../artifacts/monster-audio/soundflow/ani.tsv) 涉及 16 个已挂载标签。ACT 有独立声音路径，不能由此断定同一动作完全无声。

[原生构造和动画复核](../../artifacts/monster-audio/soundflow/review.md) 记录槽位、消费者和例子。203 个 ID 有构造声音未找到同名脚本或代码，须按实例再查。另有 [虚表候选](../../artifacts/monster-audio/callbacks.tsv) 涉及 71 个有缺挂载标签的 ID。扫描限制在 `7AB000..87FFFF` 和至多两级直接调用。没有其他证据的候选未计入上述 100 个 ID。

## 台词、气泡与同时播放的声音

[怪物发言](../../artifacts/monster-audio/script-speech.tsv) 共 1,250 行，含 MOB 726 行、ACT 的 `[SPEECH]` 471 行及 `[SAY SPEECH]` 53 行。1,244 行引用词条，6 行直接写有文字。210 行有 ACT 同帧声音，其中 **10 个 ID 的 22 行**关联项目缺项。例如 56410 尚武者伦茨的“发！”“击！”“拳！”都有同帧声音缺项。原版 `501510 → 539A70` 负责文字，声音另行提交。同帧的音效可能是攻击或环境声，未逐句辨音，不能把这 22 行直接当成缺少配音。

**至少 72 个怪物 ID 缺少特定事件的发言请求。** [第 24 组 on etc](../../artifacts/monster-audio/speech/missing.tsv) 涉及 71 个 ID 和 79 处调用。[其他场合](../../artifacts/monster-audio/speech/extra.tsv) 涉及 7 个 ID，其中 6 个重叠。通用概率发言仍可能显示相同词条。详见 [逐分支核对](../../artifacts/monster-audio/speech/review.md)。

- 711 锤王波罗丁的攻击原槽 3 在 `80DB14` 请求“你！”“给我！”“跪下！！”，在 `80DB49` 播放对应声音。[项目代码](../../crates/game/src/dungeon/battle/knights.rs) 已轮换这三段声音，缺同次发言。
- 1072、55012 犬使摩震原槽 5 的“宠物们，出动吧！”和口哨声缺少调用，口哨声原包有、项目未挂载。另一句“咬他！”的 `MYOJIN_ORDER` 在原 XML 就没有登记。

## APC

- [声音](../../artifacts/monster-audio/apc/sounds.tsv) 共 296 个标签，287 个离线混音有信号。**项目缺 5 个，关联 11 个 APC**。分别为 `BAT_FLAP`、`FT_AVATAR_HORROR_03`、`BELZEBUITE_SKILL_CRASH`、`HEDGEHOG_HIT` 和 `MATEO_FLY`。其中 10 个 APC 有相应事件或动作 AI 返回声明，606 只见快捷物品引用。另有 4 个原档缺项。
- [台词](../../artifacts/monster-audio/apc/speech.tsv) 共 1,189 行，分布于 171 个 APC。其余 31 个在原版没有台词行。AIC、AI、KEY 未发现逐句配音声明。职业动作、被动对象和投掷物都可能独立发声。
- **42 个 APC 的 67 行需分别看待**。3 行缺原词条，其中 10602 史莫克将军消失时概率为 10%，10202 和 10203 死亡时概率为零。2 行缺概率、5 行键越界、3 行缺 KEY。剩余 54 行未见相应 AI 返回，只作触发条件待核。详见 [APC 复核](../../artifacts/monster-audio/apc/review.md)。

## 验证范围和复跑

[资源核对](../../artifacts/monster-audio/summary.json) 逐字节比对原客户端和项目读取的 18,328 份怪物相关 PVF 条目、[7,313 份 APC 相关条目](../../artifacts/monster-audio/apc/summary.json) 及相关词表。两者范围有重叠。按 [database.rs](../../crates/client/src/audio/database.rs) 的 109 份清单核实实际挂载。398 个 NPK 的 3,860 个样本在原版 46 个 SoundPacks 里都有一致正文。按原 XML 首次登记、RANDOM 和 GROUP 分支分别检查，[2,156 个完整样本标签](../../artifacts/monster-audio/mix.tsv) 每个单独请求均有非零信号。

[离屏绘制](../../artifacts/monster-audio/balloons.tsv) 逐行调用项目词条读取器及 MessageBalloon。独立场景使用 `Canvas::desktop()` 的 854×480 画布，核对首行文字控件、与空场景的像素差异和三秒回收。怪物 1,250 行、APC 1,186 行均通过，APC 其余 3 行无正文。另有 [7 项客户端回归](../../artifacts/monster-audio/client-targeted.log)、[4 项怪物回归](../../artifacts/monster-audio/game-targeted.log) 和 [89 个地图 APC 模板回归](../../artifacts/monster-audio/apc/game-test.log) 通过。

未登记的 [200 份 MOB](../../artifacts/monster-audio/unregistered.tsv) 和 [12 份 AIC](../../artifacts/monster-audio/apc/unregistered.tsv) 单列。[依赖检查](../../artifacts/monster-audio/dependencies.tsv) 留有 50 处未解析引用、1 处不完整声音声明及 `scream_base.ani` 的 `GRAPHIC EFFECT 6`。另有 5 行声音、6 行发言超出主动画帧数，1 份 ACT 没有主动画。未穷尽原生动态选音、装备触发、网络两端及每个战斗分支，未做全量实战听音。

在仓库根目录使用本机 Citris-60 和已安装的离线依赖执行以下命令。输出在 `artifacts/monster-audio/`。原生发言缺口和 Rust 调用处经过本次人工核对，后续代码变化需重审对应分支。

```sh
.venv/bin/python tools/audit_monster_audio.py
.venv/bin/python tools/check_monster_audio.py
.venv/bin/python tools/report_monster_audio.py
```

| 核对来源 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Citris-60 Script.pvf | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 项目 Script.pvf | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| audio.xml | `bbdb4aa8f37593ed597f2752840f2a298dcbb0309852abec98fc2f08b2e202fb` |
