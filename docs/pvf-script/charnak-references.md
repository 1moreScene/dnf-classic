# 斯顿雪域的动画与粒子缺失引用

版本和 SHA-256 见[斯顿雪域](charnak.md)。经 `version_manifest.load_sources()` 定位的 Citris-60 和项目 PVF 中，七份直接引用文件的解密内容逐字相同。按声明文件所在目录展开，21 条引用指向 19 个两边都不存在的完整路径。未发现 Rust 把下列引用拼到错误目录。

| 对象 | 原声明与实际影响 | 原入口及 Rust 对照 |
| --- | --- | --- |
| 图腾 8440、8442 | 共用 `Particle/totem_particle.ptl`。六个 ANI 写成 `totem_pltcle0…5`，同目录实际是 `totem_particle0…5`。缺失的是销毁碎片，主体和子物件仍有各自的 ACT。 | 4ACF86 登记 +7A0，4ADBC9…4ADC33 销毁时发射。见 `passive_object.rs` 的 `emit_destroy_particle`。 |
| 投弹 30423 | `monster/toy/particle/dropbombtail.ptl` 引用本目录上一级的 `Animation/DropBombTail1…3.ani`。同名文件在 `character/gunner` 下。主体和销毁粒子另有显式跨目录引用。尾焰缺图不阻止下落和创建 30424。 | 66352F 使用 OBJ 目录及 DBF774，663239…6632E4 独立创建爆炸。见 `passive_object/drop_bomb.rs`。 |
| 封印门 30518、30519、30528 | `[string data]` 前两项为空，第三项为 `Particle/BarrelDestroy.ptl`。四个同名模板均在 `monster/cosmofiend` 之外。缺失粒子不撤销耐久阈值、门的附层或守护者。 | 607020 → 49C150 → 61F6A0，61F74A 按 OBJ 目录查找，+8E8 留下未装入模板的发射器。Rust `breakable.rs` 此槽为空，`breakable/seal.rs` 对应 6C24A0、6C52B0。 |
| 美杜莎莎 56036 与 8061 | `RangeAttack.act` 的八个 `[SUB ANI]` 在怪物目录缺失。主体 `RangeAttack.ani`、攻击资料和第 0 帧创建 8061 仍有效。8061 目录虽有 `snake0…7.ani`，其 `body.act` 只用 `body.ani`，第 0、1、2 帧经 `Effect.ptl` 发射 `StoneSmoke.ani`。 | AF42A1 取 ACT 目录，AE828F 与 AE8383 分别构造主体、附层。见 `passive_object.rs` 的 `AttachedClip::for_motion` 和 `dungeon/battle.rs`。 |
| 寒冰潜伏者 56452 | `slotor1/action/Sit.act` 缺主体 `../animation/Sit.ani`。坐起动作仍存在，主动画帧号为 −1，不能通过 `[FRAME] 1 1`。该行为不会抽取攻击 8 或 7，其他 AI 入口另计。 | 51255D 保存 ACT，4C96B5 请求坐起，4CC5A7 检查结束。Rust `dungeon/battle.rs` 保留 ACT，`battle/reaction.rs` 和 `battle/peer.rs` 共用正常状态 1。 |

## 寒冰潜伏者的倒地恢复

9307 第 2 行是 57 级普通怪物。其 CNAIMonster 虚表为 DF48A4。4C9660 使用 +390、+3BC 判断坐起动作是否存在。该行没有直接的 `[sit motion]`，但 5124DF → 4B0D20 读取 `[sit action]` 后将 ACT 存入 +1B9C，+3BC 的 7A6920 会返回它。AE8269 → ADE260 → ADDF90 查不到指定 ANI，ADE024 置结束位，AE82B1 仍然保存主体指针。

