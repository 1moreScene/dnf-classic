# .mob 文件与文本标签

[第一脊椎和第二脊椎](../../spine.md)保留 `[attack motion]` 的空槽与 `[attack kind]` 的初始开关。[巨型黑章鱼](../../spine-starfish.md)的 7、8 由派生回调启动，蓝章鱼追击教徒时从 3 换到 2。[长脚罗特斯](../../spine-lotus.md)的 `[int data]` 前四项对应攻击 12 至 15 的独立抽取阈值，`[etc motion]` 0 至 9 是两组巢穴，10 至 13 是待机臂，20 至 35 是单臂攻击的特效和画面，判交仍用主体。

[树精丛林](../../jungle.md)中，500、501、502 的 `[int data]` 从槽 0 计数。槽 2 是吐出种子的 OBJ 编号，树魔另以槽 3 指定施法毫秒数、槽 4 指定可用次数。`[attack motion]` 的原槽 1、2 共用起手，抓取类型决定后续 `[etc motion]` 的槽 4 或 5。扎根施法和恢复附层分别用槽 0、8。夜叉一系的条件和反击参数见[夜叉](../../jungle-hunter.md)，猫妖一系和黄昏传道师见[猫妖与神官](../../jungle-lugaru.md)。

[龙人之塔](../../sky-dragon.md) 70 和 72 的 `[int data]` 是受击后呼叫蓝翼龙的间隔毫秒数和百分比。51 的 `[attack info]` 比 `[attack motion]` 短，6FA3B0 越界时不覆盖实例已装入的攻击资料。

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：856；解密后总字节数：1925473；带词法诊断文件：0。

[邪龙斯皮兹头部和祭品](../../drake.md)的固定类别和零移速约束脚底位置。1010 的朝向由 CNDrake 设置。其 `[attack motion]` 保留五个原槽，`[etc motion]` 0 至 3 依次为喷射、收招、献祭指令和咆哮附层。`[int data]` 的 4 是召唤等级，14 是数量，15、16 是指令和等待时长。1011 自己的第 0 项控制追击后自爆的时限。

下表区分声明读取、实际消费及待核对的标签。版本、原始地址、支持范围和缺口见 [MOB 核对记录](../../mob.md)和[战斗回调](../../monster-behavior.md)。

内容分类 `text_lexed`：856 个文件。示例：

