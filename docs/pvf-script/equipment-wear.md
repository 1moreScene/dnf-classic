# 普通装备穿戴条件与说明

适用范围为城镇和已就绪副本中背包空间 0（快捷槽 3～8、装备页 9～40）和角色空间 3 的部位 9～18。依据本机 Citris-60，地址为 `raw-exe/DNF.exe` 映像的虚拟地址，基址 `400000`。可复核[指令、虚表、词条和逐件注册记录](evidence/equipment-wear-exe.json)与[反汇编](evidence/equipment-wear-exe.txt)。快捷键分派、EQU `[cool time]` 与疾影手的调用链见[物品拖动与穿戴冷却](../resources/item-drag.md#副本普通装备与穿戴冷却)。

| 文件 | SHA-256 |
| --- | --- |
| `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| `dnf-client/Script.pvf`，来源版本 50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| `dnf-client/native/ui-numbered-zh.str` | `dc75986309fdc56842ceb183fb34debe475189cce1c741a868d09161ba6cd52e` |

## 声明与实例

普通 EQU 根作用域的 `[required skill]` 读取一个有符号整数。缺省或 −1 表示无技能要求，0 仍须查询。项目拒绝重复、缺参、多参、越界整数和非整数。子段中出现的同名标签不改写根值。运行时目录释放说明字段后，`EquipmentParameters.required_skill` 仍保留，查询不必重读 EQU。

1. `8DB190 → 8DB36F → 8CAB10` 初始化装备声明，`8CAC89..8CAC9A` 在 `+5C` 写入 −1。`8DBA8D..8DBAB3` 匹配标签并通过 `899580` 读取编号。`46A21B` 复制到装备实例 `+138`，由 `CNRDEquipment` 虚表 `D29DFC +F8 → 4F7890` 返回的 `+124` 再偏移 `+14` 访问。
2. `[usable job]` 的六个职业标记经 `8DB934..8DB9A5` 进入声明 `+40`，`469E72` 复制至实例 `+54`。`[minimum level]` 经 `8DBA44` 写入声明 `+54`，`469E80` 复制至实例 `+8`。这些偏移分别以各自的结构起点计算。
3. [EQU 词法清单](items/equ.md)统计 319 份含标签的脚本。按 `equipment/equipment.lst` 逐项读取根标签得到 315 件，均为武器。下表按职业与编号统计，三份 SKL 的 `[type]` 均为 `[passive]`，`[maximum level]` 均为 1。运行时直接使用声明和技能表。

| 允许职业 | 编号 | SKL | 注册件数 |
| --- | --- | --- | ---: |
| `[swordman]` | 33 | `skill/swordman/equiplightsword.skl` | 116 |
| `[fighter]` | 34 | `skill/fighter/equipboxingglove.skl` | 109 |
| `[mage]` | 91 | `skill/mage/equipbroom.skl` | 90 |

## 本机穿入与卸下

1. [右键、拖动和交换](../resources/item-drag.md)进入 `488A20`。`488B4F` 比较目标部位，`488B58` 调用角色 `+45C → 4C73F0`。七张角色虚表在此处以及技能入口 `+6A0` 使用相同实现。`4C74F4` 查职业标记，`4C7507` 与本机角色指针 `[10DC134]` 比较，`4C7544` 对 −1 跳过所需技能判断。
2. `4C7568 → +6A0 → 4F26A0` 在转换为索引前判断 `0 ≤ 编号 < 222`，经 `4F2F00` 访问角色 `+268C`。空位可经 `5658E0` 查资料并走 `4F7EF0`、`563CE0` 的实例创建路径。`4C7576 → 4044A0(1)` 查 `CNRDSkill +31C` 生效等级。对象缺失或生效等级等于零都拒绝。客户端查询活动角色的技能集合，包含未放入快捷栏的被动技能。未学技能无需为穿戴操作写入学习表。
3. `4C7608 → 484490 → 4841F0` 计算等级要求。当前仅取无特殊修正的普通路径，最低为 1。项目把无副作用的部位、职业、等级校验放在 `inventory::check_worn`，与服务端读取穿戴记录共用。申请穿入时另用 `meets_required_skill` 查询技能。
4. `488B64 → 45E2B0` 检查异界气息。增幅选项精确等于 128 时，`488B6F..488B85` 取 `4AC1` 并调用 `951100(43)`，使用[消息窗](../resources/message-dialog.md)，本次不发请求。`488B99` 随后才检查 `+18() +28` 的封装位。封装确认使用 40 号窗，`9A9D7F` 再进入物品移动路径。客户端确认时重读原槽、编号和当前资格。
5. 申请只校验即将穿入的物品。存放、换格、读取已穿戴的旧记录和卸下到空位不追加技能或净化条件。成功后沿用 `412C83 → 487750` 的[穿脱、默认装备、技能等级及属性重算](../resources/avatar-skill-level.md)。资格判断本身不修改属性、HP、技能或命中数据。

## 耐久耗尽与项目穿戴规则

本版 `CNRDEquipment` 虚表 `D29DFC +118 → 4F7A10..4F7A3B` 先读实例 `+130` 的最大耐久，再读 `+700` 的当前耐久。仅上限非零且当前值为零时返回损坏。`9CB66F` 用该结果给说明中的耐久行标色。原词条 233 说明耐久度为零时装备无法发挥威力。

[原指令测试](../../tests/test_item_icon_eligibility.py)分别给出当前值与上限 0/0、1/25、0/25。最后一组的损坏结果为 1，但职业、等级和所需技能均符合时，`488B3F..488BED` 仍继续到冷却检查，`483C40 → 4C73F0` 也未调用 `483CF6` 画红色遮罩。测试隔离了绘制和外部查询，未执行原版完整联网交易。

**本项目额外规定**，普通装备部位 9～18 损坏时禁止新穿入。图标、客户端发起和服务端命令 19 的交换事务共用 `inventory::meets_equip_requirements`，按本次实例的耐久调用 `Equipment::usable`。右键、快捷键、双向拖放及解封确认均检查即将穿入的一件。损坏的旧件保留原槽，可卸下、以完好装备替换或[修理](npc.md)。不在 `check_worn` 拒绝已穿戴行，避免阻断角色登录。无耐久上限的物品和装扮选择项不受影响。

本项目只修改穿入限制和图标。已穿戴时仍按原有规则分别计算[攻防属性](equipment-stats.md)、[武器类型](weapon-sub-type.md)、[套装技能资料](equipment-sets.md)和[移动倍率](equipment-fields.md)。例如碎风乱波剑（27114）损坏后仍保留 1.5 倍 Y 轴移动倍率。

有耐久上限的武器必须修满才能重新封装。原版[物品箱](../resources/item-box.md)在 `9BE0D1..9BE0FD` 比较当前耐久和上限，不相等时在 `9BE101` 取词条 1691“无法放入未修理的物品”并返回。通过后才在 `9BE128..9BE13B` 按模式 1 检查其他封装条件。穿戴时先解封，正常磨损发生在解封之后。

背包、穿戴栏和快捷栏复用[原资格遮罩](../resources/item-drag.md#物品使用资格与红色遮罩)。修理成功后由命令 25 更新实例并恢复属性和图标。[回环与离屏测试](../../tests/test_equipment_wear.py)用破损的铁剑（27000）逐像素比较修理前后，用 (旧) 蓝星烁芒剑（28203）分别验证满耐久封装时弹出解封确认、已解封且耐久耗尽时拒绝重新穿入，用卡妮娜的希望☆（26001）验证无耐久上限的称号仍能穿入。

本机 `Citris60-Server-src-20261206.zip` 内下述 `InventoryHandlers.cs` 第 1514～1528 行检查部位、职业和等级。`Data/Inventory/CharacterStore.Inventory.cs` 第 703～853 行的 `SwapEquipment` 在校验和迁移时没有零耐久门槛，文件 SHA-256 为 `0fa3baefd5fd119fa3d8dbfa51fb604132bf70fa0e724be5f7346f0627ed73de`。

## 实例来源与说明绘制

背包列表、背包增量和角色详情分别在 `4278F7`、`427B5B`、`42400B` 读取增幅选项。新建实例走 `4279FA → 59DE80`，`59DF5B` 调用 `45AFD0`。更新和详情另见 `427ED3`、`4240D9`。`45B1D6` 起将选项与基础值分别写到参数区 `+28`、`+30`。新建路径经 `59E4A0 → 46EC90 → 469CB0 → 46B41D` 调用 `+108 → 46BC10`，更新另见 `427EE1`、`4240EA`。`46BF0D → 410270` 将参数复制到实例 `+6E8`。虚表 `+10C → 4F78C0` 取该区，所以增幅选项在实例 `+710`。此处的 `+28` 与封装位属于不同结构。

- `9CBDA8` 判断职业，`9CC054` 跳过 −1。允许当前职业时 `9CC082 → 5612A0` 查询本机技能。异职业时 `9CC0D0..9CC0F4` 按职业表顺序查首个允许职业的资料。取 SKL 的 `[name]` 和原词条 `041D`。`9CC109..9CC164` 仅在职业相符且生效等级 **大于零** 时用 `FFFFFFFF`，其余为 `FF3232FF`。穿戴处使用非零比较，两处跳转条件分别保留。城镇说明缓存包含生效等级为正的技能编号。无技能快照的离屏工具预览对本职业保留白色。
- `9CC1E7 → 9C3E70` 输出基础属性，`9CC1FF → 9C9E50` 经 `45ACB0` 取增幅选项。128 先空一行，按宽度 168 折行显示 `5339`，颜色为 `FF0000FF`。1～4 也先空一行，取 `5339 + 选项` 和 `45FDF0` 返回值，经 `EB4CFC` 的 `%s + %d` 组行，颜色为 `FFF000FF`。颜色均为原 COLORREF。其他选项不插入该段。
- 悬停和穿戴共同调用 `Amplification::bonus`，复用[增幅常量、等级、稀有度和部位权重](equipment-stats.md)。保留实际强化等级索引、两次向零截断以及最后加实例基础值的次序。说明计算不向角色追加属性。

## 联机与验证边界

`488D48` 发送命令 19。城镇与副本复用交换事务，服务端对本角色和当前技能编号查询 `character_skills`。现有 `4F0E10` 先还原学习等级，`4E2F70` 跳过未学技能，已学调整逐条保底一级。因此当前城镇常驻来源下，学习等级是否非零与本机资格判断一致。失败沿用移动失败回执，换位与解封均不提交。成功仍返回命令 19、通知 14 及 USERINFO 0、1。没有新增协议字段。

本机 `Citris60-Server/src/Citris60.Server` 仅用于核对现有包和交换入口。`Handlers/Items/InventoryHandlers.cs` 的 `ReadEquipmentMove`、`EquipmentRules` 和 `SwapEquipment` 见 1371～1528 行，SHA-256 为 `9bb33fd28ec50c51d15a8d9437e846502c2bf74e9c938898ea92aa023eee99e8`。`Rules/Items/ItemAndEconomyPackets.cs` 第 65 行和 `Rules/World/WorldAndPvpPackets.cs` 第 550 行写入 `U8(item.EnhanceType)`，SHA-256 分别为 `c3e1416601917a4fc6eb83b75344ad0e581097666b6007e028a2f84c461d75b5` 和 `5bc16b1be506533df6fd1cdde6076b81bb5c2b205ca15a73d4e4b5a5b806a944`。没有官方服务端可核实，事务复查属于本项目实现。

在仓库根目录运行以下命令。

```powershell
cargo build --offline --locked -p dnf-client -p dnf-server -p dnf-tools
python -X utf8 tools/equipment_wear_evidence.py --check
$env:PYTHONPATH = 'tests'
python -X utf8 -m unittest -v test_equipment_wear test_equipment_parser test_equipment_stats
```

[原指令夹具](../../tests/reference_equipment_wear_exe.py)隔离执行缺省初始化、显式读取后的写入、实例复制、角色资格、说明颜色和解封前分支。词法输入、类型转换、未实例化的 SKL 查询及消息窗出口由夹具提供。[自动化测试](../../tests/test_equipment_wear.py)对照 315 × 5 组注册装备输入和 256 × 2 × 2 组选项、技能、封装组合，另查异常声明、说明、旧记录卸下、离屏操作及回环事务。增幅数值另运行[原 45FDF0](../../tests/reference_equipment_stats_exe.py)。未动态运行完整原客户端。

特殊账户的等级修正、`[control index]`、其他模式、宠物、转职自动学习和净化或清除操作尚未接入这条链。[职业精通](mastery.md)在穿戴成功和技能等级重算后计算。若后续来源能独立改变技能的零级状态，服务端的非零判断需要同步扩展。
