# 场地 NPC、物品店与装备修理

博肯、格林·林德与维尔·克鲁的公会相关入口详见[势力申请和公会基地](power.md)。

## 本地版本和复核方法

| 来源 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a |
| Citris-60/Script.pvf | 5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230 |
| Citris60-Server/src/Citris60.Server/Handlers/Items/EquipmentDurabilityHandlers.cs | 35c085bab43423994c04a2fef9ebd1665fce4bb29db2cc4c7b8b3a5f3218e6c2 |
| Citris60-Server/src/Citris60.Server/Data/Inventory/CharacterStore.Equipment.cs | 5c207f36b16a0dca7dadecbbffc4cf231ca3081ee1d2d738caeaacf9e5b525a0 |

服务端文件来自本机完整参考目录。下文地址均为该 EXE 的十六进制虚拟地址，可用以下命令导出主要调用点。测试里的 OriginalSkills 只在隔离的 x86 内存执行 459C30。

```powershell
python tools/exe_disasm.py --range 0x5200A1:0x520143 --range 0xAA74D0:0xAA79EC --range 0x4A44FB:0x4A4524 --range 0xA6FFF8:0xA70EAF --range 0xA70EB0:0xA722E0 --range 0xA7429A:0xA743D7 --range 0x97A7A0:0x97C22D --range 0x9521C0:0x95234E --range 0x9A96E0:0x9A9BE0 --range 0x45A600:0x45A760 --range 0x459C30:0x459CE0 --range 0x41450B:0x4146AA --output artifacts/npc-trace.json
```

## 赛丽亚商城目录

上述同版 EXE 的 A712F1 检查 [sera shop] 以及 43FDE0 的频道类型，A6E81A 检查窗口状态后调用 A93EA0。A93ECF 的 13070 为教学中禁止打开商城的提示。A94E8D 传入 Etc/NewCashShop.etc，A94E99 进入 8BC3A0。8BC427..8BC51C 读取七组 [npc info] 和分类标记。8BC528..8BC688 区分六类商品，8BC6A1..8BC7FC 读取赠送限制。8BC824..8BC942 读取奖励区间和三元组，8BC914 检查权重和。8BC94F 读取禁止叠加购买货号，8BCA33..8BCAB7 的推荐表检查职业 0 至 5，每组读取九个部位，零编号改为 -1。

同版 Citris60-Server 的 CashShopAndPackageRules.cs 中 ReadCashGoods 按货号索引，跳过 -1 占位，重复货号保留第一项。CashShopRules 解析当前使用的六类表，保留期限序号和负数列。装扮行未声明直接价格，不能将缺价当零价。赛丽亚入口及购买、赠送、礼包和附件领取的范围见[商城结算](cash-shop.md)。参考服务端 CashShopHandlers.cs 中命令 68 为按钮探测，实际购买和赠送使用命令 67。

## 登记表与场地实例

- 5200A1..520142 以 14h 步长遍历 MAP 的 [NPC]。五项是编号、方向、X、Y、Z。4A4A50 → 4A4DC0 → 4A4630 创建实例，51F090 登记至 22h 域，虚表 +C8、+8C 设置朝向和位置。8FA711、8FA73A 读取场地动画和声音。8FA924 检查角色。各段结构见 [NPC](generated/types/npc.md)、[SHP](generated/types/shp.md) 及归档中的 sample/npcsample.npc 和 sample/itemshopsample.shp。
- 原版只在地图类型 1 将编号在 [1000,2000) 的实例 Z 加 1000。项目到结算才创建这组对象。其余 MAP 实例按声明进房即创建，包括[两塔每一层的死神](tower-npc.md)。场地 NPC 不参与攻击、被击和怪物清场计数。与[物品召唤](item-summons.md)的 4F86A0 → 39h → 94546D 共用脚本、动画和命中登记。地图对象随房间销毁，召唤物沿用原到期时钟。地图实例不发送同伴召唤包。
- 4A47CC → AD8030 → AD61F0 取得首帧裁剪边。4A2F7A..4A2FEF 使用顶边上方 16 处绘制场地名，4A39BA 只在 4A2600 启动计时后推进一秒淡入，地图常驻 NPC 默认立即显示。51C6E0 逆序查找，51C7BC 通过 4A2D10 按脚点和高度区分区域，详见[鼠标](../resources/game-cursor.md)。自动转向、场地环境音的完整条件仍待核对。
- 例子为 npc/npc.lst 的 1000 → npc/delilah.npc → [item shop] 1000 → itemshop/itemshop.lst → equipmentshop_dungeon1.shp，类型为 [weapon shop]，商品为 1016。[field name] 引用 8::field_name_1735。林纳斯 NPC 编号 1 的物品店编号为 2。金库继续由 [item storage] 0 及容量决定外观。

[逐个 NPC 的菜单和操作范围](npc-coverage.md)列出所有登记项。npc.lst 有 65 个编号，16 指向归档中缺少的 board_pub.npc，其他 64 个能加载。另有 11 个未登记的 NPC 脚本。排除 sample 后，MAP 中有 355 处 NPC 声明，1000、1001、1005 分别占 175、72、6 处。仅 map/hendonmyre/jap_replace/hendon.map 引用未登记的 43、46 到 54，项目不为这些编号虚构替代人物。登记、地图声明与可交互菜单分开验证。

## 翻牌结束与位置

AA74D0 按 AA79EC 分派，第 8 阶段 AA75AD 在卡牌淡出开始时执行，第 9 阶段 AA790A 显示 EPLP。AA8446 的间隔为 1500 毫秒。客户端按经过的时间跨越阶段，补进大帧跨过的淡入时长，避免每帧重复放置。

