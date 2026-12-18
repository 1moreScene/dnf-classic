# 赛丽亚与商城结算

## 来源

引用的文件均为本机 60Citris，地址为客户端虚拟地址。

| 文件 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a |
| Citris-60/Script.pvf | 5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230 |
| CashShopHandlers.cs | 1EE81352400EC5950555D5406D9CD9E560066BD792530696B81BD28CED0AFBA1 |
| CashShopAndPackageRules.cs | F4B3709E4D6B29F63024CEFCA107EBDEF7878DB26C4906858C0EE65F636083C5 |
| AvatarRules.cs | 609BDB321DDC5955C79F1D969F9E94C48579CB3A9A2AFF6EC5D0F558B6BBA87B |
| CharacterStore.Mail.cs | 7D411A39B41B61EF7D2191957A617803314D2DB15ACE8DD9B05F2CF7A702CD28 |

## 菜单和素材

8FA83E 取 [sera shop]，A712F1 经 4A4D40 检查角色 2，43FDE0 排除特殊频道，动作 27h。A6E81A 调 A93EA0。A94A1C 载入 NewCashShop.img，A94AE3 起调用 A89310、A8F670、A8C900、A8CE70、A8CFF0 和 A89540。A94E8D 的目录为 Etc/NewCashShop.etc。解析细节见 [NPC](npc.md)。

tools/npc_resources.py 仅打包商城使用的一份 IMG。CS_BuyWindow.img 复用装扮包。背景和槽位用 76、75，A94CB7、A94CE9、A94D2E、A94D5D 的整篮赠送和购买按钮用 26 和 30 起的四帧。商品名优先使用 EQU 和 STK 的译名，按职业筛选装扮，选项用 45F450 的原装扮属性文字。点选属性可切换，点购物篮格可移除，Escape 逐层退出。当前实现按原图尺寸排版，尚未逐项确认全部坐标、试穿、推荐和排序。未接第三方充值入口。

## 购买和赠送

- A82AC4、A891D7 经 B3CA20 发送 43h，B3CB00 写入字段。410800..410818、4202B8、41FFF0 分派到 4190CC，419107..419143 读取模式及五个整数。68 转 419779，在参考服务端只作按钮探测。通知 53 走 42368A → 430611..430666，子类 1 更新账号点券。
- CashShopAndPackageRules.cs 的 ReadCashPurchases 和 ReadCashGiftPurchases 读模式、赠送时的角色名、数量、每件支付方式、属性、期限和货号，再读装扮和礼包选择表。CashShopHandlers.cs 逐条校验，未知货号 21，背包满 4，金币不足 10，点券不足 11，自赠 7。普通装扮按期限索引查 EQU，不能接受客户端价格。复活币入主背包货币格 1，金库从当前容量核对前置档。库存、扩容、余额通知先于本件应答。
- AppendCashPackageGrant 对 [cera package] 递归展开。每组 [package data] 是编号与数量对。路径深度限制 16，展示奖励最多 100 项，循环、选项越界、残留附选均回滚。当前商城目录的 421 个礼包未找到 [package data selection] 实例，带选择和带期限段依据参考服务端读取，不能视为已验证的在售样本。
- 本项目在持有城镇角色租约时以每件商品为一个 SQLite 事务。校验限购、扣款、礼包发放或创建附件邮件一起提交。CharacterStore.Mail.cs 对应的商城邮件复用 character_mail，另用 cash_gifts 保留购买起算的期限。提取操作和已领取标志同一事务，不能重复发放。反馈按逐件应答移除购物篮成功行。

## 边界及验证

未接入契约类权益、需要宠物实例的商品、角色服务、点券以外的装扮兑换券、复活倒计时购买、管理员绕过和额外抽奖。未识别的奖励拒绝交易，不按普通消耗品发放。没有在本版登记 STK 中找到 [avatar gift type] 的实际券。测试只向临时数据库写入点券。

8FA987 和 8FA9A8 读 [mouse register] 与 [security card make]，分别为 0Ch、0Dh。A7127F..A7214E 的常规菜单未见读取 0Ch。A71EB8..A71FE0 读取 0Dh 和账号 +770，切换 31h 或 32h、33h，7522..7526 涉及手机短信和安全卡认证。参考服务器中尚未找到可用的发卡服务，未产生模拟认证结果。

tests/test_cash_shop.py 通过临时 TLS 频道验证单买、混合购物篮、跨角色赠送领取、重复领取、余额不足、装扮过期时间、九件套入库及满包回滚。离屏回放从 NPC 2 点击进入四类标签、移除商品、取消赠送、结算并检查两项余额。tests/test_npc.py 的 test_entries 比较重打包条目和原包。

商城邮件同样经过 97 号信件列表。装扮即使没有徽章也写满 30 字节孔位。购买时和领取时共用 grant_deadline，采用脚本和实例规定的截止日期。到期后附件不再显示或可领，正文仍保留至原信件期限。test_avatar_gift 核验列表、过期拒领、另一件装扮的选择属性和截止时间。
