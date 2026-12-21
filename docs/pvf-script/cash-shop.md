# 赛丽亚与商城结算

## 来源

引用的文件均为本机 60Citris，地址为客户端虚拟地址。

| 文件 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a |
| Citris-60/Script.pvf | 5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230 |
| Citris-60/Citris.dll | 786ed3eabc78401218dc83d20aa408fcba632b549e56cd857df611e2e9e19023 |
| CashShopHandlers.cs | 1EE81352400EC5950555D5406D9CD9E560066BD792530696B81BD28CED0AFBA1 |
| CashShopAndPackageRules.cs | F4B3709E4D6B29F63024CEFCA107EBDEF7878DB26C4906858C0EE65F636083C5 |
| AvatarRules.cs | 609BDB321DDC5955C79F1D969F9E94C48579CB3A9A2AFF6EC5D0F558B6BBA87B |
| CharacterStore.Mail.cs | 7D411A39B41B61EF7D2191957A617803314D2DB15ACE8DD9B05F2CF7A702CD28 |
| CharacterStore.Inventory.cs | 0FA3BAEFD5FD119FA3D8DBFA51FB604132BF70FA0E724BE5F7346F0627ED73DE |
| AvatarCompoundHandlers.cs | 9D31CC8D58BE1E1764CBD7A8B9EE968BDE867801BDA667F98C37AC3E837B0B1D |

## 菜单和素材

8FA83E 取 [sera shop]，A712F1 经 4A4D40 检查角色 2，43FDE0 排除特殊频道，动作 27h。A6E81A 调 A93EA0。A94A1C 载入 NewCashShop.img，A94AE3 起调用 A89310、A8F670、A8C900、A8CE70、A8CFF0 和 A89540。A94E8D 的目录为 Etc/NewCashShop.etc。解析细节见 [NPC](npc.md)。

tools/npc_resources.py 的 cash_resources 分别重封 NewCashShop.img 和 CS_EventTag.img，CS_BuyWindow.img、CS_SetAvataEdit.img 复用已有资源。单独更新商城可在根目录设置 `$env:PYTHONPATH='tools'` 后执行 `python -c "from npc_resources import cash_resources,load_sources,ROOT; cash_resources(load_sources()['client'], ROOT/'dnf-client')"`。生成的资源和清单位于本机 dnf-client。

tools/cash_shop_language.py 校验 Citris.dll 版本。67108F54..67109080 从 67144910 读取 65 行，步长 24，简体中文指针在 +16。67109D3C 取资源 10/205/1033，复用 LZ5S 解压。671062A5..6710642E 按原始字节计算 FNV-1a，键后按两字节对齐，长度高位标识前缀。6710D0D0 先查完整键，6710D0EF..6710D1D0 再从 671442F0 的 24 个款式中分离后缀，匹配前缀。运行时使用生成的 native/cash-shop-zh.json。

## 商城和结算窗口

