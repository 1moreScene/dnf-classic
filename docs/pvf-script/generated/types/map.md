# .map 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：1908；解密后总字节数：4597908；带词法诊断文件：1。

以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。

内容分类 `text_lexed`：1908 个文件。示例：

- map/hendonmyre/hendon_auction.map
- map/sunderlandpoison/b801.map
- map/ocean/n2629.map

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/NPC] | 289 | 284 | map/hendonmyre/hendon_auction.map:249 | 结束 [NPC] 段。 |
| [/ai character] | 109 | 109 | map/test_lorien/apcs101.map:173 | 结束地图 APC 摆放表。 |
| [/animation] | 1607 | 1607 | map/hendonmyre/hendon_auction.map:232 | 结束独立地图动画列表。 |
| [/background animation] | 1417 | 1417 | map/hendonmyre/hendon_auction.map:43 | 结束平铺背景动画列表。 |
| [/dungeon] | 1712 | 1712 | map/sunderlandpoison/b801.map:19 | 词法识别；语义待验证 |
| [/event monster position] | 1359 | 1359 | map/sunderlandpoison/b801.map:500 | 词法识别；语义待验证 |
| [/extended tile] | 414 | 414 | map/whiteland/hell_whiteland.map:48 | 词法识别；语义待验证 |
| [/guild agit entrance info] | 8 | 8 | map/alfhlyra/gate_alfh.map:142 | 结束公会基地出入口表。 |
| [/item] | 2 | 2 | map/floatingcastle/sample.map:69 | 词法识别；语义待验证 |
| [/monster AI specific] | 1 | 1 | sample/mapsample.map:101 | 词法识别；语义待验证 |
| [/monster condition] | 32 | 32 | map/darkelfcemetary/e5401.map:251 | 结束条件怪物摆放表。 |
| [/monster specific AI] | 1412 | 1412 | map/sunderlandpoison/b801.map:462 | 词法识别；语义待验证 |
| [/monster team] | 5 | 5 | map/coldboy/b5802.map:233 | 词法识别；语义待验证 |
| [/monster] | 1767 | 1767 | map/sunderlandpoison/b801.map:451 | 结束普通怪物摆放表。 |
| [/passive object] | 1738 | 1738 | map/sunderlandpoison/b801.map:359 | 词法识别；语义待验证 |
| [/sound] | 1754 | 1754 | map/hendonmyre/hendon_auction.map:46 | 词法识别；语义待验证 |
| [/special passive object] | 1081 | 1081 | map/sunderlandpoison/b801.map:486 | 结束 special passive object 表 |
| [/tile] | 1908 | 1908 | map/hendonmyre/hendon_auction.map:29 | 词法识别；语义待验证 |
| [/town movable area] | 53 | 53 | map/hendonmyre/hendon_auction.map:72 | 结束城镇通路表。 |
| [/virtual movable area] | 53 | 53 | map/hendonmyre/hendon_auction.map:90 | 词法识别；语义待验证 |
| [Enchant-Dark] | 1 | 1 | sample/mapsample.map:250 | 词法识别；语义待验证 |
| [Enchant-Light] | 1 | 1 | sample/mapsample.map:249 | 词法识别；语义待验证 |
| [Enchant-Water] | 1 | 1 | sample/mapsample.map:248 | 词法识别；语义待验证 |
| [Etc-Neverfly] | 1 | 1 | sample/mapsample.map:256 | 词法识别；语义待验证 |
| [Etc-Reserrection] | 1 | 1 | sample/mapsample.map:257 | 词法识别；语义待验证 |
| [Immune-ActiveStatus] | 1 | 1 | sample/mapsample.map:246 | 词法识别；语义待验证 |
| [Immune-Dark] | 1 | 1 | sample/mapsample.map:245 | 词法识别；语义待验证 |
| [Immune-Fire] | 1 | 1 | sample/mapsample.map:242 | 词法识别；语义待验证 |
| [Immune-Light] | 1 | 1 | sample/mapsample.map:244 | 词法识别；语义待验证 |
| [Immune-Water] | 1 | 1 | sample/mapsample.map:243 | 词法识别；语义待验证 |
| [NPC] | 289 | 284 | map/hendonmyre/hendon_auction.map:233 | 每行按 NPC 编号、朝向、X、Y、Z 读取。普通城镇按脚点排序，地下城结算位置见 [NPC](../../npc.md)。 |
| [Speedup-Attack] | 1 | 1 | sample/mapsample.map:252 | 词法识别；语义待验证 |
| [Speedup-Hitrecovery] | 1 | 1 | sample/mapsample.map:253 | 词法识别；语义待验证 |
| [Speedup-Hpregen] | 1 | 1 | sample/mapsample.map:255 | 词法识别；语义待验证 |
| [Speedup-Move] | 1 | 1 | sample/mapsample.map:251 | 词法识别；语义待验证 |
| [Speedup-Wakeup] | 1 | 1 | sample/mapsample.map:254 | 词法识别；语义待验证 |
| [&#96;[Enchant-Fire] | 1 | 1 | sample/mapsample.map:247 | 词法识别；语义待验证 |
| [ai character] | 109 | 109 | map/test_lorien/apcs101.map:164 | 每行依次读取 AIC 编号、XYZ、队伍、怪物类型、随机掉落和指定掉落次数。通知 29 中 APC 行号独立于怪物表。按队伍判断敌对，见[根特](../../antberr.md)。 |
| [animation] | 1607 | 1607 | map/hendonmyre/hendon_auction.map:91 | 每行包含 ANI 路径、图层、世界坐标 X、Y、Z，逐行创建独立动画。 |
| [apc random point] | 17 | 17 | map/deadtower/035f.map:140 | 地图随机 APC 可用总点数。频道按 AIC 出场点数从小到大划区间，逐次选取并扣除，使用从 64 开始的摆放行。 |
| [auto revive interval] | 2 | 2 | map/chaostest/46000.map:1251 | 词法识别；语义待验证 |
| [background animation] | 1417 | 1417 | map/hendonmyre/hendon_auction.map:36 | 每行指定 ANI 路径、图层及上下位置。按首帧画布宽和缩放确定周期，使用当前帧位移横向平铺。 |
| [champion] | 10 | 10 | map/sunderlanddark/h2807.map:344 | 本地图随机提升为精英的普通怪物摆放行数，区别于摆放行内部的精英类型和值列表。 |
| [chaos final gate index] | 3 | 3 | map/chaostest/chaos_temp.map:246 | 词法识别；语义待验证 |
| [chaos gate bonus fp] | 1 | 1 | map/chaostest/46000.map:1257 | 词法识别；语义待验证 |
| [chaos gate index] | 3 | 3 | map/chaostest/chaos_temp.map:244 | 词法识别；语义待验证 |
| [chaos phase fp] | 2 | 2 | map/chaostest/46000.map:1249 | 词法识别；语义待验证 |
| [chaos phase max] | 4 | 4 | map/chaostest/chaos_temp.map:228 | 词法识别；语义待验证 |
| [chaos phase time] | 4 | 4 | map/chaostest/chaos_temp.map:226 | 词法识别；语义待验证 |
| [chaos zone] | 1 | 1 | map/chaostest/chaos_20.map:194 | 词法识别；语义待验证 |
| [dungeon start area] | 166 | 166 | map/groznyoutside/grozny01.map:46 | 词法识别；语义待验证 |
| [dungeon] | 1712 | 1712 | map/sunderlandpoison/b801.map:17 | 词法识别；语义待验证 |
| [elemental property] | 1 | 1 | sample/mapsample.map:72 | 一个属性字符串，8EE720 通过 899A30 转换为火、水、暗、光或无属性。[小地图](../../../resources/dungeon-minimap.md)在 A4B846 按属性选择图标。 |
| [event monster position] | 1359 | 1359 | map/sunderlandpoison/b801.map:487 | 8EF677 读取三整数位置列表；494E59、4954AB 对大于等于 100 的怪物行号取余一百后读取此表。参考服第一类事件目前使用普通行位置，见 noirpera.md。 |
| [extended tile] | 414 | 414 | map/whiteland/hell_whiteland.map:26 | 词法识别；语义待验证 |
| [far sight scroll] | 1624 | 1624 | map/hendonmyre/hendon_auction.map:30 | [distantback] 远景横向滚动百分比，缺省 100。 |
| [greed] | 1773 | 1773 | map/sunderlandpoison/b801.map:22 | 词法识别；语义待验证 |
| [guild agit entrance info] | 8 | 8 | map/alfhlyra/gate_alfh.map:135 | 公会基地出入口。每组为矩形左上坐标、宽高和两个目标值。4902D0 找不到反向通路时，取该表首组矩形中心。见[公会基地](../../power.md#公会通知和换区)。 |
| [item] | 2 | 2 | map/floatingcastle/sample.map:68 | 词法识别；语义待验证 |
| [map loading image path] | 24 | 24 | map/deadtower/028f.map:131 | 词法识别；语义待验证 |
| [map name] | 1907 | 1907 | map/hendonmyre/hendon_auction.map:250 | 词法识别；语义待验证 |
| [middle sight scroll] | 1506 | 1506 | map/hendonmyre/hendon_auction.map:32 | [middleback] 中景横向滚动百分比，缺省 100。 |
| [monster condition] | 32 | 32 | map/darkelfcemetary/e5401.map:210 | 条件怪物摆放表。记录布局与普通怪物相同，行号在普通表之后。 |
| [monster spawn pos] | 20 | 20 | map/deadtower/035f.map:142 | 先读数量，再读每项三整数。战场通知 91 按位置序号取前两项，B28C53 从对象 +210 取初始高度。塔内 4951CB 以随机 APC 摆放行减 64 后对点数取余，49524B 只取 X、Y，高度为 0。 |
| [monster specific AI] | 1413 | 1413 | map/sunderlandpoison/b801.map:452 | 8EED27 按怪物行读取。8EED85 的 [zone defence] 保存类型 1 和两个坐标，495806 经 +5E0 将其安装到实例。失去目标按模式 27 返回指定点。见[斯顿雪域](../../charnak.md)。 |
| [monster team] | 5 | 5 | map/coldboy/b5802.map:226 | 词法识别；语义待验证 |
| [monster] | 1768 | 1767 | map/sunderlandpoison/b801.map:360 | 普通怪物摆放表。每行依次为编号、自动等级、等级、X、Y、Z、随机掉落、指定掉落、复制类型与怪物类型。精英和超级精英的类型后跟属性数和属性字符串，空表按房间种子抽取。见[精英属性](../../../resources/monster-health.md#精英属性)。CNAIMonster 的入场标记见[地图怪物入场](../../mob.md#地图怪物入场)。 |
| [near sight scroll] | 1622 | 1622 | map/hendonmyre/hendon_auction.map:34 | [close] 近景横向滚动百分比，缺省 100。 |
| [onAttack-bleeding] | 1 | 1 | sample/mapsample.map:259 | 词法识别；语义待验证 |
| [onAttack-blind] | 1 | 1 | sample/mapsample.map:264 | 词法识别；语义待验证 |
| [onAttack-confuse] | 1 | 1 | sample/mapsample.map:260 | 词法识别；语义待验证 |
| [onAttack-lightning] | 1 | 1 | sample/mapsample.map:262 | 词法识别；语义待验证 |
| [onAttack-poison] | 1 | 1 | sample/mapsample.map:263 | 词法识别；语义待验证 |
| [onAttack-slow] | 1 | 1 | sample/mapsample.map:261 | 词法识别；语义待验证 |
| [onAttack-stun] | 1 | 1 | sample/mapsample.map:258 | 词法识别；语义待验证 |
| [passive object] | 1738 | 1738 | map/sunderlandpoison/b801.map:110 | 词法识别；语义待验证 |
| [pathgate pos] | 1856 | 1856 | map/sunderlandpoison/b801.map:50 | 8EEA76 读取左、右、上、下四对 XY。494A45 至 494D12 按通道方向选择 DGN 中的普通、领主或墙壁物件。见[神殿外围](../../temple-map.md)。 |
| [player number] | 1907 | 1907 | map/hendonmyre/hendon_auction.map:1 | 参战人数下限和上限。三张 Grenselos 战场为 2 至 8 人，单人可先入场待机。 |
| [pvp practice start area] | 24 | 24 | map/hendonmyre/west_ura.map:17 | 练习时的两组出生区域。按红、蓝顺序读取两个 x、y、宽、高矩形，玩家取第一组，练习 APC 取第二组。缺少标签时 8EFABD 从 [pvp start area] 的后两组复制。 |
| [pvp start area] | 1907 | 1907 | map/hendonmyre/hendon_auction.map:4 | 个人战、红队、蓝队出生区域，按此顺序读取三个四整数矩形，结合角色足迹选择落点。战场 B29127 用角色编号与席位之积在第一组采样。 |
| [shadow type] | 6 | 5 | map/hendonmyre/hendon_pub_pvp v2.map:26 | 地图阴影类型，未指定为普通黑影。[mirror] 在高档绘制倒影，[more darker] 使用全黑投影。见[角色投影](../../../resources/options.md#角色阴影和地面倒影)及[脚步选音](../../../resources/audio.md#城镇地下城和决斗场的脚步声)。 |
| [sound] | 1754 | 1754 | map/hendonmyre/hendon_auction.map:44 | 词法识别；语义待验证 |
| [special passive object] | 1081 | 1081 | map/sunderlandpoison/b801.map:463 | 依次读取 OBJ 编号、XYZ、内容数和各内容类型与五个参数。monster 用全表行号，item 只对含 item 的行计数，trap 按声明顺序选首个成功项。封印门的 hell party 内容按组号、权重、波次三列读取。 |
| [tile] | 1908 | 1908 | map/hendonmyre/hendon_auction.map:19 | 词法识别；语义待验证 |
| [town movable area] | 53 | 53 | map/hendonmyre/hendon_auction.map:47 | 城镇通路。每组为矩形左上坐标、宽高、目标城镇和区域。48FDA0 取包含角色原点的首个矩形，目标城镇为 -2 时走公会基地入口，-1 时进入地下城选图。见[公会基地](../../power.md#公会通知和换区)。 |
| [type] | 1907 | 1907 | map/hendonmyre/hendon_auction.map:17 | MAP 的用途。地下城按所属编号、通路图形和用途选房。[normal] 为普通房，[boss] 为最终领主房，8EE439 将 [dummy] 读为 2。假领主摆放保留领主类型，跳过通关校验。见[迷乱之村](../../hameln.md)。 |
| [virtual movable area] | 53 | 53 | map/hendonmyre/hendon_auction.map:73 | 词法识别；语义待验证 |