AA75AD..AA7690 检查队伍 +10..+1C 和 570FE0。当前取战斗控制角色，找不到时用本机角色。多人时原版的具体席位条件尚未完全确认。AA76D9 取横向瓦片数乘 224。角色 X、Y 均负时从地图中央、Y 270 开始，以 10 为步长在 300 范围内找可站点。朝向 +CC 为 1 时 X 加 80，否则减 80，再限于 200 至地图宽减 200。

AA7805 遍历 22h 域。靠近右边 300 范围时向左 100，靠近左边 300 范围时向右 100。其余位置按 +B8 先左后右判断，均不可用时 Y 加 10。+8C 设置 Z 为零。项目复用地图站位检查，碰撞足迹未完整还原。AA77A6 的 BB9Ah 被动对象及 AA78B3 对 1000 额外检查的 +224 与 4A28D0 条件仍未接入。

## 菜单和物品店

`registered_npc_command_order` 遍历 npc.lst，按六个职业分别构建菜单。测试对 51 个有普通菜单的登记号各构造三组条件，检查 918 次布局中 20 类命令的相对次序及实际按钮坐标。任务、势力、公会基地和副职业条件由测试注入，只验证排列。编号 16 缺脚本，独立窗口和没有普通命令的登记项见[操作范围](npc-coverage.md)。

- 4A4503、4A451F 调用 A70EB0。NPC 分支按已登记的命令数计算按钮位置，纵坐标为标题顶边加上 21 ×（已有命令数 + 1）。A71018、A7108E、A71160、A71256、A712CA、A7133E 依次定位对话、物品店、学习技能、任务、恢复虚弱、商城。未满足条件的命令不占行。
- A713DA..A72232 中已接入的后续入口依次为公会、强化、增幅、公会基地创建或删除、分解、装扮转换、生产、势力申请及势力战、乘船、分解机修理、分解机升级、放弃副职业。显示顺序由命令登记顺序决定，与按钮创建顺序及脚本角色项顺序无关。
- A7223A..A7226E 取 NPC 数据 +80h 的问候语，A7429D..A742B8 跳过空命令表。A7437F..A74391 显示并定位菜单后，A743AE 压入 EBECA8 的 `COMMAND_SHOW`，A743B9 调用 4498C0。客户端与玩家菜单共用 `party-audio.json` 的 `sounds/ui/commandshow.wav`。每次弹出只播放一次，重绘、头顶直达任务和教学直达学习窗口不触发此音效。按钮沿用 `COMMAND_SELECT`。

- 放弃副职业由 NPC 的 `[job change]` 声明。A7214A..A721CF 检查角色 20h，并将其参数与玩家 +228h 的副职业比较。A72205..A72232 定位并显示 +158h 按钮，登记命令 3Fh。A70D8A..A70DBB 调用 5847C0，使用 +180h 的 Popup02.img，普通、悬停、按下、禁用依次为 145、146、147、145，均为 100×21。144 是独立的 214×29 礼物横幅。当前登记表中使用此按钮的是莎兰（附魔师）、罗莉安（炼金术师）、诺顿（分解师）和艾丽丝（控偶师）。`registered_npc_windows` 检查菜单各按钮的帧尺寸，`test_sharan_giveup_button` 离屏核对三态像素和确认框。

- A71043 查角色 0，A711D1、A711E6 检查发言条件。A6FFF8 和 A7003A 分别用 Popup.img 的 47..49 和 44..46。A6FB66 行高为 21，A6F00E 处理菜单外点击。普通对白沿用 A10F58、A11380 的发言方解析和 107 号窗口，当前按等级筛选无附加条件的台词。台词抽取顺序、任务和好感度条件尚未还原。
- 97C20F..97C22C 查店主与类型，97A7A0 按类型启用修理。常驻 7 号 CNRDItemShopWindow 在 97BA0A 建 19×20 单元并移至 (78,153)。97AA51、97B01C 从 (3,19) 起按 30 像素网格画 7×7 个位置，97BB8B 安装滚动条。商品按原下标保留 -1 空格。97BC50、97BD54、97BE5B、97BF61 取 21070..21073 号文字，后两项相对 X 为 114、171，Y 为窗口高减 23。当前接入商品查看、买卖和修理。凯丽和克伦特另有[强化与增幅](upgrade.md)入口。赠礼采用下文的关系表和回礼流程。转职、任务和其余专有服务仍有缺口。
- 97ADF3 进入模式 6，A6BDC1 取 Base 第 9 帧。97AE2C 选择全修。9521C0..95234D 检查装备和余额，9A9AF4、9A9B19 取 1104、1105 号文字，9A9B82 定位 37 号确认窗，9A9625、9A963C 创建按钮。97AB63 关闭店铺。在菜单或确认窗打开时下层不接受点击。店铺与物品栏同时打开，关闭后恢复 EPLP 操作。

## 马琳·基希卡与摩伽陀

| 本机 Citris60-Server 文件 | SHA-256 |
| --- | --- |
| Rules/World/QuestRules.cs | E2A8EF5B7DE89A46D382F61A03829318B8B1B4B4E95EE0BEA3A1D66039833649 |
| Proto/Core/RequestPackets.cs | 83EEA2EC8562DCA4A6EFB1D6C53B16C954C2DB2DBDC07CBB841288898EBCC3EF |
| Handlers/Core/CharacterHandlers.cs | 9043C7CAC26E3CCE2DCBFE2516CCD949729F98E5E2037964D0AF0E5E3047F3A7 |
| Data/Character/CharacterStore.Quests.cs | 3CC571090240AC06D8A5A353DF34312D438C95BEF9BE7E7468EABC0E62E863B7 |
| Handlers/Core/TownAndTutorialHandlers.cs | EF3273874C89F79A596826565946B17B96963608F191BA79820D762A8A14CCD1 |

