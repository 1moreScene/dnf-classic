# 默认装备、强化和增幅

以本地 Citris-60 的 `Script.pvf` 和 `raw-exe/DNF.exe` 为准。EXE SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。运行 `.venv/Scripts/python.exe tools/equipment_stats_evidence.py` 可重建[映像区段、脚本摘要与默认装备查询结果](evidence/equipment-stats-exe.json)。地址为原 VA，索引区间左闭右开。

## 角色与实例

- `4DABF0` 按职业和部位查询。武器部位 9 按职业编号 0～5 依次返回 27900、29000、31300、33300、35000、31300。`4B1490..4B1551` 处理默认外观。`4DEBA0..4DECA1` 用角色职业和部位创建默认实例，`4DEC0E..4DEC20 → 59DE80` 的 additional 为 0。角色默认项不写入物品栏。
- `4F7A10..4F7A3C` 核对最大和当前耐久；`46B550..46B5C3`、`46B7D0..46B858` 没有可用装备时经虚表 +638 取默认项。项目将耐久耗尽的数值回退与持有物品分开。装备实际编号决定数值，外观替换不提供能力。
- `46BC10..46BF33 → 466FB0` 读取实例 +10C 的 additional 与强化参数，使用 `45B5B0` 对应的装备属性随机变化。武器以 EQU 的 `[sub type]` 选择 CHR 攻击、声音、技能倍率及神枪手对应的枪械资料。默认外观按 EQU、LAY、ANI 和 variation 取图，见 `tools/default_weapon_resources.py`。
- `8DB65D..8DB680 → 469DE5` 的 `[grade]` 经装备记录和 `48BE20` 到 +1C。强化使用这一等级，穿戴等级走 `8DBA44..8DBA67`。`45AFD0..45B260` 取得强化等级 N（attribute 低五位）、选项和基础值（+28、+30）。

## 三份 ETC 的标签

`469CF7..469D06` 向 108D938 装载 `etc/upgrade.etc`。`485470..485522` 另装载 `etc/amplifyupgrade.etc` 和 `etc/amplifyitem.etc`。前两份共用 `8B54E0..8B6200` 对应的结构，第三份见 `8B8693..8B8930`。脚本读取保留全部标签、参数和嵌套作用域，以下区分实际取值和仅保留的字段。

| upgrade.etc 与 amplifyupgrade.etc | 本次消费范围 |
| --- | --- |
| `[table]` | 每行十列。第 1 列武器，第 2、4 列防具、首饰无视防御相关数值，第 3、5 列对应百分比。其余列保留。 |
| `[level]`、`[stat weights by rarity]` | 三组等级除数、六个稀有度属性权重。 |
| `[notice]`、`[cost weights by rarity]`、`[type]`、`[cost]`、`[repair cost rate by upgrade level]`、`[destroy level by rarity]`、`[max upgrade level by rarity]` | 保留原参数，不由已穿戴属性计算执行交易。 |
| `[disjoint]` | 子项 `[correction grade by rarity]` 按稀有度键读取。另保留 `[disjoint bonus item]`、`[equip level const]`、`[upgrade failed bonus weight by rarity]`、`[upgrade const for bonus item count]`。 |
| `[amplification const]` | 仅 amplifyupgrade.etc 有，每行四个整数，按 N 和选项索引。 |

| amplifyitem.etc | 本次消费范围 |
| --- | --- |
| `[option mapping table]` | 选项 1～4 对应 HP 上限、MP 上限、力量、智力。0、128 不追加。 |
| `[amplification weight by level]`、`[rarity weight]`、`[equip level const]`、`[bonus weight by equipment type]` | 等级系数、六个稀有度权重、装备等级常量、部位 9～18 的十个权重。 |
| `[option data]`、`[purify material]`、`[invest option]`、`[reinvest option]` | 保留原参数。已有实例的基础值由 enhance_value 下发。 |

## 计算与消费

1. `469016..4693EA` 强化 N 大于零才读取常规表第 N−1 行（下标从零起）。`8B3660..8B3908` 将 1 + grade / 组别除数写回单精度，依次乘表项和稀有度权重。`469073..4691BC` 选首个允许的职业，以子类型索引 `908497..908520` 装入 1092420/28 的物攻、魔攻倍率。分别乘倍率后向零截断，基础攻击为零的一侧不追加。`469218/469277` 分别处理 11～15、16～18。百分比列仅乘稀有度权重（`5C1BD0`）。
2. `45FDF0..45FF98` 令 d = grade − 稀有度修正等级 − amplifyitem 的装备等级常量。先向零截断 (1 + d × 等级系数) × 稀有度权重 × 增幅常量[N][选项−1]，再乘部位权重并再次向零截断，加上 enhance_value。`46BADE..46BBED` 按选项追加。增幅常量用 N，与强化行的下标不同。
3. `45B7C0..45C948` 安装基础攻击与防御（+2A8、+2B8、+2C8、+2D8）、无视攻击（+2E8、+300）、防御追加（+2F0、+308）和百分比（+2F8、+310）。攻速、施放、移动按千分单位，MP 恢复倍率按百分单位。暴击写 +318、+320。抗魔在 `A088C8 → 493700` 遍历 19 个部位，从实例能力 +36C 求和。命中显示读 +340。普通装备 stuck 在 `463902..463914` 进入攻击 +108，装扮 STUCK ON ATTACK 由 `45F34F..45F383` 处理，命中判定见 `4FB0EE..4FB112`。
4. `4BCCC0..4BCE18` 以力量、智力分别放大武器基础物攻、魔攻。`A07D33..A07F60` 再加独立无视攻击，说明见 `A09B00`。伤害按 `4FD290 → 9366A0 / 936960 → 9373F0` 分别封送基础值、四维和追加值，避免再乘面板结果。体力和精神进入伤害平减。`4FD500..4FD5C6 → 4FF120` 以目标抗性减去来源对应元素强化，随后处理有效属性。`4C1FEF..4C2086` 经 `46FD20` 读取僵直度，传给 `4C9960` 第五个参数。
5. 项目在 USERINFO1 详细资料到达时从基础记录重建，PROGRESS 改变等级时重算成长后重放当前装备一次。实际武器类型发生变化时更新职业及声音资料。沿用[受击接收](../resources/character-hit-receive.md)的控制端结算和 0x13 通知，未增加新的伤害包字段。

攻击元素及 `[stuck]` 现已接入[公共 ATK 安装](equipment-attack.md)：每次从资源副本重建，再按来源逐条追加，命中现场不再重复添加装备汇总。

## 复核边界

`tests/reference_equipment_stats_exe.py` 用独立 PVF 读取和内存夹具运行原默认查询、强化分支、倍率函数与增幅函数。虚表资料、保护浮点存储、文件装载及外部调用边界见脚本。`tests/test_equipment_stats.py` 比较原指令和 Rust 面板及战斗输入。`tests/test_growth_session.py` 与 `tests/test_equipment.py` 另测本项目实际会话。未动态运行完整原客户端，[职业精通](mastery.md)和[附魔](enchant.md)另有验证记录。未验证所有装备条件触发、其他模式和原服交易。强化操作、净化、费用与失败处理见[强化、增幅与异界气息](upgrade.md)。