- A94A1B..A94A46 加载界面和角标，A94BEA 引用 EBF6E0 主分类坐标。A8F670..A8FBC6 使用 EBF630 的十个装扮部位、EBF680 的职业表和 23056..23059、23089 等分类字符串。翻页器位于 (311,126)。背景和槽位用 76、75，A94CB7..A94D5D 的整篮赠送和购买按钮用 26 和 30 起的四帧。
- A94EA3 调 A90F70..A90FE3，单独保留并移除复活币目录末项。A90190..A90444、A906E0..A90777 区分商品、优惠、宠物蛋和消耗品。A929C0..A92AAA 逆序列礼包。项目按 STK 的 [suitable job] 筛选，缺失时检查礼包中装扮的 EQU 职业限制，客户端和服务端共用 expand_package。男枪手样本的页数和首屏顺序与截图对照过，未逐条确认其他职业和全部筛选分支。
- A8FC7A、A8A3A4 引用 EBF5F0，商品两列从 x=12、205 开始，y=150，行距 80。A8FC38..A8FC70 和 A8A5D8..A8A5E6 对应 90..98 帧、横偏移 106、纵偏移 29 起每行 19。悬停后移入跨出卡片的菜单仍保留当前商品。A8B140..A8B8B2 排列名称、金额、说明、等级，A8B8F5..A8BA35 显示角标。A8D013..A8D2BB 的购物篮使用 WindowCommon 第 57 帧，从 (416,85) 按 30 像素间隔排列 35 格。A94DD1..A94E4A 对应充值和刷新图像。
- A85E96..A86039 用 23065、(76,58) 和 40×29 单元建立结算窗。A819E5、A81A3B 读取 23066、23093。A8489B..A84F15 使用 23071..23073、23068 和 23076 展示金额。A85382..A855C3 使用 23062..23064，按钮相对坐标为 (301,354)、(358,354)、(415,354)。保留下层商城，弹窗独占输入，Escape 逐层退出。装扮属性沿用 45F450 的文字来源，期限切换到对应货号。套装按每页四件选择属性，页码箭头允许先浏览，下一步检查选择是否齐全。
- 遮罩透明度和套装窗布局依据提供的 640×480 截图校对。套装首屏上一步的原版处理未确认，项目将该按钮返回商城。点券刷新和外部充值只展示入口。

## 装扮试穿和预设

- A91810..A91AC9 经 408E10、408FF0 取各职业独立的模型。A9266B 显示时从动作 0 开始。A950BC..A951AB 对手动和到时切换共用环绕与重新计时，每次更新至多切一段。A87B90..A87D19 从 (474,200) 绘制，取指针次序为 +8、+0、+4、+C。4B3DB9..4B40B0 及 907B6E、907B97、907CDF、907EF4 对应 [waiting motion]、[rest motion]、[move motion]、[back motion]。前三段各 2000 毫秒，移动动画速度 120%，末段 1000 毫秒。
- A87C7D 按职业号索引 EBF698，每项三个有符号整数。帧号和横偏移依次为 (8,-50)、(3,0)、(1,-35)、(12,-20)、(4,-35)、(2,0)，纵偏移均为零。4C9620、AD6F00、ADB2A0、ADAF80 对应跳帧和暂停。试穿使用外观图层，不启动战斗动作，不改变穿戴实例。
- A8C900 建立推荐、重置、保存和编号按钮，A896E0 绘制选择标记 104。A953F6..A9549A 分派点击。A93260..A934B5 循环本职业 [recommended avatar list]，A94760 重置，A93060 装载已保存位置，空位置仅选择。A91A8D、A8BCC1 切至其他职业时不允许保存。
- A88780..A8883D、A93F6E..A93FC1 的 1076BF0 键号 30..33 对应 AVATAR_CODY_1..4。B2C5A0、B2DD30、B2DB10 按角色段读写 DNF.cfg。40 字节含使用标记、3 字节对齐和 9 个小端装扮编号，空部位为 -1。末尾校验沿用 CNRDConfigFile。读取时按当前职业、部位及商品注册表核验。

## 角标、等级和衣柜

- A8B8BD..A8BA35 使用 CS_EventTag.img 的 0、1 或 2、3 帧。底帧常显，BA9E40 加法绘制上层，透明度按 |毫秒数 mod 2000 − 1000| × 255 / 1000 变化。A8F01E..A8F29E 的分类相位相反。A8AF60、A8EE20、A8BA35 和 A8F081 另有依赖限时销售状态的 1200 毫秒分支，未取得对应服务器下发样本，不能把该分支套到通常的 New 和 Event 上。
- A8B19A..A8B1F5 等级大于 1 才画 NewCashShop.img 的 102 帧，商品原点加 (9,59)。A894E6..A89521 经 483510、BB6900、BB6930 使用 EB5920 指向的 small_nonstroke.img，起帧参数 -1，位数 2。A85FAA..A86016 和 A84338..A843A2 的结算行使用 CashShopImg.img 第 10 帧，行原点加 (9,48)，起帧参数 28。两处的数字都由 BB6D10 对应的 NumberSet 在底图原点加 (17,2) 绘制。重封清单为 cash-shop-digit.json 和 cash-shop-level.json。
- A872DA..A87377 切换装扮、主背包消耗品、宠物和宠物消耗品。A6C310、A6C3F0 以 21 格为一页，EBF8F8 起点 (411,295)，步长 30。A875D7..A87684 用上下文 21 将实例交给 42 号说明窗，A95348..A9539B 试穿使用 6，真实穿戴使用 21。42 和 119 号窗共用背包的物品与套装计算，选择属性沿用 45F450。装扮套装标题取 Strings/equipment.txt 中与成员同组的 *_set_name。结算和消息模态层截断下层命中。

