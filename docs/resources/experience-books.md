# 角色经验书、SP 技能书、属性石与 INCREASE_STATUS

## 范围

消耗栏的四本角色经验书都是 `[stackable type]` 为 `[etc] 1`、最低等级 1、全职业、堆叠上限 1000 的物品。路径以 `stackable/` 为根，正文摘要见[原始清单](../pvf-script/items/files.tsv)。STK 未声明经验量。下表按参考服 PermanentItemRules 的效果 1 与中英文名称、说明交叉核对。决斗经验、公会经验、SP 书和经验加成药不使用这份面值表。

| 编号 | STK | 角色经验 |
| ---: | --- | ---: |
| 1034 | book_exp1.stk | 100 |
| 1035 | book_exp2.stk | 1000 |
| 1036 | book_exp3.stk | 10000 |
| 1037 | book_exp4.stk | 100000 |

## SP 技能书与属性石

以下十种也从 59595B 的编号跳表进入 596BC7。1031 的原声明是 `[etc] 8`，其余九种是 `[etc] 1`。参数并非面值。下表按 Citris60-Server 的 Rules/Items/EquipmentAndConsumableRules.cs 第 462 行附近的 PermanentItemRules.Entries 列出。效果号用十进制，属性偏移为十六进制。

| 编号 | 名称 | 效果 | 命令 32 增量 | 存放字段 |
| ---: | --- | ---: | ---: | --- |
| 1031、1038 | SP+5技能书、SP+20技能书 | 0 | 5、20 | 技能树 SP、进度余额 |
| 1039 | 力量之石 | 4 | 50 | 08 |
| 1040 | 智慧之石 | 6 | 50 | 0C |
| 1041 | 体力之石 | 5 | 50 | 0A |
| 1042 | 精神之石 | 7 | 50 | 0E |
| 1043 | 生命之石 | 2 | 250 | HP 上限 00 |
| 1044 | 魔力之石 | 3 | 250 | MP 上限 04 |
| 1045 | 速度之石 | 8 | 10 | 移动速度 42 |
| 1046 | 抗性之石 | 9 | 10 | 四属性抗性 10、12、14、16 |

- 5AAD1F 的城镇分支、首堆选择、使用音及发包与经验书相同。两类 `[use wav]` 分别为 SP_UP_ITEM、ABILITY_UP_ITEM，从原 sounds_ui.npk 重封至 permanent_sounds_ui.npk。
- 415F2F 用类别 19 和词条 303h，415F73 播放 SP_GET。40FF20 取余额，加实际增量后交给 404710。此处只收到命令回复，不生成升级通知 37。
- 4162EB 经 +5E8 取得原紧凑记录。416330..41655E 修改上表字段，416550 循环四次。416628 的类别 31 使用 307h 至 30Eh 和增量除十后的数值。416640 经 +5E4、+5EC 重新安装与刷新。项目沿用 4DE3C0 对应的属性换算，再应用穿戴与现有效果，角色面板和战斗读取同一份属性。
- 参考服 Data/Inventory/CharacterStore.ItemLocksAndTimed.cs 第 367～456 行保存实际消耗次数，Handlers/Items/PermanentItemHandlers.cs 对这两类只发命令回复。项目同事务扣物品、登记角色、面值、效果和次数，溢出则回滚。每次组装 USERINFO1 都从 CHR 的等级属性叠加石头，避免重复应用。
- Data/Character/CharacterStore.Skills.cs 第 389 行及 Data/Inventory/CharacterStore.Premium.cs 第 556、807 行给出重置和恢复时的永久 SP 处理。转职和遗忘初始化保留累计书值。恢复时在快照余额及期间整级 SP 上仅追加快照之后的书值。角色升级的 SP 门槛不变。

## 历史用石与属性上限

参考服 `CharacterStore.Progression.cs` 的 `ApplyLevelGrowthLocked` 在越界时拒绝成长。本项目按确认的例外规则，允许已有高属性角色转职、觉醒和升级。每次生成 USERINFO1，从当前职业和等级的 CHR 基础值出发，按效果汇总 `character_permanent_items.amount × used_count`。力量、体力、智力、精神和四项抗性各自以有符号 16 位最大值 32767 封顶，HP、MP 上限沿用无符号 32 位，移动速度沿用 65535。只限制本次还原出的数值，保留完整消耗记录。以后职业或等级改变时仍从原始记录重算。新石头必须能完整生效，四抗中任一项无法容纳整次增长就拒绝，物品和记录均不变。SP 技能书和升级发点规则不变。

[回归样例](../../tests/test_quest_growth.py)中，34 级鬼剑士已使用 632 颗力量之石，原始力量为 70 + 33 × 33 + 632 × 50 = 32759。转剑魂后增加 32，原先写入 32791 会在交付事务中触发整数转换错误。现按 32767 写入属性段，重登时仍保留 632 颗的记录。该数量用于重现边界，不能据此推断玩家存档。

## 客户端证据