- monster/new_flydragon/summon_serimalion.mob
- monster/magma/goliath.mob
- monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/ability category] | 856 | 856 | monster/new_flydragon/summon_serimalion.mob:28 | 对应区段结束标记。 |
| [/action list] | 90 | 90 | monster/newmonsters/silverspoon/silverclown/runsilverclown.mob:88 | 对应区段结束标记。 |
| [/ai pattern] | 440 | 440 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:197 | 对应区段结束标记。 |
| [/atk super on scr] | 69 | 34 | monster/newmonsters/gbl/invader/invader.mob:129 | 对应源区段的结束标记，保留原拼写。 |
| [/attack action] | 349 | 349 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:144 | 对应区段结束标记。 |
| [/attack info] | 845 | 842 | monster/new_flydragon/summon_serimalion.mob:125 | 对应区段结束标记。 |
| [/attack kind] | 407 | 407 | monster/new_flydragon/summon_serimalion.mob:96 | 对应区段结束标记。 |
| [/attack motion] | 409 | 409 | monster/new_flydragon/summon_serimalion.mob:121 | 对应区段结束标记。 |
| [/catch item] | 1 | 1 | monster/act8/masaccio/masaccio.mob:143 | 对应源区段的结束标记，保留原拼写。 |
| [/category] | 854 | 854 | monster/new_flydragon/summon_serimalion.mob:33 | 对应区段结束标记。 |
| [/common champion drop item] | 632 | 632 | monster/new_flydragon/summon_serimalion.mob:70 | 对应区段结束标记。 |
| [/common champion elemental property] | 233 | 230 | monster/new_flydragon/summon_serimalion.mob:11 | 对应区段结束标记。 |
| [/cooltime] | 451 | 451 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:154 | 对应区段结束标记。 |
| [/counter attack] | 7 | 7 | monster/bantu/tower_bantuamazones.mob:237 | 对应源区段的结束标记，保留原拼写。 |
| [/dash attack] | 9 | 7 | monster/icetiger/shavante.mob:399 | 对应源区段的结束标记，保留原拼写。 |
| [/death tower item] | 38 | 38 | monster/dog/tower_dog.mob:94 | 对应区段结束标记。 |
| [/equipment] | 36 | 36 | monster/succubus/azuriness.mob:110 | 对应区段结束标记。 |
| [/etc action] | 44 | 44 | monster/newmonsters/gbl/invader/invader.mob:132 | 对应源区段的结束标记，保留原拼写。 |
| [/etc attack info] | 89 | 89 | monster/new_flydragon/summon_serimalion.mob:140 | 对应源区段的结束标记，保留原拼写。 |
| [/etc attack infp] | 1 | 1 | monster/nugol/babynugol.mob:150 | 归档中的非标准闭合拼写。保留原标记，不擅自更正。 |
| [/etc motion] | 343 | 343 | monster/new_flydragon/summon_serimalion.mob:136 | 对应源区段的结束标记，保留原拼写。 |
| [/event super on scr] | 24 | 24 | monster/new_golem/bronzegolem.mob:164 | 对应源区段的结束标记，保留原拼写。 |
| [/expert] | 420 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:184 | 对应区段结束标记。 |
| [/hero] | 48 | 48 | monster/act8/wooden_doll_p/wooden_doll_p.mob:256 | 对应源区段的结束标记，保留原拼写。 |
| [/herog] | 1 | 1 | monster/act8/knifetooth/knifetooth.mob:213 | 归档中的非标准闭合拼写。保留原标记，不擅自更正。 |
| [/hold attack] | 14 | 14 | monster/thief/myojin.mob:470 | 对应源区段的结束标记，保留原拼写。 |
| [/indepandant drop] | 3 | 3 | monster/newmonsters/eventbak/eventbak.mob:131 | 归档中独立掉落结束标签的异拼，保留原文。 |
| [/independent drop] | 170 | 169 | monster/lugaru/lugaru.mob:85 | 对应区段结束标记。 |
| [/int data] | 334 | 334 | monster/new_flydragon/summon_serimalion.mob:144 | 对应源区段的结束标记，保留原拼写。 |
| [/item] | 613 | 607 | monster/new_flydragon/summon_serimalion.mob:66 | 对应区段结束标记。 |
| [/jump attack] | 8 | 6 | monster/icetiger/shavante.mob:355 | 对应源区段的结束标记，保留原拼写。 |
| [/king] | 420 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:196 | 对应区段结束标记。 |
| [/level of difficulty] | 10 | 10 | monster/act8/botticelli/botticelli_event.mob:301 | 对应源区段的结束标记，保留原拼写。 |
| [/list] | 78 | 21 | monster/tau/taumetacow.mob:186 | 结束独立列表。后续数值继续按十一列独立掉落读取。 |
| [/master] | 420 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:190 | 对应区段结束标记。 |
| [/normal] | 420 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:178 | 对应区段结束标记。 |
| [/pattern] | 4 | 3 | monster/act8/congcong/congcong.mob:215 | 对应源区段的结束标记，保留原拼写。 |
| [/ready action] | 43 | 22 | monster/icetiger/shavante.mob:331 | 对应源区段的结束标记，保留原拼写。 |
| [/reflection object] | 3 | 3 | monster/newmonsters/screamingcave/skullkane/skullkane.mob:253 | 对应源区段的结束标记，保留原拼写。 |
| [/specific gen rate item] | 1 | 1 | monster/newmonsters/cartel/westcoast/tower/tower_o.mob:95 | 对应区段结束标记。 |
| [/speech on situation] | 304 | 304 | monster/magma/goliath.mob:211 | 对应源区段的结束标记，保留原拼写。 |
| [/super champion drop item] | 21 | 21 | monster/goblin/warroom_goblinthrowertaskmaster.mob:67 | 对应区段结束标记。 |
| [/throw attack] | 51 | 31 | monster/darkelf/darkelf_guard.mob:175 | 对应区段结束标记。 |
| [/warp attack] | 4 | 2 | monster/thief/myojin.mob:486 | 对应源区段的结束标记，保留原拼写。 |
| [HP MAX] | 2 | 2 | sample/monstersample.mob:77 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [HP regen speed] | 356 | 356 | monster/magma/goliath.mob:80 | 两个整数。按等级插值乘 0.001f，结合成长修正前的基础 HP 计算恢复率。与 MP 分开累积余额，控制端对存活对象结算。 |
| [MP MAX] | 2 | 2 | sample/monstersample.mob:78 | 两份来源存在此拼写。904416 的同级分派未确认根标签覆盖，怪物上限从能力表第 7 列取得。见[怪物 MP](../../../resources/monster-mp.md) |
| [MP regen speed] | 269 | 269 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:91 | 两个整数。按等级插值后乘 0.001f，再乘当时的 MP 上限并向零截断，结果用于活动对象的 MP 恢复。见[怪物 MP](../../../resources/monster-mp.md) |
| [ability category] | 856 | 856 | monster/new_flydragon/summon_serimalion.mob:12 | 按顺序登记属性、运算符和整数。已消费 HP、攻防、移动速度、攻击速度和硬直恢复和 STUCK。 |
| [ability table] | 491 | 491 | monster/new_flydragon/summon_serimalion.mob:34 | 表 0、1 按等级查行，战场表 2 和混沌表 3 按 DGN 编号查行。塔类型 10 优先选表 1，保留实际等级。 |
| [action list] | 108 | 108 | monster/newmonsters/silverspoon/silverclown/runsilverclown.mob:84 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [add gravity in aerial] | 12 | 12 | monster/act8/botticelli/botticelli_event.mob:146 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [ai pattern] | 440 | 440 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:172 | 按四档难度登记有序路径。地图控制者使用第 3 槽的动作返回值。事件、目的地和移动方式的消费尚不完整。 |
| [ambient sound] | 144 | 142 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:120 | CNAIMonster 首次更新按对象播放组 16，自身注销时停止。903F80、7AD9B1、7AB440。详见[斯顿雪域](../../charnak.md)。 |
| [appear sound] | 207 | 203 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:122 | CNAIMonster 首次取得目标后播放一次，怪物类型 3、8 走全局，其余走对象。903FFA、7ADA55。 |
| [atk super on scr] | 69 | 34 | monster/newmonsters/gbl/invader/invader.mob:128 | 按原攻击槽建立独立霸体对象，计算耐久、恢复及破甲，退出攻击时解除。 |
| [attack action] | 332 | 332 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:140 | 按 MOB 的原下标装载 ACT 和主体 ANI。有主体的槽可独立于 ATK 存在。执行行为后按当前实例切换攻击资料和碰撞判定。 |
| [attack delay] | 441 | 440 | monster/new_flydragon/summon_serimalion.mob:58 | 旧式怪物攻击检查的基础间隔。50B722 取浮动值，50B766 在筛选候选前更新下次检查时间。逐招冷却另计。 |
| [attack info] | 845 | 842 | monster/new_flydragon/summon_serimalion.mob:122 | ATK 按原下标配对，512F11 对显式空路径构造缺省攻击资料，保留命中回调。512ED3 对非空异常槽加怪物等级。512E8D 未命中 ATK 缓存时保留该槽的默认资料。ACT 可按帧改变当前资料。 |
| [attack kind] | 407 | 407 | monster/new_flydragon/summon_serimalion.mob:71 | 三个概率依次用于普通活动对象、未命中候选时的独立抽取、221h 对象。初始开关后为前后上下的外内边界，50A1A0、50A1F4 经 503460 按主体和武器各层攻击框扩展外沿。 500DD0 经 +6E0、+6E4 按原槽改变实例开关和首列概率，保留冷却。 |
| [attack motion] | 408 | 408 | monster/new_flydragon/summon_serimalion.mob:118 | 相对 MOB 的 ANI。缺失主体时保留原槽编号。部分派生类在动作帧或退出时发射物件，见 monster-attacks.md。 |
| [attack sound] | 143 | 140 | monster/newmonsters/ranjerus/tempester/tempester.mob:67 | CNAIMonster 进入攻击状态 8 时由对象播放，独立于 ANI 帧音效。903FBD、4CB7EE。 |
| [attack speed] | 856 | 854 | monster/new_flydragon/summon_serimalion.mob:42 | 两端攻击速度。插值和能力修正后应用难度第 5 行乘数（从零计），影响状态 8 动画。 |
| [back vision] | 6 | 6 | monster/newmonsters/ancient/noir_dimension_gate/noir_dimension_gate.mob:90 | 903CF9 写入模板，CNAIMonster 在 7AB32B 读取 AI +24C。视野非零且该值为 −1 时排除背后的目标，同 X 不排除。其余值沿用 [vision] 的距离限制。 |
| [basic action] | 2 | 2 | monster/newmonsters/ancient/noir_dimension_gate/noir_dimension_gate.mob:119 | 对应的 ACT 引用，保留相对文件名。 已解析，完整运行时效果待核对。 |
| [bleeding resistance] | 255 | 255 | monster/magma/goliath.mob:68 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [blind resistance] | 267 | 266 | monster/magma/goliath.mob:56 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [burn resistance] | 216 | 216 | monster/magma/goliath.mob:77 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [cast speed] | 674 | 672 | monster/new_flydragon/summon_serimalion.mob:45 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [catch item] | 1 | 1 | monster/act8/masaccio/masaccio.mob:139 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [category] | 854 | 854 | monster/new_flydragon/summon_serimalion.mob:29 | 类别序列，参与分类显示、HP 修正和防具伤害计算。 |
| [change direction by target] | 22 | 22 | monster/newmonsters/ranjerus/sniper/sniper.mob:125 | 整数开关。控制者检查转向和移动方向更新时读取，关闭时保留原朝向。 |
| [come in action ex] | 6 | 6 | monster/newmonsters/screamingcave/bloodystormhardy/bloodystormhardy.mob:165 | 入场 ACT、可选临时对象 ACT、触发范围的 X 和 Y 半径。第二项非空时独立播放，在主体离开首帧或结束时移除。 |
| [come in action] | 10 | 10 | monster/newmonsters/gbl/gbltentaclenamed/gbltentaclenamed.mob:128 | 入场 ACT、触发范围的 X 和 Y 半径。带入场标记的地图怪物暂停在第零帧，敌人进入矩形后播放，结束转待机。 |
| [come in motion] | 2 | 2 | monster/goblin/sample.mob:51 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [common champion drop item] | 632 | 632 | monster/new_flydragon/summon_serimalion.mob:67 | 怪物类型 1 的物品与权重对，普通掉落后追加一次抽取。 |
| [common champion elemental property] | 233 | 230 | monster/new_flydragon/summon_serimalion.mob:6 | 精英元素候选序列，重复区段先清空，保留段内重复项。 |
| [confuse resistance] | 243 | 242 | monster/magma/goliath.mob:71 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [cooltime] | 451 | 451 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:150 | 按攻击编号排列的有符号毫秒数，实例独立计时，严格超时后恢复。 |
| [counter attack] | 7 | 7 | monster/bantu/tower_bantuamazones.mob:229 | 达到 HP 条件后锁存开启。控制端按状态、命中来源和概率切入反击原槽，成功时提前结束受击处理。 |
| [curse resistance] | 303 | 303 | monster/magma/goliath.mob:53 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [damage action 1] | 367 | 366 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:132 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [damage action 2] | 358 | 358 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:134 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [damage motion 1] | 453 | 453 | monster/new_flydragon/summon_serimalion.mob:110 | 相对 MOB 的 ANI，按对应动作播放。 |
| [damage motion 2] | 441 | 441 | monster/new_flydragon/summon_serimalion.mob:112 | 相对 MOB 的 ANI，按对应动作播放。 |
| [damage sound] | 334 | 324 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:124 | 受击反应成立时由目标自身播放的声音标签，独立于 ATK 的 [hit wav]。空值不播放。见 [魔剑受击声](../../screaming-cave.md#魔剑受击声)。 |
| [dark attack] | 1 | 1 | sample/monstersample.mob:96 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [dark resistance] | 367 | 366 | monster/magma/goliath.mob:35 | 两端属性抗性，按等级插值后写入受击方属性。 |
| [dash attack] | 9 | 7 | monster/icetiger/shavante.mob:380 | 按子键读取函数和攻击编号、震动三项、起止速度、持续时间、准备时间、动画起始编号。准备、冲刺、碰壁读取连续三个附加动作，速度按等级插值。[shakeable] 三项为开关、时长、强度。首次碰壁时交给公共震屏处理。 |
| [deadlystrike resistance] | 1 | 1 | sample/monstersample.mob:110 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [death tower item] | 38 | 38 | monster/dog/tower_dog.mob:93 | 塔内物品编号、权重对。普通怪物共用一次 0 至 9999 的累积区间抽取，APC 在 AIC 中逐项独立抽取。 |
| [deelement resistance] | 1 | 1 | sample/monstersample.mob:109 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [destination change term] | 438 | 438 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:164 | 目的地更新间隔，单位毫秒。545A60 使用独立计时，已接入模式 0 和 1。 |
| [destroy count damage] | 2 | 2 | monster/newmonsters/slime/slime_firm/slime_firm.mob:58 | 非零时作为命中伤害返回值，并参与初始当前 HP 计算。 |
| [destroy count] | 2 | 2 | monster/newmonsters/slime/slime_firm/slime_firm.mob:56 | 与 destroy count damage 均非零时，两者乘积写初始当前 HP，能力上限单独保留。 |
| [die effect] | 749 | 749 | monster/new_flydragon/summon_serimalion.mob:97 | 三个有符号整数，依次为模式条件、尸块编号与禁用掩码。 |
| [die sound] | 323 | 314 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:126 | CNAIMonster 进入死亡状态 5 时由对象播放。904074、4CAE0F。 |
| [diving sight] | 3 | 3 | monster/thief/tower_mouseheadsue.mob:57 | 9047DB 和 9047E2 连续读取两项整数，均未保存，不改变实际视野。 |
| [down action] | 314 | 314 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:136 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [down motion] | 373 | 373 | monster/new_flydragon/summon_serimalion.mob:114 | 相对 MOB 的 ANI，按对应动作播放。 |
| [drop item offset] | 5 | 5 | monster/newmonsters/queen_rosi/queen_rosi.mob:210 | 906D0E 读取两个有符号整数。5118E3 和 5118EF 均复制第一项。CNAIMonster 的 7AB9E0 在选点之前将首项分别加到 X、Y，物品生成后还原。 |
| [equipment magical defense] | 1 | 1 | sample/monstersample.mob:85 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [equipment physical attack] | 1 | 1 | sample/monstersample.mob:83 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [equipment physical defense] | 1 | 1 | sample/monstersample.mob:84 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [equipment] | 40 | 38 | monster/succubus/azuriness.mob:106 | 数量后跟该数量的装备路径，重复段累加，装备动画按层合成。 |
| [etc action] | 44 | 44 | monster/newmonsters/gbl/invader/invader.mob:130 | 905829 登记独立 ACT 表，按原槽保留空项。512A6D 至 512B2B 装入动作，CUSTOM 转移通过 7A6BD0 取对应槽，不能用同号的额外 ANI 遮盖后续触发器。 |
| [etc attack info] | 90 | 90 | monster/new_flydragon/summon_serimalion.mob:137 | 按声明顺序保留空项。513021 对非空异常槽加怪物等级，抓咬和抓取按附加动作取对应攻击。[多尼尔](../../zepplin.md)在 837090 取槽 0 配合下压主体判交。 |
| [etc motion] | 343 | 343 | monster/new_flydragon/summon_serimalion.mob:126 | 额外文件引用表，按声明顺序保留空项。 已解析，完整运行时效果待核对。信徒 0、1、2 对应牺牲、维修、施法，4 至 6 为施法附件。载具 0、1 为准备附件。[多尼尔](../../zepplin.md)的 4、5 为准备和下压，6、7 为冲击附层。EX 型 0 至 3 为前后炮管，8、9 为火光。 |
| [event super on scr] | 24 | 24 | monster/new_golem/bronzegolem.mob:154 | 按常驻、时间或 HP 门槛开启独立霸体，按段处理单次、重复、恢复、破甲和同步。counter 无登记样本。 |
| [ex] | 10 | 10 | monster/act8/botticelli/botticelli_event.mob:289 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [expert] | 420 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:179 | AI 区段切换至冒险难度，空表回退到普通难度。 |
| [face image] | 859 | 851 | monster/new_flydragon/summon_serimalion.mob:101 | 头像 IMG 和帧号，末次声明生效。 |
| [fire attack] | 1 | 1 | sample/monstersample.mob:94 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [fire resistance] | 358 | 357 | monster/magma/goliath.mob:29 | 两端属性抗性，按等级插值后写入受击方属性。 |
| [fix move direction] | 0 | 0 | 原客户端 E9D228 | 905B89 读取非零整数置位。5017A0 在状态 0 有目标时默认比较双方 X，置位后改用水平移动方向，停止时保留朝向。与 7AB760 的转向参数分开。 |
| [floating height] | 492 | 492 | monster/new_flydragon/summon_serimalion.mob:4 | 浮空高度，整数。903E91 写模板 +10，4AC840 写实例 +1F0。该值参与地图通行。60018 和 60041 经 94590F 调 500BB0，在 500C19 设定初始高度。7D0875 经 4CA263 至 4CA2D3 给出待机悬浮目标。4C3370/4C35D0 的命令图形创建 Y 减此值，Z 另加对象身高。[多尼尔](../../zepplin.md)的 +210 为 836080。495482 对普通摆放优先使用正悬浮高度，837316 在下压时临时替换 +1F0，835F90 退出时恢复。 |
| [flying mark] | 2 | 2 | monster/newmonsters/cartel/cypher/poltergeistobject/poltergeistobject.mob:9 | 声明时仅 1 开启悬浮标记，0 明确关闭。未声明时按原版悬浮高度、召唤资料与可见性判断。 |
| [freeze resistance] | 333 | 329 | monster/magma/goliath.mob:44 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [hell monster] | 8 | 8 | monster/cosmofiend/braze_grim.mob:47 | 整数非零置位。弱点追加伤害先按怪物类别处理，其他类别置位时整除 6，见[装备攻击](../../equipment-fields.md)。深渊组最后死亡的对象置位时不试抽该组的专属装备，见[深渊派对](../../hellparty-server.md)。 |
| [hero] | 59 | 49 | monster/act8/wooden_doll_p/wooden_doll_p.mob:251 | 9037C4 未登记第五难度。AI 区段内的路径按当前难度槽保留。 |
| [hit recovery] | 854 | 854 | monster/new_flydragon/summon_serimalion.mob:48 | 两端硬直恢复，插值和能力修正后影响受击。 |
| [hold attack] | 14 | 14 | monster/thief/myojin.mob:456 | 按原攻击槽和函数号进入抓取、附着撕咬或吸血。使用受体身份、偏移、附加动作和攻击下标、次数上下限。函数 1 另读两项减速。 |
| [hold resistance] | 255 | 249 | monster/magma/goliath.mob:74 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [hp regen rate] | 19 | 19 | monster/newmonsters/tau/event_child_tau/event_child_tau.mob:128 | 906F93 读取两个单精度系数，分别用于有目标和无目标时的 HP 恢复。502C20 对类型 3、8 用 HP 上限乘系数后加基础恢复量，任一项为负时改用 0.15、0.60。失明且无目标时另按四分之一截断。 |
| [independent drop] | 173 | 172 | monster/lugaru/lugaru.mob:73 | 十一列。物品、四档概率、四档人数次数、上限和列表标记。普通房间服务端先结算此表。 |
| [int data] | 334 | 334 | monster/new_flydragon/summon_serimalion.mob:141 | 有符号整数数组。[城主宫殿](../../palace-of-lord.md)中 3000 的槽 0 为多人近身时追加新星的概率，80 至 84 的槽 0 为起身检测距离，80 的槽 1 为重新判定的间隔，82 的槽 2 至 6 为 23008 创建参数。 已解析，完整运行时效果待核对。信徒施法取 0 作为召唤模板，[龙头炮](../../temple-catapult.md) 270 取下标 0 作为炮弹模板 30034。[牛头兵和牛头械王](../../vilmark.md)分别读取下标 0 和 13 的动作缩放百分比。 [暗黑城原生派生类](../../underfoot.md)读取六骑士的阶段、周期、伤害、召唤与目标参数；巨人读取血量阈值、召唤等级/数量，油商读取红石参数和油瓶编号。1081 使用槽 1、2 修改速度，槽 3、5 控制累计伤害阈值和窗口，槽 4 为投射物反击概率。50090 读取槽 0、1 的防守矩形和槽 2 的恢复倍率，50091 读取槽 0、1 的震屏参数。按原构造器区分槽含义，不把同名整数表统一解释成技能等级。[多尼尔](../../zepplin-unload.md)在 835D20 取槽 0 作为投放读条的毫秒数。 |
| [intelligence] | 204 | 200 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:168 | 三个整数。7AC930 在攻击树之后比较第一项攻击概率。7ABFB0 每隔第三项毫秒按第二项概率恢复脚本目的地，否则保留随机结果 2 至 4，7ACA77 统一提交目的地 2。 |
| [is direction to move] | 26 | 26 | monster/newmonsters/silverspoon/silverclown/runsilverclown.mob:3 | 整数模式。站立时模式 0、2 按目标横坐标，其余按实际水平速度方向。攻击状态转向尚待接入。 |
| [is grabable] | 4 | 4 | monster/act8/chiefmong/chiefmong.mob:173 | 非零允许抓取。CNAIMonster 构造时设置实例开关，默认开启，ACT 可在运行时覆盖。 |
| [is on the object] | 3 | 3 | monster/newmonsters/goblin/guardiantraper/guardiantraper1.mob:3 | 启用位和吊灯受击次数。CNAIMonster 按坐标绑定 CNChandelierWithAction，达到次数后由控制端发状态 19，乘员落地后解除。 |
| [item] | 613 | 607 | monster/new_flydragon/summon_serimalion.mob:65 | 物品编号与权重对，普通掉落按地图指定次数抽取。 |
| [jump attack] | 8 | 6 | monster/icetiger/shavante.mob:332 | 按原攻击槽、帧范围、距离倍率与坐标限制起跳。类型 0 不读跳跃高度，碰撞按附加动作下标换主体，落地定位结束帧。其他类型待核对。 |
| [jump motion] | 38 | 38 | monster/spider/spider.mob:130 | 相对 MOB 的跳跃主体 ANI。夜叉系由 +301D 决定能否进入状态 6，起跳、下落及落地帧取 81D2DE。 |
| [jump power] | 57 | 57 | monster/lugaru/lugaru.mob:39 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [jump speed] | 44 | 44 | monster/lugaru/lugaru.mob:42 | 9045F6 读取根声明的两个等级端点，909F35 至 909F55 缺省为 100，按等级插值。90628D 的跳跃攻击内子键单独读取。 |
| [jumpattack info] | 12 | 12 | monster/skeleton/infernalskeleton.mob:148 | 跳跃攻击 ATK 相对路径，9058A9 读入，512D76 对非空异常槽加怪物等级，512DF5 装载，4CB7A2 至 4CB7AB 在状态 7 安装。11 个登记骷髅主动跳攻走状态 8 原槽 2 的普通攻击表。独立状态 7 的主动入口未证实。 |
| [jumpattack motion] | 13 | 13 | monster/skeleton/infernalskeleton.mob:136 | 跳跃攻击 ANI 相对路径，90558C 读入，511FB8 装载，4CB76E 在状态 7 取出并安装。11 个登记骷髅主动跳攻走状态 8 原槽 2 的普通攻击表。独立状态 7 的主动入口未证实。 |
| [keep distance with target] | 416 | 412 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:166 | 903B7C 写入 AI 模板 +220。模式 1 在目标 X 左侧减去该距离，右侧和同 X 时加上该距离。 |
| [keep distance] | 9 | 9 | monster/soldier/sandorexpeller.mob:106 | 90515A 读整数至 +800，51189B 写入 +25FC。501F78 允许保持距离以内的目标，504F9C 按朝向修正目标横坐标。-1 表示不修正。 |
| [keep range distance with target] | 151 | 151 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:155 | 与目标保持距离的四个有符号参数。 已解析，完整运行时效果待核对。 |
| [king] | 430 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:191 | AI 区段切换至王者难度，空表回退到普通难度。 |
| [last action] | 74 | 74 | monster/newmonsters/slime/slime_frantic/slime_frantic.mob:78 | 进入死亡状态 5 时，用 MOB 目录和相对 ACT 路径创建独立末动作。类型 3、8 不随主体动画结束自动移除。详见 [末动作](../../last-action.md)。 |
| [layer] | 1 | 1 | sample/monstersample.mob:59 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [level of difficulty] | 10 | 10 | monster/act8/botticelli/botticelli_event.mob:285 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [level] | 856 | 856 | monster/new_flydragon/summon_serimalion.mob:36 | 等级下限、上限。92AC90 先判上界，区间内按有符号整数插值。7B13FB、7B1459 也用这两个端点插值同族通知距离和人数。 |
| [lie frame] | 416 | 416 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:112 | 浮空保持、浮空结束、落地开始、落地结束、恢复开始帧。 |
| [light attack] | 1 | 1 | sample/monstersample.mob:97 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [light resistance] | 338 | 337 | monster/magma/goliath.mob:38 | 两端属性抗性，按等级插值后写入受击方属性。 |
| [lightning resistance] | 272 | 271 | monster/magma/goliath.mob:62 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [list] | 78 | 21 | monster/tau/taumetacow.mob:181 | 独立掉落的物品编号与权重对，按权重和抽取。 |
| [magical attack] | 1 | 1 | sample/monstersample.mob:81 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [magical defense] | 1 | 1 | sample/monstersample.mob:82 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [master] | 430 | 420 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:185 | AI 区段切换至勇士难度，空表回退到普通难度。 |
| [monster title] | 19 | 19 | monster/act8/merman/merman_boss.mob:3 | 对应的 ANI 引用，保留相对文件名。 已解析，完整运行时效果待核对。 |
| [move action] | 385 | 385 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:130 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [move motion] | 437 | 437 | monster/new_flydragon/summon_serimalion.mob:106 | 相对 MOB 的步行 ANI。状态 0 按两轴速度判定步行，持续移动和转向时保持动画进度。 |
| [move speed] | 856 | 854 | monster/new_flydragon/summon_serimalion.mob:39 | 两端移动速度。插值和能力修正后应用难度第 6 行加数（从零计），同时影响状态 0 的两轴移动和步行动画速率。 |
| [moveback action] | 5 | 5 | monster/act8/mini_flu/mini_flu.mob:131 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [name] | 856 | 856 | monster/new_flydragon/summon_serimalion.mob:145 | 名称字面量或字符串表引用，供怪物信息显示。 |
| [no change target] | 1 | 1 | monster/newmonsters/ranjerus/bitbusty/bitbusty.mob:130 | 9039DB 写模板 +24C，复制到脚本 AI +250。默认 1 允许换目标。56506 的 0 使 544CE0 首次赋值后锁定，前目标死亡或为空时本轮只解除锁定，下一次才可改写。与基类 +2430 分开。 |
| [normal] | 429 | 419 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:173 | AI 区段切换至普通难度，空表回退到普通难度。 |
| [out of targetting] | 10 | 10 | monster/newmonsters/ranjerus/tempester/tempester.mob:62 | 9051BC 读取开关至 +804，5118A7 写入 +2600。50ECC0 选敌时排除该值非零的候选怪物。 |
| [overhead gauge type] | 4 | 4 | monster/newmonsters/lizardman/avengers/megaira/body.mob:20 | 501790 检查值等于 1。4BBA60 绘制头顶单条 HP，用原 apcgage.img 第 0、1 帧并按比例裁剪。 |
| [overturn action] | 305 | 305 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:138 | 对应的 ACT 引用，保留相对文件名。 已解析，完整运行时效果待核对。 |
| [overturn motion] | 381 | 381 | monster/new_flydragon/summon_serimalion.mob:116 | 对应的 ANI 引用，保留相对文件名。 已解析，完整运行时效果待核对。 |
| [pattern] | 4 | 3 | monster/act8/congcong/congcong.mob:210 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [physical attack] | 1 | 1 | sample/monstersample.mob:79 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [physical defense] | 1 | 1 | sample/monstersample.mob:80 | 保留源声明及参数。未在本版 MOB 根分派中确认独立读取或运行时效果。 |
| [piercing resistance] | 39 | 39 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:76 | 两端贯穿抗性，发射方参与贯穿判定。 |
| [poison resistance] | 302 | 300 | monster/magma/goliath.mob:47 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [proc action] | 43 | 43 | monster/newmonsters/dollmaster/calamary/body.mob:122 | 512C75 装载独立 ACT 至 +128，类型 13、下标零。普通换招保留实例。受击、命中和注销分别派发，空主体不合成帧或 Tick。创建和普通动作共用 33h、15h 流程。 |
| [ready action] | 43 | 22 | monster/icetiger/shavante.mob:324 | 原攻击槽后接数量及 ANI 路径、图层对。按首个匹配组挂载，切换动作时移除。 |
| [reflection object] | 3 | 3 | monster/newmonsters/screamingcave/skullkane/skullkane.mob:242 | 攻击原槽和百分比成对排列。攻击中命中符合条件的 PTL 物件时回收旧物件，镜像运动并沿用已过时间。队伍 200 至 204 的空归属重建待核对。 |
| [rigidity] | 1 | 1 | sample/monstersample.mob:93 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [set damage check] | 37 | 37 | monster/act8/wooden_doll_p/wooden_doll_p.mob:117 | 7AD8F7 读取怪物初始累计伤害时长，单位毫秒。超过期限后清零重计，可被 ACT 覆盖。 |
| [sight] | 462 | 461 | monster/new_flydragon/summon_serimalion.mob:54 | 原生怪物视野。地图怪物入场时每个额外席位增加 50。501ED0 以 +2558 取值，零不限制距离。脚本 AI 另从 +248 取视野。 |
| [sit action] | 297 | 297 | monster/newmonsters/silverspoon/silverclown/runsilverclown.mob:68 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [sit motion] | 374 | 374 | monster/new_flydragon/summon_serimalion.mob:108 | 相对 MOB 的坐起动作。倒地恢复转状态 1 时经 +5F4 调用派生回调，无坐起动作时可直接站立。 |
| [sleep resistance] | 247 | 245 | monster/magma/goliath.mob:59 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [slow resistance] | 253 | 250 | monster/magma/goliath.mob:41 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [spawn prob] | 18 | 18 | monster/goblin/warroom_goblinthrowertaskmaster.mob:68 | 906CE6 读取整数到脚本 +A20。战场按 DGN 指定的类型与模板顺序取权重，单组总和可能超过 100。客户端收到通知 91 后不重抽模板。 |
| [specific gen rate item] | 1 | 1 | monster/newmonsters/cartel/westcoast/tower/tower_o.mob:94 | 首值为抽取分母，后接物品与权重对，覆盖普通和类型追加抽取。 |
| [speech on situation] | 304 | 304 | monster/magma/goliath.mob:192 | 每组为场合名、原文或文本引用、整数参数。9059E6 按场合分组，攻击用第三列原槽。5041D0 按下标或位置与对象号取词条，501510 显示气泡。已接攻击、受击、死亡、起身、视野变化和 50074 防御发言。复仇组 23 由 1Dh 的 0Bh 或同族 0Eh 触发，后者要求非豁免模式并找到目标。求援入口待核。 |
| [stone resistance] | 268 | 266 | monster/magma/goliath.mob:65 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [stuck resistance] | 23 | 23 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:79 | 两端 STUCK 抗性。按等级插值，再应用能力和装备修正，参与受击方概率计算。 |
| [stuckbonus on damage] | 734 | 723 | monster/new_flydragon/summon_serimalion.mob:60 | 四个整数，两对等级端点。物理攻击按攻击者 +1C4 选取对应的 STUCK 概率加成，见 [ATK](../../atk.md) |
| [stun resistance] | 260 | 259 | monster/magma/goliath.mob:50 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [summon skill status up rate] | 21 | 21 | monster/soldier/sandorexpeller.mob:29 | 十个单精度值，按召唤技能等级修正基础及装备能力。 |
| [super champion drop item] | 21 | 21 | monster/goblin/warroom_goblinthrowertaskmaster.mob:66 | 怪物类型 2 的物品与权重对，普通掉落后追加一次抽取。 |
| [superarmor on attack] | 12 | 12 | monster/newmonsters/tau/event_child_tau/event_child_tau.mob:114 | 开关与 STUCK 加点。进入普通攻击时开启并加点，退出扣回。第二项为零仍能开启。 |
| [targeting attacker] | 12 | 12 | monster/magma/goliath.mob:100 | 90497A 读入模板 +6FD，51170D 复制到 +2573，普通评分中的读取尚未证实。 |
| [targeting bonus] | 80 | 80 | monster/newmonsters/goblin/event_goblin/shylock/shylock.mob:35 | 903A18 连续读取 22 个权重，第 21、22 项后分别读取状态和异常状态名列表，余项保留。547560 过滤敌人与视野，546650 与 APC 共用评分，分数相同保留先登记者。未声明时首项 50、其余 0。脚本怪物的第二项取 +2434 最近攻击者。 |
| [targeting downed] | 8 | 8 | monster/magma/atlas.mob:102 | 904ABD 写模板 +710。5116E9 至 5117AE 未复制到评分开关 +258E，普通实例保留原初值。 |
| [targeting from direction] | 4 | 4 | monster/skeleton/skullkane.mob:103 | 9049A8 读入模板 +6FE，511719 复制到 +2574，普通评分中的读取尚未证实。 |
| [targeting high HP] | 7 | 7 | monster/dingo_humpri/humpri.mob:88 | 非零时按声明顺序写入等级或 HP 选择模式，高为 2、低为 1。506BC0、506D90 在候选同值时更新为后项。 |
| [targeting high level] | 68 | 68 | monster/newmonsters/tau/event_child_tau/event_child_tau.mob:108 | 非零时按声明顺序写入等级或 HP 选择模式，高为 2、低为 1。506BC0、506D90 在候选同值时更新为后项。 |
| [targeting low HP] | 60 | 60 | monster/lugaru/lugaru.mob:52 | 非零时按声明顺序写入等级或 HP 选择模式，高为 2、低为 1。506BC0、506D90 在候选同值时更新为后项。 |
| [targeting low level] | 51 | 51 | monster/lugaru/lugaru.mob:50 | 非零时按声明顺序写入等级或 HP 选择模式，高为 2、低为 1。506BC0、506D90 在候选同值时更新为后项。 |
| [targeting low magical attack] | 1 | 1 | sample/monstersample.mob:147 | 非零时启用对应四维低值偏好，按力量、体力、智力、精神排列，51175F 至 511789 复制，502080 计分。 |
| [targeting low magical defense] | 1 | 1 | sample/monstersample.mob:148 | 非零时启用对应四维低值偏好，按力量、体力、智力、精神排列，51175F 至 511789 复制，502080 计分。 |
| [targeting low physical attack] | 1 | 1 | sample/monstersample.mob:145 | 非零时启用对应四维低值偏好，按力量、体力、智力、精神排列，51175F 至 511789 复制，502080 计分。 |
| [targeting low physical defense] | 8 | 8 | monster/magma/infernaltitan.mob:102 | 非零时启用对应四维低值偏好，按力量、体力、智力、精神排列，51175F 至 511789 复制，502080 计分。 |
| [targeting nearest] | 226 | 225 | monster/gunner/robot/hphealrx78.mob:51 | 90494C 读入模板 +6FC，511701 复制到 +2572，普通评分中的读取尚未证实。 |
| [targeting on attack] | 1 | 1 | sample/monstersample.mob:136 | 选敌条件的整数开关。 已解析，完整运行时效果待核对。 |
| [targeting on damage] | 1 | 1 | sample/monstersample.mob:137 | 选敌条件的整数开关。 已解析，完整运行时效果待核对。 |
| [targeting time term] | 109 | 109 | monster/icetiger/shavante.mob:97 | 选敌间隔，默认 1000 毫秒，按原值保留零和负数。无目标和目标离场分支另行判断。 |
| [think term] | 438 | 438 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:162 | AI 思考间隔，已接入支持的动作决策。 |
| [throw attack] | 51 | 31 | monster/darkelf/darkelf_guard.mob:150 | 按攻击编号匹配，主体动画当前帧号从零计，严格大于 [throw frame] 才可投掷。按槽读取对象、文件和偏移，空文件名保留定点对象和参数。509F26 按声明播放一次 [throw sound]，多次重复分支尚未完整接入。 |
| [vision] | 394 | 393 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:160 | 903CB4 写入模板，CNAIMonster 在 7AB2EF 读取 AI +248。零跳过距离和朝向检查。非零时，修正纵深后的整数距离须不超过视野乘 D263B8 再截断的数值。见[热血街护卫队员](../../fortress-street-ai.md#首房护卫的视野)。 |
| [waiting action] | 399 | 399 | monster/newmonsters/ancient/infected_ghoulc/infected_ghoulc.mob:128 | 相对 MOB 的 ACT，读取主体 ANI。攻击动作支持部分按帧切换 ATK 的行为。 |
| [waiting motion] | 455 | 455 | monster/new_flydragon/summon_serimalion.mob:104 | 相对 MOB 的 ANI，按对应动作播放。 |
| [warlike] | 732 | 724 | monster/new_flydragon/summon_serimalion.mob:56 | 默认 50，入场每个额外席位增加 7。50634B 对非豁免模式的敌方目标以模板值加条件修正决定是否反向寻路。 |
| [warp attack] | 4 | 2 | monster/thief/myojin.mob:471 | 按攻击原槽与方式选择最远目标或无色技能使用者，在动作结束后按偏移换位，按声明计时追击和恢复。 |
| [water attack] | 1 | 1 | sample/monstersample.mob:95 | 两个整数，按等级排列的属性端点。 已解析，完整运行时效果待核对。 |
| [water resistance] | 416 | 415 | monster/magma/goliath.mob:32 | 两端属性抗性，按等级插值后写入受击方属性。 |
| [weapon break resistance] | 35 | 35 | monster/newmonsters/snowman/frenken_baby/runfrenken_baby.mob:56 | 按等级插值写入怪物异常状态抗性表，具体状态的结算覆盖范围各异。 |
| [weight] | 856 | 856 | monster/new_flydragon/summon_serimalion.mob:51 | 两端重量，按等级插值，参与死亡效果。 |
| [width] | 460 | 460 | monster/new_flydragon/summon_serimalion.mob:1 | 平面足迹宽度、深度，供移动碰撞。 |