## 装扮取得和孔位

1. 8DDF6F 引用 E96304 的 [avatar type select]。8DDF85..8DDFA9 先留出第零项，8DDFBD..8DE0CD 逐行读取天数、金币、胜点、点券、孔数和各孔颜色，最多五孔。8CFD74 对 A、B、C、D、S 分别取 1、2、4、8、16，8E43B0 追加整行。A8B620..A8B64F 用 A8A750 找第 4 档后显示 23091。A865A3..A865EE 在第 3、4 档之间选择。客户端经 A82AC4、A891D7 发 67，服务端按货号重新检查期限、价格、选项和孔位。没有客户端自报孔位的字段。
2. 本版 EQU 逐行检查结果和[徽章](emblem.md)一致。7 天、30 天均无孔，永久行既有无孔也有 AA、BB、CC、DD、SCC。每个 EQU 最多一种非空永久方案。39000 的 120000 是 7 天无孔，120002 是 3080 点券永久 AA。48842 的 240824 是 6500 点券永久 CC。不能用同一个物品编号推断所有期限。
3. 参考服 AvatarRules.cs 的 ReadAvatarPurchase 在 262..325 排除非零孔数。CashShopHandlers.cs 创建物品时没有设置孔位，CharacterStore.Inventory.cs 归一化缺失字段为全零。ReadAvatarSocketPlan 在 AvatarCompoundHandlers.cs 第 386 行用于开孔道具。以上参考服逻辑无法解释用户提供的实机永久礼包双蓝孔截图，客户端指令也不能证明原服的所有发放策略。
4. 本项目对单买逐行取值。对没有单件货号的新永久礼包部件和普通新发放，采用该 EQU 唯一非空永久方案。没有方案或限时赠品保持无孔。该默认选择是依据截图和 PVF 的项目实现。男枪手 B 款 80001544 对应 10148566，九件依次 AA、AA、BB、CC、CC、DD、无孔、BB、DD，其中腰甲 104530963 的第 4 档为两个 D。旧实例无法区分原始无孔和遗漏发放，读取、移动、登录均不重建。
5. 每孔按小端 u16 颜色和 u32 徽章编号存储，新孔徽章编号为零。97 号附件、98 号提取、库存和通知 13、14 保留全部 30 字节及原始孔号。423320、9C1420、9CA2CF、9CE085 消费实际实例。后续 A2B040、A29CE0、A29F6C、214 校验与镶嵌以及穿戴时的 46B7D0 属性合并见[徽章](emblem.md)。无孔稀有装扮另有[镶孔生成器 7421](emblem.md#无孔装扮与镶孔生成器)，使用 219 命令开启实例孔位。

## 购买和赠送

- A82AC4、A891D7 经 B3CA20 发送 43h，B3CB00 写入字段。410800..410818、4202B8、41FFF0 分派到 4190CC，419107..419143 读取模式及五个整数。68 转 419779，在参考服务端只作按钮探测。通知 53 走 42368A → 430611..430666，子类 1 更新账号点券。
- CashShopAndPackageRules.cs 的 ReadCashPurchases 和 ReadCashGiftPurchases 读模式、赠送时的角色名、数量、每件支付方式、属性、期限和货号，再读装扮和礼包选择表。CashShopHandlers.cs 逐条校验，未知货号 21，背包满 4，金币不足 10，点券不足 11，自赠 7。普通装扮按期限索引查 EQU，不能接受客户端价格。复活币入主背包货币格 1，金库从当前容量核对前置档。库存、扩容、余额通知先于本件应答。
- AppendCashPackageGrant 对 [cera package] 递归展开。每组 [package data] 是编号与数量对。路径深度限制 16，展示奖励最多 100 项，循环、选项越界、残留附选均回滚。当前商城目录的 421 个礼包未找到 [package data selection] 实例，带选择和带期限段依据参考服务端读取，不能视为已验证的在售样本。
- 本项目在持有城镇角色租约时以每件商品为一个 SQLite 事务。校验限购、扣款、礼包发放或创建附件邮件一起提交。CharacterStore.Mail.cs 对应的商城邮件复用 character_mail，另用 cash_gifts 保留购买起算的期限。提取操作和已领取标志同一事务，不能重复发放。反馈按逐件应答移除购物篮成功行。

## 边界及验证

[三种契约](contracts.md)购买时生效，赠礼在提取时生效。技能风格固定券 195 要求遗忘之契约有效。未接入需要宠物实例的商品、角色服务、点券以外的装扮兑换券、复活倒计时购买、管理员绕过和额外抽奖。未识别的奖励拒绝交易，不按普通消耗品发放。没有在本版登记 STK 中找到 [avatar gift type] 的实际券。测试只向临时数据库写入点券。

8FA987 和 8FA9A8 读 [mouse register] 与 [security card make]，分别为 0Ch、0Dh。A7127F..A7214E 的常规菜单未见读取 0Ch。A71EB8..A71FE0 读取 0Dh 和账号 +770，切换 31h 或 32h、33h，7522..7526 涉及手机短信和安全卡认证。参考服务器中尚未找到可用的发卡服务，未产生模拟认证结果。

tests/test_cash_shop.py 通过临时 TLS 频道验证单买、混合购物篮、跨角色赠送领取、重复领取、余额不足、装扮过期时间、九件套入库及满包回滚。离屏回放从 NPC 2 点击进入四类标签，检查悬停、遮挡、试穿、选择期限后扣款、套装逐件属性和宠物蛋禁止购买。test_language 核对离线词条，tests/test_npc.py 的 test_entries 比较重打包条目和原包。

商城邮件同样经过 97 号信件列表。装扮即使没有徽章也写满 30 字节孔位。购买时和领取时共用 grant_deadline，采用脚本和实例规定的截止日期。到期后附件不再显示或可领，正文仍保留至原信件期限。test_avatar_gift 核验列表、过期拒领、另一件装扮的选择属性和截止时间。

## 复核步骤

在仓库根目录使用项目 Python 环境，将 PYTHONPATH 设为 tests 和 tools。先运行 `cargo build -p dnf-client -p dnf-server --bins`。需要重新生成资源时按上文执行 cash_resources。

- `python -m unittest test_cash_shop` 核对原指令和坐标表、等级图片参数、六职业动作、四套预设跨进程重读、角标反相、单买与礼包发放。test_wardrobe 通过 67 购买男枪手 B 款，重登后核对腰甲、空格、衣柜换页、试穿与结算遮挡，随后以 6500 点券买入永久上衣。test_socket_purchase 在重登后把 2050 镶到第二个孔，核对通知及库存。test_socket_gift 覆盖邮件提取。test_new_avatar_instances 覆盖普通取得的 AA、SCC 和旧无孔实例。
- `python -m unittest test_item_hover test_item_sets test_emblem test_item_claim` 核对通用说明窗、装备套装、徽章交易及自助领取。9C0DED..9C0E71 先以 470 减去套装窗高限制主窗纵坐标，再将套装窗放在主窗下移 10 像素处。
- `python -m unittest test_npc.NpcMaterials.test_entries test_npc.NpcSession.test_skill_contract` 核对原包与重封包的条目及技能窗商城入口。上述回放运行项目客户端与隔离频道，原版只核对本机指令、资源、脚本及用户截图。
