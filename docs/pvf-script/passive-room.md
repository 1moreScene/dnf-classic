# ACT 场景判断、触发器与对象移除

使用本机 Citris-60 的脚本及原始程序。原始地址为十六进制虚地址。[证据清单](evidence/passive-lifecycle-exe.json)给出各段边界、字节摘要、调用地址和工厂表。[提取脚本](../../tools/passive_lifecycle_evidence.py)加 `--check` 可重新核对。角色、已结束召唤阵的 MOB 和 APC、现有被动对象组成此次检查的对象集合。

| 文件 | SHA-256 |
|---|---|
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| dnf-client/Script.pvf 50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| Citris60-Server 的 Net/PeerRelayServer.cs | `d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13` |

## CHECK DISTANCE

`AFAF0E → AFA625 → AFBE5D` 读两个整数，指令号为 31。执行端 `AFF626` 调用 `544B50(1)` 后没有使用返回值。`AFF663`、`AFF670` 均执行 `AF3BF0(0)`，将第一项分别传给 `4FC970` 的 X、Y 距离。两个数均保留。用 `coalmine_gate.act` 的 100、150 验证时，平面偏移 (100,100) 通过，(0,101) 失败。Z 不参与。

- 以 ACT 来源的房间为准，扫描 `+D4 → +90..+94`。成功只表示有符合条件的对象，保留此前 WHICH 的选择结果。普通 `[DISTANCE]` 仍然按候选逐个过滤。
- `4A5CA0` 检查类型掩码 11，`4FB700` 检查敌我。普通 OBJ 可以发起扫描，不作为本次搜索中的活动对象。`4FCA19..4FCA43` 排除队伍 200 至 204 及死亡对象。`4FCA65` 和 `4FCA89` 均包含边界。
- `43EE30` 沿父对象查找活动来源。`4FB734` 检查状态 15，混乱时排除主人自身及带角色掩码 111 的对象后可突破通常的队伍限制。对战场景模式 6 的专门判断和 `4FB7C1` 的额外回调未验证。

## TRIGGER 与 TRIGGER CHECK

| 声明 | 原始入口与现有行为 |
|---|---|
| `[TRIGGER] n [ON]`、`[OFF]`、`[RESET]` | `AF6032..AF6284` 和 `AEC970..AECC73`。当前动作的写入对象为行为来源。`AE3670` 只写记录的 +18，`AE36C0` 清 +10 和 +19，开关保持不变。首次安装读取 ENABLE。同版不识别 CHECK TIME，详见[严格核查](act-strict.md) |
| `[TRIGGER] [CUSTOM] a n` 后接上述操作 | `AECB20` 从来源 +7C 取对象。`AECB82 → 43EED0` 根据额外动作表查下标 a。`AECC0D` 再检查触发器 n。实例独立保存开关，进入其他动作后仍可检查，在 `4AAAFE..4AAB22` 取回对应动作时使用这些开关。自定义动作的实际表长在 OBJ 上解析，空槽不补建 |
| `[TRIGGER CHECK] n [ON]` 或 `[OFF]` | `AFBAA0..AFBCB2` 解析。`B0034C..B003CC` 对当前 ACT 读取 `AE3620`，可查到同一轮前一个触发器刚写入的开关 |
| `[TRIGGER CHECK] [CUSTOM] a n` | `B00535..B00680` 按候选查询动作。`+370` 为 OBJ 额外表，`+3D8` 为活动对象的额外表。缺失、空动作或 n 越界时直接移除候选，即使查询 OFF 也不保留。跨对象读取本轮房间快照，接收 33 时不重新决定目标 |

原读取表还包括 MOVE、STAY、SIT、DOWN、DAMAGE 和 ATTACK。DAMAGE 和 ATTACK 带动作下标。当前三类对象里，只有 OBJ 已提供可读写的自定义 ACT 表。现有召唤物使用待机 ANI，缺少相应的动作时不能命中这些条件，写入也不会替它们建立额外动作。角色职业执行器没有冒用怪物的 ACT。

## 行为受体与创建归属

