# .dgn 文件与文本标签

[第一脊椎和第二脊椎](../../spine.md)的 `[quest connection]`、`[escape hell]` 决定护送迷宫的可用条件。第一脊椎可在活动 36 开启时使用 `[event monster]`。第二脊椎原值 20000 超过参考服概率字段的上限 10000，保留原文并在活动开启时按参考服校验。`[event monster2]` 是独立声明。

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：78；解密后总字节数：210181；带词法诊断文件：0。

以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。

内容分类 `text_lexed`：78 个文件。示例：

- dungeon/act1/lorien.dgn
- dungeon/act6/astraythief.dgn
- dungeon/act3/2ndbackbone.dgn

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/boss item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:146 | 结束 [boss item drop list]。 |
| [/boss map specification] | 44 | 13 | dungeon/village/grim_low/grim01.dgn:84 | 词法识别；语义待验证 |
| [/boss map] | 117 | 75 | dungeon/act1/lorien.dgn:53 | 结束当前迷宫的领主候选坐标表。 |
| [/clear condition] | 2 | 2 | dungeon/village/gbl/gbl_branchofarad.dgn:140 | 8ABDA6 结束当前迷宫的通关条件表。 |
| [/common champion item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:142 | 结束 [common champion item drop list]。 |
| [/common monster item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:140 | 结束 [common monster item drop list]。 |
| [/death tower map indexes] | 3 | 3 | dungeon/towers/towerofillusion.dgn:80 | 结束楼层和地图编号表。 |
| [/event monster2] | 54 | 54 | dungeon/act1/lorien.dgn:83 | 结束第二类事件五列记录，8AD081 检查头首项非零时累计记录不可为空。 |
| [/event monster] | 54 | 54 | dungeon/act1/lorien.dgn:74 | 词法识别；语义待验证 |
| [/item] | 1 | 1 | sample/dungeonsample.dgn:28 | 词法识别；语义待验证 |
| [/map specification] | 698 | 62 | dungeon/act6/astraythief.dgn:49 | 词法识别；语义待验证 |
| [/monster difficulty bonus] | 3 | 3 | dungeon/impossible/goblinkingdom.dgn:106 | 词法识别；语义待验证 |
| [/spawn boss index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:90 | 结束 [spawn boss index]。 |
| [/spawn common champion index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:79 | 结束 [spawn common champion index]。 |
| [/spawn common monster index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:72 | 结束 [spawn common monster index]。 |
| [/spawn step resource pool] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:105 | 结束 [spawn step resource pool]。 |
| [/spawn super champion index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:85 | 结束 [spawn super champion index]。 |
| [/special passive object item] | 53 | 53 | dungeon/act1/lorien.dgn:65 | 结束 special passive object item 表 |
| [/start map] | 117 | 75 | dungeon/act1/lorien.dgn:47 | 词法识别；语义待验证 |
| [/super champion item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:144 | 结束 [super champion item drop list]。 |
| [/tower apc equalization] | 3 | 3 | dungeon/towers/towerofillusion.dgn:2880 | 结束塔内 APC 均衡表。 |
| [/tower equalization] | 3 | 3 | dungeon/towers/towerofillusion.dgn:1591 | 结束塔内玩家均衡表。 |
| [/tower monster equalization] | 3 | 3 | dungeon/towers/towerofillusion.dgn:4169 | 结束塔内怪物均衡表。 |
| [/tower recovery] | 8 | 3 | dungeon/towers/towerofillusion.dgn:95 | 结束本段塔内恢复区间。 |
| [ai character appear rate] | 3 | 3 | dungeon/towers/towerofillusion.dgn:20 | 词法识别；语义待验证 |
| [ancient dungeon] | 8 | 8 | dungeon/chaos/mazeofmillenium20-30.dgn:20 | 整数。Citris60-Server 对非零值豁免离图虚弱，本项不免疲劳。 |
| [basis level] | 78 | 78 | dungeon/act1/lorien.dgn:16 | 8AB8C0 读取地下城基准等级，495F98 写入 +B8。 |
| [battle spawn time] | 5 | 5 | dungeon/village/grim_low/grim02.dgn:152 | 8ACB46 保存战场生成时间参数，当前三档均为 1200000。实际生成顺序由通知 91 决定。 |
| [boss exp const] | 5 | 5 | dungeon/village/grim_low/grim02.dgn:150 | 战场生成类型 3 的经验常数，读入 +2D0。 |
| [boss item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:145 | 战场生成类型 3 的物品掉落列表，原始整数序列保留顺序，允许空表。 |
| [boss item drop prob] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:129 | 战场生成类型 3 的物品掉落概率参数，读入 +280。 |
| [boss map specification] | 44 | 13 | dungeon/village/grim_low/grim01.dgn:80 | 词法识别；语义待验证 |
| [boss map] | 117 | 75 | dungeon/act1/lorien.dgn:48 | 8AC245 读取本组迷宫的领主候选坐标对。通知 28 确认首格，有假领主时由通知 38 更新。[-1,-1] 表示没有领主。 |
| [boss room entrance condition] | 3 | 3 | dungeon/act4/shadowmaze.dgn:211 | 词法识别；语义待验证 |
| [champion] | 75 | 75 | dungeon/act1/lorien.dgn:18 | 8AB91E 读取普通、冒险、勇士、王者四列。参考服 ApplyDungeonChampions 依次乘 100%、150%、250%、500% 取整，乘百再除以首组迷宫面积取整。0 至 99 抽值小于该阈值时，将一个合格普通实例提升为精英。见 bloodhell-events.md。 |
| [clear condition] | 2 | 2 | dungeon/village/gbl/gbl_branchofarad.dgn:136 | 8ABD45 开始当前迷宫的通关条件表。子项依序读取类型及两个整数，通关进度跨房间保留。见 gbl.md。 |
| [clear map] | 1 | 1 | dungeon/village/moonlightpub/aganzo.dgn:42 | 词法识别；语义待验证 |
| [coin limit] | 14 | 14 | dungeon/warroom/grenselos20-30.dgn:12 | 本次地下城全队成功使用复活币的次数上限，跨房间累计。缺省或 -1 不限，0 禁用，低于 -1 无效。同名取最后一项。见[复活币与团灭回城](../../revival-server.md)。 |
| [common champion exp const] | 5 | 5 | dungeon/village/grim_low/grim02.dgn:146 | 战场生成类型 1 的经验常数，读入 +2C8。 |
| [common champion item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:141 | 战场生成类型 1 的物品掉落列表，原始整数序列保留顺序，允许空表。 |
| [common champion item drop prob] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:125 | 战场生成类型 1 的物品掉落概率参数，读入 +278。 |
| [common monster exp const] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:131 | 战场生成类型 0 的经验常数，读入 +2C4。 |
| [common monster item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:139 | 战场生成类型 0 的物品掉落列表，原始整数序列保留顺序，允许空表。 |
| [common monster item drop prob] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:123 | 战场生成类型 0 的物品掉落概率参数，读入 +274。 |
| [cutscene image] | 78 | 78 | dungeon/act1/lorien.dgn:3 | 词法识别；语义待验证 |
| [death tower map indexes] | 3 | 3 | dungeon/towers/towerofillusion.dgn:28 | 先读条数，随后每对为从 1 开始的楼层与 MAP 编号。通知 154 携带总数，155 逐层携带编号和实际生成表。 |
| [destroy object] | 1 | 1 | dungeon/village/gbl/gbl_branchofarad.dgn:137 | 8ABDC2 将类型设为 0。两个整数为被动对象模板号和要求破坏的数量。4ABB47 逐行匹配模板，剩余数大于零才扣一次，控制端通过命令 42 上报。 |
| [dimension dungeon] | 3 | 3 | dungeon/impossible/goblinkingdom.dgn:38 | 两个整数。异界次数分组和本组每日上限。分组 0 不计次，1～3 各自按角色在北京时间 06:00 换日，同组上限须一致。非零组免离图虚弱，仍扣疲劳。见[入场结算](../../../resources/dimension-dungeon.md)。 |
| [dummy appear count] | 1 | 1 | dungeon/act6/villageoftemptation.dgn:89 | 8ACE06 读取最终领主前的假领主出现次数。BuildDummyRoute 每次从 [boss map] 排除上一格再选，通知 38 在假领主死亡时公布下一格。见[迷乱之村](../../hameln.md)。 |
| [dungeon type] | 4 | 4 | dungeon/towers/towerofillusion.dgn:10 | 8ACEAF 将 power dungeon 写为类型 2，与 [powerwar dungeon] 同用。Citris60-Server 对 tower of death 免疲劳和离图虚弱。见[南部溪谷](../../power-dungeon.md)。 |
| [entering title] | 72 | 72 | dungeon/act1/lorien.dgn:1 | 词法识别；语义待验证 |
| [escape hell] | 37 | 14 | dungeon/act4/magmacave.dgn:220 | 随机深渊筛选时非零排除此任务迷宫。 |
| [event monster2] | 54 | 54 | dungeon/act1/lorien.dgn:75 | 8ACF69读取双整数头及五整数行；重复段覆盖头并追加行，次数非零要求累计行非空。触发源仍未证，不代套第一类开关，见noirpera-event2.md。 |
| [event monster] | 54 | 54 | dungeon/act1/lorien.dgn:66 | 8AD0A8读取Attempts、Chance，再读Monster、Count、Weight、RandomDrops、SpecificDrops；重复段追加行，次数非零要求累计行非空。参考服活动36的生成链见noirpera.md，读取原执行见noirpera-event2.md。 |
| [evil rate] | 3 | 3 | dungeon/impossible/goblinkingdom.dgn:48 | 8AD684 依次读[抗魔值](../../dgn.md#抗魔值)达成比例下界、属性倍率下限、达成比例上界、属性倍率上限，整数各乘单精度 0.01。 |
| [evil] | 3 | 3 | dungeon/impossible/goblinkingdom.dgn:43 | 8AD641 读取四个难度的[抗魔值](../../dgn.md#抗魔值)要求，493670、493800 对当前要求为零的难度不作修正。 |
| [experience increasing point] | 72 | 72 | dungeon/act6/astraythief.dgn:18 | 词法识别；语义待验证 |
| [explain] | 75 | 75 | dungeon/act1/lorien.dgn:86 | 词法识别；语义待验证 |
| [fatigue result] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:153 | 8AC567 保存战场结果疲劳参数，当前三档均为 0。 |
| [fatigue] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:151 | 8AC53E 保存战场疲劳参数，与 [fatigue result] 分项读取。 |
| [gold card use] | 1 | 1 | dungeon/southerndale/grimseeker.dgn:121 | 49D222 默认为开启，8AD945 按整数非零更新。42BB75 和 AA6ACA 关闭时跳过第二排黄金牌，免费牌保留。见[南部溪谷](../../power-dungeon.md)。 |
| [gold drop prob] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:121 | 8AC847 写入战场金币掉落概率参数。 |
| [greed] | 117 | 75 | dungeon/act1/lorien.dgn:38 | 词法识别；语义待验证 |
| [hell dungeon] | 47 | 47 | dungeon/act6/astraythief.dgn:122 | 值 1 时允许核对封印房与世界地图的深渊条件。 |
| [hit count] | 47 | 46 | dungeon/act6/astraythief.dgn:111 | 49CB29 初始化四个整数为零，8ACC30 顺序覆盖。缺项先写零再停，未访问列保留。未证实用于当前深渊封印。 |
| [item] | 1 | 1 | sample/dungeonsample.dgn:25 | 词法识别；语义待验证 |
| [join cost gold] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:119 | 8AC81E 保存 DGN 参战金币参数。选档和开战扣费实际读取 WarArea.etc 的 [door fee]。 |
| [kill count const] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:117 | 8AC7F2 写入击杀计数系数，单精度。脚本未给出计分公式。 |
| [map specification] | 698 | 62 | dungeon/act6/astraythief.dgn:45 | 词法识别；语义待验证 |
| [max monster] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:115 | 8AC590 写入战场怪物数量上限。客户端 B28B83 依通知 91 给出的当前上限放行。 |
| [maze info] | 117 | 75 | dungeon/act1/lorien.dgn:34 | 迷宫及其房间、首领、地图和关联任务声明。选择次序见[任务迷宫](../../../resources/quest.md#任务迷宫难度和入场物品)。 |
| [minimap image] | 75 | 75 | dungeon/act1/lorien.dgn:6 | 一个 IMG 路径，指定[地下城小地图](../../../resources/dungeon-minimap.md)与 CNRDDungeonMap 共用的房间图集。8AB78C 读取，496166 保存图集。 |
| [minimum required level] | 78 | 78 | dungeon/act1/lorien.dgn:14 | 8AB7F3 读取最低入场等级。495F6B 写入 +A4，629930 用它插值碉堡耐久。 |
| [monster difficulty bonus] | 3 | 3 | dungeon/impossible/goblinkingdom.dgn:53 | 词法识别；语义待验证 |
| [monster spawn base interval] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:111 | 8AC4EC 写入基础生成间隔。客户端实际调度按通知 91 的前一行间隔。 |
| [monster spawn random interval] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:113 | 8AC515 写入随机生成间隔参数。客户端不另掷随机数。 |
| [monster type spawn cost] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:62 | 8AC46E 按类型顺序读取四个生成消耗值。 |
| [monster type spawn interval rate] | 3 | 3 | dungeon/warroom/grenselos20-30.dgn:106 | 8AC4AC 按类型顺序读取四个生成间隔倍率，单精度。 |
| [monster type spawn prob] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:57 | 8AC437 读取四个生成类型权重，依次对应普通、普通精英、超级精英、领主。 |
| [name] | 75 | 75 | dungeon/act1/lorien.dgn:84 | 词法识别；语义待验证 |
| [necessary party] | 3 | 3 | dungeon/impossible/goblinkingdom.dgn:41 | 一个整数 0～4。RequirePartySize 开启时按有效席位检查最低人数，0 无要求。三份异界 DGN 都写 4，原服配置默认关闭人数检查。见[入场结算](../../../resources/dimension-dungeon.md)。 |
| [pathgate object] | 75 | 75 | dungeon/act1/lorien.dgn:23 | 词法识别；语义待验证 |
| [player kc] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:147 | 8AC5B9 保存玩家 KC 参数。当前三档均为 20。 |
| [powerwar dungeon] | 1 | 1 | dungeon/southerndale/grimseeker.dgn:117 | 8ACB82 整数非零使势力战地下城标志生效。频道按当前队伍逐席复核上次胜方和个人战点。见[南部溪谷](../../power-dungeon.md)。 |
| [quest connection] | 39 | 16 | dungeon/act4/magmacave.dgn:141 | 词法识别；语义待验证 |
| [recommended level] | 1 | 1 | dungeon/southerndale/grimseeker.dgn:123 | 词法识别；语义待验证 |
| [required item] | 11 | 11 | dungeon/chaos/mazeofmillenium20-30.dgn:16 | 物品编号、数量、是否消耗。远古地下城入场按队员核对。 |
| [revision table] | 1 | 1 | dungeon/southerndale/grimseeker.dgn:119 | 8AD906 按 PVF 根目录读取等级修正表路径。495D1C 和 587A80 在入场时加载各等级十三列倍率。见[南部溪谷](../../power-dungeon.md)。 |
| [seal door appear rate] | 47 | 46 | dungeon/act6/astraythief.dgn:116 | 8ACC6D 读取一个整数写入 +170，未确认百分比单位或随机深渊调用。见 floating-castle.md。 |
| [seal door map index] | 83 | 46 | dungeon/act6/astraythief.dgn:106 | 深渊模式替换封印格的地图编号，按通知 28 所选迷宫取值。 |
| [seal door pos] | 83 | 46 | dungeon/act6/astraythief.dgn:108 | 当前迷宫的封印格横纵坐标，与同一迷宫的地图编号成对使用，零坐标有效。 |
| [size] | 117 | 75 | dungeon/act1/lorien.dgn:35 | 词法识别；语义待验证 |
| [spawn boss index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:86 | 战场生成类型 3 的模板顺序表，通知 91 的序号从零开始。 |
| [spawn common champion index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:73 | 战场生成类型 1 的模板顺序表，通知 91 的序号从零开始。 |
| [spawn common monster index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:67 | 战场生成类型 0 的模板顺序表，通知 91 的序号从零开始。 |
| [spawn step max] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:91 | 8AC76A 写入战场生成阶段的最大下标。 |
| [spawn step resource pool] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:93 | 8AC78A 读取各生成阶段的资源数，当前三档从第 0 项到 [spawn step max] 项。 |
| [spawn super champion index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:80 | 战场生成类型 2 的模板顺序表，通知 91 的序号从零开始。 |
| [special passive object item] | 53 | 53 | dungeon/act1/lorien.dgn:54 | 每组为编号、等级、条目数和各道具编号与权重。等级为 -1 时取 basis level。MAP 的 item 分别指定组、指定表抽取次数及普通表抽取次数 |
| [start map] | 117 | 75 | dungeon/act1/lorien.dgn:42 | 词法识别；语义待验证 |
| [super champion exp const] | 5 | 5 | dungeon/village/grim_low/grim02.dgn:148 | 战场生成类型 2 的经验常数，读入 +2CC。 |
| [super champion item drop list] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:143 | 战场生成类型 2 的物品掉落列表，原始整数序列保留顺序，允许空表。 |
| [super champion item drop prob] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:127 | 战场生成类型 2 的物品掉落概率参数，读入 +27C。 |
| [tower apc equalization] | 3 | 3 | dungeon/towers/towerofillusion.dgn:1592 | B078D0 和 B08BD0 在列 0、2 按根对象分流。队伍大于 11 且类型为 0x111 的角色取此表，行号限制在已声明等级内。 |
| [tower dialog] | 230 | 3 | dungeon/towers/towerofillusion.dgn:103 | 层号、时机和词条引用。8AD421 读取 on start 或 on complete，按本层进场或清场打开 107 号对话窗口。 |
| [tower equalization] | 3 | 3 | dungeon/towers/towerofillusion.dgn:303 | B08BD0 按等级读每行 13 列。玩家、根对象队伍 0 至 11 和未传对象的技能参数用本表，角色 HP 取下标 2。 |
| [tower fp cubepiece] | 3 | 3 | dungeon/towers/towerofillusion.dgn:87 | B081A0 在场景 10 且本字段为 1 时，把玩家技能的无色小晶块需求 3037 改为 6515。APC 不扣玩家背包。 |
| [tower high skill initial cool time rate] | 3 | 3 | dungeon/towers/towerofillusion.dgn:84 | 8AD265、8AD283 读入两个浮点倍率，+36C、+374 保留小数。模块 10 的运行时使用条件待核。 |
| [tower high skill initial cool time] | 3 | 3 | dungeon/towers/towerofillusion.dgn:81 | 8AD205、8AD228 读取两个浮点数，各经 C5C294 向零截断写入 +35C、+364。模块 10 的运行时使用条件待核。 |
| [tower item drop] | 1 | 1 | dungeon/towers/towerofillusion.dgn:101 | 塔内物品掉落开关。Citris60-Server 在缺省或 1 时读取 [death tower item]。迷妄之塔显式为 0。 |
| [tower limit of stackable item] | 3 | 3 | dungeon/towers/towerofillusion.dgn:89 | 塔内道具使用限制。死亡之塔为 1，限制消耗品为塔内临时物品及编号 24。迷妄之塔为 0。 |
| [tower max clear item num] | 3 | 3 | dungeon/towers/towerofillusion.dgn:26 | 整塔结算时每席可发牌数上限。按楼层牌数叠加资格后取此值与协议上限 10 的较小者。客户端用该值决定每席槽数、翻牌起始时间和结束检查范围，未发牌的槽保持灰色。 |
| [tower monster equalization] | 3 | 3 | dungeon/towers/towerofillusion.dgn:2881 | B078D0 和 B08BD0 在列 0、2 对根对象队伍大于 11 且类型为 0x211 的怪物取此表。B08FCA 取列 2，B08FEC 截断基础 HP。有直接主人时 B09015 再乘 ETC 召唤倍率。 |
| [tower recovery] | 8 | 3 | dungeon/towers/towerofillusion.dgn:91 | 起止层与缺省百分比，结束层 0 表示无上界。其后每行是起始秒、截止秒和百分比，左闭右开。54F1D1 清场调用，存活角色按 HP、MP 上限分别计算，500 毫秒恢复。 |
| [warroom map index] | 4 | 4 | dungeon/warroom/grenselos20-30.dgn:55 | 8AC417 写入战场地图编号，与通知 87 的地图字段、MAP 的地下城归属互查。见[战场脚本](../../warroom-pvf.md)。 |
| [worldmap info] | 78 | 78 | dungeon/act1/lorien.dgn:8 | 词法识别；语义待验证 |