| 阶段 | 原指令与观测 |
| --- | --- |
| 倒地恢复 | 4CCB7B…4CCC34 在倒地动画结束后调用 4C9660。存活、无眩晕和睡眠、没有更高优先级请求时，控制席经 4C96B5、4FC5B0 排队，51E1F9 → 4FD040 发送 05h 状态 1，参数长度为 0。若两种坐起声明都没有，则 4C969F 直接请求状态 0。 |
| 接收坐起 | 942C54 按双标识查找，942DBE → 7AD0C0 → 50EF20 → 4CA0D0。4CA332 安装坐起，4CA352 → 4F9970 → 4A6BB0 → AE4D40 → AD9BC0 清除结束位，帧号仍为 −1。50F1C5 的 +5F4 指向 500A60，此普通身份不创建领主冲击波。 |
| 下一次动作更新 | 4A8B4D → AE7840 → ADABE0 → ADA970。ADAA15 或 ADAA36 发现无帧，经 ADABA7 → ADA6A0 → ADABCD 再次置结束位。AE78E1 → AE4FA0 实参为 −1，AE529B → AFD3E0 的帧判断失败。此时 7AC9C3 → 4BAB60 也不接受状态 1 的周期选招。 |
| 恢复站立 | 4A8B75 → 7AD8A0，7ADB0E → 50D200，50DEEA → 4CBD70。4CC5A7 读取 ACT 主体的结束位，4CD001 再请求无参状态 0。4FC5B0 对观察席拒绝请求，仍等控制席的 05h 到达。4CA15D…4CA1AF 恢复待机主体。 |

原项目将查不到主动画当成没有坐起声明，导致省略状态 1，并拒收该状态。现在仅在已装入的坐起 ACT 引用缺失主体时保留空帧。普通 ANI 入口仍拒绝空表。`animation.rs` 先重置，再于首次更新标记结束。无帧期间没有主体攻击框、受击框和帧触发。`client/src/dungeon/combat.rs` 跳过主体装图及影子，独立附层和异常层仍按自身时钟绘制。

## 验证范围

`4B07E0 → 93B340 → 93DAD0` 以调用者目录和文件名查询 PTL。93DAF9…93DB11 查找失败返回。912C87…912CA0 经 89AA90 将 PTL 所在目录写到模板 +CC。查找成功时 93BCAF 复制到发射器 +14C，93C09B 以此目录构造 ANI。Rust `particle_scene.rs` 对上述有寿命的图形粒子保留原槽并使用 `Visual::Empty`。未把同目录近似拼写或其他目录同名文件替换进去。

运行 `PYTHONPATH=tools:tests .venv/bin/python -m unittest test_charnak_references`。探针以归档实际查找结果替代模板库，隔离内存分配与外部服务，保留目录截取、调用实参、缺图状态位和帧判断。`test_missing_sit_state` 用脚本解析后的路径衔接 ACT 和主体分配分支，将原发送函数的字段交回 942C54，执行至 942DC4。移动、音效、对象查询和底层网络读写由测试提供。比较控制席、观察席、未结束、无坐起声明四种输入。

Rust `charnak_missing_sit` 从真实 MAP 的倒地开始，走反弹和恢复、NUDP 重复投递及观察席延后接收。记录同一实例连续两次更新的无参状态 1、0，核对两侧帧号和结束位。`charnak_slots_blocked`、`charnak_slots_down`、`get_up_dispatch`、`get_up_recovery_paths` 对照缺帧和可正常播放的动作。客户端 `charnak_empty_sit_pixels` 由接收入口回放 0、4、1、0，在 854×480 宽屏离屏画面检查待机和倒地有主体像素，坐起期间未登记主体，末次待机恢复绘制。

另核对 `test_drop_bomb`、`test_seal_thresholds`、`test_open_seal` 以及 Rust 的 `odesa_drop_bomb`、`hell_party_seal_peer`、`charnak_totem_change_and_replay`、`charnak_totem_freeze`、`breakable_totem_particle_lookup`。尚未与原客户端逐帧画面和跨设备网络实测比对。