- 55BBF1 读取 [quest mapping table]。选角同步见 4115A7..411611，55B700、55B830 用每块 64 字节、每字节从低位到高位的 512 位标记。频道按 QuestRules.CompletionGroupBases 经非连续分组映射生成块，按组序号升序发送。任务 4414 映射到 3560，属于第 6 组的第 488 位。完成记录取自 character_completed_quests，尚未实现该任务链的领取与提交。
- 8FA903 将 [move town] 设为角色 8。A71E48..A71EB0 取控件 +118h 和命令 2Fh。A6FC1C..A6FC2B 读第二组菜单图片，A7040C..A70432 使用 112..115 帧。A6E56C 的分支 A6E6AB 调 4817C0 查询 113Eh，未完成时显示 19055。通过后 A6E6DB 取目标城镇，B1F220..B1F27D 用 19054 打开 142 号窗。项目复用现有确认框布局。
- B1E680..B1E740 确认后发 38，方向 5。根特市场的 56 指向城镇 3、区域 6、位置 (272,272)，西海岸的 60 指向城镇 6、区域 0、位置 (390,270)。本项目在现有 SET_USER_AREA 上复核当前地图中的角色、任务与落点，成功后沿用 USER_AREA、AREA_USERS 通知。组队切换和特殊频道限制未单独验收。

## 导师技能学习

本机参考服的另外三份依据如下。

| 文件 | SHA-256 |
| --- | --- |
| Rules/World/CharacterGrowthAndSkills.cs | 5658BEC232D2CFAA38E8A09D59CD97408ADA0313B06F66E69615E556DF248412 |
| Handlers/Items/SkillHandlers.cs | 1C95E8935230CDFC3835C1961709DBF9D63EABE50060CED6C78FBD921D506D39 |
| Proto/Core/CitrisCompat.cs | 72FB2C65DFCB1940FC649F17DF28E7D6289A3B16E3D42A6539E77812E0472EE3 |

