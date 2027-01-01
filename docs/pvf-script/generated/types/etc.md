# .etc 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：82；解密后总字节数：1875612；带词法诊断文件：0。

以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。

内容分类 `empty`：1 个文件。示例：

- etc/pcbanglevelbuff.etc

内容分类 `text_lexed`：81 个文件。示例：

- etc/premiumlist.etc
- etc/deathtowerclient.etc
- etc/etcparameter.etc

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/AI LIST] | 1 | 1 | etc/pvppracticeailist.etc:18 | 结束 [AI LIST] |
| [/EMOTICON TAG] | 1 | 1 | etc/emoticontypetags.etc:142 | 结束聊天表情触发词表。 |
| [/MOVE DIR] | 46 | 1 | etc/ultimateskillcutscene.etc:33 | 结束本条技能插图的移动段。见[技能插图](../../../resources/skill-cutscene.md) |
| [/PVP CHANNEL INFO] | 1 | 1 | etc/pvpchannellist.etc:20 | 结束 [PVP CHANNEL INFO] |
| [/PVP equalization for tournament] | 2 | 2 | etc/etcparameter.etc:2653 | 词法识别；语义待验证 |
| [/PVP equalization] | 2 | 2 | etc/etcparameter.etc:1364 | 结束普通决斗场等级平衡表。 |
| [/SLANG] | 2 | 2 | etc/slangname.etc:151 | 结束名称过滤列表。在 SlangList.etc 中至此必须完整读完所有原词和替换文字对。 |
| [/amplification const] | 1 | 1 | etc/amplifyupgrade.etc:3857 | 结束 [amplification const] 段。 |
| [/anton] | 1 | 1 | etc/gmlist.etc:23 | 结束[anton] 名字段 |
| [/apc image index pair] | 1 | 1 | etc/dialogwindowimageindex.etc:136 | 结束 APC登记段。 |
| [/apply date] | 38 | 1 | etc/premiumlist.etc:48 | 词法识别；语义待验证 |
| [/assault channel] | 1 | 1 | etc/serverparameter.etc:564 | 词法识别；语义待验证 |
| [/assault chaos point weight] | 1 | 1 | etc/serverparameter.etc:594 | 词法识别；语义待验证 |
| [/assault cost] | 1 | 1 | etc/serverparameter.etc:562 | 词法识别；语义待验证 |
| [/assault equalization] | 2 | 2 | etc/etcparameter.etc:4413 | 词法识别；语义待验证 |
| [/assault extra revision] | 2 | 2 | etc/etcparameter.etc:4420 | 词法识别；语义待验证 |
| [/at gunner] | 1 | 1 | etc/disjoint.etc:302 | 词法识别；语义待验证 |
| [/atgunner] | 2 | 1 | etc/unlimitchallenge.etc:96 | 词法识别；语义待验证 |
| [/avatar disjoint for parts info] | 1 | 1 | etc/disjoint.etc:332 | 结束装扮转换按品级与九个部位选择礼包编号，无彩色孔和皮肤使用此表 |
| [/avatar disjoint info] | 1 | 1 | etc/disjoint.etc:303 | 结束装扮转换按职业、三个品级和五种孔色选择礼包编号 |
| [/avatar] | 3 | 3 | etc/ori_newcashshop.etc:16193 | newcashshop.etc 中结束对应段。 |
| [/bad] | 5 | 1 | etc/npcrelationevent.etc:26 | 词法识别；语义待验证 |
| [/bakal] | 1 | 1 | etc/gmlist.etc:27 | 结束[bakal] 名字段 |
| [/belt avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:1321 | 词法识别；语义待验证 |
| [/bonus item info] | 1 | 1 | etc/newcashshop.etc:163319 | newcashshop.etc 中结束对应段。 |
| [/bonus weight by equipment type] | 1 | 1 | etc/amplifyitem.etc:90 | 结束 [bonus weight by equipment type] 段。 |
| [/bonus] | 4 | 1 | etc/cleanpadbuff.etc:11 | 词法识别；语义待验证 |
| [/boss monster hpregen rate] | 2 | 2 | etc/etcparameter.etc:4444 | 词法识别；语义待验证 |
| [/burning fatigue event param] | 1 | 1 | etc/serverparameter.etc:391 | 结束燃烧疲劳活动参数表。 |
| [/cain] | 1 | 1 | etc/gmlist.etc:6 | 结束[cain] 名字段 |
| [/can not give item] | 38 | 1 | etc/npcrelationevent.etc:29 | 词法识别；语义待验证 |
| [/casillas] | 1 | 1 | etc/gmlist.etc:14 | 结束[casillas] 名字段 |
| [/category event tag] | 1 | 1 | etc/newcashshop.etc:166929 | newcashshop.etc 中结束对应段。 |
| [/channel] | 13 | 1 | etc/channelrecommendlevel.etc:7 | 词法识别；语义待验证 |
| [/coat avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:951 | 词法识别；语义待验证 |
| [/coin] | 2 | 2 | etc/ori_newcashshop.etc:16219 | newcashshop.etc 中结束对应段。 |
| [/collect dungeon statistic server] | 1 | 1 | etc/serverparameter.etc:319 | 词法识别；语义待验证 |
| [/consume items] | 1 | 1 | etc/chaosfpshop.etc:56 | 词法识别；语义待验证 |
| [/control of equipment drop prob per level range] | 1 | 1 | etc/itemdropinfo_control.etc:231 | 词法识别；语义待验证 |
| [/control of gold drop amount rate per level] | 1 | 1 | etc/itemdropinfo_control.etc:211 | 词法识别；语义待验证 |
| [/correction grade by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2834 | 词法识别；语义待验证 |
| [/cost weights by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2567 | 结束 [cost weights by rarity] 段。 |
| [/cost] | 2 | 2 | etc/amplifyupgrade.etc:2689 | 结束 [cost] 段。 |
| [/counter] | 1 | 1 | etc/wararea.etc:28 | 结束 [counter]。 |
| [/creature] | 1 | 1 | etc/newcashshop.etc:162812 | newcashshop.etc 中结束对应段。 |
| [/cube index] | 10 | 2 | sample/disjointsample.etc:9 | 词法识别；语义待验证 |
| [/dead tower apc equalization] | 1 | 1 | etc/deathtowerclient.etc:2659 | 词法识别；语义待验证 |
| [/dead tower equalization] | 1 | 1 | etc/deathtowerclient.etc:1370 | 词法识别；语义待验证 |
| [/dead tower monster equalization] | 1 | 1 | etc/deathtowerclient.etc:3948 | 词法识别；语义待验证 |
| [/dead tower recovery] | 3 | 1 | etc/deathtowerclient.etc:23 | 词法识别；语义待验证 |
| [/destroy level by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2797 | 结束 [destroy level by rarity] 段。 |
| [/dialog on map complete] | 45 | 1 | etc/deathtowerdialog.etc:8 | 词法识别；语义待验证 |
| [/dialog on map start] | 45 | 1 | etc/deathtowerdialog.etc:4 | 词法识别；语义待验证 |
| [/difficulty] | 2 | 2 | quest/questparameter.etc:24 | 词法识别；语义待验证 |
| [/diregie] | 1 | 1 | etc/gmlist.etc:8 | 结束[diregie] 名字段 |
| [/disjoint] | 2 | 2 | etc/amplifyupgrade.etc:2835 | 词法识别；语义待验证 |
| [/door fee] | 1 | 1 | etc/wararea.etc:40 | 结束 [door fee]。 |
| [/drop prob] | 1 | 1 | etc/itemdropinfo_clearreward.etc:82 | 词法识别；语义待验证 |
| [/dungeon] | 7 | 1 | etc/channel_info.etc:6 | 词法识别；语义待验证 |
| [/effect file levels] | 559 | 1 | etc/effectlevel.etc:12 | 词法识别；语义待验证 |
| [/emoticon animation info] | 1 | 1 | etc/emoticontypetags.etc:273 | 结束聊天表情的动画和声音资料。 |
| [/equipment part set] | 68 | 1 | etc/equipmentpartset.etc:36 | 词法识别；语义待验证 |
| [/equipment rarity] | 1 | 1 | character/expertjob.etc:102 | 词法识别；语义待验证 |
| [/escalade tutorial reward] | 1 | 1 | etc/serverparameter.etc:848 | 结束教学奖励三元组列表。 |
| [/event] | 1 | 1 | etc/servereventinfo.etc:4 | 词法识别；语义待验证 |
| [/expertness increase] | 1 | 1 | character/expertjob.etc:76 | 词法识别；语义待验证 |
| [/extended rarity weight] | 1 | 1 | etc/reseal.etc:23 | 词法识别；语义待验证 |
| [/face avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:587 | 词法识别；语义待验证 |
| [/fairy items] | 1 | 1 | etc/chaosfpshop.etc:85 | 词法识别；语义待验证 |
| [/fatigue event param] | 1 | 1 | etc/serverparameter.etc:429 | 词法识别；语义待验证 |
| [/fighter] | 3 | 2 | etc/disjoint.etc:217 | 词法识别；语义待验证 |
| [/first] | 1 | 1 | etc/gmlist.etc:4 | 结束[first] 名字段 |
| [/gift disallowance] | 1 | 1 | etc/newcashshop.etc:163473 | newcashshop.etc 中结束对应段。 |
| [/gift only] | 1 | 1 | etc/newcashshop.etc:163479 | newcashshop.etc 中结束对应段。 |
| [/gold card blank item] | 1 | 1 | etc/itemdropinfo_clearreward.etc:346 | 词法识别；语义待验证 |
| [/gold card cost table] | 1 | 1 | etc/itemdropinfo_clearreward.etc:324 | 结束黄金牌金币费用表。 |
| [/gold limit from level] | 1 | 1 | etc/goldlimitbylevel.etc:202 | 词法识别；语义待验证 |
| [/good] | 11 | 1 | etc/npcrelationevent.etc:11 | 词法识别；语义待验证 |
| [/grade] | 1 | 1 | etc/reseal.etc:7 | 词法识别；语义待验证 |
| [/group] | 87 | 1 | etc/hellparty.etc:31 | 结束 group 段。 |
| [/gunner] | 3 | 2 | etc/disjoint.etc:234 | 词法识别；语义待验证 |
| [/hair avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:412 | 词法识别；语义待验证 |
| [/hat avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:227 | 词法识别；语义待验证 |
| [/hellparty basic values] | 1 | 1 | etc/hellparty.etc:13 | 结束 hellparty basic values 段。 |
| [/hellparty monster group] | 1 | 1 | etc/hellparty.etc:1124 | 结束 hellparty monster group 段。 |
| [/hilder] | 1 | 1 | etc/gmlist.etc:16 | 结束[hilder] 名字段 |
| [/improve items] | 1 | 1 | etc/chaosfpshop.etc:114 | 词法识别；语义待验证 |
| [/integer] | 5 | 1 | etc/gunnerdefaultguninfo.etc:14 | 词法识别；语义待验证 |
| [/invest option] | 1 | 1 | etc/amplifyitem.etc:64 | 结束 [invest option] 段。 |
| [/item] | 19 | 4 | etc/ori_newcashshop.etc:16374 | newcashshop.etc 中结束对应段。 |
| [/items] | 7 | 1 | etc/premiumlist.etc:41 | 词法识别；语义待验证 |
| [/job info] | 6 | 1 | etc/jobexplanation.etc:4 | 词法识别；语义待验证 |
| [/kill count effect range] | 1 | 1 | etc/power.etc:68 | power.etc 中结束击杀数特效范围，每组两个整数。已解析，战斗或结算用途待核。 |
| [/legacy info] | 7 | 2 | sample/disjointsample.etc:54 | 词法识别；语义待验证 |
| [/level] | 3 | 3 | etc/unlimitchallenge.etc:11 | 词法识别；语义待验证 |
| [/light server no] | 1 | 1 | etc/serverparameter.etc:432 | 结束大区号列表，不将后续公告计入集合。 |
| [/light server notice] | 1 | 1 | etc/serverparameter.etc:461 | 词法识别；语义待验证 |
| [/limit grownup buff cnt fatigue battery] | 1 | 1 | etc/serverparameter.etc:811 | 词法识别；语义待验证 |
| [/luck point deduction rare] | 1 | 1 | etc/serverparameter.etc:652 | 词法识别；语义待验证 |
| [/luck point deduction unique] | 1 | 1 | etc/serverparameter.etc:678 | 词法识别；语义待验证 |
| [/luck point] | 1 | 1 | etc/serverparameter.etc:617 | 词法识别；语义待验证 |
| [/mage] | 3 | 2 | etc/disjoint.etc:268 | 词法识别；语义待验证 |
| [/magic enchant] | 1 | 1 | character/expertjob.etc:110 | 词法识别；语义待验证 |
| [/material] | 13 | 13 | etc/compoundavatar_swordman.etc:1511 | 词法识别；语义待验证 |
| [/max upgrade level by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2803 | 结束 [max upgrade level by rarity] 段。 |
| [/message] | 1 | 1 | etc/unlimitchallenge.etc:269 | 词法识别；语义待验证 |
| [/monster card rarity] | 1 | 1 | character/expertjob.etc:109 | 词法识别；语义待验证 |
| [/monster image index pair] | 1 | 1 | etc/dialogwindowimageindex.etc:181 | 结束 怪物登记段。 |
| [/neck avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:766 | 词法识别；语义待验证 |
| [/not stackable buy] | 1 | 1 | etc/newcashshop.etc:163491 | newcashshop.etc 中结束对应段。 |
| [/notice legacy with type] | 1 | 1 | etc/serverparameter.etc:229 | 结束袖珍罐公告的装扮类型列表。 |
| [/npc image index pair] | 1 | 1 | etc/dialogwindowimageindex.etc:105 | 结束 NPC登记段。 |
| [/one byte range] | 1 | 1 | etc/invalidname.etc:4 | 词法识别；语义待验证 |
| [/one byte skip char] | 1 | 1 | etc/slangname.etc:165 | 词法识别；语义待验证 |
| [/one byte] | 1 | 1 | etc/invalidname.etc:13 | 词法识别；语义待验证 |
| [/option data] | 1 | 1 | etc/amplifyitem.etc:29 | 结束 [option data] 段。 |
| [/option mapping table] | 1 | 1 | etc/amplifyitem.etc:12 | 结束 [option mapping table] 段。 |
| [/overequip list] | 1 | 1 | etc/premiumlist.etc:25 | 结束越级穿戴的部位分组。 |
| [/ozma] | 1 | 1 | etc/gmlist.etc:29 | 结束[ozma] 名字段 |
| [/package] | 1 | 1 | etc/newcashshop.etc:163269 | newcashshop.etc 中结束对应段。 |
| [/pants avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:1136 | 词法识别；语义待验证 |
| [/pcroom card blank item] | 1 | 1 | etc/itemdropinfo_clearreward.etc:366 | 词法识别；语义待验证 |
| [/power up bonus] | 1 | 1 | etc/power.etc:95 | 结束强化队伍属性表。 见[势力战强化队伍](../../power-up.md)。 |
| [/power up noti time] | 1 | 1 | etc/power.etc:36 | 结束强化队伍预告秒数表。 见[势力战强化队伍](../../power-up.md)。 |
| [/premium] | 1 | 1 | etc/newcashshop.etc:162657 | newcashshop.etc 中结束对应段。 |
| [/prey] | 1 | 1 | etc/gmlist.etc:12 | 结束[prey] 名字段 |
| [/priest] | 3 | 2 | etc/disjoint.etc:285 | 词法识别；语义待验证 |
| [/prohibited name] | 2 | 2 | etc/etcparameter.etc:2751 | 结束禁用名称表。44C973..44C99F 逐项读取名称，遇到结束标签返回外层解析。 |
| [/pvp defense bonus] | 2 | 2 | etc/etcparameter.etc:2788 | 词法识别；语义待验证 |
| [/pvp experience] | 1 | 1 | etc/pvp_ref.etc:64 | 结束 [pvp experience] |
| [/pvp hit recovery by damage motion time] | 2 | 2 | etc/etcparameter.etc:4440 | 词法识别；语义待验证 |
| [/pvp map basic data] | 10 | 1 | etc/pvpmapbasicdata.etc:20 | 结束 [pvp map basic data] |
| [/pvp map order] | 1 | 1 | etc/pvpmapbasicdata.etc:12 | 结束 [pvp map order] |
| [/pvp rank rate] | 1 | 1 | etc/pvp_ref.etc:76 | 结束 [pvp rank rate] |
| [/pvp serial lose prevetion] | 2 | 2 | etc/etcparameter.etc:2773 | 词法识别；语义待验证 |
| [/pvp stuck bonus by damage motion time] | 2 | 2 | etc/etcparameter.etc:4432 | 词法识别；语义待验证 |
| [/radio day] | 2 | 2 | etc/etcparameter.etc:3120 | 词法识别；语义待验证 |
| [/random buff info] | 1 | 1 | etc/power.etc:153 | 结束胜方随机增益表，八行均须完整。 |
| [/rare rate] | 14 | 13 | etc/compoundavatar_swordman.etc:22 | 词法识别；语义待验证 |
| [/rarity weight] | 2 | 2 | etc/reseal.etc:15 | 词法识别；语义待验证 |
| [/rate of success decrease] | 1 | 1 | character/expertjob.etc:30 | 词法识别；语义待验证 |
| [/recommended avatar list] | 1 | 1 | etc/newcashshop.etc:166923 | newcashshop.etc 中结束对应段。 |
| [/reinvest option] | 1 | 1 | etc/amplifyitem.etc:78 | 结束 [reinvest option] 段。 |
| [/repair cost rate by upgrade level] | 2 | 2 | etc/amplifyupgrade.etc:2791 | 结束 [repair cost rate by upgrade level] 段。 |
| [/returnitem list] | 1 | 1 | etc/premiumlist.etc:29 | 词法识别；语义待验证 |
| [/reward card num] | 1 | 1 | etc/deathtower.etc:208 | 词法识别；语义待验证 |
| [/reward exp weight] | 1 | 1 | etc/deathtower.etc:107 | 词法识别；语义待验证 |
| [/reward item rate per map max count] | 1 | 1 | etc/itemdropinfo_clearreward.etc:124 | 词法识别；语义待验证 |
| [/reward_client] | 1 | 1 | etc/unlimitchallenge.etc:255 | 词法识别；语义待验证 |
| [/reward_server] | 1 | 1 | etc/unlimitchallenge.etc:97 | 词法识别；语义待验证 |
| [/roxy] | 1 | 1 | etc/gmlist.etc:25 | 结束[roxy] 名字段 |
| [/ruke] | 1 | 1 | etc/gmlist.etc:18 | 结束[ruke] 名字段 |
| [/season2 upgrade effect] | 2 | 2 | etc/etcparameter.etc:4862 | 结束增幅光晕表。本版在声明的第 21 行之前结束。 |
| [/seria] | 1 | 1 | etc/gmlist.etc:21 | 结束[seria] 名字段 |
| [/server message event kind] | 1 | 1 | etc/serverparameter.etc:876 | 词法识别；语义待验证 |
| [/server message index kind] | 1 | 1 | etc/serverparameter.etc:868 | 词法识别；语义待验证 |
| [/server message index onoff] | 1 | 1 | etc/serverparameter.etc:858 | 词法识别；语义待验证 |
| [/server] | 11 | 1 | etc/channel_info.etc:641 | 词法识别；语义待验证 |
| [/server_id] | 1 | 1 | etc/unlimitchallenge.etc:5 | 词法识别；语义待验证 |
| [/shoes avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:1506 | 词法识别；语义待验证 |
| [/siroco] | 1 | 1 | etc/gmlist.etc:10 | 结束[siroco] 名字段 |
| [/skill info] | 2 | 2 | sample/disjointsample.etc:80 | 结束普通分解技能及职业参数段。 |
| [/skill] | 367 | 2 | character/expertjob.etc:95 | 词法识别；语义待验证 |
| [/special items] | 1 | 1 | etc/chaosfpshop.etc:143 | 词法识别；语义待验证 |
| [/speciality class] | 1 | 1 | character/expertjob.etc:88 | 词法识别；语义待验证 |
| [/stamina recover dialog] | 1 | 1 | etc/tutorialinfo.etc:242 | 结束虚弱恢复对话序列。 |
| [/stamina recovery cost] | 1 | 1 | etc/serverparameter.etc:207 | 结束等级费用表，不计入价格项。 |
| [/stat random variation] | 2 | 2 | etc/etcparameter.etc:4476 | 词法识别；语义待验证 |
| [/stat weights by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2575 | 词法识别；语义待验证 |
| [/string] | 5 | 1 | etc/gunnerdefaultguninfo.etc:23 | 词法识别；语义待验证 |
| [/swordman] | 3 | 2 | etc/disjoint.etc:251 | 词法识别；语义待验证 |
| [/table] | 2 | 2 | etc/amplifyupgrade.etc:2552 | 结束 [table] 段。 |
| [/time table] | 1 | 1 | etc/wararea.etc:14 | 结束 [time table]。 |
| [/tip] | 1 | 1 | etc/tutorialdungeontip.etc:31 | 词法识别；语义待验证 |
| [/title balloon info] | 1 | 1 | etc/titleballooninfo.etc:284 | 结束称号气球登记表。 |
| [/tutorial info] | 66 | 1 | etc/tutorialinfo.etc:12 | 结束 教程登记段。 |
| [/tutorial message] | 2 | 2 | etc/etcparameter.etc:2670 | 词法识别；语义待验证 |
| [/two byte range] | 1 | 1 | etc/invalidname.etc:33 | 词法识别；语义待验证 |
| [/two byte skip char] | 1 | 1 | etc/slangname.etc:188 | 词法识别；语义待验证 |
| [/two byte] | 1 | 1 | etc/invalidname.etc:48 | 词法识别；语义待验证 |
| [/type] | 2 | 2 | etc/amplifyupgrade.etc:2587 | 结束 [type] 段。 |
| [/upgrade effect] | 2 | 2 | etc/etcparameter.etc:3091 | 结束普通强化光晕表。 |
| [/upgrade failed bonus weight by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2818 | 结束 [upgrade failed bonus weight by rarity] 段。 |
| [/upper rare rate] | 12 | 12 | etc/compoundavatar_swordman.etc:42 | 词法识别；语义待验证 |
| [/white ip] | 1 | 1 | etc/whiteipportlist.etc:392 | 词法识别；语义待验证 |
| [/white port] | 1 | 1 | etc/whiteipportlist.etc:396 | 词法识别；语义待验证 |
| [/world drop] | 4 | 4 | etc/worlddropwararea.etc:695 | 词法识别；语义待验证 |
| [196 channel server info] | 2 | 2 | etc/etcparameter.etc:21 | 词法识别；语义待验证 |
| [AI LIST] | 1 | 1 | etc/pvppracticeailist.etc:1 | 练习对手编号和 AI 角色编号成对登记 |
| [ANI FILE] | 46 | 1 | etc/ultimateskillcutscene.etc:9 | 反引号内为相对 Script.pvf 根目录的 ANI 路径。见[技能插图](../../../resources/skill-cutscene.md) |
| [COMMON TRAP EXPLOSION] | 1 | 1 | etc/difficultpenalty.etc:1 | 词法识别；语义待验证 |
| [EMOTICON TAG] | 1 | 1 | etc/emoticontypetags.etc:1 | 聊天表情触发词。按原序从编号 0 分组，每个 $END 结束一组，空组 40 和 41 保留下标。 |
| [FLIP TYPE] | 46 | 1 | etc/ultimateskillcutscene.etc:4 | 0 保持原方向，1 在角色朝向值不等于 1 时镜像，2 在传入的屏幕横坐标小于 250 时镜像。见[技能插图](../../../resources/skill-cutscene.md) |
| [HP MAX] | 1 | 1 | etc/cleanpadbuff.etc:14 | 词法识别；语义待验证 |
| [MOVE DIR] | 46 | 1 | etc/ultimateskillcutscene.etc:11 | 依次读取目标 X、目标 Y 和整数。与前一点相同则第三项为等待毫秒，异点则为每 100 毫秒的移动距离。见[技能插图](../../../resources/skill-cutscene.md) |
| [MP MAX] | 1 | 1 | etc/cleanpadbuff.etc:16 | 词法识别；语义待验证 |
| [ONAIR ONLY] | 22 | 1 | etc/ultimateskillcutscene.etc:37 | 整数 1 限制为频道类型 7，省略时不限制。见[技能插图](../../../resources/skill-cutscene.md) |
| [PVP CHANNEL INFO] | 1 | 1 | etc/pvpchannellist.etc:1 | 大区、条数，逐条为名称、下界、上界、类型 |
| [PVP equalization for tournament] | 2 | 2 | etc/etcparameter.etc:1365 | 词法识别；语义待验证 |
| [PVP equalization] | 2 | 2 | etc/etcparameter.etc:76 | 每级 13 个浮点倍率。首列为 1 的行登记为基准等级。列及使用时机见[等级平衡](../../pvp-balance.md)。 |
| [PVP high skill initial cool time rate] | 2 | 2 | etc/etcparameter.etc:2660 | 词法识别；语义待验证 |
| [PVP skill damage equalization rate] | 2 | 2 | etc/etcparameter.etc:2658 | 562760 对符合条件的技能伤害列做等级换算后乘此倍率，再经 449F70 取整。模式 6 同样经过 562968。 |
| [PVP slave hp equalization for tournament] | 2 | 2 | etc/etcparameter.etc:2656 | 词法识别；语义待验证 |
| [PVP slave hp equalization] | 2 | 2 | etc/etcparameter.etc:2654 | 词法识别；语义待验证 |
| [SKILL INDEX] | 46 | 1 | etc/ultimateskillcutscene.etc:1 | 按职业编号、技能编号开始一条技能插图记录。按文件顺序取首个两项均匹配的记录。见[技能插图](../../../resources/skill-cutscene.md) |
| [SLANG] | 2 | 2 | etc/slangname.etc:1 | SlangName.etc 为角色命名逐词表。SlangList.etc 为 8B5000 读的 430 对词与替换文字，宠物改名经 A22BF6 → B3BC40 查原词子串。 |
| [START POSITION] | 46 | 1 | etc/ultimateskillcutscene.etc:6 | 插图起始屏幕坐标 X、Y，ANI 帧位移在绘制时叠加。见[技能插图](../../../resources/skill-cutscene.md) |
| [abuse point penalty] | 1 | 1 | etc/serverparameter.etc:103 | 词法识别；语义待验证 |
| [abuser ban time] | 1 | 1 | etc/power.etc:39 | 914425 写入规则表 +38，原值 15。项目按分钟用于服主对角色的势力战禁入，独立于主动退出的五分钟。[判罚](../../power-penalty.md) |
| [active status duration] | 2 | 2 | etc/activestatustable.etc:3 | 词法识别；语义待验证 |
| [active status etc parameters] | 1 | 1 | etc/activestatustable_ex.etc:96 | 词法识别；语义待验证 |
| [active status level absolute rate] | 1 | 1 | etc/activestatustable_ex.etc:243 | 8B30B1 整数乘 D15FF4 的单精度 0.01，等级差乘此系数后加到相对修正结果 |
| [active status level rate] | 1 | 1 | etc/activestatustable_ex.etc:241 | 8B3078 整数乘 D15FF4 的单精度 0.01，等级差乘此系数再加 1 得到相对倍率 |
| [active status max level] | 2 | 2 | etc/activestatustable.etc:1 | 词法识别；语义待验证 |
| [active status power 1] | 2 | 2 | etc/activestatustable.etc:21 | 词法识别；语义待验证 |
| [active status power 2] | 2 | 2 | etc/activestatustable.etc:56 | 词法识别；语义待验证 |
| [active status user to user damage rate] | 3 | 3 | etc/etcparameter.etc:2663 | 词法识别；语义待验证 |
| [additional result const] | 1 | 1 | etc/disjoint.etc:183 | 每组先读大奖除数，非零则再读普通除数和百分比。 |
| [additional result] | 1 | 1 | etc/disjoint.etc:168 | 六组分解额外奖励，每组先读数量再读候选物品。 |
| [agit upgrade info] | 1 | 1 | etc/guild.etc:88 | 8CF3DF 固定五行，依次为阶段、金币、公会势力战点数和势力战券数量。创建用首行，升级按当前阶段索引下一行。见[公会基地升级](../../guild-facilities.md)。 |
| [amplification const] | 1 | 1 | etc/amplifyupgrade.etc:2836 | 每行对应增幅等级，四列对应四种异次元属性。 |
| [amplification weight by level] | 1 | 1 | etc/amplifyitem.etc:30 | 增幅附加值的品级修正系数。倍率为 1 加上（品级减稀有度对应修正值再减装备等级常量）乘本项。 |
| [ancient bind cube] | 6 | 6 | etc/ancient_compound_avatar/40001000_mage.etc:183 | 词法识别；语义待验证 |
| [ancient dungeon add rate] | 1 | 1 | etc/hellparty.etc:12 | 远古地下城额外增长万分率。 |
| [anton] | 1 | 1 | etc/gmlist.etc:22 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [apc exp weight] | 1 | 1 | etc/deathtower.etc:209 | 词法识别；语义待验证 |
| [apc image index pair] | 1 | 1 | etc/dialogwindowimageindex.etc:106 | APC对白图集路径及编号与帧号的整数对。索引值 −2 保留发言者名称并改用 NPC 图集第 48 帧。 |
| [apply date] | 38 | 1 | etc/premiumlist.etc:46 | 词法识别；语义待验证 |
| [apply target server] | 2 | 1 | etc/premiumlist.etc:275 | 词法识别；语义待验证 |
| [assault channel] | 1 | 1 | etc/serverparameter.etc:563 | 词法识别；语义待验证 |
| [assault chaos point weight] | 1 | 1 | etc/serverparameter.etc:573 | 词法识别；语义待验证 |
| [assault cost] | 1 | 1 | etc/serverparameter.etc:462 | 词法识别；语义待验证 |
| [assault equalization] | 2 | 2 | etc/etcparameter.etc:3125 | 词法识别；语义待验证 |
| [assault extra revision] | 2 | 2 | etc/etcparameter.etc:4414 | 词法识别；语义待验证 |
| [assault level panalty] | 1 | 1 | etc/serverparameter.etc:571 | 词法识别；语义待验证 |
| [assault term panalty keep up time] | 1 | 1 | etc/serverparameter.etc:569 | 词法识别；语义待验证 |
| [assault term panalty] | 1 | 1 | etc/serverparameter.etc:567 | 词法识别；语义待验证 |
| [assault user runaway notice] | 1 | 1 | etc/serverparameter.etc:565 | 词法识别；语义待验证 |
| [at gunner] | 1 | 1 | etc/disjoint.etc:286 | 词法识别；语义待验证 |
| [atgunner] | 2 | 1 | etc/unlimitchallenge.etc:83 | 词法识别；语义待验证 |
| [attack speed] | 1 | 1 | etc/cleanpadbuff.etc:23 | 词法识别；语义待验证 |
| [attr] | 38 | 1 | etc/premiumlist.etc:32 | 词法识别；语义待验证 |
| [avatar disjoint for parts info] | 1 | 1 | etc/disjoint.etc:304 | 装扮转换按品级与九个部位选择礼包编号，无彩色孔和皮肤使用此表 |
| [avatar disjoint info] | 1 | 1 | etc/disjoint.etc:200 | 装扮转换按职业、三个品级和五种孔色选择礼包编号 |
| [avatar] | 3 | 3 | etc/ori_newcashshop.etc:10 | newcashshop.etc 中装扮货号、装备编号、期限序号、标记、限制组及一个有符号附加值，货号 -1 不上架。 |
| [bad] | 5 | 1 | etc/npcrelationevent.etc:12 | 词法识别；语义待验证 |
| [bakal] | 1 | 1 | etc/gmlist.etc:26 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [bal kun penalty] | 1 | 1 | quest/questparameter.etc:29 | 词法识别；语义待验证 |
| [ban interval] | 1 | 1 | etc/wararea.etc:41 | 战场禁止再次参与的间隔参数，8B2BBF 写入 +EC。当前值 1800000，脚本本身未指明触发条件。 |
| [base rising value] | 1 | 1 | etc/hellparty.etc:5 | 组队通关基础增长量。 |
| [base value] | 1 | 1 | etc/hellparty.etc:4 | 队伍累计初值。 |
| [basic powerwar point] | 1 | 1 | etc/power.etc:69 | 项目给胜方有击杀的公会发放的基础战点。 见[势力战](../../power-war.md)。 |
| [basis of equipment rarity dicision] | 1 | 1 | etc/serverparameter.etc:82 | 词法识别；语义待验证 |
| [basis of item dicision] | 1 | 1 | etc/serverparameter.etc:80 | 词法识别；语义待验证 |
| [basis of rarity dicision] | 4 | 4 | etc/itemdropinfo_clearreward.etc:96 | 普通怪物表按四种非金币类别各读取六个累计阈值，首个不小于随机值的列为稀有度。 见[副本掉落](../../../resources/dungeon-loot.md)。深渊装备表先读档数，每档六项累计稀有度阈值。 |
| [basis of stackable rarity dicision] | 1 | 1 | etc/serverparameter.etc:87 | 词法识别；语义待验证 |
| [belt avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:1137 | 词法识别；语义待验证 |
| [bonus item info] | 1 | 1 | etc/newcashshop.etc:163270 | newcashshop.etc 中价格区间、奖励项数和物品、数量、权重三元组，每组权重合计 1000。 |
| [bonus weight by equipment type] | 1 | 1 | etc/amplifyitem.etc:79 | 增幅附加值按部位 9 至 18 取倍率。 |
| [bonus] | 4 | 1 | etc/cleanpadbuff.etc:1 | 词法识别；语义待验证 |
| [boss monster hpregen rate] | 2 | 2 | etc/etcparameter.etc:4441 | 词法识别；语义待验证 |
| [burning fatigue event param] | 1 | 1 | etc/serverparameter.etc:320 | serverparameter.etc 每十项一行。燃烧活动的通关经验按累计疲劳取第一列阈值至下一阈值前的第二列百分比。最后一行仅作区间上界。 |
| [cain] | 1 | 1 | etc/gmlist.etc:5 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [can not give item] | 38 | 1 | etc/npcrelationevent.etc:27 | 词法识别；语义待验证 |
| [casillas] | 1 | 1 | etc/gmlist.etc:13 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [cast speed] | 1 | 1 | etc/cleanpadbuff.etc:25 | 词法识别；语义待验证 |
| [category event tag] | 1 | 1 | etc/newcashshop.etc:166924 | newcashshop.etc 中四个分类活动标记，具体图标用途待核。 |
| [cerashop discount rate] | 1 | 1 | etc/premiumlist.etc:423 | 词法识别；语义待验证 |
| [channel] | 13 | 1 | etc/channelrecommendlevel.etc:1 | 词法识别；语义待验证 |
| [character level fatigue battery constance] | 1 | 1 | etc/serverparameter.etc:697 | 词法识别；语义待验证 |
| [character type] | 13 | 13 | etc/compoundavatar_swordman.etc:1 | 词法识别；语义待验证 |
| [character] | 6 | 1 | etc/skillpreload.etc:1 | 词法识别；语义待验证 |
| [clear exp bonusrate] | 1 | 1 | etc/serverparameter.etc:8 | 词法识别；语义待验证 |
| [clear rank exp bonusrate] | 1 | 1 | etc/serverparameter.etc:22 | 按 B、A、S、SS、SSS 的顺序给出五档通关评级经验倍率。C 及以下没有评级加成。 |
| [coat avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:767 | 词法识别；语义待验证 |
| [coin] | 10 | 3 | etc/premiumlist.etc:44 | newcashshop.etc 中复活币商品，使用九列普通商品格式。 |
| [collect dungeon statistic server] | 1 | 1 | etc/serverparameter.etc:232 | 词法识别；语义待验证 |
| [consume items] | 1 | 1 | etc/chaosfpshop.etc:1 | 词法识别；语义待验证 |
| [content] | 25 | 1 | etc/tutorialtip.etc:9 | 词法识别；语义待验证 |
| [control of durability decrease rate] | 1 | 1 | etc/itemdropinfo_control.etc:232 | 词法识别；语义待验证 |
| [control of equipment drop prob per level range] | 1 | 1 | etc/itemdropinfo_control.etc:223 | 词法识别；语义待验证 |
| [control of equipment drop prob] | 1 | 1 | etc/itemdropinfo_control.etc:212 | 词法识别；语义待验证 |
| [control of gold drop amount rate per level] | 1 | 1 | etc/itemdropinfo_control.etc:12 | 词法识别；语义待验证 |
| [control of gold drop amount rate] | 1 | 1 | etc/itemdropinfo_control.etc:1 | 词法识别；语义待验证 |
| [correction grade by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2821 | 词法识别；语义待验证 |
| [cost weights by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2560 | 强化或增幅费用的六个稀有度倍率。 |
| [cost] | 2 | 2 | etc/amplifyupgrade.etc:2588 | 按装备 [grade] 索引的 100 项费用。 |
| [counter] | 1 | 1 | etc/wararea.etc:15 | 战场各时刻的计数。8B2C39 读入 +00，8B2C57 记录首个最大值所在下标到 +E8。 |
| [creature] | 1 | 1 | etc/newcashshop.etc:162658 | newcashshop.etc 中宠物商品，使用九列普通商品格式。 |
| [cube creation const] | 1 | 1 | etc/disjoint.etc:160 | 分解计算的除数及六个稀有度系数。 |
| [cube index] | 10 | 2 | sample/disjointsample.etc:2 | 词法识别；语义待验证 |
| [damage fomula constant] | 2 | 2 | etc/etcparameter.etc:30 | 词法识别；语义待验证 |
| [damaged equipment ratio] | 1 | 1 | etc/serverparameter.etc:691 | 词法识别；语义待验证 |
| [dark resistance] | 1 | 1 | etc/cleanpadbuff.etc:34 | 词法识别；语义待验证 |
| [dead tower active status user to user damage rate] | 2 | 2 | etc/deathtowerclient.etc:8 | 词法识别；语义待验证 |
| [dead tower apc active property] | 1 | 1 | etc/deathtowerclient.etc:62 | 词法识别；语义待验证 |
| [dead tower apc equalization] | 1 | 1 | etc/deathtowerclient.etc:1371 | 词法识别；语义待验证 |
| [dead tower apc stuck rate] | 1 | 1 | etc/deathtowerclient.etc:80 | 词法识别；语义待验证 |
| [dead tower armor grade] | 1 | 1 | etc/deathtowerclient.etc:60 | 词法识别；语义待验证 |
| [dead tower equalization] | 1 | 1 | etc/deathtowerclient.etc:82 | 词法识别；语义待验证 |
| [dead tower gunner hit delay rate] | 1 | 1 | etc/deathtowerclient.etc:54 | 词法识别；语义待验证 |
| [dead tower gunner stuck rate] | 1 | 1 | etc/deathtowerclient.etc:56 | 词法识别；语义待验证 |
| [dead tower high skill initial cool time rate] | 1 | 1 | etc/deathtowerclient.etc:5 | 词法识别；语义待验证 |
| [dead tower monster equalization] | 1 | 1 | etc/deathtowerclient.etc:2660 | 词法识别；语义待验证 |
| [dead tower recovery max stair] | 1 | 1 | etc/deathtowerclient.etc:52 | 词法识别；语义待验证 |
| [dead tower recovery] | 3 | 1 | etc/deathtowerclient.etc:10 | 词法识别；语义待验证 |
| [dead tower skill damage equalization rate] | 1 | 1 | etc/deathtowerclient.etc:3 | 44A61A 读取塔内技能伤害率，56293D 在技能伤害取整前使用。等级均衡表由对应 DGN 提供。 |
| [dead tower slave hp equalization] | 1 | 1 | etc/deathtowerclient.etc:1 | 44A5E6 将有直接主人的怪物生命倍率写入 1072168。B09015 在 DGN 生命倍率截断后再次相乘并截断。 |
| [dead tower weapon grade] | 1 | 1 | etc/deathtowerclient.etc:58 | 词法识别；语义待验证 |
| [decrease abuse point] | 1 | 1 | etc/serverparameter.etc:101 | 词法识别；语义待验证 |
| [decrease experience point] | 1 | 1 | etc/serverparameter.etc:105 | 词法识别；语义待验证 |
| [decrease powerwar point per day] | 1 | 1 | etc/power.etc:77 | 914679 写入规则表 +98，原值 0。项目按东八区自然日扣减个人战点，离线补扣至零。[日结](../../power-penalty.md) |
| [destroy level by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2792 | 按稀有度指定从哪一级开始失败即破碎，缺项使用行内惩罚。 |
| [devzone channel server info] | 2 | 2 | etc/etcparameter.etc:24 | 词法识别；语义待验证 |
| [dialog on map complete] | 45 | 1 | etc/deathtowerdialog.etc:5 | 词法识别；语义待验证 |
| [dialog on map start] | 45 | 1 | etc/deathtowerdialog.etc:1 | 词法识别；语义待验证 |
| [difficulty rates] | 1 | 1 | etc/hellparty.etc:10 | 四档副本难度对累计增长的加成万分率。 |
| [difficulty] | 2 | 2 | quest/questparameter.etc:1 | hellparty.etc 中先读档数，每档依次为字母、掉落次数、经验倍率、随机权重和付票权重。 |
| [diregie] | 1 | 1 | etc/gmlist.etc:7 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [disjoint bonus item] | 2 | 2 | etc/amplifyupgrade.etc:2805 | 破碎后按条件发放的额外材料编号。 |
| [disjoint] | 2 | 2 | etc/amplifyupgrade.etc:2804 | 词法识别；语义待验证 |
| [divine armor defense constant] | 2 | 2 | etc/etcparameter.etc:62 | 词法识别；语义待验证 |
| [door fee] | 1 | 1 | etc/wararea.etc:29 | 战场费用表。9B5047 和 B292FC 按内存档号加 2 取金币数，首三档为 2500、10000、30000。 |
| [drop bonusrate of monster kind] | 1 | 1 | etc/serverparameter.etc:53 | 词法识别；语义待验证 |
| [drop item type prob] | 1 | 1 | etc/itemdropinfo_clearreward.etc:86 | 词法识别；语义待验证 |
| [drop kind prob] | 1 | 1 | etc/itemdropinfo_clearreward.etc:83 | 词法识别；语义待验证 |
| [drop prob count] | 4 | 4 | etc/itemdropinfo_clearreward.etc:1 | 深渊装备表中的等级区间行数。 |
| [drop prob number] | 1 | 1 | etc/serverparameter.etc:28 | 词法识别；语义待验证 |
| [drop prob] | 4 | 4 | etc/itemdropinfo_clearreward.etc:3 | 普通怪物及物件表每行是起止等级、金币、堆叠、装备、配方、宠物装备五项概率。通关表另读。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [dungeon difficulty drop bonusrate] | 4 | 4 | etc/itemdropinfo_clearreward.etc:91 | 普通怪物表按五个掉落类别分别读取四档难度倍率。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [dungeon difficulty drop prob] | 1 | 1 | etc/itemdropinfo_monster_hell.etc:3 | 等级上下限和四档难度的装备掉落千分率。 |
| [dungeon difficulty exp bonusrate] | 1 | 1 | etc/serverparameter.etc:17 | 普通、冒险、勇士、王者四档击杀与通关经验倍率，深渊派对另乘本波击杀经验倍率。见[深渊派对](../../hellparty-server.md)。 |
| [dungeon difficulty gold drop bonusrate] | 1 | 1 | etc/itemdropinfo_clearreward.etc:108 | itemdropinfo_clearreward.etc 按普通至王者排列四档通关金币倍率。与人数、评级共同作用于中间值与金币基数，分别向下取整。 |
| [dungeon difficulty reward bonusrate] | 1 | 1 | etc/serverparameter.etc:70 | 词法识别；语义待验证 |
| [dungeon] | 7 | 1 | etc/channel_info.etc:1 | 词法识别；语义待验证 |
| [durability decrease rate] | 2 | 2 | etc/etcparameter.etc:5 | 普通武器、非武器装备、神枪手武器的耐久消耗基础千分率，依次为三个整数。 |
| [easy assault range] | 1 | 1 | etc/power.etc:9 | 突袭目标与发起人的允许距离，按同街坐标比较。 见[势力战](../../power-war.md)。 |
| [effect file levels] | 559 | 1 | etc/effectlevel.etc:1 | 词法识别；语义待验证 |
| [emoticon animation info] | 1 | 1 | etc/emoticontypetags.etc:143 | 按触发词组的下标逐行读取 ANI 路径、整数参数和声音标签。第 30 组只登记声音。 |
| [end level fatigue battery weight] | 1 | 1 | etc/serverparameter.etc:695 | 词法识别；语义待验证 |
| [end] | 1 | 1 | etc/tutorialtip.etc:301 | 词法识别；语义待验证 |
| [equip level const] | 3 | 3 | etc/amplifyitem.etc:46 | 词法识别；语义待验证 |
| [equipment part set] | 68 | 1 | etc/equipmentpartset.etc:1 | 词法识别；语义待验证 |
| [equipment rarity] | 1 | 1 | character/expertjob.etc:96 | 词法识别；语义待验证 |
| [equipment weight constant] | 2 | 2 | etc/etcparameter.etc:27 | 词法识别；语义待验证 |
| [escalade tutorial reward] | 1 | 1 | etc/serverparameter.etc:814 | 按教学模块号、物品编号、数量逐组三整数读取。物品 0 为金币。同一模块可有多项。命令 153 首次正常读完时入账。 |
| [event point per fatigue] | 1 | 1 | etc/serverparameter.etc:681 | 词法识别；语义待验证 |
| [event] | 1 | 1 | etc/servereventinfo.etc:1 | 词法识别；语义待验证 |
| [exp reward table] | 1 | 1 | quest/questparameter.etc:31 | 词法识别；语义待验证 |
| [exp reward] | 1 | 1 | etc/power.etc:11 | power.etc 中经验奖励参数。已解析，战斗或结算用途待核。 |
| [exp] | 2 | 1 | etc/premiumlist.etc:116 | premiumlist.etc 中当前 [type] 的通关经验加成百分比。此版只有类型 5、12 各写 5，不能用于未声明的类型 43、44。 |
| [expertness exp] | 2 | 1 | character/expertjob.etc:31 | 词法识别；语义待验证 |
| [expertness increase] | 1 | 1 | character/expertjob.etc:47 | 词法识别；语义待验证 |
| [expire time] | 1 | 1 | etc/premiumlist.etc:271 | 词法识别；语义待验证 |
| [explain] | 22 | 1 | etc/tutorialbook.etc:3 | etc/tutorialbook.etc 中紧随标题的说明文本，由教程说明窗口显示。 |
| [extended rarity weight] | 1 | 1 | etc/reseal.etc:16 | 词法识别；语义待验证 |
| [face avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:413 | 词法识别；语义待验证 |
| [fairy items] | 1 | 1 | etc/chaosfpshop.etc:57 | 词法识别；语义待验证 |
| [fatigue battery per grownup buff active] | 1 | 1 | etc/serverparameter.etc:707 | 词法识别；语义待验证 |
| [fatigue event param] | 1 | 1 | etc/serverparameter.etc:392 | 词法识别；语义待验证 |
| [fatigue] | 8 | 1 | etc/premiumlist.etc:42 | 词法识别；语义待验证 |
| [fighter] | 3 | 2 | etc/disjoint.etc:201 | 词法识别；语义待验证 |
| [fire resistance] | 1 | 1 | etc/cleanpadbuff.etc:30 | 词法识别；语义待验证 |
| [first channel server info] | 2 | 2 | etc/etcparameter.etc:14 | 词法识别；语义待验证 |
| [first grade bonus powerwar point] | 1 | 1 | etc/power.etc:71 | 项目结算第一名的公会排名战点。 见[势力战](../../power-war.md)。 |
| [first loading MAX] | 2 | 2 | etc/etcparameter.etc:4421 | 词法识别；语义待验证 |
| [first] | 1 | 1 | etc/gmlist.etc:1 | 读完名字后跳过，不加入大区邮件发件人列表 |
| [ghost revival base time] | 1 | 1 | etc/power.etc:13 | 势力战突袭阵亡后的幽灵复活基础时间，单位秒。914373..91438D 读入 +14，当前表值 30。每次重用此值，详见[幽灵复活](../../power-ghost.md)。 |
| [gift disallowance] | 1 | 1 | etc/newcashshop.etc:163320 | newcashshop.etc 中禁止赠送的货号。 |
| [gift only] | 1 | 1 | etc/newcashshop.etc:163474 | newcashshop.etc 中仅可赠送的货号。 |
| [gold bonus] | 3 | 1 | etc/premiumlist.etc:153 | 词法识别；语义待验证 |
| [gold card blank item] | 1 | 1 | etc/itemdropinfo_clearreward.etc:327 | 词法识别；语义待验证 |
| [gold card cost table] | 1 | 1 | etc/itemdropinfo_clearreward.etc:125 | 每两项为地下城基准等级、黄金牌金币费用。领取前按原余额检查，入库成功时扣费。 |
| [gold card create rate] | 1 | 1 | etc/itemdropinfo_clearreward.etc:325 | 词法识别；语义待验证 |
| [gold drop ref table] | 1 | 1 | etc/itemdropinfo_common.etc:1 | 按实际等级取金币基数和上下浮动百分比，金币袋另按基数计算。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [gold limit from level] | 1 | 1 | etc/goldlimitbylevel.etc:1 | 词法识别；语义待验证 |
| [gold reward table] | 1 | 1 | quest/questparameter.etc:131 | 词法识别；语义待验证 |
| [good] | 11 | 1 | etc/npcrelationevent.etc:3 | 词法识别；语义待验证 |
| [grade] | 15 | 14 | etc/compoundavatar_swordman.etc:3 | 词法识别；语义待验证 |
| [green level penalty] | 1 | 1 | quest/questparameter.etc:25 | 词法识别；语义待验证 |
| [grey level penalty] | 1 | 1 | quest/questparameter.etc:27 | 词法识别；语义待验证 |
| [group index] | 87 | 1 | etc/hellparty.etc:24 | 深渊怪物组编号，对应封印门的候选组。 |
| [group] | 87 | 1 | etc/hellparty.etc:25 | 深渊难度字母后重复模板编号与 APC 标志，1 为 APC。 |
| [grow video download url] | 2 | 2 | etc/etcparameter.etc:3123 | 词法识别；语义待验证 |
| [grownup buff per fatigue battery active] | 1 | 1 | etc/serverparameter.etc:709 | 词法识别；语义待验证 |
| [guild create cost] | 1 | 1 | etc/guild.etc:1 | 建会消耗的金币。 |
| [guild exp book] | 1 | 1 | etc/guild.etc:81 | 8CF35C..8CF39D 读三组编号和公会经验增量。1200 对应 20000，1201、1202 未在本版 stackable.lst 登记。命令 32 按首堆使用。 |
| [guild exp prob] | 1 | 1 | etc/guild.etc:57 | 后续经验权重的分组数。8CF283 保存该值，8CF2F9..8CF303 据此控制读表次数。 |
| [guild exp weight] | 1 | 1 | etc/guild.etc:59 | 角色等级下限、上限和疲劳经验百分比。等级范围包含两端，各组不能重叠。每次扣疲劳向下截断，通关再按公会人数加权。 |
| [guild level demand for agit] | 1 | 1 | etc/guild.etc:77 | 创建和升级公会基地所需的公会等级。9A4262、9A467C 读取，按频道等级下标核验。 |
| [guild level demand for buying guild exp book] | 1 | 1 | etc/guild.etc:79 | 购买公会经验书的公会等级要求。8CF3A8..8CF3C2 读入 10，项目按数据库公会等级校验购买者。 |
| [guild levelup cost] | 1 | 1 | etc/guild.etc:3 | 每行依次为等级、累计经验门槛与升级金币，参考服从等级下标零开始。 |
| [guild mail] | 1 | 1 | etc/guild.etc:75 | 全体公会成员邮件的单次邮费。8CF320 写入 +D4，9FC3B2 和 9FCFB4 分别计算余额、显示邮费。 |
| [guild parameter end] | 1 | 1 | etc/guild.etc:135 | 公会参数结束标记，不带值。 |
| [guild point acquirement ratio] | 1 | 1 | etc/guild.etc:55 | 公会点数取得比例的原整数。 |
| [guild storage upgrade info] | 1 | 1 | etc/guild.etc:109 | 8CF43A 固定五行五列。项目按阶段、金币、战点、战券、额外格数解释，末列逐级累加。见[公会仓库](../../guild-facilities.md)。 |
| [gunner dash attack speed revision] | 2 | 2 | etc/etcparameter.etc:55 | 词法识别；语义待验证 |
| [gunner] | 3 | 2 | etc/disjoint.etc:218 | 词法识别；语义待验证 |
| [hair avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:228 | 词法识别；语义待验证 |
| [hat avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:43 | 词法识别；语义待验证 |
| [hellparty basic values] | 1 | 1 | etc/hellparty.etc:1 | 随机深渊队伍累计量与增长参数。 |
| [hellparty monster group] | 1 | 1 | etc/hellparty.etc:23 | 按编号定义带难度档的深渊怪物组。 |
| [hellparty script end] | 1 | 1 | etc/hellparty.etc:1125 | 深渊派对脚本终止。 |
| [hilder] | 1 | 1 | etc/gmlist.etc:15 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [hit delay time max] | 2 | 2 | etc/etcparameter.etc:67 | 词法识别；语义待验证 |
| [hit delay time min] | 2 | 2 | etc/etcparameter.etc:70 | 词法识别；语义待验证 |
| [hit recovery max] | 2 | 2 | etc/etcparameter.etc:64 | 词法识别；语义待验证 |
| [image download url] | 2 | 2 | etc/etcparameter.etc:3121 | 词法识别；语义待验证 |
| [image] | 25 | 1 | etc/tutorialtip.etc:11 | 词法识别；语义待验证 |
| [improve items] | 1 | 1 | etc/chaosfpshop.etc:86 | 词法识别；语义待验证 |
| [increase abuse point] | 1 | 1 | etc/serverparameter.etc:99 | 词法识别；语义待验证 |
| [index] | 38 | 1 | etc/npcrelationevent.etc:1 | 词法识别；语义待验证 |
| [integer] | 5 | 1 | etc/gunnerdefaultguninfo.etc:3 | 词法识别；语义待验证 |
| [inventory limit] | 3 | 1 | etc/premiumlist.etc:163 | 词法识别；语义待验证 |
| [invest option] | 1 | 1 | etc/amplifyitem.etc:51 | 赋予选项、材料编号与数量。 |
| [item drop ref table] | 4 | 4 | etc/itemdropinfo_clearreward.etc:367 | 普通怪物表按实际等级查下减、上加值，生成等级区间左闭右开。见[副本掉落](../../../resources/dungeon-loot.md)。深渊装备表按地下城基准等级查下减、上加值，等级区间同样左闭右开。 |
| [item initial cooltime] | 1 | 1 | etc/power.etc:41 | power.etc 中道具初始冷却时间。已解析，战斗或结算用途待核。 |
| [item] | 19 | 4 | etc/ori_newcashshop.etc:16220 | newcashshop.etc 中普通商品的货号、物品编号、数量、金币、奖章、点券、名称、标记和限制组。 |
| [items] | 7 | 1 | etc/premiumlist.etc:36 | 词法识别；语义待验证 |
| [job info] | 6 | 1 | etc/jobexplanation.etc:1 | 词法识别；语义待验证 |
| [kill count effect range] | 1 | 1 | etc/power.etc:47 | power.etc 中击杀数特效范围，每组两个整数。已解析，战斗或结算用途待核。 |
| [kill point to end power war] | 1 | 1 | etc/power.etc:7 | 一方累计击杀点数达到该值时提前结束场次。 见[势力战](../../power-war.md)。 |
| [legacy info] | 7 | 2 | sample/disjointsample.etc:43 | 词法识别；语义待验证 |
| [level difference rates] | 1 | 1 | etc/hellparty.etc:8 | 最高成员等级与基准等级差的绝对值按 0 至 10、11 至 19、20 以上取万分率。 |
| [level] | 31 | 6 | etc/tutorialdungeontip.etc:3 | 词法识别；语义待验证 |
| [light resistance] | 1 | 1 | etc/cleanpadbuff.etc:36 | 词法识别；语义待验证 |
| [light server monster attack speed] | 2 | 2 | etc/etcparameter.etc:3094 | 词法识别；语义待验证 |
| [light server monster hitrecovery] | 2 | 2 | etc/etcparameter.etc:3096 | 词法识别；语义待验证 |
| [light server monster hpmax] | 2 | 2 | etc/etcparameter.etc:3098 | 词法识别；语义待验证 |
| [light server monster magical attack] | 2 | 2 | etc/etcparameter.etc:3104 | 词法识别；语义待验证 |
| [light server monster magical defence] | 2 | 2 | etc/etcparameter.etc:3106 | 词法识别；语义待验证 |
| [light server monster move speed] | 2 | 2 | etc/etcparameter.etc:3092 | 词法识别；语义待验证 |
| [light server monster physical attack] | 2 | 2 | etc/etcparameter.etc:3100 | 词法识别；语义待验证 |
| [light server monster physical defence] | 2 | 2 | etc/etcparameter.etc:3102 | 词法识别；语义待验证 |
| [light server no] | 1 | 1 | etc/serverparameter.etc:430 | 919FA7 逐整数登记大区号。441320 以 CHANNELINFO 的大区号查找，命中时 423B1F 选择 TN 分级。见[年龄分级](../../../resources/age-type.md)。 |
| [light server notice] | 1 | 1 | etc/serverparameter.etc:433 | 词法识别；语义待验证 |
| [lightning time per number] | 1 | 1 | etc/activestatustable_ex.etc:245 | 词法识别；语义待验证 |
| [limit fatigue battery charging amount] | 1 | 1 | etc/serverparameter.etc:693 | 词法识别；语义待验证 |
| [limit fatigue battery level] | 1 | 1 | etc/serverparameter.etc:699 | 词法识别；语义待验证 |
| [limit grownup buff cnt fatigue battery] | 1 | 1 | etc/serverparameter.etc:711 | 词法识别；语义待验证 |
| [luck point deduction gap] | 1 | 1 | etc/serverparameter.etc:618 | 词法识别；语义待验证 |
| [luck point deduction rare] | 1 | 1 | etc/serverparameter.etc:627 | 词法识别；语义待验证 |
| [luck point deduction unique] | 1 | 1 | etc/serverparameter.etc:653 | 词法识别；语义待验证 |
| [luck point] | 1 | 1 | etc/serverparameter.etc:595 | 词法识别；语义待验证 |
| [mage] | 3 | 2 | etc/disjoint.etc:252 | 词法识别；语义待验证 |
| [magic enchant] | 1 | 1 | character/expertjob.etc:1 | 词法识别；语义待验证 |
| [magical attack] | 1 | 1 | etc/cleanpadbuff.etc:7 | 词法识别；语义待验证 |
| [magical defense] | 1 | 1 | etc/cleanpadbuff.etc:9 | 词法识别；语义待验证 |
| [material] | 13 | 13 | etc/compoundavatar_swordman.etc:1507 | 词法识别；语义待验证 |
| [max base value] | 1 | 1 | etc/hellparty.etc:2 | 随机深渊累计上限和显示百分比的分母。 |
| [max gift count] | 1 | 1 | etc/newcashshop.etc:163480 | newcashshop.etc 中赠送数量上限。 |
| [max upgrade level by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2798 | 按稀有度指定等级上限，未列项保留缺省。 |
| [message] | 1 | 1 | etc/unlimitchallenge.etc:256 | 词法识别；语义待验证 |
| [min base value] | 1 | 1 | etc/hellparty.etc:3 | 衰减后下限。 |
| [min fatigue battery per buff active] | 1 | 1 | etc/serverparameter.etc:705 | 词法识别；语义待验证 |
| [min fatigue battery per money active] | 1 | 1 | etc/serverparameter.etc:703 | 词法识别；语义待验证 |
| [monster card rarity] | 1 | 1 | character/expertjob.etc:103 | 词法识别；语义待验证 |
| [monster exp bonusrate] | 1 | 1 | etc/serverparameter.etc:10 | 词法识别；语义待验证 |
| [monster exp weight] | 1 | 1 | etc/deathtower.etc:211 | 词法识别；语义待验证 |
| [monster image index pair] | 1 | 1 | etc/dialogwindowimageindex.etc:137 | 怪物对白图集路径及编号与帧号的整数对。索引值 −2 保留发言者名称并改用 NPC 图集第 48 帧。 |
| [monster type drop bonusrate] | 2 | 2 | etc/itemdropinfo_monseter.etc:100 | 普通怪物表按五个类别分别读取普通、两类精英和领主倍率。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [move speed] | 1 | 1 | etc/cleanpadbuff.etc:21 | 词法识别；语义待验证 |
| [name] | 28 | 1 | etc/premiumlist.etc:224 | 词法识别；语义待验证 |
| [nation code] | 3 | 3 | etc/etcparameter.etc:1 | 词法识别；语义待验证 |
| [neck avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:588 | 词法识别；语义待验证 |
| [no] | 25 | 1 | etc/tutorialtip.etc:1 | 词法识别；语义待验证 |
| [not stackable buy] | 1 | 1 | etc/newcashshop.etc:163482 | newcashshop.etc 中禁止叠加购买的货号。 |
| [notice legacy with rarity] | 1 | 1 | etc/serverparameter.etc:218 | 可强化罐触发频道公告的最低稀有度。与强化等级、装扮部位条件独立。 |
| [notice legacy with type] | 1 | 1 | etc/serverparameter.etc:220 | 可强化罐触发频道公告的装扮部位类型列表，按 [equipment type] 首项匹配。 |
| [notice legacy with upgrade] | 1 | 1 | etc/serverparameter.etc:230 | 可强化罐触发频道公告的最低强化等级，含该等级。 |
| [notice] | 2 | 2 | etc/amplifyupgrade.etc:2553 | 频道强化和增幅公告下限。成功比较新等级，失败比较惩罚前等级，达到下限时发通知 86 的子类 1。 |
| [npc image index pair] | 1 | 1 | etc/dialogwindowimageindex.etc:1 | NPC对白图集路径及编号与帧号的整数对。索引值 −2 保留发言者名称并改用 NPC 图集第 48 帧。 |
| [npc info] | 3 | 3 | etc/ori_newcashshop.etc:1 | newcashshop.etc 中七组头像路径和图片帧号。 |
| [one byte range] | 1 | 1 | etc/invalidname.etc:1 | 词法识别；语义待验证 |
| [one byte skip char] | 1 | 1 | etc/slangname.etc:152 | 词法识别；语义待验证 |
| [one byte] | 1 | 1 | etc/invalidname.etc:5 | 词法识别；语义待验证 |
| [onoff] | 1 | 1 | etc/unlimitchallenge.etc:1 | 词法识别；语义待验证 |
| [option data] | 1 | 1 | etc/amplifyitem.etc:13 | 选项、权重和初始值三列，含 NONE。 |
| [option mapping table] | 1 | 1 | etc/amplifyitem.etc:1 | 增幅属性名称与实例类型编号的对应表。 |
| [over equipinfo] | 4 | 1 | etc/premiumlist.etc:155 | 首项为组数，之后每对为部位组号和允许越过的等级数。霸王之契约读取类型 22。 |
| [over skill] | 1 | 1 | etc/premiumlist.etc:408 | 允许提前学习的等级数。达人之契约读取类型 27，仅用于编号低于 200 的技能。 |
| [overequip list] | 1 | 1 | etc/premiumlist.etc:1 | premiumlist.etc 的部位分组。每组先写部位数，再写对应数量的装备类型，组号从 1 开始。 |
| [ozma] | 1 | 1 | etc/gmlist.etc:28 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [package] | 1 | 1 | etc/newcashshop.etc:162813 | newcashshop.etc 中礼包货号、物品编号、三种价格、名称、标记、限制组和两个有符号附加值。 |
| [pants avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:952 | 词法识别；语义待验证 |
| [party member drop bonusrate] | 2 | 2 | etc/itemdropinfo_clearreward.etc:103 | 普通怪物表按五个类别分别读取一至四人倍率。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [party rates] | 1 | 1 | etc/hellparty.etc:11 | 按队伍人数顺序的增长加成万分率。 |
| [party user number drop bonusrate] | 1 | 1 | etc/serverparameter.etc:48 | 词法识别；语义待验证 |
| [party user number exp bonusrate] | 1 | 1 | etc/serverparameter.etc:12 | 按一至四人排列的击杀与通关经验倍率。组队加成已计入基础经验，结算时单独展示。 |
| [party user number reward bonusrate] | 1 | 1 | etc/serverparameter.etc:75 | 词法识别；语义待验证 |
| [pc room bonus] | 1 | 1 | etc/power.etc:96 | power.etc 中网吧奖励参数。已解析，战斗或结算用途待核。 |
| [pc room party exp bonus rate] | 1 | 1 | etc/serverparameter.etc:812 | 词法识别；语义待验证 |
| [pcroom card blank item] | 1 | 1 | etc/itemdropinfo_clearreward.etc:347 | 词法识别；语义待验证 |
| [physical attack] | 1 | 1 | etc/cleanpadbuff.etc:3 | 词法识别；语义待验证 |
| [physical defense] | 1 | 1 | etc/cleanpadbuff.etc:5 | 词法识别；语义待验证 |
| [point per fatigue] | 1 | 1 | etc/serverparameter.etc:679 | 词法识别；语义待验证 |
| [point per play time] | 1 | 1 | etc/serverparameter.etc:683 | 词法识别；语义待验证 |
| [power join cost] | 1 | 1 | etc/power.etc:1 | power.etc 中申请势力费用。 |
| [power join guild level] | 1 | 1 | etc/power.etc:3 | power.etc 中申请所需公会等级。 |
| [power join quest] | 1 | 1 | etc/power.etc:5 | power.etc 中申请相关任务编号。 |
| [power parameter end] | 1 | 1 | etc/power.etc:154 | power.etc 中参数表结束。 |
| [power up assault count] | 1 | 1 | etc/power.etc:21 | 强化资格的突袭场数。项目按每场势力战内同队至少两场完整突袭处理。 见[势力战强化队伍](../../power-up.md)。 |
| [power up assault victory ratio] | 1 | 1 | etc/power.etc:23 | 强化资格的突袭胜率。项目按不高于 49% 处理。 见[势力战强化队伍](../../power-up.md)。 |
| [power up bonus] | 1 | 1 | etc/power.etc:84 | 强化队伍的十项整数。580EA0 用下标 1 至 7 登记七种能力，用下标 8、9 增加 HP、MP 上限。首项未见该路径取用。 见[势力战强化队伍](../../power-up.md)。 |
| [power up generate period] | 1 | 1 | etc/power.etc:25 | 强化队伍分配周期。项目按开战后每七分钟重新分配。 见[势力战强化队伍](../../power-up.md)。 |
| [power up noti time] | 1 | 1 | etc/power.etc:27 | 强化队伍预告时刻。项目按距下次分配的剩余秒数触发通知 233。 见[势力战强化队伍](../../power-up.md)。 |
| [power up ratio] | 1 | 1 | etc/power.etc:19 | 强化队伍比例。项目按阵营各 5% 取整，合格队伍至少选一队。 见[势力战强化队伍](../../power-up.md)。 |
| [power war dungeon info] | 1 | 1 | etc/power.etc:81 | B1E7D0 要求检查胜方的城镇号和区域号。当前为赫顿玛尔 2、区域 7。 见[势力战](../../power-war.md)。 |
| [powerwar enter age limit] | 1 | 1 | etc/power.etc:45 | 势力战准入年龄。本项目账号年龄未知时按用户要求跳过该检查。 见[势力战](../../power-war.md)。 |
| [powerwar enter level limit] | 1 | 1 | etc/power.etc:43 | 进入势力战的最低角色等级。 见[势力战](../../power-war.md)。 |
| [powerwar point multiple number] | 1 | 1 | etc/power.etc:98 | 项目结算公会和个人战点的倍率。 见[势力战](../../power-war.md)。 |
| [premium] | 1 | 1 | etc/newcashshop.etc:162546 | newcashshop.etc 中契约等商品，使用九列普通商品格式，零价行不列入可售目录。 |
| [prey] | 1 | 1 | etc/gmlist.etc:11 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [priest] | 3 | 2 | etc/disjoint.etc:269 | 词法识别；语义待验证 |
| [priority] | 25 | 1 | etc/tutorialtip.etc:3 | 词法识别；语义待验证 |
| [prohibited name] | 2 | 2 | etc/etcparameter.etc:2671 | 44C919 清空并重建禁用名称表，当前版本 79 个 4 号词条引用。A22BA1 宠物改名按完整名称逐项比对。 |
| [purify material] | 1 | 1 | etc/amplifyitem.etc:48 | 净化书编号与单次用量。 |
| [pvp avatar cooltime] | 2 | 2 | etc/etcparameter.etc:4863 | 词法识别；语义待验证 |
| [pvp deathmatch battle time for tournament] | 1 | 1 | etc/pvp_ref.etc:85 | 锦标赛生存战时限，毫秒 |
| [pvp deathmatch battle time] | 1 | 1 | etc/pvp_ref.etc:79 | 生存战时限，毫秒 |
| [pvp defense bonus] | 2 | 2 | etc/etcparameter.etc:2774 | 词法识别；语义待验证 |
| [pvp experience loss] | 1 | 1 | etc/pvp_ref.etc:65 | 起始等级编号与每日减少量。56E390、A55550 用于满条及提示，单场败北扣除另由 Settle 计算 |
| [pvp experience max grade] | 1 | 1 | etc/pvp_ref.etc:1 | 决斗等级经验表的最高等级 |
| [pvp experience] | 1 | 1 | etc/pvp_ref.etc:3 | 逐级的等级编号和累计经验界限 |
| [pvp hit recovery bonus by damage motion time] | 2 | 2 | etc/etcparameter.etc:4433 | 词法识别；语义待验证 |
| [pvp map basic data] | 10 | 1 | etc/pvpmapbasicdata.etc:13 | 地图编号、两种预览图帧号及三个标记，标记用途待核实 |
| [pvp map order] | 1 | 1 | etc/pvpmapbasicdata.etc:1 | 地图登记编号序列，首项为随机 |
| [pvp normal battle time for tournament] | 1 | 1 | etc/pvp_ref.etc:83 | 锦标赛普通时限，毫秒 |
| [pvp normal battle time] | 1 | 1 | etc/pvp_ref.etc:77 | 普通时限，毫秒 |
| [pvp rank rate grade] | 1 | 1 | etc/pvp_ref.etc:68 | 排名比例表对应的等级参数 |
| [pvp rank rate] | 1 | 1 | etc/pvp_ref.etc:70 | 排名比例参数，保留脚本顺序 |
| [pvp relay battle time for tournament] | 1 | 1 | etc/pvp_ref.etc:87 | 锦标赛擂台赛时限，毫秒 |
| [pvp relay battle time] | 1 | 1 | etc/pvp_ref.etc:81 | 擂台赛时限，毫秒 |
| [pvp serial lose prevetion] | 2 | 2 | etc/etcparameter.etc:2752 | 词法识别；语义待验证 |
| [pvp stuck bonus by damage motion time] | 2 | 2 | etc/etcparameter.etc:4425 | 词法识别；语义待验证 |
| [pvp title cooltime] | 2 | 2 | etc/etcparameter.etc:4865 | 词法识别；语义待验证 |
| [quest parameter end] | 1 | 1 | quest/questparameter.etc:231 | 词法识别；语义待验证 |
| [radio day] | 2 | 2 | etc/etcparameter.etc:3112 | 词法识别；语义待验证 |
| [radio time] | 2 | 2 | etc/etcparameter.etc:3108 | 词法识别；语义待验证 |
| [random buff info] | 1 | 1 | etc/power.etc:104 | [胜方随机增益](../../power-up.md) 的类型号 0 至 7、百分比标志和四档单精度值。5C0570 按事件 44 的类型、等级取行，转为角色能力。 |
| [ranking bonus decrease point] | 1 | 1 | etc/power.etc:75 | 公会排名战点每下降一名减少的数值。 见[势力战](../../power-war.md)。 |
| [ranking bonus grade] | 1 | 1 | etc/power.etc:73 | 可获排名战点的末位名次。 见[势力战](../../power-war.md)。 |
| [rare rate] | 14 | 13 | etc/compoundavatar_swordman.etc:5 | 词法识别；语义待验证 |
| [rarity weight] | 2 | 2 | etc/reseal.etc:8 | 词法识别；语义待验证 |
| [rate of success decrease] | 1 | 1 | character/expertjob.etc:2 | 词法识别；语义待验证 |
| [rate] | 1 | 1 | etc/tutorialdungeontip.etc:1 | 词法识别；语义待验证 |
| [real channel server info] | 2 | 2 | etc/etcparameter.etc:17 | 词法识别；语义待验证 |
| [recommended avatar list] | 1 | 1 | etc/newcashshop.etc:163492 | newcashshop.etc 中职业编号和九件装扮，零转换为未指定的 -1。 |
| [refresh power war process info] | 1 | 1 | etc/power.etc:17 | power.etc 中进程信息刷新参数。已解析，战斗或结算用途待核。 |
| [reinvest option] | 1 | 1 | etc/amplifyitem.etc:65 | 扭转后的选项、材料编号与数量。 |
| [repair cost rate by upgrade level] | 2 | 2 | etc/amplifyupgrade.etc:2690 | upgrade.etc 中按强化等级索引的修理倍率，45A689 的表有 100 项。未验证 amplifyupgrade.etc 的独立应用条件。 |
| [required user powerwar point 4 dungeon] | 1 | 1 | etc/power.etc:79 | B1EB18 检查的最低个人战点，项目只校验不扣除。 见[势力战](../../power-war.md)。 |
| [respon penalty time] | 1 | 1 | etc/power.etc:15 | 重生惩罚时间。914398..9143B3 读入 +18，当前表值 120。原版何时适用未证，按用户指定不叠加到[幽灵复活](../../power-ghost.md)。 |
| [result reward prob number] | 1 | 1 | etc/serverparameter.etc:58 | 词法识别；语义待验证 |
| [result reward prob] | 1 | 1 | etc/serverparameter.etc:60 | 词法识别；语义待验证 |
| [return iteminfo] | 3 | 1 | etc/premiumlist.etc:159 | 词法识别；语义待验证 |
| [returnitem list] | 1 | 1 | etc/premiumlist.etc:26 | 词法识别；语义待验证 |
| [reward card num] | 1 | 1 | etc/deathtower.etc:108 | 词法识别；语义待验证 |
| [reward exp weight] | 1 | 1 | etc/deathtower.etc:7 | 词法识别；语义待验证 |
| [reward gold weight] | 1 | 1 | etc/deathtower.etc:5 | 词法识别；语义待验证 |
| [reward item prob] | 1 | 1 | etc/deathtower.etc:1 | 词法识别；语义待验证 |
| [reward item rate per map max count] | 1 | 1 | etc/itemdropinfo_clearreward.etc:113 | 词法识别；语义待验证 |
| [reward] | 16 | 1 | etc/npcrelationevent.etc:8 | 词法识别；语义待验证 |
| [reward_client] | 1 | 1 | etc/unlimitchallenge.etc:98 | 词法识别；语义待验证 |
| [reward_server] | 1 | 1 | etc/unlimitchallenge.etc:12 | 词法识别；语义待验证 |
| [roxy] | 1 | 1 | etc/gmlist.etc:24 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [ruke] | 1 | 1 | etc/gmlist.etc:17 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [script version] | 2 | 2 | etc/etcparameter.etc:3 | 词法识别；语义待验证 |
| [season2 upgrade effect] | 2 | 2 | etc/etcparameter.etc:4477 | 增幅的效果顺序及逐级光晕，每行另含四个整数。以实际读到的行数为准，见[武器光晕](../../upgrade.md#武器光晕)。 |
| [second radio time] | 2 | 2 | etc/etcparameter.etc:3110 | 词法识别；语义待验证 |
| [seria] | 1 | 1 | etc/gmlist.etc:19 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [server message event kind] | 1 | 1 | etc/serverparameter.etc:869 | 词法识别；语义待验证 |
| [server message index kind] | 1 | 1 | etc/serverparameter.etc:859 | 词法识别；语义待验证 |
| [server message index onoff] | 1 | 1 | etc/serverparameter.etc:849 | 词法识别；语义待验证 |
| [server] | 11 | 1 | etc/channel_info.etc:69 | 词法识别；语义待验证 |
| [server_id] | 1 | 1 | etc/unlimitchallenge.etc:3 | 词法识别；语义待验证 |
| [shoes avatar] | 13 | 13 | etc/compoundavatar_swordman.etc:1322 | 词法识别；语义待验证 |
| [siroco] | 1 | 1 | etc/gmlist.etc:9 | 本大区带 GM 标识的邮件发件人角色名列表，可为空 |
| [skill durability decrease rate] | 2 | 2 | etc/etcparameter.etc:9 | 技能耐久消耗的浮点系数，乘 SKL 的耐久度减少率。 |
| [skill info] | 2 | 2 | sample/disjointsample.etc:69 | disjoint.etc 的首项是普通分解技能编号。95239A 按技能生效等级限制装备 [grade]，后续职业参数未接入。 |
| [skill prob] | 2 | 2 | sample/disjointsample.etc:82 | 词法识别；语义待验证 |
| [skill] | 367 | 2 | character/expertjob.etc:92 | 词法识别；语义待验证 |
| [special items] | 1 | 1 | etc/chaosfpshop.etc:115 | 词法识别；语义待验证 |
| [speciality bonus] | 1 | 1 | character/expertjob.etc:89 | 词法识别；语义待验证 |
| [speciality class] | 1 | 1 | character/expertjob.etc:77 | 词法识别；语义待验证 |
| [stamina recover dialog] | 1 | 1 | etc/tutorialinfo.etc:239 | 按顺序登记虚弱恢复窗口的对话字符串引用，通过 string.lst 解析。 |
| [stamina recovery cost] | 1 | 1 | etc/serverparameter.etc:107 | 从等级 1 起逐级给出体力 10 恢复到 100 的金币基数。超出表尾取最后一项。实际费用为基数乘以缺少的体力再整除 90。见[虚弱恢复](../../../resources/stamina-recovery.md)。 |
| [stand up invincible time] | 2 | 2 | etc/etcparameter.etc:73 | 两个整数，普通与决斗场起身关闭受击框的毫秒数。44C457 依次安装，4CA30A 按模式 4 选择第二项。见[决斗场受击保护](../../pvp-protection.md) |
| [stat random variation] | 2 | 2 | etc/etcparameter.etc:4445 | 词法识别；语义待验证 |
| [stat weights by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2568 | 词法识别；语义待验证 |
| [straight victories] | 1 | 1 | etc/power.etc:37 | 发送 237 的连续胜利次数门槛，项目以有效连续击杀计数。 见[势力战](../../power-war.md)。 |
| [string] | 5 | 1 | etc/gunnerdefaultguninfo.etc:15 | 词法识别；语义待验证 |
| [sub base rates] | 2 | 1 | etc/hellparty.etc:6 | 衰减万分率，参考服按最后一项赋值。 |
| [sub type] | 5 | 1 | etc/gunnerdefaultguninfo.etc:1 | 词法识别；语义待验证 |
| [summoned monster status up rate] | 2 | 2 | etc/etcparameter.etc:50 | 词法识别；语义待验证 |
| [swordman] | 3 | 2 | etc/disjoint.etc:235 | 词法识别；语义待验证 |
| [table] | 2 | 2 | etc/amplifyupgrade.etc:1 | 本版两张强化表每行十列。前五列为数值参数，后五列依次为失败率、失败结果、降级量、材料编号、数量。 |
| [term] | 38 | 1 | etc/premiumlist.etc:34 | premiumlist.etc 中当前期限编号对应的天数。 |
| [test channel server info] | 2 | 2 | etc/etcparameter.etc:11 | 词法识别；语义待验证 |
| [time assault super power state after powerwar] | 1 | 1 | etc/power.etc:102 | 项目在突袭战斗结束后保护参战者的秒数。 见[势力战](../../power-war.md)。 |
| [time assault super power state on join powerwar] | 1 | 1 | etc/power.etc:100 | 项目在刚进入势力战时保护参战者的秒数。 见[势力战](../../power-war.md)。 |
| [time table] | 1 | 1 | etc/wararea.etc:1 | 战场开放时刻表，8B2AAF 读入 +60，+F0 保存项数。与 [counter] 逐项对应。见[战场脚本](../../warroom-pvf.md)。 |
| [time] | 1 | 1 | etc/tutorialdungeontip.etc:5 | 词法识别；语义待验证 |
| [tip] | 1 | 1 | etc/tutorialdungeontip.etc:7 | 词法识别；语义待验证 |
| [title balloon info] | 1 | 1 | etc/titleballooninfo.etc:1 | 称号气球。每行两个称号编号、停留与移动 ANI 文件名、水平与垂直偏移。第二编号为 −1 时只对应第一件。 |
| [title] | 47 | 2 | etc/tutorialtip.etc:7 | etc/tutorialbook.etc 中每项的标题文本，按文件顺序排列。此处仅指教程目录。 |
| [tournament mp rate] | 2 | 2 | etc/etcparameter.etc:4423 | 词法识别；语义待验证 |
| [tutorial info] | 66 | 1 | etc/tutorialinfo.etc:1 | 依次为教程编号、停靠位置、对白条数、标题与对白引用。107 号窗按一条共用或六职业分别取用。 |
| [tutorial message] | 2 | 2 | etc/etcparameter.etc:2665 | 词法识别；语义待验证 |
| [two byte range] | 1 | 1 | etc/invalidname.etc:14 | 词法识别；语义待验证 |
| [two byte skip char] | 1 | 1 | etc/slangname.etc:166 | 词法识别；语义待验证 |
| [two byte] | 1 | 1 | etc/invalidname.etc:34 | 词法识别；语义待验证 |
| [type] | 40 | 3 | etc/premiumlist.etc:30 | 强化和增幅表中按部位 9 至 18 取费用倍率。premiumlist.etc 中指定期限或权益编号，商品分别引用两者。 |
| [unify server prefix] | 1 | 1 | etc/serverparameter.etc:686 | 词法识别；语义待验证 |
| [unit money active fatigue battery] | 1 | 1 | etc/serverparameter.etc:701 | 词法识别；语义待验证 |
| [unlimit fatigue] | 1 | 1 | etc/premiumlist.etc:273 | 词法识别；语义待验证 |
| [upgrade const for bonus item count] | 2 | 2 | etc/amplifyupgrade.etc:2819 | 计算等级差平方前扣除的等级。 |
| [upgrade effect] | 2 | 2 | etc/etcparameter.etc:2789 | 普通强化的等级行数和逐级光晕。每行含文本、层数、半周期及每层八个整数，见[武器光晕](../../upgrade.md#武器光晕)。 |
| [upgrade failed bonus weight by rarity] | 2 | 2 | etc/amplifyupgrade.etc:2809 | 额外奖励数量按稀有度取倍率。 |
| [upgrade with compound] | 1 | 1 | etc/serverparameter.etc:92 | 词法识别；语义待验证 |
| [upgrade with legacy] | 1 | 1 | etc/serverparameter.etc:208 | 可强化袖珍罐的强化档位。按每档的权重与等级区间在万分位抽取，再在闭区间内抽强化等级，称号除外。 |
| [upper grade] | 12 | 12 | etc/compoundavatar_swordman.etc:23 | 词法识别；语义待验证 |
| [upper rare rate] | 12 | 12 | etc/compoundavatar_swordman.etc:25 | 词法识别；语义待验证 |
| [version] | 1 | 1 | etc/serverparameter.etc:3 | 词法识别；语义待验证 |
| [water resistance] | 1 | 1 | etc/cleanpadbuff.etc:32 | 词法识别；语义待验证 |
| [white ip] | 1 | 1 | etc/whiteipportlist.etc:1 | 词法识别；语义待验证 |
| [white port] | 1 | 1 | etc/whiteipportlist.etc:393 | 词法识别；语义待验证 |
| [world drop] | 4 | 4 | etc/worlddropwararea.etc:1 | 普通 worlddrop.etc 按怪物等级读取第二列和物品、权重对，以 -1 结束。参考服用有效权重和覆盖第二列，先判概率再抽物品。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [내용] | 2 | 1 | sample/tutorialtipsample.etc:9 | 词法识别；语义待验证 |
| [이미지경로] | 2 | 1 | sample/tutorialtipsample.etc:14 | 词法识别；语义待验证 |
| [일련번호] | 2 | 1 | sample/tutorialtipsample.etc:4 | 词法识别；语义待验证 |
| [제목] | 2 | 1 | sample/tutorialtipsample.etc:7 | 词法识别；语义待验证 |
| [중요도] | 2 | 1 | sample/tutorialtipsample.etc:5 | 词法识别；语义待验证 |
| [튜토리얼팁끝] | 1 | 1 | sample/tutorialtipsample.etc:29 | 词法识别；语义待验证 |

## 参考服外部参数

`config/member_reward_config.etc` 的 `[member bonus fatigue limit]` 按角色、账号顺序给出每游戏日师徒疲劳返还上限。有效范围各为 0 至 32767，任一为零即停止疲劳返还。同版 `etc/serverparameter.etc` 未声明此段，外部表不计入上述 PVF 标签统计。若 PVF 给出唯一非空同名段，按 `GameServices.MentorDefinitions` 优先使用该段。来源、数值和消费路径见[师徒登记与结算](../../mentor-server.md)。
