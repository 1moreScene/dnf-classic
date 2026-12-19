# 当前武器子类型

角色判断用 `player.weapon()`，装备快照用 `bonuses.weapon()`。后者在没有实例或编号未定义时返回 `None`。跨职业逻辑使用 [WeaponSubType](../../crates/game/src/character/weapon.rs)，进入职业逻辑后直接使用该职业的枚举。男女神枪手共用 `GunnerWeapon`。

```rust
use dnf_game::character::weapon::{SwordmanWeapon, WeaponSubType};

let is_light_sword = player.weapon() == WeaponSubType::Swordman(SwordmanWeapon::LightSword);
```

需要对照原始编号时，`player.weapon_sub_type()` 和 `bonuses.weapon_sub_type()` 保留有符号的 EQU `[sub type]`。从外部资料读取时使用 `WeaponSubType::from_native(job, value)`，先核对职业和编号，再转下标。装载 CHR 表用 `bonuses.weapon_index()?`，表长由各消费者检查。意念驱动报文的武器字节保持原编号，接收时用 `PriestWeapon::try_from` 校验。原映像未恢复出方法符号，Rust 方法和枚举按标签、职业和名称表命名。

## 角色查询

Citris-60 的 `raw-exe/DNF.exe` 为 x86，映像基址 `00400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文为十六进制 VA 和字节偏移。项目 `dnf-client/Script.pvf` 版本 50325，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。

1. `8DBE05` 比较 `DDAAB4` 的 `[sub type]`。普通根字段经 `899580` 取整数，`8DBE41` 写记录 `+A8`。另一分支 `8DBE31` 写子记录 `+40`，本查询只跟踪前者。`46A144..46A194` 将部位从记录 `+A4` 写到实例 `+124`，用 `+A8` 写入实例 `+128` 的双副本整数。
2. `4E8500 → 4C83C0` 在 `4C84AF` 把实例写入角色 `+1DB0 + 4 × 部位`，武器部位 9 对应 `+1DD4`。`4E8720 → 4C85B0` 在 `4C85D7` 清空。换装回执和重算见[职业精通](mastery.md)。
3. `IRDCharacter` 的虚表 `DF087C`、`IRDAICharacter` 的 `DF1044` 和下表各职业的 `+644` 均为 `4DCBD0`。ECX 为角色，无显式参数。指针为空时 `4DCBEE` 返回 `-1`。有实例时调用装备虚表 `+F8`，`CNRDEquipment` 的 `D29DFC + F8 → 4F7890` 返回实例 `+124`。调用方再加 4，尾调用 `402180`，EAX 原样返回子类型，不查耐久或外观。
4. `4DC3D0` 仅在空槽时调用 `4DABF0`，经 `+638 → 4DEBA0` 获得职业默认件并通过 `+43C` 装入。此后查询返回默认件的子类型。`+44C → 4DEB40` 会过滤与 `+2BA8` 对应缓存相同的默认件，`+644` 直接读当前槽位。

## 职业与编号

`CFC341..CFC543` 初始化名称表，`9CB0FA..9CB116` 用 `职业 × 6 + 子类型` 索引 `1160E00`。名称取自 `dnf-client/native/ui-numbered-zh.str`。括号中的词条存在于名称表，本次有耐久的注册武器样本没有命中。横线表示该列没有对应的编号词条。

| 职业与虚表 | 0 | 1 | 2 | 3 | 4 | 5 | 默认编号与子类型 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CNSwordman DF1844 | 短剑 | 太刀 | 钝器 | 巨剑 | （剑） | 光剑 | 27900 → 2 |
| CNFighter DF2044 | 手套 | 臂铠 | 爪 | 拳套 | （钝器） | 东方棍 | 29000 → 0 |
| CNGunner DF2844，男女 | 左轮枪 | 自动手枪 | 步枪 | 手炮 | 手弩 | — | 31300 → 1 |
| CNMage DF304C | 矛 | 棍棒 | 魔杖 | 法杖 | 扫把 | — | 33300 → 1 |
| CNPriest DF389C | 十字架 | 念珠 | 图腾 | 镰刀 | 战斧 | — | 35000 → 0 |

## 调用方

- 上挑在 `79D1D4 / 79D1EC / 79D203` 分别比较 3、0、5，`79D2E7` 再次查询。见[职业动作](mastery-actions.md)。
- `4E414F` 取子类型，按 `+2C1C` 的命中资料表每行 `58` 字节索引。越界与无实例时返回 5 的是 `4E4140`。技能耐久修正 `4DF006 / 4DF02C → 4E4200 / 4E4260`、技能倍率 `4E4380` 也调用 `+644`。
- `5C10DB..5C110E` 先查原件是否损坏，再查子类型。`5C1114..5C1126` 逐项比较允许列表，空指针的 `-1` 不命中武器精通。Rust 在此保留有符号返回值，空槽不影响其他被动重算。
- `46B7F0..46B854` 计算属性时可改用默认件，未向当前槽位写入替身。例如短剑 27000 损坏后，当前子类型仍为 0，属性使用 27900 的 2。Rust 的 `EquipmentBonuses.weapon_id`、`weapon_kind` 保留[属性计算](equipment-stats.md)语义。玩家和 APC 创建、换装用当前子类型更新职业表，无新增协议字段。

## 复核范围

运行 `.venv/Scripts/python.exe tests/test_weapon_sub_type.py`。Python 在隔离 x86 映像中从记录写入实例，再执行槽位赋值、虚表查询、损坏判断和命中资料行选择。Rust 测试使用真实 PVF，比较六个职业各五种武器的完好和损坏状态，以及六次卸下。另测空指针、默认件过滤和越界值。记录输入、对象内存和命中资料行由夹具提供，未运行完整原客户端或在线换装。

REA 证据编号

- `46A144` 写入区间 `ev_ba307adda7905e23c300add3b0eb449272e29e7f3b6282854e6895cba4c6626b`
- `4DCBD0` 原字节 `ev_f8c7d3224a7be97a999b03d7aec496e8c7806489f7c8adad701e38f4e4a9f0a9`
- `4DCBD0` 临时反编译 `ev_e73b11d90ecc82c9283ad7f7f32ca7276040af84ccae9a4e442fa13c4a6e51f3`