- A7007C 使用 Popup 128..130。8FACD5 的分职业表见[指针](../resources/game-cursor.md)。项目向本职业及 [common] 中的普通技能提供学习入口。A710CB 至 A710E4 检查 27 号 NPC 的任务 355 完成位，未完成时不显示技能入口。955AE4 → 95AD30 → 98ADF0 在接口管理器 +80h 登记窗口。98AF22、98AF2A 取 SkillShop.img 和文字 21062，98AF5F、98AF61、98AF75、98AF77 设 19×22 格及位置 (78,106)。989EA0 与 98A20E..98A74A 从相对 Y 46 起，以 43 为行距，显示 5 行。98A215、98A24F 取 WindowCommon 26、27，98A4CB 经 561AB0 绘图标，98A594..98A59A 在 (37,19) 取 SkillShop 第 0 帧并显示 SP 消耗。98A6C2 在 (76,19) 取第 1 帧并提示未达到的等级。98A6FE 调用 561660 查前置技能，条件不满足才在 (142,19) 取第 2 帧。当前等级以文字显示，未复现图标上的数字叠加。
- 98A7F5 与 5621C6 共同调用 562000。98AA15 失败分支分别取 1250、770、13060。98A9FD 显示 32 号确认，9B21FF → 5621B0 → 5621EC..562211 发 31，单字节技能编号。参考端 CitrisCompat 在命令前插树号 0，响应删除该树号。415BA9..415BCD 读取剩余 SP u16 和槽位、技能、等级各 u8，415C94..415CD6 经 56AC90 和 5612A0 处理技能，415CE9 后刷新。
- 共用 SkillDataTables 的 [required level]、[required level range]、[growtype maximum level]、[second growtype maximum level]、[purchase cost]、[growtype fitness]、[pre required skill]。新主动技能优先分配 0..5，面板槽按 [skill class] 分配。扣 SP、写技能等级和首次分配槽号同一事务完成。成功后用原有 install_skill_info 重建技能与装备加成。列表目前按声明顺序显示，职业分组筛选、技能学习提示全页、公会技能与双树未接入。学习与预览共用[达人之契约](contracts.md)的等级修正。阿尔伯特的任务、名单、职业筛选及价格见[偷学和施放](swordman.md#偷学和施放)。

## 买卖、分解与生产

本节另用本机 Citris60-Server/src/Citris60.Server 的以下文件。

| 文件 | SHA-256 |
| --- | --- |
| Handlers/Items/CommerceHandlers.cs | 6A01039065C5B6DC1B42BF3488B068E2864E0E00C171F353F7D9D8CC700AB660 |
| Pvf/PvfScriptHelpers.cs | 4CD6A43DC16A71FB68499F3C067567D86833836C4B2A6CE57F8C16CD74ACAE45 |
| Handlers/Items/CompoundHandlers.cs | A373897EAAB1369543277D6E26492104E6FB45636575CE1E331956F0657149B4 |

- 97AD89、97ADBE、97AE5F 经 94E0D0 分别设置模式 5、4、7。A6BE0D、A6BE16、A6BE25 决定 Base 末帧为 67、71、117，A6BF62 在按下时固定末帧，松开时每百毫秒取 EBE9B0 的偏移。选择商品时用店内格的物品编号，出售或分解时用背包的实际格。窗口世代改变或目标已变时不能提交旧确认。
- 9A7E4F..9A7F7D 使用 949..951，9A7BB5..9A7C04 发 21，三个 u32 为物品、件数、商店。410800..410818 通过 4202B8 和 41FFF0 分派，命令 21 的购买结果进入 413157。服务器校验 SHP、城镇或副本清场、金币、胜点、[need material]、分栏与期限。普通副本要求通关后交易。两塔允许在已载入的楼层向[本层物品店](tower-npc.md)出售，商店 1001 的商品表为空。未接入点券和势力战点数。9AA306..9AA34C 发 24，空间 u8、槽 u16、数量 u16。参考服务端另要求三者之和 u32。出售用 [value]，无此项取 [price]，先按 equipment/pricetable.tbl 的 [비율] 除千取整，再按剩余耐久比例截断。参考服 CommerceHandlers.cs 的 Handle_SELL_ITEM 同样取 u16 件数并校验来源和库存。
- 952040..952196 先检查能否出售。装备直接进入确认。堆叠物品的虚表 +34 返回数量，大于 1 才在 952160 打开 CNRDStackNumberSet 模式 3。A74F07..A74F7C 默认填满，项目按命令 24 的 u16 范围限制单笔数量。A7546D 跳过零件数，A757ED..A7580A 在需要确认时打开 35 号 CNRDItemSellConfirmWindow。购买确认对应 A75773 的 34 号。9AA091..9AA103 以单价乘件数，装备取 1110，堆叠物品即使只有一件也取 1111。项目在数量提交时复核店铺、槽位和物品编号，最终确认再次核价。
- 同版 `raw-exe/DNF.exe`（SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）在 952090、952175 将管理器 +19A0 是否为出售模式 5 记入 1160430，95218C 暂时清零模式。多件时 952127..952160 经 A74BA0 将标记保存在数量窗 +3C，A757ED..A7580A 转入确认窗时再写 1160430。9AA380 确认调用 9AA1E0 后，9AA3B2..9AA3C3 按标记调用 94E0D0(5)，无需等待频道回复。取消和普通拖入不恢复出售模式，952052..95206A 拒绝不可出售物品时没有清零。项目只对原店铺仍有效的确认恢复此模式。`tests/test_npc.py` 的 NativeShopRules 替换发包、关闭回调并传递数量窗字段，分别执行装备、单件和多件分支。NpcSession 用客户端回放验证连续出售。
- 命令 24 进入 413B53，失败跳往 413CFC。成功在 413BEB 写余额，413BEF..413C04 取背包第零格虚表 +40 交给 4498C0。48AD2C..48AD88 以金额 0 调用 47CFB0 创建该格，47D066..47D091 选 GOLD_DROP1。D20DDC 的 +30 指向 484310，更新数量时保留 +6C 的声音，+40 指向 48BF00 读取它。声音与[地面金币](../resources/dungeon-loot.md)共用资源。tests/test_npc.py 覆盖两种入口、数量与确认取消、部分出售、装备出售和余额溢出拒绝。离屏验证检查播放命令，未对比原进程的扬声器输出。
- A702D0 使用 Popup 204..206。NPC 的 `[disjoint item]` 进入 A6EA50..A6EA61，调用 97DF60(1) 和 953440(11,0)。97DFCF 启用 +1CC 的分解按钮，97F0F0..97F13F 清光标并打开装备页。97F156..97F194 按 NPC 编号取标题，诺顿 13 用 40015，梅尔文·里克特 59 用 21165。97ED3C..97EE33 设置 40017、40003 两个按钮和窗口位置 (78,219)。
- 97EA6C 表的第 1 项经 97EA20 调 97C730。ItemToolWindow.img 第 0 帧在 (2,35)，40018 在 (3,18)。97E9A7..97E9B7 将绘制原点减 (31,90)，97C7E2..97C94D 依次绘制 DisjointShopWindow.img 的右壳 20、左壳 17、齿轮 34、面板 30、工作层 31 和光效 15。97E9E7..97EA04 空闲每 300 毫秒、工作每 100 毫秒更新帧序号。齿轮、工作层和工作中的外壳加序号模 3，光效加最低位。与玩家分解商店共用时钟计算和加色层，后者另有费用、等级和耐久。
- 97EE63 点装备分解才切换光标 7。拖放经 97DCD8..97DDCC 检查空间、槽位和物品编号，97DDF8 表的模式 1 落到 952350。952413..952438 保存是否从光标 7 进入，清空操作并打开 38 号 CNRDItemDisjointConfirmWindow。9A8F04..9A90AF 绘制装备、960 及 19×8 格窗口，指针减 (74,89) 后限于屏内。9A8E30..9A8EC3 复核机器和槽位，97EFE0 → 97F09D 播放 DISSOLVE_WORK，再由 97DEF0 置状态 1 并重启计时器。97E186..97E1DF 严格超过 2000 毫秒后复查原物品，调用 489440，发送成功进状态 2。489493..4894CE 发 28，槽 u16、空间 u8。
- 414CCD..414E83 读原槽和空间，414D30 打开 39 号 CNRDItemDisjointResultWindow。每项为槽 u16、物品编号和数量各 u32。9BEB10..9BED9C 使用 963、DISSOLVE_ITEM 和同编号合并，9BE790..9BEADD 按 19×15 格显示三行，行距 39。414EE9..414F33 错误 17、23、22、19、4 分别对应 760..764。项目频道沿用 `production.rs` 和 `Store::deliver` 写入交付后的各堆数量，客户端在应用 14 前扣除旧堆，结果窗仅展示增量。普通分解与强化失败共用无色晶体与稀有度奖池，普通分解没有强化额外奖励。
- 484CA1..484CC2 加载 etc/disjoint.etc，8AB0CF..8AB11F 将 [skill info] 首项写入 +F0，转存 FC71AC。本版为 179，六职业技能表均指向各自的 DisjointItem.skl。95239A..952413 调 5612A0 查本机技能，+31C 为生效等级。零级提示 410，装备 +1C 的 [grade] 超过技能等级十倍提示 411，装备字段来源见[装备数值](equipment-stats.md)。鬼剑士与格斗家的 CHR 初始 [skill] 已有 179 等级 7。428BF1..428C04 在接收技能时对该编号另传 7，本次未改技能同步或写入角色等级。
- 以上地址来自本页指定哈希的静态反汇编。离屏用例 `tests/test_upgrade.py` 的 `test_norton_disjoint` 和 `test_norton_full` 走诺顿入口，不覆盖另一位 NPC 的实机画面或原进程逐帧对照。
- **项目扩展：NPC 批量分解和高价值装备确认**。本版已证实的 28 每次只传一个槽位和空间。批量选择、清单与追加确认按项目要求在客户端实现，玩家分解商店的定价、费用和耐久流程保持原样。普通拖放与操作 7 仍能单件分解。点击「选择物品」(19161) 后按背包空间、槽位和实例记录选择，再点同一格取消，右键或「取消」退出多选。勾选复用[任务奖励的选中层](../resources/quest.md)，同一套函数按 986914..986971 依次画 ItemSelect.img 的 0、1 帧，图标原有命中区域不变。
- 「装备分解」(40017) 打开 38 号确认窗，多件清单按勾选顺序每页三行。无论单件还是多件，EQU 的 `[rarity]` 为 3、4 时逐件追加确认，使用原编号 60096、60097 的神器、史诗名称、235 末行的不可复原警告和 960 的问题。取消任一层都不发包，保留多选清单，重新提交从第一层开始。以 27021「(旧) 紫薇星剑」和 27098「无影剑 - 艾雷诺」验证两个分支。
- 全部确认后播放一次工作动画，超过 2000 毫秒才发首件。每笔 28 应答先按旧库存计算本次增量，应用 14 后再复查剩余装备和锁定状态、提交下一件。每件独立结算，遇错停止，已完成的交付保留并汇总显示在 39 号窗。用例 `test_norton_batch` 验证同编号不同槽、勾选、滚动、取消、重试与合堆，`test_norton_batch_full` 验证中途满栏后首件成功、第二件回滚、第三件未提交。
- A70360 的 Popup 207..209 对应生产。角色 [product item] 指向 SHP，罗杰为 29 → 20。9BB28C、9BB419 取技能与材料标题。9BB7EA 和 9BB935 经 9BAF70 校验，9BB819 检查来源，9BB8CA 用 486370 查询背包。9BB834..9BB8AC 发 27，u32 来源、u8 模式、u16 数量及尾字节。模式 0 消耗指定槽图纸，模式 1 仅接受 NPC 生产表列出的编号。9BB971 打开 188 号窗口。4148B7..41499B 处理消耗表，414A18..414BF1 处理产物槽、编号、数量和选项。项目补发库存通知 14，按槽合并同一事务内的删除和再发放。UI 每次确认一件，未实现 Shift 数量窗、原生产进度和多页结果演出。当前生产只交付主背包产物，材料仅支持堆叠类。买卖确认复用已有通用确认框布局。
- 罗杰的 ItemProduct1.shp 列出配方 5062。stackable/recipe/rcp_leather_3.stk 每次消耗破旧的皮革 3028 一份、金币 200，产出普通皮革 3139 一份。频道按扣料后的库存调用 `Store::deliver`，可以补入同种堆叠或复用刚腾出的槽。材料栏 73..104 已满且无处补堆时，剩余原料仍占槽，交付失败，事务回滚。
- 9BB7F5..9BB800 和 9BB935..9BB94B 在可制作次数不足时取 929。参考服 `CompoundHandlers.cs` 将 `StoreItemResult.Full` 编为 4。原 EXE 的普通合成失败分支 414C52..414C95 没有直接映射 4 和 10，项目按中文词条含义分别显示 758（无法存放合成物品）和 750（所持金额不足）。副职业制作按 41BE0F..41BE1A 将 4 映射到 44077。`tests/test_upgrade.py` 的 `test_roger_window` 和 `test_roger_material_capacity` 分别检查窗口与频道事务。
- 克伦特 26 → 商店 35 销售 5092..5100，设计图产出 1183..1191。详见[强化、增幅和异界气息](upgrade.md)。[itemshop] 在 45 出现，项目仅在 SHP 中的 [NPC] 回指时识别该写法，原加载器是否同样识别该拼写未证实。常规 [item shop] 允许多个 NPC 共用同一商店。5 的 [recover stamina] 复用现有虚弱恢复入口。
- 数据覆盖为 npc.lst 的 65 个登记号，其中 16 对应的 board_pub.npc 缺失。按 [role] 分类，物品店还包含共享 21 的 31、34、35，教程 63 共享 2 的 15，势力战 96、98 使用 39、38。13、59 可分解，17 可强化，26 可增幅，22 走金库。无角色段的脚本只尝试对话。37、55 可乐自动售货机、90..98 的活动与势力战功能、18 的公会和 2、63 的商城与安全服务没有完整交互。登记和显示不代表每个服务可用。

## 报价、确认与频道事务

9A9870 遍历空间 3 的 0..22 与空间 0 的 3..8，普通背包只参与指定槽位的单件修理。虚表 +100h → 45A600 → 459C30。基价乘品级加五的和，再做整数除十。结果乘 D1F810 的单精度 0.1，除以耐久上限，乘损失耐久和强化倍率。每件截断后再累加。45A689 在强化等级小于 100 时查 108DDD4，8B5DB2 读取 etc/upgrade.etc 的 [repair cost rate by upgrade level]。

9A96E0..9A9772 发送命令 25，正文为 u8 空间、u16 小端槽位，全修发送 00 FF FF。频道按已选角色、持有的租约与频道库存重新计算。事务中校验原槽位、物品编号、耐久、强化等级、期限与金币，失败回滚。成功正文为 01、剩余金币 u32 和原目标，失败为 00 和错误码。41450B..4146A9 成功后恢复耐久并播放 ITEM_REPAIR，+110h 对应 45E330。客户端在回包后同步库存和穿戴信息，损坏装备恢复时重算属性。无额外扣款或修理同伴包。

与参考服务端存在两处差异。参考实现对缺失的 [repair price] 与显式 -1 的处理不一致，项目取 [repair price]、[value]、[price] 中首个非负值。27000 缺少修理价，测试采用其 [value] 560。这一缺省策略尚未由原版装载全过程证实。参考库对 additional 等于 1 有检查，项目 EQU 的 additional 存放品质种子，修理原样保留。

## 构建与回归

先准备游戏 UI、金库与物品召唤的清单，再执行下列命令。重封工具只读取本地 Citris-60，复用已有 IMG 和字符串表。R_NPC_Marlene_TALK、R_NPC_Marlene_FAREWELL 未在本版音频登记中找到，不替换成其他人物的语音。

```powershell
python tools/npc_resources.py
cargo build -p dnf-tools -p dnf-client -p dnf-server
cargo test -p dnf-pvf --lib -- npc_scripts quest_completion_table
cargo test -p dnf-client registered_npc_windows
cargo test -p dnf-game --lib repair_arithmetic
$env:PYTHONPATH = "tools;tests"
python -m unittest -v test_npc test_upgrade test_dungeon_result
```

归档批量测试覆盖 npc/ 的 75 个 NPC 和 itemshop/ 的 42 个 SHP。登记项测试逐帧解码 64 个 NPC 的动画，并以 1 级鬼剑士加载 51 个菜单，检查其商品图标。金库走单独窗口。离屏回归以临时角色实际通关洛兰，点开德利拉，确认修复快速栏短剑，核对 SQLite 中品质、耐久和金币，关店后返回城镇。该用例不验证多人落点或其他地图的特殊条件。

## 赠送礼物和好感度

同版 EXE 与脚本摘要见上文。以下文件位于本机 Citris60-Server/src/Citris60.Server。

| 文件 | SHA-256 |
| --- | --- |
| Handlers/Core/FreeCoinAndNpcGiftHandlers.cs | 599A7A0526EEE00B4E3EEC10FC909DCD027DCAFAEFC481879BDE4DF987B4988B |
| Rules/World/SocialAndGuildRules.cs | A35FD5D2A26CF453D364BEF92A66BA609D0205B08C529E61B7D1434C98FF83B8 |
| Data/Social/CharacterStore.NpcFavor.cs | B591923443A67B1BC2A83FD852007B96D226558702AA57692CEDFFB91AFFEDA8 |
| Handlers/Items/VendingHandlers.cs | D387E0B502601CF4EFF298A0C0EEEAA95664D69E1722584346CE44BEA8A4C789 |

- 8FA2EA、8FA3BD、8FA491、8FA4C5 对应 npc/common.dat。8FB323、8FB372、8FB3C7、8FB60D、8FB6A6、8FB786、8FBA65 读单个 NPC 的好感度、心情、偏好和回礼。公共表登记 38 个 NPC，等级门槛 20，前置任务 0。好感度四档上界分别为 1000、2000、3000、3200。同一角色最多三个 NPC 超过 3000。附加的中断对话天数规则只保留脚本声明，未结算离线衰减。
- A14545、A14618 对话按钮使用 44004、44005。952AE8、952B32 进入 41 号确认框，9A9278 单件和多件分别用 44008、44009。9A94E1 至 9A9558 发 236，正文为 NPC 编号 u16、空间 u8、槽位 u16、物品编号和数量各 u32。频道在城镇租约内核对可堆叠物、任务栏、锁、期限、模板、数量和等级，在同一事务提交回礼与好感度。超出每日次数时不扣物，未达到偏好起送量仍会扣物。回礼按赠送前的等级、心情和变化抽取，达到好感度上限后仍按实际偏好确定方向。
- 414268、4142A1 选取例外对白或常规对白并重开 107。A12D7C 至 A12DDB 比较好感等级减一、逆序心情、增加或不变或减少。A16F00 至 A16F3E 按本档上下限计算进度，A0E4CB 至 A0E52E 按 55 像素裁剪 npc_favor_gauge.img 第三帧。通知 208 为 u16 行数和重复的 u16 编号、u16 好感度。209 的值为 u8 心情。当前项目在开放等级后同步，城镇命令处理后检查变化。没有接入单独的回礼展示弹窗及全部表情动画。
- 同版参考端 FreeCoinAndNpcGiftHandlers.cs 第 108 至 203、243 至 460 行及 SocialAndGuildRules.cs 第 460 至 764 行。命令采用本版编号，额外通过 14 同步实际发生变化的库存。测试使用临时频道和原脚本林纳斯，覆盖偏好跨级失效、满次、跨日、心情轮转和重登。

## 黑钻售货机

- 常驻 19 的构造入口为 955EBF、95EC65。96B703 载入 VendingMachine.img，96B71C 和 96B72A 设置 19 × 20 格和 21380 号标题。96B772、96B79F 分别用 21382、21383。96C05A 画背景，96B8C4 设可见范围，96BCCF 画选择框。96B416 检查背包余量，96DD94 开启 100 号确认框。当前滚动按图标步进，帧间隔与原程序的运动曲线尚未逐帧校准。
- 96D063 至 96D0AF 发 229，NPC 角色参数加一得到机器号，组号为 1，槽位 u16。VendingHandlers.cs 读取十字节或补零到十六字节，按 VM 权重抽取一行。本版只有 etc/pcroom.vm，80 号 NPC 位于 HendonMyre/Hendon.map。保留零号金币和一号复活币的货币路径，物品通过库存分栏及到期时间校验。回包的内嵌物品列表在客户端交由共用库存模块更新。停止不再抽签。公告标志保留未广播，契约奖品 30、43 在 229 应答后通过通知 66 更新账号期限。37、55 的角色是另一类可乐售货机，不能复用 80 的奖池。
- 用 python -m unittest -v test_npc_favor 及 cargo test -p dnf-pvf -- npc_favor_rules vending_ranges 验证。新增素材由 tools/npc_resources.py 对 sprite_interface.NPK 中两项 IMG 单独重封，测试逐项比对来源字节。

## 邮箱与附件

沿用页首 raw-exe/DNF.exe。992A0F 的 21 号窗口负责收发，9FA8C8 至 9FA8EC 的 22 号窗口显示正文，确认窗口编号 115。9FBEF3 至 9FBFCB、9FF8D2 写单封邮件命令 97。9F9E79、9FB599 提取附件 98，9FEB8F 开箱 99，9FA39D、9FA445、9FC1D7 修改信件状态 144。通知 97 在 433EBE 读取，附件编号后直接跟发件人长度，只有信件段在编号后附加一个 u32。此差异也见 CitrisCompat.cs 第 1294 行。未证实本版支持较新参考端的多附件命令。

| 本机 Citris60-Server 源文件 | SHA-256 |
| --- | --- |
| ServerSession.Mail.cs | D60ED10AEEA26E27896213FD583A078B08C1934B2F32E489B15A8B92ECC16761 |
| CharacterStore.Mail.cs | 7D411A39B41B61EF7D2191957A617803314D2DB15ACE8DD9B05F2CF7A702CD28 |
| ItemAndEconomyPackets.cs | C3E1416601917A4FC6EB83B75344AD0E581097666B6007E028A2F84C461D75B5 |
| RequestPackets.cs | 83EEA2EC8562DCA4A6EFB1D6C53B16C954C2DB2DBDC07CBB841288898EBCC3EF |
| CitrisCompat.cs | 72FB2C65DFCB1940FC649F17DF28E7D6289A3B16E3D42A6539E77812E0472EE3 |

ServerSession.Mail.cs 第 144 至 239 行按会话分页，每次 20 封，先通知再回复。CharacterStore.Mail.cs 第 285 至 295、847 至 870 行给出 15 天期限以及有未领附件时禁止保存或删除的条件。ItemAndEconomyPackets.cs 第 286 至 384 行给出正文与附件分段。RequestPackets.cs 第 389 行的物品邮费与本版 EXE 有差异，见下文。UpgradeHandlers.cs 第 398 至 432 行在背包满时改寄整批损毁结晶。CharacterStore.Mail.cs 第 58 至 81 行将未能入包的翻牌奖励转寄。以上服务端规则来自本地参考实现，客户端 EXE 无法独立证实。

9FFA58 至 9FFAA9 虽取得 MailWindow2.img 的第 0 帧，同时用 21114 设置窗口名。9FFAB0 至 9FFAD4 设置 19 × 20 格、(78,153) 及样式 5。9FFB52 至 9FFC2A 在 (2,17) 以 70 为步长，用 WindowCommon.img 86 至 89 和 21110 至 21112 设置三个原生页签。9FCB8E 在第一页签的 (-4,18) 画 NewWindowUI/MailWindow.img 第 2 帧，9FD109 在寄信页的 (-1,63) 画第 0 帧，9FA4FC 在阅读窗的 (-1,4) 画第 1 帧。9FEC1F、9FEC72 使用公共编辑皮肤 63 至 65。9FEF3E、9FF004 设置 21113 和 21401 两个按钮。9FFD50 至 9FFE1D 的十行属于寄信页候选人下拉框，9FC98D 取 +D8 的第二项，9FCAA6 从该页 +80 读人名。

9FF09D 至 9FF0E0 在收件人编辑框右侧放 WindowCommon.img 第 59 至 62 帧。9FFE8C 在 (53,59) 放置 +104 的首项，9FCA58 读取 6586。9FFD50 在 (53,75) 开始放最近联系人，均使用 MailWindow2.img 第 27、28 帧。9FEA36 至 9FEADE 检查公会等级 1 或 2，权限不足提示 6585。项目共用可编辑 BasicComboBox 和原图行按钮。[公会邮件](guild-server.md#公会邮件)沿用命令 97，收件人写 g，尾字段写本人公会编号。9FF9BD 经 9FD830、9FD750、B2C5A0 取账号配置第 22 项，01076C48 指向 ECC4B8 的 LATEST SEND TO NAME。9FE0A0 至 9FE261 去重并经 B2DD30 写回。每行 32 个 UTF-16 码元，共 640 字节，复用 DNF.cfg 原有校验。

9FEE35 至 9FEEBB 创建宽 207 的多行正文区，起点为窗口坐标加 (8,70)，七行，行间距 3。9FEEC3 写入 23016，9FB160 处理首次点击。9FBCF1 和 9FF771、9FF957 经 BB52C0 读取同一份正文，未编辑时保留默认内容。9FBD1E、9FBD5D 用 B71110 的字节长度和 255 在 (170,174) 显示计数。构造参数另有 0xFE，编辑区以显示上限为准，GBK 按完整字符截断。未用原版实测边界输入。

9FB080 定位附件，9FB260 检查 32 × 32 的落点。9FF5EE 至 9FF635 检查拖动状态，9FF290 处理来源和可交易条件，A74BA0 模式 6 选数量，9FF180 放入，9FE590 取回。9FC480 使用物品说明上下文 13，9CE7FD 与 9CE828 取 2055，9FB359 取帮助 5494。9FB0B7 设置基础邮费 100，9FC294 至 9FC2EC 按金币数的 5% 收费，最多 10000，带物品另加 900。项目两端按此计费，与所附官方截图中零金币附件的 1000 一致。参考端 RequestPackets.cs 第 392 行另加 1000。

通知 99 MAILBOX_UNLOADED 在 4385C4 分派至 4342E7，由 BC8250 读取有符号短整数。正数经 A5BD20 输出系统类 31、ABGR 0xff4e78ff 的 2065。9FAF80、423170 更新状态，A50A70 至 A50B9D 读取未加载数和 9FB6D0 的列表长度，A4F566 排列城镇 HUD 提示。用户提供的原版画面可见 MainHUD.img 第 51 帧，位置 (271,411)。词条 21127 说明点击可开启邮箱，复用城镇邮箱的开箱请求。项目首次入城统计有效未读信与未领附件，在线投递随事务提交推送，开箱后按剩余页、未读和未领状态显示。服务端推送时机、已加载信件的完整过滤条件和图标动画尚未用原版联机验证。

以上寄信和提示路径的 REA 反编译记录为 ev_4bfae0b1f9106f073d4de42513ebeb4c663e4c5e3c567623af884ab1600a6cb8，另对照同一映像反汇编。

9FFC63、9FFCC9 分别构造收件和保管页，9FFCEC 将两者定位到 (0,46)。9FDBF1 读取 WindowCommon.img，9FDCCC 设置轨道高度 186，9FDD09 的滚动条横向偏移 219。9FDD50 至 9FDDB3 建五个邮件格，行距 43。9FD5E9 至 9FD62C 以滚动值加行号查找邮件，空行也保留。9FADCB 至 9FADDD 取 MailWindow2.img，格子宽 216 高 40。9FD5CB 转入 9FD350，以 WindowCommon.img 第 26 帧为行底，(5,5) 画第 57 帧。A00278 设置图标坐标 (6,6)，9FAE30 按物品指针画附件或第 29 帧信封，纯金币邮件保留信封，在第二行画第 15 帧和金额。9FCCA0 至 9FCE84 的普通发件人起点 (42,6)，第二行起点 (41,24)，宽 130，正文为空时显示物品名或金币。9FB760 至 9FBA6D 显示剩余时间或保存日期，日期以本地测试环境的东八区换算。9FB73D 叠加公共第 27 帧。9FBB10 至 9FBBF7 对悬停附件用上下文 12。9FC1D7 至 9FC226 标为已读并开启 22 号窗口。

44DDC5 至 44DDCF 把 Etc/GMList.etc 交给 8BAF60。8BB0C4 至 8BB0D2 仅消费 [first] 中的名字，8BB150 至 8BBB66 向十二个独立的大区列表追加名字。42389F 至 4238B2 保存 CHANNELINFO 的大区字节。9FC7D0 至 9FC8DD 查找发件人时，大区值减一，负值或超出十二组都取首组，9FFF50 比较名字。9FCD07 至 9FCD52 为匹配的名字画 MailWindow2.img 的第 31 帧，标识起点 (42,6)，文字起点 (108,9)。此标识只参与显示。

tests/reference_mail_exe.py 在固定哈希的私有映像中执行 9FDD50 至 9FDDB5、9FD350、9FAE30、9FB6F0，以及 9FB080、9FB260 和 9FEE51 至 9FEE94 的定位与命中指令。控件分配、绘图接口及文字等子调用由测试替代。tests/test_mail.py 用原指令产生的五组位置和帧号检查布局，另以客户端实际截图的同一区域检查指针进入、离开后的高亮变化。此验证未对原客户端的完整窗口做逐像素比对。

## 达芙妮的装扮转换

8F8210、8FAA3E 将 [convert avatar] 解为 17，A71A8E 查询此角色，A71AD0、A71AEF 将偏移 12Ch 的按钮加入菜单，动作 34h。A7031E 至 A7033A 对应 popup02.img 的 119、120、121。97151D 至 971539 选择装扮背包，952450 至 9524CA 检查类型并打开 155。489615 至 489651 发送 DISJOINT_AVATAR 215，槽位 u16 和物品编号 u32。415082、4150B6 从装扮栏移除，4150CF 打开 156，4150EF、415136 至 41514E 读取数量、目标槽、物品和数量，415201、415230 更新物品栏和窗口。8AB33F、8AB374、8AB41D 读取 disjoint.etc 中按职业和部位分组的转换表。

本地参考 AvatarCompoundHandlers.cs 第 171 至 307 行（SHA-256 9D31CC8D58BE1E1764CBD7A8B9EE968BDE867801BDA667F98C37AC3E837B0B1D）与 AvatarRules.cs 第 469 至 508 行（609BDB321DDC5955C79F1D969F9E94C48579CB3A9A2AFF6EC5D0F558B6BBA87B）按装扮品级、职业、部位和孔色选取礼包，奖励共用 [booster info] 抽取。使用永久装扮，材料栏不足则保留原装扮。服务器抽取与原运营服随机序列未比对。
