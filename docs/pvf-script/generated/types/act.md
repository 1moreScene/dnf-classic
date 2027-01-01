# .act 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：7568；解密后总字节数：4515621；带词法诊断文件：0。

下表区分动作声明、通用执行器和怪物实例的实际支持范围。详见 [AI 与 ACT 核对记录](../../ai-act.md)。

内容分类 `empty`：1 个文件。示例：

- monster/newmonsters/screamingcave/hardystorm/action/proc.act

内容分类 `text_lexed`：7567 个文件。示例：

- passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act
- passiveobject/actionobject/spc/laowu/action/buff.act
- monster/newmonsters/lizardman/dragon_man/action/change_breath.act

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [%] | 612 | 359 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:43 | 词法识别；语义待验证 |
| [+] | 738 | 412 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:57 | 词法识别；语义待验证 |
| [-] | 4 | 1 | passiveobject/actionobject/monster/tower_of_despair/action/reina04.act:17 | 词法识别；语义待验证 |
| [/APPENDAGE] | 113 | 105 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:51 | 词法识别；语义待验证 |
| [/BEHAVIOR] | 14176 | 4500 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:365 | 结束行为组。 |
| [/BEHVIOR] | 1 | 1 | monster/newmonsters/golem/ricubaby/action/bomb.act:128 | 词法识别；语义待验证 |
| [/CASTING EX] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/yellow_autotile_bomb05.act:64 | 词法识别；语义待验证 |
| [/CHECKUP] | 4694 | 1413 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:25 | 词法识别；语义待验证 |
| [/COLOR CHANGE EFFECT] | 67 | 63 | monster/newmonsters/goblinkingdom/bombgoblin/action/bomb.act:63 | 词法识别；语义待验证 |
| [/CREATE PASSIVEOBJECT] | 7414 | 1865 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:361 | 词法识别；语义待验证 |
| [/DELETE APPENDAGE] | 21 | 19 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:206 | 词法识别；语义待验证 |
| [/DIM] | 765 | 445 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:24 | 结束当前变量赋值。 |
| [/FALL] | 12 | 12 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/fall_tile.act:39 | 词法识别；语义待验证 |
| [/HP APPENDAGE] | 5 | 5 | monster/newmonsters/grim_priest/grimpriest_nubelus/action/bloodsucking.act:83 | 结束该段范围 HP 变更参数，后续行为不属于该附加。 |
| [/IF] | 878 | 426 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:61 | 结束当前触发器中的表达式比较。 |
| [/INDEX] | 34 | 26 | monster/newmonsters/bantu/_rabbitmedusa/action/ordercover.act:19 | 词法识别；语义待验证 |
| [/IS INDEX] | 3353 | 761 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:20 | 词法识别；语义待验证 |
| [/IS NOT INDEX] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/block2.act:44 | 词法识别；语义待验证 |
| [/IS OBJECT TYPE] | 184 | 112 | monster/newmonsters/goblin/guardianmaster/action/attack.act:49 | 词法识别；语义待验证 |
| [/IS TEAM] | 28 | 14 | passiveobject/actionobject/spc/_cannontrap/action/bodyleft.act:28 | 词法识别；语义待验证 |
| [/MOTION] | 7515 | 7514 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:9 | 结束动作演出声明。 |
| [/PULL APPENDAGE EX] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/booldrave.act:61 | 词法识别；语义待验证 |
| [/RANDOM SELECT] | 543 | 265 | passiveobject/actionobject/spc/despair_tower/sjar/action/sjar_coin_fortune_appear.act:22 | 词法识别；语义待验证 |
| [/RANDOM] | 2 | 1 | passiveobject/actionobject/monster/blood_an/action/move_back.act:24 | 词法识别；语义待验证 |
| [/RHYTHM ACTION] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/frontfly_attack2.act:84 | 词法识别；语义待验证 |
| [/SET POS FORCE] | 185 | 93 | passiveobject/actionobject/monster/grim/priest_noirfera/action/counter1_4.act:40 | 结束这一组坐标、方向、曲线和移动对象参数。AEF97B 在遍历本组受体之前清空上一批位置绑定。 |
| [/SET SPEED] | 1329 | 682 | passiveobject/actionobject/monster/riding/action/drak_sword.act:42 | 词法识别；语义待验证 |
| [/SOUND PROBABILITY] | 20 | 20 | passiveobject/actionobject/monster/jeff/dummy_assaulter/action/shoot.act:18 | 结束带权重的声音表。 |
| [/SOUND] | 1552 | 1551 | monster/newmonsters/lizardman/dragon_man/action/change_breath.act:7 | 结束声音表。 |
| [/SPEECH] | 500 | 496 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:29 | 结束台词表。 |
| [/SUB ANI WITH XYZ] | 14 | 14 | passiveobject/actionobject/spc/laowu/action/buff.act:22 | 词法识别；语义待验证 |
| [/SUB ANI WITH XY] | 1 | 1 | monster/newmonsters/dragon/scasa/action/shout_2_loop.act:60 | 结束带二维偏移的附加动画表。 |
| [/SUB ANI] | 3187 | 3187 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:8 | 结束附加动画表。 |
| [/SUMMON APC] | 15 | 13 | passiveobject/actionobject/monster/giselle/action/joker.act:28 | 结束本次 APC 召唤参数。 |
| [/SUMMON MONSETER] | 1 | 1 | passiveobject/actionobject/monster/gashengrigun/action/summon.act:50 | 词法识别；语义待验证 |
| [/SUMMON MONSTER] | 382 | 252 | monster/newmonsters/realsky/mirkius/action/summon.act:26 | 词法识别；语义待验证 |
| [/TEAM] | 9 | 6 | passiveobject/actionobject/common/action/goblin_fire_arrow.act:16 | 词法识别；语义待验证 |
| [/TELEPORT] | 134 | 92 | monster/newmonsters/draconian/magneus/action/hallucination.act:42 | 词法识别；语义待验证 |
| [/TIRGGER] | 2 | 1 | passiveobject/actionobject/breakableobject/action/scasaegg_fluid.act:48 | 词法识别；语义待验证 |
| [/TRIGGER] | 14895 | 4461 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:51 | 结束触发器声明。 |
| [/sound] | 3 | 3 | monster/newmonsters/aradman/grim_neuer/action/damage1.act:7 | 词法识别；语义待验证 |
| [&lt;=] | 2372 | 1073 | passiveobject/actionobject/spc/laowu/action/buff.act:35 | 词法识别；语义待验证 |
| [&lt;] | 1114 | 428 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:27 | 词法识别；语义待验证 |
| [=&lt;] | 44 | 38 | monster/newmonsters/spider/slotor1/action/webattack.act:47 | 词法识别；语义待验证 |
| [=&gt;] | 245 | 166 | passiveobject/actionobject/monster/jeff/dummy_assaulter/action/shoot.act:91 | 词法识别；语义待验证 |
| [=] | 1025 | 508 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:22 | 词法识别；语义待验证 |
| [&gt;=] | 2140 | 470 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:46 | 词法识别；语义待验证 |
| [&gt;] | 243 | 180 | passiveobject/actionobject/spc/_snipescope/action/body.act:21 | 词法识别；语义待验证 |
| [ACTIVE STATUS] | 71 | 66 | passiveobject/actionobject/monster/shonan/action/poison.act:140 | 请求目标进入指定异常，按原等级与概率结算。自身和所选对象均走受体控制端，等级为零时不建立异常。 |
| [ADD CATEGORY] | 26 | 26 | monster/newmonsters/screamingcave/kingnugol/action/damage1.act:22 | AF7039、AEDF8D 用整数去重添加类别。24 还固定平面坐标。紧接标签而无数值时播放入口读零，无类别变更。 |
| [ADD LAYER] | 19 | 12 | monster/newmonsters/lizardman/avengers/megaira/action/stay.act:29 | AF8C95、AF0F58、7ABAA0 按顺序取层号、ETC 动画槽、X、Y。四项可用数值表达式，随机偏移允许倒序。按层插入并重启动画时钟。 |
| [AI CHARACTER] | 46 | 35 | passiveobject/actionobject/spc/laowu/action/buff.act:28 | 词法识别；语义待验证 |
| [ALL CHARACTER TEAM] | 167 | 98 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:63 | 词法识别；语义待验证 |
| [ALL ENEMY] | 28 | 26 | passiveobject/actionobject/spc/_snipescope/action/body.act:15 | 词法识别；语义待验证 |
| [ALL MONSTER TEAM] | 112 | 52 | passiveobject/actionobject/monster/direzie/action/circle_of_magic_3.act:10 | 词法识别；语义待验证 |
| [ALL OUR TEAM] | 5 | 5 | monster/newmonsters/goblin/throwgoblin/action/bomb.act:24 | 词法识别；语义待验证 |
| [ALLOW FIXTURE] | 3 | 2 | monster/act8/ghost_flu/action/hide_return.act:27 | 词法识别；语义待验证 |
| [ALL] | 1 | 1 | monster/act8/mermanhook/action/fastmove.act:27 | 词法识别；语义待验证 |
| [APPEND HIT] | 24 | 22 | passiveobject/actionobject/spc/despair_tower/action/sogno_hit.act:40 | 对所选目标以当前攻击资料和命令指定的接触偏移追加判交，沿用目标控制端结算。 |
| [APPENDAGE] | 113 | 105 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:40 | AF7B9B 读取持续时间、能力、操作和数值。同一项重新施加会替换旧记录。使用 5B0470 的属性消费者，正期限到达后撤销。92B1A0 原 [hit recovery] 返回类别 30，写 +358 并修正正数 ATK 命中停顿；受击恢复 +258/+260 对应类别 34。 AF7BE1 取单个持续时间，播放时跳过后续标签前的多余整数。 地图物件对怪物和 APC 分别写入各自的能力记录，控制端和 33h 接收端共用。 |
| [ATTACKRECT] | 373 | 306 | passiveobject/actionobject/common/action/junktree.act:38 | 控制攻击框开关或重置已命中记录。同一触发器可先后执行多个行为，停留在原帧不重复清空。 |
| [ATTACK] | 619 | 497 | monster/newmonsters/aradman/grim_kungfu_staff/action/jump.act:45 | 在 SET ACTION 中以 AF6CF1 读取一个攻击编号或随机表达式，再读取 NOW 或 END。作为 CHANGE ACTION FILE 的槽时先读编号再读路径。 |
| [ATTACK_COMMAND] | 28 | 24 | passiveobject/actionobject/monster/action/darkattack2.act:23 | AF6E2D 读取原攻击槽号，AEDBE8 把攻击请求交给选中实例的控制者。 |
| [AXIS INDEX] | 1 | 1 | monster/newmonsters/grim_priest/grimpriest_nubelus/action/dash.act:68 | 读取一个碰撞轴编号。0 为 X，1 为 Y，2 为 Z。只在该轴发生移动碰撞时执行行为。 |
| [BACKSIDE] | 1 | 1 | passiveobject/actionobject/monster/shonan/action/wave_mosis.act:32 | 词法识别；语义待验证 |
| [BASE ANI] | 7511 | 7510 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:2 | MOTION 段中相对 ACT 定位主体 ANI。外层单独声明不生效。 |
| [BEHAVIOR] | 14215 | 4510 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:346 | 按出现顺序登记一组行为，编号从零开始。 |
| [BOUNCE FROM THE WALL] | 2 | 1 | passiveobject/actionobject/spc/_testcyclone/action/hurricaneofjudgement.act:56 | 词法识别；语义待验证 |
| [CAMOUFLAGE] | 5 | 5 | monster/newmonsters/lizardman/avengers/alecto/action/backroll.act:57 | AF0E87 指定伪装开关和毫秒数。怪物实例跨动作计时，影响选敌和显示，关闭或到期播放解除动画。 |
| [CASTING EX] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/yellow_autotile_bomb05.act:58 | 词法识别；语义待验证 |
| [CASTING] | 36 | 36 | monster/act8/botticelli/action/tongbae.act:39 | AF74C8 读取施法时长及完成行为号。AEF05A 启动施法条，AE6C90 在动作结束时移除。4A8B4D、4A8B6C 分别推进当前动作与独立处理动作。AE7AB8 在施法记录与当前 ACT 相同时跳过完成行为。 |
| [CENTER MSG] | 11 | 1 | passiveobject/actionobject/spc/despair_tower/action/control_drop.act:337 | 词法识别；语义待验证 |
| [CHANGE ACTION FILE] | 284 | 79 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:52 | AF991A、AF1DB3 行为 31h。后接目标动作和相对 ACT 路径，DAMAGE、ATTACK、CUSTOM 在路径前读槽号。更换实例的后续动作文件，见[地下城 OBJ 排查](../../dungeon-object-audit.md)。 |
| [CHANGE ATTACK INFO] | 1 | 1 | monster/goblin/action_goblin/changeattackinfo.act:15 | 词法识别；语义待验证 |
| [CHANGE ATTACKINFO] | 31 | 24 | passiveobject/actionobject/monster/shonan/action/kaizen_thunder.act:84 | 按 ACT 相对路径切换当前攻击资料。同帧行为依次执行，命中读取当帧已生效的资料，换动作重新取原槽。 |
| [CHANGE DIRECTION BY TARGET] | 26 | 26 | monster/newmonsters/ranjerus/fireman/action/return_damage1.act:22 | 非零开启按目标转向，零关闭。 |
| [CHANGE DISGUISER] | 1 | 1 | passiveobject/actionobject/monster/action/quest_masa.act:16 | 词法识别；语义待验证 |
| [CHANGE FLOATING HEIGHT] | 1 | 1 | monster/act8/chiefmong/action/proc.act:38 | 词法识别；语义待验证 |
| [CHANGE GRAVITY] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/purple_autotile_gravity00.act:20 | 词法识别；语义待验证 |
| [CHANGE MY TARGET] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/blackhole_mine_4p.act:35 | 词法识别；语义待验证 |
| [CHANGE SIZE END] | 35 | 31 | monster/newmonsters/screamingcave/nugol/action/nugoleat.act:51 | 尺寸插值的终点百分比。ADDD48、ADDD6E 以新比例除以旧横向比例，同步缩放攻击框和受击框。 |
| [CHANGE SIZE START] | 18 | 14 | monster/newmonsters/screamingcave/nugol/action/nugoleat.act:49 | 颜色变化效果的起始尺寸，以百分比指定。怪物动作经 5ABA80 → AE3770 → ADDC40 覆盖 ANI 横纵比例，100 表示原图尺寸。 |
| [CHANGE TIME] | 67 | 63 | monster/newmonsters/goblinkingdom/bombgoblin/action/bomb.act:59 | 词法识别；语义待验证 |
| [CHARACTER ATTACKSUCCESS] | 31 | 1 | monster/newmonsters/screamingcave/highspectresslene/action/kiss.act:38 | 词法识别；语义待验证 |
| [CHARACTER COOLTIME RESET] | 1 | 1 | monster/act8/blackscalemoussambani/action/cooltimereset.act:20 | AFA1B2 读取一个整数，AFA206 释放临时记录。严格检查参数，本版不重置冷却，后续指令继续读取。 |
| [CHARACTER TEAM] | 1 | 1 | passiveobject/actionobject/monster/lizardman/action/lizard_stonebody2.act:13 | 词法识别；语义待验证 |
| [CHARACTER] | 665 | 392 | monster/newmonsters/aradman/grim_kungfu_staff/action/jump.act:30 | 词法识别；语义待验证 |
| [CHARCTER TEAM] | 10 | 7 | passiveobject/actionobject/spc/_cannontrap/action/bodyleft.act:27 | 词法识别；语义待验证 |
| [CHCKUP] | 1 | 1 | passiveobject/actionobject/monster/screamingcave/comein/action/comein_attackside.act:16 | 词法识别；语义待验证 |
| [CHECK AREA] | 4 | 1 | monster/newmonsters/goblin/action_sample/action/_stay.act:8 | AFAE89 读取四个整数，AFAF09 跳过提交。严格检查参数，本版不改变候选对象，后续指令继续读取。 |
| [CHECK DISTANCE] | 22 | 18 | passiveobject/actionobject/monster/treasurenamed/action/detect.act:11 | 词法识别；语义待验证 |
| [CHECK PARTY SLOT] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/jail_p.act:28 | 词法识别；语义待验证 |
| [CHECK SPECIFIC BUFF] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/purple_autotile_gravity00.act:19 | 词法识别；语义待验证 |
| [CHECK TIME] | 1049 | 267 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:13 | 本版不识别。结束当前触发器，保留此前的指令，不按该数值设置触发间隔。 |
| [CHECKED NO] | 3603 | 800 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:26 | 词法识别；语义待验证 |
| [CHECKUP OBJECT] | 1654 | 1007 | monster/newmonsters/lizardman/dragon_man/action/change_breath.act:14 | 词法识别；语义待验证 |
| [CHECKUP] | 4713 | 1418 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:17 | 词法识别；语义待验证 |
| [COLOR CHANGE EFFECT] | 67 | 63 | monster/newmonsters/goblinkingdom/bombgoblin/action/bomb.act:54 | AF20B8 / AF22AD 选取活动对象。5AB570、5AB790 设置通道与缩放的起止值，5AB919 检查寿命。AF23D3 跳过缺省字段，仅指定尺寸时沿用主体原色。装备召唤的自身帧效果随主体显示。 |
| [COOLTIME RESET] | 1 | 1 | monster/newmonsters/goblin/action_sample/action/cooltimereset.act:11 | 词法识别；语义待验证 |
| [CREATE OBJECT] | 1 | 1 | monster/newmonsters/ranjerus/bitbusty/action/proc.act:4 | 词法识别；语义待验证 |
| [CREATE PASSIVEOBJECT] | 7414 | 1865 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:347 | AF5050 读取子物件声明，AEB972 处理等级，AEB9B3、AEBB18 处理定点或 PTL 运动。怪物按触发器选定的接收者和坐标区间创建。4FA3A0、4FA610 经 15h 发送。见 monster-attacks.md。 |
| [CURSE APPENDAGE] | 1 | 1 | monster/goblin/action_goblin/curseappendage.act:16 | AF8514 读取伤害、半径、保留参数和受体等待毫秒。5EA150 创建诅咒光环，角色预警后由控制端检查 42005，同队怪物入场恢复并获得攻速附加。第三项的后续用途尚未确认。 |
| [CUSTOM] | 2581 | 932 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:40 | 作为 SET ACTION 的参数时，怪物 AED638 取 +484 的基数，被动物件 AEDA81 取 +36C 的基数。两者均用 AE34A0 求额外动作下标。 |
| [DAMAGE HP] | 12 | 12 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/fall_tile.act:31 | 词法识别；语义待验证 |
| [DAMAGE] | 58 | 30 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:62 | 在 CHANGE ACTION FILE 中是带下标的受击槽。在 SET ACTION 中由 AED5EC 选择状态 3。波西克的两份第七组没有触发器引用，也未提供击退参数。 |
| [DARKSCALP APPENDAGE] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/bakal/nagor/action/darkscalp.act:41 | 词法识别；语义待验证 |
| [DEFAULT ATTACK INFO] | 3 | 3 | monster/newmonsters/gbl/webcannon/action/buster.act:13 | 词法识别；语义待验证 |
| [DEFAULT ATTACKINFO] | 7 | 7 | passiveobject/actionobject/spc/_avengers/overkill2/action/loop.act:16 | 声明动作默认攻击资料的文件名。 |
| [DEFAULT] | 26 | 26 | passiveobject/actionobject/monster/shonan/action/poison.act:158 | 词法识别；语义待验证 |
| [DELETE APPENDAGE] | 21 | 19 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:201 | AF0C32 按来源、能力、操作和数值移除匹配记录，持续时间不参与匹配。地图物件经 33h 对怪物和 APC 也保留来源。 |
| [DESTROY OBJECT] | 7 | 7 | monster/act8/dark_ghost/action/proc.act:4 | 词法识别；语义待验证 |
| [DESTROY] | 1613 | 1517 | passiveobject/actionobject/spc/laowu/action/buff.act:42 | AF64D2 的操作数 14。AECEB4 按类型分派，地图怪物由目标控制者报告命令 42 并等待通知 38；无频道行的召唤走 17h，普通 OBJ 复用销毁与末动作。不得猜作独立无掉落删除包，见 noirpera.md。 |
| [DIE_COMMAND] | 2 | 2 | monster/newmonsters/goblinkingdom/glig/glig/action/grow.act:52 | 词法识别；语义待验证 |
| [DIM] | 765 | 445 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:20 | AF754D 读取赋值。AEF2CF 使用来源 ACT 的 +2E4 变量表，按名称写入整数。同一怪物的移动和休息动作可各有独立的 time1。见[根特东门](../../gent-east.md)。 |
| [DIRECT DO BEHAVIOR] | 49 | 42 | monster/newmonsters/direzie/action/backstep.act:57 | 词法识别；语义待验证 |
| [DIRECTION] | 13 | 5 | monster/newmonsters/cartel/peltshu/action/jump_summon2.act:73 | 词法识别；语义待验证 |
| [DISEASE APPENDAGE] | 3 | 3 | passiveobject/actionobject/monster/frenken/action/body.act:20 | 词法识别；语义待验证 |
| [DISPLAY TARGET] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/yellow_autotile_bomb05.act:62 | 词法识别；语义待验证 |
| [DISTANCE] | 1168 | 584 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:39 | 词法识别；语义待验证 |
| [DISTROY] | 1 | 1 | passiveobject/actionobject/common/action/jeff_obliquemissile.act:30 | 词法识别；语义待验证 |
| [DO BEHAVIOR] | 16159 | 4416 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:48 | 按选择器和行为下标执行，选择结果为空时受触发器条件约束。 AFC153 遇到缺少选择器的组尾时不提交本条。 |
| [DO ME] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/yellow_autotile_bomb05.act:63 | 词法识别；语义待验证 |
| [DO PROC BEHAVIOR] | 102 | 45 | monster/newmonsters/ancient/noir_dimension_gate/action/proc.act:13 | AE5175 检查来源 +128，仍从来源 ACT 表按选择器执行；33h 类型 13 路由独立动作。没有独立动作的来源不执行，见 noirpera.md。 |
| [DOWN] | 69 | 62 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:59 | 词法识别；语义待验证 |
| [EFFECT ALPHA END] | 34 | 33 | monster/newmonsters/goblinkingdom/bombgoblin/action/bomb.act:57 | 词法识别；语义待验证 |
| [EFFECT ALPHA START] | 1 | 1 | passiveobject/actionobject/act8/monster/mermadia/action/eel2.act:17 | 词法识别；语义待验证 |
| [EFFECT BLUE END] | 2 | 1 | passiveobject/actionobject/monster/wooden_doll/action/buttom_eff.act:26 | 词法识别；语义待验证 |
| [EFFECT BLUE START] | 3 | 2 | monster/newmonsters/militiaman/militiaman/action/bomb.act:27 | 词法识别；语义待验证 |
| [EFFECT GREEN END] | 2 | 1 | passiveobject/actionobject/monster/wooden_doll/action/buttom_eff.act:34 | 词法识别；语义待验证 |
| [EFFECT GREEN START] | 2 | 1 | passiveobject/actionobject/monster/wooden_doll/action/buttom_eff.act:32 | 词法识别；语义待验证 |
| [EFFECT RED END] | 33 | 32 | monster/newmonsters/goblinkingdom/bombgoblin/action/bomb.act:55 | 词法识别；语义待验证 |
| [EFFECT RED START] | 2 | 1 | passiveobject/actionobject/monster/wooden_doll/action/buttom_eff.act:28 | 词法识别；语义待验证 |
| [ENABLE] | 1635 | 625 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:11 | 读取触发器的初始开关。运行中修改仅影响对应实例。 |
| [END] | 170 | 165 | monster/newmonsters/screamingcave/kingnugol/action/laserspit.act:55 | 作为 SET ACTION 参数时，AF6D99 对应操作数 12。AEB490 暂存下一状态与参数，在当前动作结束时提交。 |
| [ENEMY TEAM] | 9 | 7 | monster/newmonsters/grim_priest/grimpriest_nubelus/action/bloodsucking.act:78 | 词法识别；语义待验证 |
| [ETC_COMMAND] | 41 | 41 | monster/newmonsters/goblin/throwgoblin/action/bomb.act:31 | 读取命令、是否传目标和持续时间。控制端按 0x34 发送，接收端校验对象与控制权。 |
| [FACE TO FACE] | 5 | 3 | monster/act8/dark_ghost/action/attack1_start_hero.act:47 | 词法识别；语义待验证 |
| [FALL] | 12 | 12 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/fall_tile.act:26 | 本版不识别。结束当前行为。后续 MOTION 由外层读取，缺少结束符时一直读到文件尾。 |
| [FIX DIRECTION] | 463 | 91 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:358 | 词法识别；语义待验证 |
| [FIXTURE] | 18 | 18 | monster/act8/woodendoll_ny/action/woodendoll_yellow.act:27 | 紧接 ADD CATEGORY 或 REMOVE CATEGORY 时属于下一标签。899580 未读到整数返回零，不把这个标签替换为类别 24。 |
| [FLASH SCREEN EX] | 3 | 3 | passiveobject/actionobject/spc/despair_tower/action/gravity_stay1.act:41 | 词法识别；语义待验证 |
| [FLASH SCREEN] | 71 | 57 | monster/act8/ghost_flu/action/sout.act:198 | 按渐入、保持、渐出毫秒数、透明度和三色分量提交底层闪屏。AF0F4B 调用 600F60 时不检查来源是否在视口内，层号为 2。见[斯卡萨与风力](../../scasa.md)。 |
| [FOLLOW SUMMONER] | 2 | 2 | passiveobject/actionobject/monster/bloodbutterfly/action/cocoon_apc2.act:59 | 词法识别；语义待验证 |
| [FOLLOWING TARGET AND DIRECTION] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/angel.act:27 | 词法识别；语义待验证 |
| [FOLLOWING TARGET] | 27 | 21 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/coinchange.act:97 | 词法识别；语义待验证 |
| [FOLLOWING TYPE] | 2 | 2 | passiveobject/actionobject/monster/giselle/action/joker.act:46 | 词法识别；语义待验证 |
| [FORCE] | 28 | 28 | passiveobject/actionobject/monster/shonan/action/poison.act:160 | 词法识别；语义待验证 |
| [FRAME] | 11261 | 3665 | monster/newmonsters/lizardman/dragon_man/action/change_breath.act:10 | 起止帧均包含。无 ON 事件时，条件未通过可在当前帧继续检查。AE516C 在行为未改变帧时置位。AE787C 经 AE3400 在首次停留零帧时清执行标志。连续采到零帧时，即使中途经过零时长末帧也不再清除。见[根特东门](../../gent-east.md)和[杰娜的光雷](../../antberr.md)。 |
| [FRONTSIDE] | 8 | 4 | passiveobject/actionobject/monster/dimensiongate/bakal/gold/action/attack_shield.act:32 | 词法识别；语义待验证 |
| [GET TARGET] | 126 | 92 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:46 | AFB888 对当前集合按距离、HP、MP、等级或随机选择。B00086 要求集合非空。LAST ATTACKSUCCESS 不属于排序字段，仅通过非空检查，不截取。 |
| [GET TIME] | 1017 | 340 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:23 | AE7F21 从 ACT 的 +7C 取得来源，BC3B90 读取其 +50 计时器，结果以毫秒为单位。 |
| [GRAVITY] | 8 | 8 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/fall_tile.act:37 | 词法识别；语义待验证 |
| [HELLOFHEAL APPENDAGE] | 2 | 2 | monster/newmonsters/screamingcave/hardystorm/action/move.act:24 | AF4EB7 依次读取反扣百分比和持续毫秒数。5B8FF0 在受体 HP 高于上次非零记录时按增量反扣，保留扣减前读数，再检查期限。 |
| [HIGH] | 3 | 3 | passiveobject/actionobject/spc/despair_tower/action/summon_ghost.act:19 | 词法识别；语义待验证 |
| [HOLD] | 63 | 55 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/jail_p.act:24 | 词法识别；语义待验证 |
| [HP APPENDAGE] | 5 | 5 | monster/newmonsters/grim_priest/grimpriest_nubelus/action/bloodsucking.act:75 | AF7F14 读取时长、半径、队伍、数值类型、基准、增减量与间隔。5E879E 按严格大于间隔判断。相同来源重新施加会替换原附加。 |
| [HP MAX] | 3 | 3 | monster/newmonsters/grim_priest/grimpriest_nubelus/action/bloodsucking.act:80 | 词法识别；语义待验证 |
| [HP] | 355 | 292 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:53 | 词法识别；语义待验证 |
| [ICE APPENDAGE] | 3 | 3 | monster/newmonsters/bantu/sati/action/magic.act:16 | AF82E6 依次读取攻击力、半径和间隔毫秒。受体附加首次等待半个间隔，之后按完整间隔请求 42003 和冰冻。详见 monster-act-runtime.md。 |
| [IF FAIL] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/frontfly_attack2.act:79 | 词法识别；语义待验证 |
| [IF SUCCESS] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/frontfly_attack2.act:74 | 词法识别；语义待验证 |
| [IF] | 878 | 426 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:55 | AFB657 读取两侧表达式和比较符。AFFE8F 取值后由 58C7A0 比较整数，未通过时不执行后续行为。 |
| [INDEX] | 7812 | 2070 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:348 | 参数含义随外围指令变化。创建被动物件时支持固定编号、RANDOM 和 RANDOM SELECT 列表。控制者在 AEB760 按 AE34A0 抽取编号。 |
| [INFECTION APPENDAGE] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/insent/action/basic2.act:52 | 词法识别；语义待验证 |
| [IS BACKPOS] | 6 | 3 | passiveobject/actionobject/breakableobject/action/pub_table_overturn.act:30 | 词法识别；语义待验证 |
| [IS DIRECTION TO MOVE] | 8 | 7 | monster/act8/zombie_marine/action/move.act:16 | 将移动方向开关归一化后写入当前实例。 |
| [IS END MAP VERTICALLY] | 1 | 1 | passiveobject/actionobject/spc/_testcyclone/action/hurricaneofjudgement.act:49 | 词法识别；语义待验证 |
| [IS END MAP] | 3 | 3 | passiveobject/actionobject/spc/_testcyclone/action/hurricaneofjudgement.act:64 | 词法识别；语义待验证 |
| [IS FIRE DAMAGE] | 5 | 5 | passiveobject/actionobject/monster/direzie/action/divol_down.act:41 | 词法识别；语义待验证 |
| [IS FRONTPOS] | 7 | 4 | monster/act8/zombie_marine/action/proc.act:9 | 词法识别；语义待验证 |
| [IS GRABABLE] | 21 | 19 | monster/act8/ghost_flu/action/bite.act:36 | AFFFE6…B00058 取活动对象 +30C 的可抓取判定，再与声明布尔值比较。 |
| [IS IN POS] | 2160 | 120 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:21 | 本版不识别。触发器读到此处即结束。若前面有 CHECK TIME，则已在该处结束。 |
| [IS INDEX] | 3413 | 791 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:18 | AFB291 读取对象编号列表。播放时首个非整数结束并消耗本列表，严格检查仍校验结束标记。 |
| [IS LEFT] | 2 | 2 | passiveobject/actionobject/monster/gbl_breeding/action/dendroid_gosh.act:16 | 词法识别；语义待验证 |
| [IS NOT INDEX] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/block2.act:42 | 词法识别；语义待验证 |
| [IS NOT TARGET STATE] | 6 | 5 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/coin1.act:42 | 词法识别；语义待验证 |
| [IS OBJECT TYPE] | 184 | 112 | monster/newmonsters/goblin/guardianmaster/action/attack.act:47 | 词法识别；语义待验证 |
| [IS OURTEAMATTACKED] | 1 | 1 | passiveobject/actionobject/event/action/cage.act:16 | 词法识别；语义待验证 |
| [IS RIGHT] | 2 | 2 | passiveobject/actionobject/monster/gbl_breeding/action/dendroid_gosh.act:33 | 词法识别；语义待验证 |
| [IS TARGET STATE] | 19 | 19 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/coinchange.act:152 | 词法识别；语义待验证 |
| [IS TARGETACTIVESTATUS] | 1 | 1 | passiveobject/actionobject/event/action/candle_bomb.act:26 | 词法识别；语义待验证 |
| [IS TEAM] | 37 | 20 | passiveobject/actionobject/spc/_cannontrap/action/bodyleft.act:26 | 词法识别；语义待验证 |
| [IS VISIBLE] | 2 | 2 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/sidefly1.act:306 | 词法识别；语义待验证 |
| [IS WATER DAMAGE] | 1 | 1 | passiveobject/actionobject/monster/disguiser/action/tower_disguisersummoner1.act:20 | 词法识别；语义待验证 |
| [JUMP OUT] | 43 | 23 | monster/newmonsters/heaven/captainshured/action/destroyyou.act:40 | AF5636 读取三个数与两个方向。方式 1 通过 16h 发送八字节跳出资料，不播放召唤阵。 |
| [JUMP TO TARGET] | 1 | 1 | monster/act8/blackscalemoussambani/action/heromove.act:22 | 词法识别；语义待验证 |
| [JUMP] | 8 | 8 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/attribute-fire_fall.act:67 | 词法识别；语义待验证 |
| [LANDTYPE APPENDAGE] | 3 | 3 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:129 | 词法识别；语义待验证 |
| [LAST ACTIVE ATTACKER] | 1 | 1 | monster/act8/ghost_flu/action/proc.act:163 | 词法识别；语义待验证 |
| [LAST ACTIVE ATTACKSUCCESS] | 13 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/gold/action/attack_shield.act:12 | 词法识别；语义待验证 |
| [LAST ATTACKER] | 29 | 17 | passiveobject/actionobject/spc/_cannontrap/action/bodyleft.act:24 | 选择受击事件记录的攻击者，独立处理动作保留事件对应身份，区别于当前 AI 目标。 |
| [LAST ATTACKSUCCESSES] | 7 | 5 | monster/act8/burnbotti/action/onekick.act:42 | 词法识别；语义待验证 |
| [LAST ATTACKSUCCESS] | 280 | 122 | passiveobject/actionobject/monster/riding/action/drak_sword.act:19 | 取本动作最近一次成功攻击的目标。命中回调保留当时的帧号与目标身份。 |
| [LAST TARGET PRIORITY] | 5 | 5 | monster/act8/burnbotti/action/turn1.act:41 | 词法识别；语义待验证 |
| [LEFT] | 101 | 51 | passiveobject/actionobject/monster/silverspoon/action/danger_prison_destory.act:59 | 词法识别；语义待验证 |
| [LEVEL] | 7812 | 2070 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:352 | 词法识别；语义待验证 |
| [LIFE TIME] | 67 | 63 | monster/newmonsters/goblinkingdom/bombgoblin/action/bomb.act:61 | 词法识别；语义待验证 |
| [LIMIT] | 966 | 610 | passiveobject/actionobject/spc/_snipescope/action/body.act:12 | 正值限制触发次数。执行器按动作实例计数，动画循环到第零帧不清次数。 |
| [LOAD TARGET] | 66 | 22 | monster/act8/botticelli/action/turn2.act:49 | 词法识别；语义待验证 |
| [LOW] | 40 | 35 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:49 | 词法识别；语义待验证 |
| [MAGIC CIRCLE] | 45 | 25 | monster/newmonsters/realsky/mirkius/action/summon.act:25 | 怪物召唤默认方式 2，先建立 48024 的三层法阵。6BE1D5 在中层到达第 9 帧时交付怪物。 |
| [ME] | 15017 | 4220 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:49 | 使用当前动作所属对象。 |
| [MIND CONTROL APPENDAGE] | 4 | 4 | monster/newmonsters/ranjerus/maryjane/action/cast.act:40 | 词法识别；语义待验证 |
| [MONSTER TEAM] | 18 | 10 | monster/newmonsters/heaven/captainshured/action/destroyyou.act:107 | 词法识别；语义待验证 |
| [MONSTER] | 477 | 311 | monster/newmonsters/ancient/noir_dimension_gate/action/proc.act:4 | 词法识别；语义待验证 |
| [MOTION] | 7523 | 7510 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:1 | 开始动作演出声明。 |
| [MOVE ME] | 139 | 90 | passiveobject/actionobject/monster/grim/priest_noirfera/action/counter1_4.act:39 | AF7B3E 识别为位置指令 10h。AE4467 对动作来源检查通行并改写它的坐标，参照对象不进入 HOLD。检查不通过时仅写高度。 |
| [MOVE REDUCE] | 9 | 9 | monster/newmonsters/ranjerus/g3/action/stay1.act:996 | AE41E0、AE4249 在 X 轴选择非加速插值，AE426E、AE429D 调 43F720。只有起点的轴不插值。 |
| [MOVE TARGET] | 19 | 17 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/tell.act:25 | 与 MOVE ME 决定 SET POS FORCE 的写入对象。以最后一项为准，未指定时移动被选中的对象。 |
| [MOVE TO TARGET] | 4 | 4 | monster/act8/botticelli/action/turn2.act:114 | 词法识别；语义待验证 |
| [MOVE TO] | 5 | 5 | monster/act8/burnbotti/action/turn1.act:44 | 词法识别；语义待验证 |
| [MOVE UNIFORM] | 9 | 8 | monster/newmonsters/ranjerus/g3/action/stay1.act:995 | 词法识别；语义待验证 |
| [MOVEBACK] | 5 | 5 | monster/act8/chiefmongghost_2nd/action/damage1.act:22 | 作为 CHANGE ACTION FILE 的动作槽未被 AF9950 识别，终止该行为组并保留前缀。 |
| [MOVE] | 58 | 58 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:56 | 词法识别；语义待验证 |
| [MP] | 2 | 2 | passiveobject/actionobject/monster/tower_of_despair/action/aura_hit.act:22 | 词法识别；语义待验证 |
| [MUCU LIMIT CONTROL] | 3 | 3 | passiveobject/actionobject/monster/dimensiongate/bakal/gold/action/defence_shield_bottom.act:53 | AF0794 → 4DD390 在目标角色启动毫秒时钟。4EEC60 检查技能的物品消耗入口，4EE8C9 到期解除，见 passive-playback.md。 |
| [MY OPPOSITE DIRECTION] | 18 | 8 | monster/newmonsters/lizardman/kungfulizard/action/counter4_1.act:101 | 词法识别；语义待验证 |
| [MY TEAM] | 3 | 3 | monster/act8/mermanmage/action/heal.act:68 | 词法识别；语义待验证 |
| [NEUTRAL] | 61 | 15 | monster/newmonsters/blood_an/goblin_propeller/action/dashshootup.act:129 | 词法识别；语义待验证 |
| [NO EFFECT] | 423 | 266 | passiveobject/actionobject/monster/giselle/action/joker.act:25 | 召唤使用直接创建方式，不经过法阵。后续 JUMP OUT 可以改写创建方式。 |
| [NORMAL] | 4 | 4 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/yellow_autotile_bomb05.act:61 | 词法识别；语义待验证 |
| [NOT USE DIRECTION] | 8 | 3 | passiveobject/actionobject/map/ghosttrain/action/ghost_move_1.act:37 | 词法识别；语义待验证 |
| [NOT USE OBJECT DIRECTION] | 1 | 1 | passiveobject/actionobject/monster/shonan/action/energyball_hit.act:17 | 词法识别；语义待验证 |
| [NOT USE OBJECT ZPOS] | 1 | 1 | passiveobject/actionobject/spc/despair_tower/action/defence_shield_bottom.act:24 | 词法识别；语义待验证 |
| [NOW] | 1652 | 1332 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:669 | 词法识别；语义待验证 |
| [OFF] | 3473 | 801 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:364 | 词法识别；语义待验证 |
| [OFf] | 3 | 3 | passiveobject/actionobject/map/dimentiongate/cosmofiend/action/rad_ballb2.act:257 | 混合大小写不符合 AF620B 的开关名称，停止读取当前行为组。 |
| [ON ATTACKSUCCESS] | 311 | 298 | passiveobject/actionobject/monster/riding/action/drak_sword.act:17 | 由实际碰撞源的控制端派发。4F953F → AE5820 对 STUCK 也派发该事件，后续条件由触发器另行检查。详见[斯卡萨](../../scasa.md)。 |
| [ON CREATE OBJECT] | 1 | 1 | monster/newmonsters/ranjerus/bitbusty/action/proc.act:2 | 词法识别；语义待验证 |
| [ON DAMAGE] | 240 | 168 | monster/newmonsters/ancient/noir_dimension_gate/action/proc.act:2 | 词法识别；语义待验证 |
| [ON DESTROY ME] | 3 | 3 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/sidefly.act:418 | 词法识别；语义待验证 |
| [ON DESTROY OBJECT] | 14 | 13 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/aura.act:45 | 对象注销时以被移除者的身份和最后位置派发。独立处理动作无需主动画即可接收。 |
| [ON END ACTION] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/warningblock.act:71 | 在退出动作时触发，区别于主体动画结束。 |
| [ON END BEHAVIOR] | 5 | 5 | monster/act8/burnbotti/action/turn1.act:25 | 词法识别；语义待验证 |
| [ON MOVE COLLISION] | 8 | 8 | passiveobject/actionobject/monster/riding/action/bullet_red.act:6 | 移动受阻时触发。未指定轴时响应 X 或 Y。怪物 ACT 已接入平面轴，普通 OBJ 沿用不区分轴的碰撞通知。 |
| [ON SET ACTION] | 473 | 462 | monster/newmonsters/realsky/mirkius/action/summon.act:6 | 在安装动作时触发。 |
| [ON] | 2605 | 671 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:12 | 词法识别；语义待验证 |
| [OVERTURN] | 18 | 18 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:73 | 词法识别；语义待验证 |
| [PARTICLE FILENAME] | 7412 | 1863 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:350 | 在 [CREATE PASSIVEOBJECT] 中相对 ACT 目录查找运动 PTL。空名或归档未命中时按无运动文件的分支放置子对象。 |
| [PARTICLE] | 690 | 335 | monster/newmonsters/lizardman/dragon_man/action/change_breath.act:50 | 怪物 ACT 以相对路径和三个坐标偏移创建临时粒子发生器，提交一批后释放发生器。见[斯卡萨与风力](../../scasa.md)。 |
| [PARTY TARGET] | 253 | 162 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/red_success_07_tile.act:7 | 词法识别；语义待验证 |
| [PASSIVE OBJECT] | 26 | 17 | passiveobject/actionobject/monster/guardiangoblin/action/throwspear2.act:20 | 词法识别；语义待验证 |
| [PASSIVE] | 2855 | 500 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:16 | 词法识别；语义待验证 |
| [PATTERN] | 42 | 7 | monster/newmonsters/goblin/action_sample/action/patternstart.act:11 | 作为 SET ACTION 的动作类型未被 AF6D1D 识别，终止该行为组。此处不解释它在其他位置的含义。 |
| [PLAYER] | 17 | 14 | passiveobject/actionobject/monster/tower_of_despair/action/death_touch_t.act:10 | 词法识别；语义待验证 |
| [POINT] | 30 | 30 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:103 | 词法识别；语义待验证 |
| [POS] | 7958 | 2136 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:354 | 创建、传送和召唤的三轴位置表达式。执行时逐轴求值，再按命令的基准对象、方向及地图绝对坐标标志换算。 |
| [PULL APPENDAGE EX] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/booldrave.act:53 | 词法识别；语义待验证 |
| [PULL APPENDAGE] | 51 | 48 | monster/newmonsters/crimebuffalo/grim_crimebuffalogeneral/action/magic1loop.act:21 | 三个整数依次给出横纵速度和持续毫秒数。附加保留来源身份，逐次朝来源移动并检查阻挡。 |
| [RANDOM CHECK] | 11 | 7 | monster/act8/mermadia_warrior/action/stay.act:20 | 本版不识别。结束当前触发器，不进行概率抽取。 |
| [RANDOM SELECT] | 575 | 265 | passiveobject/actionobject/spc/despair_tower/sjar/action/sjar_coin_fortune_appear.act:11 | 后接候选列表。AF3F64 读取速度轴候选直到首个非整数，随后 AF5FFD 继续扫描后续轴。其他上下文使用各自的列表读取器。 |
| [RANDOM] | 989 | 255 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:112 | AF3F26 保留两个端点。AE351C…AE3542 取较小端点加随机数对端点差绝对值的余数，包含较小值，排除较大值。适用于经 AE34A0 求值的 CUSTOM、创建编号及坐标。 |
| [REALDUNGEON CHECKUP] | 38 | 2 | passiveobject/actionobject/monster/soniccannon-thunder/action/__thunder.act:9 | 词法识别；语义待验证 |
| [REFRESH MOVEINFO] | 3 | 3 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/block.act:14 | 词法识别；语义待验证 |
| [REMOVE ACTIVE STATUS] | 3 | 3 | passiveobject/actionobject/spc/despair_tower/action/bleeding_lift.act:16 | 词法识别；语义待验证 |
| [REMOVE CATEGORY] | 33 | 33 | monster/newmonsters/silverspoon/silverclown_ballacrobat/action/stone_attack.act:84 | AF6FD3、AEE144 按整数删除类别，移除 24 时解除位置固定。缺少数值时不删除类别。 |
| [REMOVE LAYER] | 12 | 4 | monster/newmonsters/heaven/mechanicgiselle/mechanicgiselle/action/substay.act:51 | AF8D7D、AF0FEC、7ABAE0 依 ETC 动画槽取得原动画，4A7C50 移除首个同一动画的附层。 |
| [RESET] | 516 | 394 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:96 | 跟在 TRIGGER 后清次数和帧执行标志，保留开关。跟在 ATTACKRECT 后清除命中记录。 |
| [RESTORE] | 197 | 180 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:52 | 按指定单位恢复目标 HP 或 MP。百分比以受体相应上限为基准，自身与跨对象路径均交给受体控制端。 |
| [REVERSE] | 42 | 41 | monster/newmonsters/heaven/specialforce/action/turning.act:56 | 词法识别；语义待验证 |
| [RHYTHM ACTION] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/frontfly_attack2.act:38 | 词法识别；语义待验证 |
| [RIGHT] | 427 | 123 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:359 | 词法识别；语义待验证 |
| [SAVE TARGET OBJECT] | 30 | 28 | monster/act8/botticelli/action/turn2.act:39 | 词法识别；语义待验证 |
| [SAY SPEECH WITH POSITION] | 4 | 4 | passiveobject/actionobject/monster/haze/action/stick_talk.act:24 | 词法识别；语义待验证 |
| [SAY SPEECH] | 172 | 117 | passiveobject/actionobject/monster/treasurenamed/action/runaway.act:14 | 将原字面文本或表号引用交给发言对象，按 539A70 的普通气泡显示，随对象离场清除。 |
| [SEND DO BEHAVIOR] | 61 | 60 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/red_success_07_tile.act:153 | 词法识别；语义待验证 |
| [SEND MESSAGE] | 71 | 67 | monster/newmonsters/goblin/throwgoblin/action/bomb.act:30 | 词法识别；语义待验证 |
| [SET ACTION] | 1822 | 1479 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:666 | AED61C 将 ATTACK 编为状态 8 和原攻击下标。NOW 立即请求，END 由当前动作保存至结束。不同接收对象使用各自的状态表。 AE79B7 的 CUSTOM 以 +484 返回值加原槽号，怪物基址为 17。 AED9F9 触发 STAND 后，AF2DC9 继续本组紧随的 SET SPEED。 |
| [SET COLOR] | 4 | 4 | monster/goblin/action_goblin/die.act:26 | 词法识别；语义待验证 |
| [SET DAMAGE BOX] | 19 | 15 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/jail_p.act:58 | 词法识别；语义待验证 |
| [SET DAMAGE CHECK] | 4 | 4 | monster/newmonsters/bwanga/action/move2.act:33 | 启用时按第二个参数设置累计伤害时长，禁用时停止统计。两者均重置累计值和计时。 |
| [SET DIRECTION] | 225 | 204 | monster/newmonsters/screamingcave/kingnugol/action/laserspit.act:66 | 写入接收者朝向。TO TARGET 根据有效目标与自身 X 坐标求方向。 |
| [SET FRAME] | 173 | 140 | passiveobject/actionobject/spc/_snipescope/action/body.act:29 | AEF14A 重定位主体和附加动画，派发目标帧，跳过中间帧的触发。AE4618 即使定位到非零帧也清除帧执行标志，保留 LIMIT 次数。 |
| [SET GRABABLE] | 6 | 4 | monster/newmonsters/silverspoon/silverclown_crutches/action/a_rara.act:117 | AF8DE2 读整数，AF15FB 比较 1 后经 +52C 设置受体的可抓取开关。抓取判定另检查当前动作和状态。 |
| [SET HOLD DOWNANI] | 8 | 5 | passiveobject/actionobject/monster/shonan/action/poison.act:155 | 词法识别；语义待验证 |
| [SET HP] | 21 | 20 | monster/newmonsters/blood_an/goblin_propeller/action/selfdie.act:30 | AF6734 读取，AED114 每批受体求值一次；活动对象经 +410(value,0,1) 直接赋值及死亡门，OBJ 经 +37C 写生命。不是一次受击，不触发 ON DAMAGE，见 passive-room.md、noirpera.md。 |
| [SET OUTLINE] | 18 | 11 | passiveobject/actionobject/spc/_cypherobject/action/attack.act:14 | 词法识别；语义待验证 |
| [SET OVERTURN] | 24 | 9 | monster/newmonsters/lizardman/kungfulizard/action/counter4_1.act:127 | AF19D0 对已被抓取的目标请求翻转动作，按 AEB4D0 的可用动画顺序回退。 |
| [SET PARTY TARGET] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/flybr1.act:36 | AF1169 选择队伍席位。单人取实际席位，多人指定席位缺席且第二项为 1 时，从当前目标下一席环绕查找。 |
| [SET PASSTYPE] | 3 | 3 | passiveobject/actionobject/monster/jeff/action/healbox_stay.act:15 | 词法识别；语义待验证 |
| [SET POS FORCE] | 185 | 93 | passiveobject/actionobject/monster/grim/priest_noirfera/action/counter1_4.act:32 | AEF97B 按帧把已选择的对象绑定到指定位置，动作退出时撤销强制位置。 |
| [SET RANDOM TARGET] | 1 | 1 | monster/newmonsters/ranjerus/bitbusty/action/changetarget.act:24 | AF13BA 从本次行为的受体表抽取一次，AF1437 转为 IRDCollisionObject，544CE0 写入来源 CNAIMonster 的目标。 |
| [SET SAVED TARGET] | 4 | 4 | monster/act8/botticelli/action/turn2.act:112 | 词法识别；语义待验证 |
| [SET SPEED] | 1333 | 685 | passiveobject/actionobject/monster/riding/action/drak_sword.act:36 | AF5E55 到 AF6012 读取指定各轴。AEC8C8 调用接收者 +CC，向左时将 X 取反，Y 不反向。脚本召唤怪物已接平面速度与碰撞，Z 轴仍须单独核对。 |
| [SET TEAM] | 40 | 23 | passiveobject/actionobject/monster/at_5t_walker/action/rocketboom.act:49 | 词法识别；语义待验证 |
| [SET USE HOMING] | 29 | 22 | passiveobject/actionobject/monster/action/blackhole_mine.act:23 | 本版不识别。结束当前行为，不改变对象的跟踪设置。 |
| [SET VISIBLITY] | 11 | 6 | passiveobject/actionobject/monster/bloodbutterfly/action/cocoon_chr_start.act:42 | 词法识别；语义待验证 |
| [SET WIDTH] | 4 | 3 | passiveobject/actionobject/monster/jeff/action/healbox_stay.act:12 | 词法识别；语义待验证 |
| [SET Z ACCEL] | 1 | 1 | passiveobject/actionobject/trap/action/snowball.act:16 | AEC72B…AEC79E 设置运动记录的 Z 轴加速度。8105 进入动作时用 −2000 覆盖 OBJ 的重力加速度。见[利库天井](../../ridge.md#哥布林投石车与雪球)。 |
| [SHAKE INPUT] | 1 | 1 | passiveobject/actionobject/monster/action/bubble_explosion.act:5 | 词法识别；语义待验证 |
| [SHAKING] | 175 | 167 | passiveobject/actionobject/common/action/junktree.act:35 | 词法识别；语义待验证 |
| [SIT] | 20 | 20 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:70 | 词法识别；语义待验证 |
| [SOUND PROBABILITY] | 20 | 20 | passiveobject/actionobject/monster/jeff/dummy_assaulter/action/shoot.act:14 | 每组为声音名、帧号和权重。抽样上界为总权重与 100 的较大者，剩余区间静音。 |
| [SOUND] | 1554 | 1552 | monster/newmonsters/lizardman/dragon_man/action/change_breath.act:4 | 每组为声音名和帧号，权重 100。同帧多项共同抽取。 |
| [SPEECH] | 500 | 496 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:25 | 每组为台词引用、帧号和权重。怪物同帧按原顺序累计权重抽取一条，不足 100 的余量不发言。选中后由 +568 调用 501510，当前动作同帧不重播。 |
| [SPEED] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/booldrave.act:54 | 词法识别；语义待验证 |
| [STAND] | 172 | 157 | monster/act8/botticelli/action/turn2.act:162 | 词法识别；语义待验证 |
| [STAY] | 53 | 53 | monster/newmonsters/lizardman/dragon_man/action/change_action.act:53 | 词法识别；语义待验证 |
| [SUB ANI WITH XYZ] | 14 | 14 | passiveobject/actionobject/spc/laowu/action/buff.act:9 | 本版演出读取器跳过此声明，不生成附层。只有 SUB ANI 与 SUB ANI WITH XY 会登记附层。 |
| [SUB ANI WITH XY] | 1 | 1 | monster/newmonsters/dragon/scasa/action/shout_2_loop.act:39 | 每组在路径、帧和层次后增加 X、Y 偏移。翻面仅改变 X 偏移方向。 |
| [SUB ANI] | 3187 | 3187 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:4 | 每组依次为 ANI 路径、主体触发帧和层次。负层位于主体后方。AE4932…AE497B 在主体到达或跨过指定帧时按声明槽安装一次。主体回绕时附层独立播放，重新安装动作时重置。 |
| [SUMMON APC] | 15 | 13 | passiveobject/actionobject/monster/giselle/action/joker.act:16 | AF925E 读取 APC 召唤声明。AF186D 至 AF196F 执行。地图物件的直接召唤由房主确定编号、等级、队伍和坐标，4F8420 用 2Eh 传递选定结果和直接来源。见[根特牢笼和通讯器](../../antberr.md)。 |
| [SUMMON MARK] | 4 | 4 | passiveobject/actionobject/spc/airsword/action/ssword00_1.act:38 | 词法识别；语义待验证 |
| [SUMMON MASTER] | 76 | 57 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/action/aura.act:47 | 词法识别；语义待验证 |
| [SUMMON MONSTER] | 383 | 253 | monster/newmonsters/realsky/mirkius/action/summon.act:16 | AF5435、AEBD44 按编号、等级、位置和创建模式召唤。活动对象以当前等级为基准，被动对象用声明等级。控制端经 4FAB70 提交。 |
| [SUMMON TIME] | 34 | 20 | monster/act8/masaccio/action/proc1.act:59 | 写入召唤附加参数的持续时间，单位为毫秒。 |
| [TAKE IT] | 1 | 1 | passiveobject/actionobject/spc/_testcyclone/action/hurricaneofjudgement.act:93 | 词法识别；语义待验证 |
| [TARGET] | 544 | 91 | monster/newmonsters/gbl/invader/action/buster.act:28 | 词法识别；语义待验证 |
| [TEAM] | 158 | 124 | passiveobject/actionobject/monster/giselle/action/joker.act:26 | 词法识别；语义待验证 |
| [TELEPORT] | 134 | 92 | monster/newmonsters/draconian/magneus/action/hallucination.act:36 | AEC051 根据基准、朝向和地图位置开关换算三轴位置，检查能否放置并更新实际位置。[TARGET] 配合 [MOVE ME] 时保留选中对象作为参照，移动动作来源。见[斯顿雪域](../../charnak.md)。 |
| [TERROR APPENDAGE] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/blackearth/astaroth/action/area_start_bottom.act:55 | 词法识别；语义待验证 |
| [THROW ITS OWN] | 1 | 1 | passiveobject/actionobject/spc/_testcyclone/action/hurricaneofjudgement.act:167 | 词法识别；语义待验证 |
| [TIME] | 12 | 12 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/fall_tile.act:29 | 词法识别；语义待验证 |
| [TO TARGET] | 95 | 89 | monster/newmonsters/screamingcave/kingnugol/action/laserspit.act:67 | 词法识别；语义待验证 |
| [TRIGGER CHECK] | 1471 | 143 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:39 | 词法识别；语义待验证 |
| [TRIGGER QUESTEVENT] | 4 | 4 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/action/success.act:51 | 词法识别；语义待验证 |
| [TRIGGER] | 18024 | 4466 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:10 | 外层按出现顺序登记触发器。在行为中按原动作与触发器下标控制开关。 |
| [UP] | 48 | 26 | monster/newmonsters/heaven/captainshured/action/destroyyou.act:45 | 词法识别；语义待验证 |
| [USE MAP POS] | 1408 | 291 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:360 | 词法识别；语义待验证 |
| [USE MY BASEPOS] | 132 | 67 | passiveobject/actionobject/spc/airsword/action/ssword02.act:32 | 词法识别；语义待验证 |
| [USE MY DIRECTION] | 3805 | 664 | passiveobject/actionobject/monster/riding/action/drak_sword.act:41 | 词法识别；语义待验证 |
| [USE MY TEAM] | 2 | 2 | monster/newmonsters/golem/stormgolem/action/earthquake.act:58 | 词法识别；语义待验证 |
| [USE NEUTRAL TEAM] | 1 | 1 | passiveobject/actionobject/spc/despair_tower/eltis/action/eltis_machine_explode.act:56 | 词法识别；语义待验证 |
| [USE OBJECT ZPOS] | 196 | 111 | monster/newmonsters/silverspoon/silverclown_robert/action/arm_right.act:31 | 词法识别；语义待验证 |
| [USE TARGET POS] | 13 | 13 | monster/newmonsters/lugaru/firelugaru/action/releasebite.act:28 | 以行为选中的对象为参照。AE4152 每次重新读取其当前 XYZ 坐标，MOVE ME 不会交换参照对象。 |
| [USE TARGET TEAM] | 18 | 16 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/coinchange.act:98 | 词法识别；语义待验证 |
| [USE TARGET] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/booldrave.act:59 | 词法识别；语义待验证 |
| [VALIDTIME] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/booldrave.act:57 | 词法识别；语义待验证 |
| [WARNING MARK] | 584 | 109 | passiveobject/actionobject/monster/action/rocketman_rocket1.act:48 | AEBA2B、AEBBCF 预警模式先创建 48012，由控制端在预警结束后提交实际物件和可选运动 PTL。6CBDC5 保留原创建者。见 [monster-attacks.md](../../monster-attacks.md) 和[利库天井](../../ridge.md#哥布林投石车与雪球)。 |
| [WHICH] | 5729 | 1698 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/action/ball-light3.act:15 | 词法识别；语义待验证 |
| [WIND APPENDAGE] | 3 | 2 | monster/newmonsters/dragon/scasa/action/storm_1_ready.act:82 | 为选中的活动对象附加风力。依次读 X、Y 分量、X、Y 方向和持续毫秒数。X 方向 2、Y 方向 1 分别使对应分量取反。见[斯卡萨与风力](../../scasa.md)。 |
| [WITHIN SIGHT] | 3 | 3 | passiveobject/actionobject/spc/despair_tower/action/cypher_airexp.act:12 | 词法识别；语义待验证 |
| [X AXIS] | 1126 | 581 | passiveobject/actionobject/monster/riding/action/drak_sword.act:37 | 词法识别；语义待验证 |
| [X END] | 11 | 11 | monster/newmonsters/ranjerus/g3/action/stay1.act:988 | SET POS FORCE 的 X 终点偏移。起、终点同时声明时按本帧已过时间、帧长插值。 |
| [X START] | 185 | 93 | passiveobject/actionobject/monster/grim/priest_noirfera/action/counter1_4.act:33 | SET POS FORCE 的 X 起点偏移，AE41C1 按朝向决定符号。单个值在当前帧内保持不变。 |
| [Y AXIS] | 278 | 150 | monster/newmonsters/cartel/cypher/darkcrow/action/tornado2.act:42 | 词法识别；语义待验证 |
| [Y START] | 180 | 89 | passiveobject/actionobject/monster/grim/priest_noirfera/action/counter1_4.act:35 | SET POS FORCE 的 Y 起点偏移，AE434A 将当前偏移加到参照对象的 Y，朝向不改变符号。 |
| [Z ASIX] | 1 | 1 | passiveobject/actionobject/monster/guardiangoblin/action/throwspear.act:45 | 词法识别；语义待验证 |
| [Z AXIS] | 492 | 281 | passiveobject/actionobject/monster/riding/action/drak_sword.act:39 | 词法识别；语义待验证 |
| [Z END] | 2 | 2 | monster/newmonsters/lugaru/firelugaru/action/bite2.act:135 | 词法识别；语义待验证 |
| [Z POS] | 1 | 1 | passiveobject/actionobject/common/action/missile2.act:268 | 词法识别；语义待验证 |
| [Z START] | 184 | 92 | passiveobject/actionobject/monster/grim/priest_noirfera/action/counter1_4.act:37 | SET POS FORCE 的高度起点偏移。USE TARGET POS 与 MOVE ME 同用时加到参照对象的 Z，再写入动作来源。 |
| [ZOOM IT] | 1 | 1 | passiveobject/actionobject/monster/leshphon/action/comein.act:123 | 词法识别；语义待验证 |
| [ZPOS] | 626 | 458 | passiveobject/actionobject/monster/gbl_breeding/action/worm_blood2.act:68 | 词法识别；语义待验证 |
| [ZSPEED] | 18 | 15 | monster/newmonsters/cartel/peltshu/action/airshot.act:32 | 词法识别；语义待验证 |
| [all active status resistance] | 4 | 4 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:56 | 词法识别；语义待验证 |
| [all element] | 3 | 3 | monster/newmonsters/bwanga/action/guard.act:22 | 词法识别；语义待验证 |
| [attack speed] | 33 | 32 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:42 | 词法识别；语义待验证 |
| [cast speed] | 6 | 6 | monster/newmonsters/goblin/event_goblin/lv3goblin/action/stay_int.act:29 | 词法识别；语义待验证 |
| [dark element] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:41 | 词法识别；语义待验证 |
| [equipment magical attack] | 14 | 14 | passiveobject/actionobject/monster/tower_of_despair/action/reina04.act:25 | 词法识别；语义待验证 |
| [equipment magical defense] | 17 | 17 | monster/newmonsters/screamingcave/nugol/action/nugoleat.act:72 | 词法识别；语义待验证 |
| [equipment physical attack] | 20 | 18 | monster/newmonsters/goblin/action_sample/action/buff.act:17 | 词法识别；语义待验证 |
| [equipment physical defense] | 28 | 22 | monster/newmonsters/screamingcave/nugol/action/nugoleat.act:63 | 词法识别；语义待验证 |
| [fire element] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:35 | 词法识别；语义待验证 |
| [hit recovery] | 12 | 8 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:50 | 词法识别；语义待验证 |
| [hp max] | 12 | 11 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:48 | 词法识别；语义待验证 |
| [hp regen rate] | 14 | 11 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:32 | 词法识别；语义待验证 |
| [jump power] | 1 | 1 | passiveobject/actionobject/monster/militiaman/action/militiamanblood2.act:23 | 词法识别；语义待验证 |
| [light element] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:44 | 词法识别；语义待验证 |
| [magical attack] | 19 | 14 | monster/newmonsters/goblin/action_sample/action/buff.act:14 | 词法识别；语义待验证 |
| [magical back attack critical rate] | 1 | 1 | monster/goblin/action_goblin/appendage2.act:22 | 词法识别；语义待验证 |
| [magical critical hit rate] | 2 | 2 | monster/newmonsters/gbl/vangelis/action/summon.act:180 | 词法识别；语义待验证 |
| [magical defense] | 5 | 5 | monster/newmonsters/goblin/action_sample/action/buff.act:16 | 词法识别；语义待验证 |
| [move speed] | 67 | 61 | monster/newmonsters/goblin/madman_gonlin/action/buff1.act:45 | 词法识别；语义待验证 |
| [physical attack] | 24 | 19 | monster/newmonsters/goblin/action_sample/action/buff.act:13 | 词法识别；语义待验证 |
| [physical critical hit rate] | 2 | 2 | monster/newmonsters/gbl/vangelis/action/summon.act:183 | 词法识别；语义待验证 |
| [physical defense] | 10 | 9 | monster/newmonsters/goblin/action_sample/action/buff.act:15 | 词法识别；语义待验证 |
| [say speech] | 1 | 1 | monster/goblin/action_goblin/die.act:12 | 词法识别；语义待验证 |
| [sound] | 3 | 3 | monster/newmonsters/aradman/grim_neuer/action/damage1.act:4 | 词法识别；语义待验证 |
| [stuck] | 9 | 9 | monster/act8/mermanhook/action/rest.act:28 | 词法识别；语义待验证 |
| [water element] | 2 | 2 | passiveobject/actionobject/spc/despair_tower/action/center_shield.act:38 | 词法识别；语义待验证 |
| [z AXIS] | 1 | 1 | monster/newmonsters/bantu/elitebuffalowoman/action/kick.act:33 | 词法识别；语义待验证 |
