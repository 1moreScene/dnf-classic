# .atk 文件与文本标签

[树精丛林的机关](../../jungle-map.md)中，1070、40003、40006 的 `[attack friend]` 允许命中同队其他来源的对象，仍排除相同根对象。30051、30052 仅有 `[attack enemy]`。40003、40006 的 `[hit info]` 取 `[burn]`，以延迟扣血实际降到零的时刻报告死亡。

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：3016；解密后总字节数：845207；带词法诊断文件：0。

下表按原始拼写统计。声明安装、运行时消费和严格诊断的范围见 [ATK 攻击信息](../../atk.md)。数值类型、大小写与失败读取规则按同版本 8A19D0。

内容分类 `text_lexed`：3016 个文件。示例：

- passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk
- monster/dendroid/attackinfo/rodattack1.atk
- passiveobject/actionobject/j_event/riceobj/attackinfo/rice.atk

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/catch monster] | 2 | 2 | passiveobject/actionobject/common/attackinfo/throwwebattack_quest_masa.atk:26 | 8A19D0 无此根分支，严格检查报错。不能据此构造抓取行为 |
| [HP drain] | 9 | 9 | monster/newmonsters/screamingcave/highspectresslene/attackinfo/kiss.atk:22 | 整数转非零开关，安装至 +1A4。原 4C1CAA 资源分派不读取此项，未确认独立吸取结算 |
| [MP drain] | 45 | 45 | creature/nazarl/attackinfo/skill.atk:15 | 整数转非零开关，安装至 +1AC。原 4C1CAA 资源分派不读取此项，不能按参数值扣蓝 |
| [absolute damage] | 236 | 236 | monster/newmonsters/gbl/gbltentaclenamed/attackinfo/summon1.atk:3 | 整数，绝对伤害，参与无视防御部分的计算 |
| [active status] | 671 | 645 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:24 | 状态名、概率、等级、持续时间及专有参数。MOB 装载攻击表时将非空槽的等级作为相对实例等级的偏移。weakness 不取时长，按槽顺序安装 |
| [attack direction] | 2342 | 2342 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:17 | 打击特效方向，hit lift up、hit horizon 或 hit down |
| [attack enemy] | 2710 | 2708 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:9 | 非零允许攻击敌方 |
| [attack friend] | 113 | 112 | passiveobject/actionobject/trap/attackinfo/spiner.atk:7 | 非零允许攻击友方 |
| [attack myself] | 36 | 36 | passiveobject/monster/goblin/attackinfo/bombsub_stun.atk:11 | 非零允许攻击相同归属的对象 |
| [attack type] | 2988 | 2987 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:3 | physic、magic 或 ignore defense，对应攻击类型 0、1、2 |
| [bleeding] | 1 | 1 | sample/attackinfosample.atk:51 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [bless] | 1 | 1 | sample/attackinfosample.atk:53 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [blind] | 1 | 1 | sample/attackinfosample.atk:45 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [bounce] | 101 | 101 | monster/act8/chiefsars/attackinfo/two.atk:19 | 整数，倒地阶段的反弹控制 |
| [catch object] | 2 | 2 | passiveobject/actionobject/common/attackinfo/throwwebattack_quest_masa.atk:22 | 8A19D0 无此根分支，严格检查报错。不能据此构造抓取行为 |
| [confuse] | 1 | 1 | sample/attackinfosample.atk:55 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [critical hit] | 5 | 5 | monster/newmonsters/aganzo/sinead/attackinfo/slash.atk:26 | 单精度，攻击资料的暴击率修正 |
| [curse] | 1 | 1 | sample/attackinfosample.atk:44 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [damage bonus] | 1584 | 1583 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:1 | 整数，伤害加成百分比 |
| [damage reaction] | 3013 | 3007 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:13 | 受击反应，none、damage、down、damage except human |
| [damage] | 429 | 429 | monster/newmonsters/gbl/gbltentaclenamed/attackinfo/summon1.atk:1 | 单精度基础伤害 |
| [deadlystrike] | 1 | 1 | sample/attackinfosample.atk:50 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [deelement] | 1 | 1 | sample/attackinfosample.atk:49 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [element] | 1 | 1 | sample/attackinfosample.atk:54 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [elemental property] | 2932 | 2932 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:11 | 元素名，去重安装，未识别时清空元素集合。命中依次附加火、冰、暗、光对应的动画组 |
| [fort damage rate] | 3 | 3 | passiveobject/character/gunner/attackinfo/ez8explosion.atk:7 | 单精度百分比，目标含 fort armor 时应用 |
| [freeze] | 1 | 1 | sample/attackinfosample.atk:41 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [haste] | 1 | 1 | sample/attackinfosample.atk:52 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [hit direction] | 60 | 60 | passiveobject/character/gunner/attackinfo/gaebolgpunch.atk:16 | 命中方向，auto、front、back、outer、inner，参与背击判断 |
| [hit info] | 2809 | 2807 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:19 | 打击类型、出血标志、命中暂停整数、硬直倍率。CNCutableGrass 在查碰撞历史前读实际攻击的 blood 标志，未显式指定时角色可从 CHR 武器槽继承。burn 和 mana burn 分别在 1000 毫秒内分次请求 HP 和 MP |
| [hit wav] | 2493 | 2470 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:15 | 成功命中的音效标识，独立保存 |
| [hold] | 1 | 1 | sample/attackinfosample.atk:56 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [human damage rate] | 11 | 11 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:5 | 单精度百分比，目标含 human armor 时应用 |
| [ignore defense] | 4 | 4 | passiveobject/common/attackinfo/commonmagicalnonedamageignoredefence.atk:13 | 非零启用无视防御开关，与攻击类型独立 |
| [ignore super armor] | 6 | 6 | character/gunner/atattackinfo/twingunbladethrowgun2.atk:24 | 整数，控制霸体下的受击反应 |
| [ignore weight] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/ashcore/attackinfo/claw.atk:21 | 整数，受击位移是否忽略重量 |
| [is hit number increasing] | 36 | 36 | passiveobject/actionobject/monster/attackinfo/homingmoth.atk:22 | 非零启用受击次数累计 |
| [knuck back] | 403 | 403 | monster/dendroid/attackinfo/rodattack1.atk:31 | 整数，站立受击参数 |
| [lift up] | 2534 | 2533 | monster/dendroid/attackinfo/rodattack1.atk:15 | 整数，浮空力度 |
| [lightning] | 1 | 1 | sample/attackinfosample.atk:46 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [monster damage rate] | 46 | 46 | monster/newmonsters/gbl/gbltentaclenamed/attackinfo/summon1.atk:23 | 单精度百分比，目标不含 human、fort、divine 三种护甲时应用 |
| [none] | 1 | 1 | sample/attackinfosample.atk:57 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [poison] | 1 | 1 | sample/attackinfosample.atk:42 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [push aside] | 2508 | 2508 | monster/dendroid/attackinfo/rodattack1.atk:13 | 整数，水平击退力度 |
| [sleep] | 1 | 1 | sample/attackinfosample.atk:48 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [slow] | 1 | 1 | sample/attackinfosample.atk:40 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [stone] | 1 | 1 | sample/attackinfosample.atk:47 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [stuck prob increase] | 1 | 1 | sample/attackinfosample.atk:27 | 非零按本次攻击历史计数增加 STUCK 概率 |
| [stuck] | 91 | 91 | passiveobject/actionobject/common/attackinfo/guardiangrenadeexplosion.atk:26 | 单精度，STUCK 概率修正 |
| [stun] | 1 | 1 | sample/attackinfosample.atk:43 | 只在示例的状态列表中作为裸标签出现，8A19D0 无此根分支 |
| [weakness] | 11 | 11 | passiveobject/actionobject/monster/tower_of_despair/attackinfo/fire.atk:13 | 两个单精度百分比，触发概率和当前 HP 比例，独立于同名异常参数。武器补入和追加伤害见[装备攻击](../../equipment-fields.md) |
| [weapon damage apply] | 2290 | 2289 | passiveobject/monster/soceress/attackinfo/luis_iceniddle.atk:7 | 非零应用武器伤害 |

原入口还识别来源中未出现的 `[human active status rate]`。单精度百分比乘 0.01f 存入 +E4，在模式允许且目标含 human armor 时缩放异常概率、时长及对应参数。