本地 Citris-60，PVF 版本 50325，项目 Script.pvf SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。raw-exe/DNF.exe SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下列为 PE32 静态地址，基址 00400000，按十六进制记录。

1. 5956A0 工厂在 59595B 按编号减去 3FA，经 596D3C 和 596D2C 两表将四项分到 596BC7。596BE9 调 592240，派生实例虚表 D360F4 的 +C4 为 47D840，+C0 为 5AACD0。类型 11 返回 2。右键和快捷键经过[物品使用资格](use-feedback.md)汇合到 48A400，走 +C0。
2. 5AAD0F 调 486370，按编号取主背包第一堆。5AAD28 读取模式，非城镇走 5AAD32，类别 16、词条 4B1、RECIPE_NOTICE。四项在城镇经 5AAD98 直接调用 5AAC90，无确认框。5AACAD 先调用 47F700，5AACBC 再调用 489890。这里只产生个人经验和使用反馈，没有临时增益、战斗对象、伤害或命中。
3. 8D8C68..8D8C89 解析 [use wav] 至 +B8，4806D4 复制到实例 +70，虚表 +18 的 48BE20 返回实例 +8。47F7E8..47F804 按返回值 +68 取声音，经使用者 +118 播放。四项均为 EXPERIENCE_UP_ITEM。运行 `python tools/audio_resources.py` 生成独立声音增量包，RECIPE_NOTICE 复用组队包的 otherJoin.wav。
4. 4898D6..4898F4 发送十进制命令 32，仅有槽号 u16。410800..410818 按命令减一查 4202B8 和 41FFF0，进入 415DFD。成功后 415E24..415E44 依次读取槽 u16、效果 u8、数值 u32、附加值 u16，普通堆叠经 415EBF 调 487010 减一。失败码 19 经 416696 走日志分支。
5. 效果 1 经 415F93..415FDA 以实际增量填词条 304，类别 17。41602C..416032 将增量并入旧总量交给 +5D8。随后[通知 37 和身份详情](experience.md)更新绝对进度、等级、技能点、属性和升级反馈。窗口先记入已提示的经验，避免通知 37 再显示一次。416066 的负进度分支未在正常进度样本中验证。

REA 静态记录按工厂、资格、分派、派生使用、公共使用排列。

- `ev_e6c659ec27f8577c048dbe1338905b039d814ca06124abbac5a3f16eabca0bc6`
- `ev_8de7dadb3e62815494db3b9f77d81f970f77bf10cd1411c7789d23d0f2f497e7`
- `ev_d7a17beb51a7953458897d50a2d0599969b04e84970d5c7fdeb4b919e19a00e9`
- `ev_cc7d15aab8a0aec494871f1afff78ef26767b91a23801f28b94a3c1fe918089e`
- `ev_c7074ba9fe60e900e480ce9750ee9fb67978fe9c109d85627be4ef1edc2dac75`

## 频道与事务

对照本地 Citris60-Server-src-20261206，路径相对 src/Citris60.Server。该源码只作为参考服证据。

| 路径 | SHA-256 |
| --- | --- |
| Proto/PacketIds.cs | abd1b69980df904446ffc1cc2e01e1343048a2ad819b6b370f9dada1e86f2448 |
| Handlers/Items/PermanentItemHandlers.cs | 891ec23574f96b3a737bbdefde7b5b0daa05faefc31b54d7a2a4ac8e68aae2f2 |
| Rules/Items/EquipmentAndConsumableRules.cs | 6883b5443f5de146a737b9cee47cf55d4422df2f28f2fb7f1164cc4d4e695cfc |
| Data/Inventory/CharacterStore.ItemLocksAndTimed.cs | 4a54e21b1a13b160c154380b06b8d07e7a3ab004af6735790c0f679e2a91646d |
| Data/Character/CharacterStore.Experience.cs | f707874429191922dcad88dc019a723c61710af3d259a432a0f19323a6ccafcc |

Handle_INCREASE_STATUS 和 ConsumePermanentItem 从空间 0 的 3 至 8 或 41 至 72 槽取真实模板及数量。参考服检查加载、死亡和等级。项目频道额外按原客户端城镇限制及首堆选择复核，并检查租约、锁定、实例期限和数据库余量。扣一件和 [add_experience](../../crates/server/src/experience.rs) 共用事务。按项目规则只在升级时发整级 SP，跨级逐级累计。满级仍扣书，回包增量为 0，临近上限时只回报能增加的部分。

拒绝返回 0、19。成功返回 1、槽号、效果 1、实际增量和附加值 0。自身依次收通知 37、必要时恢复体力的通知 4、USERINFO 0 与 1、可接任务通知 21。成功回复承担扣减，不另发通知 14。街道和队伍沿用原有身份同步，不广播私人经验或背包。没有新增对等发书或结算消息。

## 验证边界

[Python 回归](../../tests/test_experience_books.py)在隔离映像中检查工厂表、虚表、模式分派、命令写入和回复入口，模式读取由测试提供。另以隔离 MySQL 库、回环频道及正式 Rust 离屏客户端验证。未启动原客户端进行联机对照。
