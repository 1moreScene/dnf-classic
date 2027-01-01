# 称号装备和聊天表情登记

本次按 `equipment/equipment.lst` 中的装备注册号读取 EQU，取根段 `[equipment type]` 为 `[title name]` 的 201 件。编号、原中文名或原字面文本、主动画、气球和聊天表情见[逐件清单](evidence/title-resources.tsv)。

## 本地资料

| 文件 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Citris-60/Script.pvf，50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| dnf-client/Script.pvf，50325 | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| etc/emoticontypetags.etc | `2f424773e1df4cf13b5e319dbeb2cd068bbbcad5d4ab231c09a95a91f127e23f` |
| etc/titleballooninfo.etc | `2a53c97e4fc378dcb6c460eb7d1d03c70d863b4f39c7db5bb6f1e13e6808fc7f` |

本次逐字节对照两份归档的装备注册表、201 份称号 EQU 和上述两份 ETC，204 份正文相同。下列地址为该 EXE 的虚拟地址。

## 装备、聊天表情与气球

`8DE407..8DE488` 对三个装备标签分别调用 `899580` 取整数。`[special ability]` 在 `8DE425` 写入 +81C，`[chat emoticon index]` 在 `8DE451` 写入 +820，`[required full set for chatting emoticon]` 在 `8DE47D..8DE482` 以非零为真写入 +824。运行目录释放普通装备的说明正文后仍保留这些原始值，装扮沿用本身的参数表。注册装备中 158 件同时声明特殊能力 1 和聊天表情编号，其中 11 件称号、147 件装扮。整套要求只出现在 22 件装扮。

[EmoticonTypeTags.etc](../../crates/pvf/src/emoticon.rs) 对应 `8BA561..8BA9FF`。`[EMOTICON TAG]` 共 97 个触发词，按每个 `$END` 结束一组。`[emoticon animation info]` 的 43 行依次保存动画文件名、整数参数与声音标签。编号从 0 开始。40 和 41 无触发词，仍分别有 SosiFoot.ani 和 SosiHand.ani。42 对应 Wedding.ani。

| 称号 | 编号 | 表中内容 |
| --- | --- | --- |
| ★广播名誉信徒★ | 26180、26197 | 第 30 组。动画路径为空，声音为 R_DNFRADIO_TITLE |
| 少女之友 | 26212～26220 | 依次对应第 31～39 组，各有 ANI 和声音。EQU 中文说明中的英文名与 ETC 中的韩文触发词分开保留 |

[TitleBalloonInfo.etc](../../crates/pvf/src/title_balloon.rs) 由 `4B61B0` 查询。每行两个称号编号、停留与移动文件名、两项有符号偏移。第二编号可为 −1，47 行对应 54 个编号。其中 50 件为注册称号，26096～26099 未在装备清单登记。26212～26220 的两列都写 Sosi_Candy.ani。单件头顶动画仍查 EQU 的 `[custom animation]`。

## 战斗能力复核

[装备收集](../../crates/game/src/character/equipment.rs)在部位 10 读取当前穿戴编号和品质种子。角色属性、技能等级、城镇移速、常驻光环与触发事件沿用普通装备入口。57 件称号共含 201 条职业、技能号与增量记录，10 件有城镇移速，5 件有常驻 MP 上限光环。按职业与技能号合并得 75 组，全部可在 `skill/skilllist.lst` 对应的职业注册表中查到，其中公共技能逐一核对六个职业。[技能等级重算](../../crates/game/src/skill.rs)先应用装备，再计算职业被动。

87 件称号声明 149 对 `[if]` 和 `[then]`。下表按触发事件统计，每对只计一次。控制端触发与对端查回见[普通装备条件](equipment-conditions.md)及[效果入口](../../crates/client/src/dungeon/equipment.rs)。

| 事件 | 原分派 | 条件数 |
| --- | --- | ---: |
| 攻击成功 | 4BEB08 → 461C60 | 62 |
| 被击 | 4C1B48 → 462430 | 30 |
| 施法 | 4E9D66 → 462310 | 43 |
| 状态变化 | 4E994D → 462CE0 | 10 |
| 定时 | 4CD072 → 463190 | 4 |

以上条件包含 136 条临时属性、4 条临时光环、23 条恢复、15 条霸体、4 条异常状态及 1 条火属性武器声明。另有四个独立攻击对象和七条召唤声明。

| 称号编号 | 原声明 |
| --- | --- |
| 26024、26026、26027、26065 | 依次创建 OBJ 48056、48055、48054、48052 |
| 26116、26117 | 召唤 APC 20405 |
| 26132 | 召唤 MOB 11 |
| 26233、26234 | 各有 MOB 61729、61730 两条召唤声明 |

六件另走[原装备工厂](evidence/equipment-factory.tsv)。[原生能力](../../crates/game/src/character/equipment_effects/specific.rs)中，26030 高贵的人格、26031 80名达人、26033 开罐之王分别按 5A25B0、5A24E0、5A2B30 接入被击事件。26057 鲸鱼饭勇士按 5A6C20 选取怪物，26070 和 26080 海之勇者 (鲨鱼) 按 590E70 对前冲攻击应用加成。

26027 王之守护 · 炎也是古拉德的火焰重甲套装的共用称号。旧版六件为 11289、13289、15279、19284、17278、26027，按项目[套装配对规则](equipment-sets.md)处理的新版六件为 11316、13315、15306、19308、17301、26027。旧版胸甲 11289 的火焰光环属于该胸甲的专用回调，未纳入称号单件验证。

## 验证范围

运行 `.venv/bin/python -B tests/test_title_effects.py -v`。Python 独立按原表统计，Rust 校验缺列、连续空组、负偏移及运行目录保留的字段。战斗夹具用真实装备和可命中种子，检查整件称号内的条件顺序、2D 编解码、卸下后拒绝重放、临时属性安装与撤销，以及 26057、26070、26080 的命中副本。夹具不覆盖每项效果在原客户端和真实多机上的逐帧表现。

本次保留既有交易和发放规则。52 件称号写有 `[usable period]`、5 件写有 `[expiration date]`，现有普通装备发放和已穿戴物品清理未统一按这两项执行。26239 卡赞的后裔、26240 奥兹玛的后裔所写 `[user power war point]` 是购买货币。参考服 PvfScriptHelpers.cs 和项目 [commerce.rs](../../crates/game/src/inventory/commerce.rs) 均不接受该货币购买。