- `[SET DIRECTION]` 的 `[TO TARGET]` 在 `AF6874` 读为 2。`AED2B9` 先查控制端。`AED392..AED440` 依次判断 IRDMonster、CNAIMonster 和 IRDAICharacter。`7AB3F0` 与 `4CD6B0` 优先取 AI 的 +308 后取 +2D0，最终以目标 X 严格大于受体 X 决定右向。只查询已有目标，缺席时原朝向保持不变，仍执行后面的牵引。当前召唤系统没有自动选敌和仇恨目标生产者。测试另行提供明确的目标引用。`AF694C`、`AF6994` 对应 MY DIRECTION 和 MY OPPOSITE DIRECTION。
- `[SET HP]` 在 `AF6734` 读取，`AED114` 在遍历受体前求值一次。`AED173` 直接调用 `+410(value,0,1)`，与[角色 HP 收包](../resources/character-attributes-hp.md)共用赋值、钳制和同步标记重置。行为通过 33 回放时不额外发 0C。普通 OBJ 经 `AED1A9 → 43EE70` 直接写 +51C，保留原值，不触发受击音效和 ON DAMAGE。召唤物没有独立 HP 执行器。
- `[CREATE PASSIVEOBJECT]` 的 `[USE TARGET TEAM]` 在 `AF515D` 读入。`AEB876` 置标志，`AEBA74` 把受体作为实际创建者，默认 `AEBAED` 取来源。带 PTL 的分支见 `AEBC1B`、`AEBC90`。预警完成时 `6CBDC5` 取 +528，在 `6CBE6D` 或 `6CBEB9` 创建子对象。显式队伍优先，未指定时继承创建者。
- `4FA44E..4FA470` 先写创建者，`4FA528..4FA55C` 再写本机网络号及新对象号。接收 15 时用已回放的 ACT 核对创建者、控制席位、编号和等级，已消费的声明不能再次创建。现有召唤物没有独立网络号，不能为它们补造 15 或 33 的独立身份。中继只按既有协议转发。

## 移除、碰撞与命中历史

`AFAF90..AFAFEC` 分开登记 `[ON DESTROY OBJECT]` 和 `[ON DESTROY ME]`。`AE6BE7 → AE5B70` 由控制端接收移除事件，`AE5D9D` 对 ME 比较自己和移除对象。`AFAD72` 的 `[WHICH] [DESTROY OBJECT]` 由 `AE5DBB` 取得本次移除的实际实例。已回收对象不再进入普通选择集合。自己管理的对象在回收前派发。召唤物、队友及其 OBJ 通过相邻房间快照发现移除，保留最后可见的身份和坐标。快照间创建又消失的外部实例、同一轮多个移除的先后顺序尚未核对。

`4AB3D6` 的 +1B4 是 `4FC030`，读取已有的[命中历史](../../crates/game/src/combat/hit_history.rs)。`4F93AA → 4FEC00` 写入，重装攻击时重置。角色已被该实例命中过，移动碰撞仍可销毁来源，但不重复递交 13。显式 APPEND HIT 沿用自己的入口。

`4FB560` 读取的是 +4AC 的通行名单。`4FC910` 的调用点在 `62075E`、`625E2F`、`629912`、`62F7F2`，`4FEB12 → 4FBC00` 移除引用。其中 `625E00` 的 CNDragonHeadFrontNentan 比较新被动对象号，`6298E0` 的 CNFreezingLuna 和 `62F7C0` 的 CNSpaceFishLair 比较怪物对象号。详见[机关通行名单与实例创建](object-pass-list.md)。

## 复核

[原指令测试](../../tests/reference_object_position.py)运行 AFED70、4FC970、4FB700 和 AE3620、AE3670、AE36C0，替换已知类型转换、存储、模式和空回调。[房间探针](../../crates/game/examples/object_lifecycle/room.rs)读取原始门、反射柱、8440 和 8441、石像和 30389。跨槽查询使用原 ACT 加测试动作表，跨角色创建用两个对象世界验证，不等同于双进程传输。实际 8854 → 30389 回环见[联机生命周期](passive-lifecycle.md)。

[逐文件清单](generated/object-gaps.json)覆盖 4,044 份 OBJ。相对上轮 3,666 份，本轮有 3,716 份通过一秒推进。按此前首个错误分类，跨动作 TRIGGER 新增 13 份，TO TARGET 12 份，CHECK DISTANCE 和 TRIGGER CHECK 各 8 份，SET HP 5 份，USE TARGET TEAM 3 份，DESTROY OBJECT 1 份。另有 21 份推进到下一项诊断，仍计入 328 份未通过对象。没有此前通过而本轮失败的文件。通过一秒推进不代表全部条件、专用逻辑及素材均能运行。
