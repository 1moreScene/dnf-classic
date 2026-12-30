# .aic 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：214；解密后总字节数：413875；带词法诊断文件：0。

下表区分模板读取与实际消费。角色入场、控制端和未覆盖的场景见 [AI 与 ACT 核对记录](../../ai-act.md)。

[armor subtype] 由 8A0088 读取，4D92BC…4D92F8 的初值为 2。4CF8A0 按类型查防具系数。原档未使用此标签，不计入下表。见 [APC 战斗接入](../../apc-coverage.md)。

[attack stuck rate] 由 8A00E5 读取单精度数，4D4462 复制到属性记录末项。本档没有声明，只验证读取，未把它叠加到攻击数据的 STUCK 概率。

[overhead gauge type] 由 8A016C 写入模板 +B44，读取一个整数。普通地下城中同队 APC 默认显示头顶 HP、MP 条，值为 1 时允许非同队 APC 显示。该版本 214 个 AIC 没有使用此标签，故不计入下表。见[召唤与换房](../../item-summons.md)。

内容分类 `text_lexed`：214 个文件。示例：

- aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic
- aicharacter/_weresist/magician/isilien/body.aic
- aicharacter/swordman/derek/derek.aic

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/additional character status] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:56 | 结束 additional character status 段。 |
| [/ai pattern] | 208 | 208 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:287 | 结束 ai pattern 段。 |
| [/character status rate] | 136 | 135 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:99 | 结束 character status rate 段。 |
| [/custom skill level] | 78 | 78 | aicharacter/_weresist/magician/isilien/body.aic:103 | 结束 custom skill level 段。 |
| [/death tower item] | 74 | 74 | aicharacter/swordman/derek/derek.aic:174 | 结束 death tower item 段。 |
| [/drop avatar item] | 6 | 6 | aicharacter/_weresist/gunner/mafia/body.aic:253 | 结束 drop avatar item 段。 |
| [/equipment] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:224 | 结束 equipment 段。 |
| [/expert] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:251 | 结束 expert 段。 |
| [/independent drop] | 52 | 52 | aicharacter/_weresist/swordman/tombstone/body.aic:277 | 结束 independent drop 段。 |
| [/key cooltime] | 18 | 18 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:341 | 结束 key cooltime 段。 |
| [/key stream] | 209 | 209 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:327 | 结束 key stream 段。 |
| [/king] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:263 | 结束 king 段。 |
| [/limit passiveobject] | 38 | 38 | aicharacter/_weresist/magician/isilien/body.aic:210 | 结束 limit passiveobject 段。 |
| [/master] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:257 | 结束 master 段。 |
| [/normal] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:245 | 结束 normal 段。 |
| [/party member] | 13 | 13 | aicharacter/swordman/rookie_sword/rookie_sword.aic:107 | 结束 party member 段。 |
| [/quick item] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:171 | 结束 quick item 段。 |
| [/quick skill] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:111 | 结束 quick skill 段。 |
| [/skill correction] | 144 | 143 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:251 | 结束 skill correction 段。 |
| [/skill data up] | 1 | 1 | aicharacter/swordman/bhan/bhan.aic:235 | 结束 skill data up 段。 |
| [/skill] | 212 | 212 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:163 | 结束 skill 段。 |
| [/speech on situation] | 201 | 199 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:462 | 结束 speech on situation 段。 |
| [/summon monster status rate] | 5 | 5 | aicharacter/_weresist/priest/east/body.aic:252 | 结束 summon monster status rate 段。 |
| [add equipment status from level] | 8 | 8 | aicharacter/priest/octipus_hunter/octipus_hunter_doll.aic:102 | 非零时在逐件装备之前，按本体等级、职业和防具类型追加物理及魔法攻防。换装重算。 |
| [additional character status] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:18 | 按原字段宽度保存 36 或 37 项。在职业成长后、倍率前追加紧凑属性。 |
| [ai pattern] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:282 | 按事件、目的地、动作、移动方法四个入口登记 AI，按难度选择。 |
| [appearance point] | 175 | 175 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:235 | 89F481 写入出场点数。DungeonLoader.AppendRandomApcs 按正点数分组，同图固定及已选编号不再入选，组内每项分母仍为原组人数。4D01B0 对非零值跳过本次装备资源遍历。 |
| [attack damage rate] | 143 | 142 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:252 | 写入本体攻击属性的最终倍率。由公共伤害计算在防御和 PvP 修正之后、破招之前应用。 |
| [character status rate] | 136 | 135 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:57 | 属性倍率浮点列。保留 37 或 41 项及重复段。对紧凑记录逐字段相乘并向零截断。 |
| [custom skill level] | 78 | 78 | aicharacter/_weresist/magician/isilien/body.aic:102 | 技能编号、覆盖等级、角色最低等级、最高等级。两个端点均包含，在零级换算后按声明顺序覆盖。 |
| [death tower item] | 74 | 74 | aicharacter/swordman/derek/derek.aic:173 | 89F48F 读取物品编号和概率。塔内允许掉落时，APC 逐行独立抽取 0 至 9999，小于概率即选中，选中后按队伍人数复制。见 [APC 场景](../../apc-modes.md)。 |
| [default equipment] | 1 | 1 | aicharacter/magician/happy_very/happy_very.aic:116 | 4D9303 初值为 1，8A00BC 按声明覆盖。唯一声明值为 0，未证实需额外发放装备。 |
| [destination change term] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:227 | 按独立时钟重算目的地。移动时按 16×12 像素分格，依据地图通行类型和物件占格搜索下一格。 |
| [drop avatar item] | 6 | 6 | aicharacter/_weresist/gunner/mafia/body.aic:243 | 两组各四个浮点值、两个整数和三列物品表。 |
| [equipment] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:172 | 每行装备编号和两个参数。穿戴部位与攻击信息按 EQU 载入，后两列保留。 |
| [expert] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:246 | 难度 1 的 AI 脚本入口。 |
| [far attack reaction rate] | 86 | 82 | aicharacter/_weresist/magician/isilien/body.aic:104 | 浮点百分数乘 100 后截断，重复声明取最后一次。受击距离至少 150 时抽取，成功后按地图可通行方向纵移 1000 毫秒。 |
| [independent drop] | 52 | 52 | aicharacter/_weresist/swordman/tombstone/body.aic:254 | 复用怪物独立掉落读取器，按十一列读取。 |
| [intelligence] | 2 | 2 | aicharacter/gunner/bloody/bloody.aic:1 | 按公共 AI 模式读取三个整数。 |
| [keep distance with target] | 211 | 211 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:229 | 目的地模式 1 以目标横坐标加减所给距离，纵坐标取目标所在位置。 |
| [keep range distance with target] | 11 | 11 | aicharacter/gunner/bloody/bloody.aic:163 | 目的地模式 11 的两轴基准偏移和随机幅度，先取两个基准值再取两个幅度。 |
| [key cooltime] | 18 | 18 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:328 | 按名称匹配首条按键流，记录冷却毫秒数。 |
| [key stream] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:288 | 按文件顺序登记名称及 KEY 路径，只有文件时取文件名主干。 |
| [king] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:258 | 难度 3 的 AI 脚本入口。 |
| [limit passiveobject] | 38 | 38 | aicharacter/_weresist/magician/isilien/body.aic:205 | 登记禁止由该 APC 创建的被动对象编号。创建和接收 15h 时按来源角色检查，空表不限制。 |
| [master] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:252 | 难度 2 的 AI 脚本入口。 |
| [minimum info] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:1 | 依次读取名称、职业、转职、两个整数、等级、六个整数、宠物名称和三个参数。地图入场按职业、转职和等级建立角色。 |
| [normal] | 7 | 7 | aicharacter/gunner/flameman/flameman.aic:240 | 难度 0 的 AI 脚本入口。 |
| [on appear] | 132 | 99 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:349 | 出现时的发言文本和概率。 |
| [on attack] | 665 | 162 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:358 | 攻击时的发言文本和概率。另读数字或名称选择器。 |
| [on damage] | 175 | 106 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:352 | 受伤时的发言文本和概率。 |
| [on die] | 118 | 107 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:346 | 死亡时的发言文本和概率。 |
| [on disappear] | 38 | 37 | aicharacter/_weresist/magician/isilien/body.aic:288 | 消失时的发言文本和概率。 |
| [on key] | 30 | 6 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:438 | 按键时的发言文本和概率。另读数字或名称选择器。 |
| [on stand] | 58 | 56 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:343 | 站立时的发言文本和概率。 |
| [party member] | 13 | 13 | aicharacter/swordman/rookie_sword/rookie_sword.aic:102 | 两列队员声明。按第二列匹配同队 APC 模板，零值表示来源对象。 |
| [pvp win point] | 147 | 147 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:237 | 89FC81 检查上限不小于下限。塔内 APC 死亡按闭区间抽一次，参战成员共用本次胜点，物品掉落开关不控制胜点。 |
| [quick item] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:164 | 按格登记物品号和数量。普通消耗品使用后扣量，投掷和放置在出手时扣量。装备按 EQU 的部位交换，换下的实例回到原快捷格，穿入后开始部位冷却。普通物品的派生效果还需结合原程序的物品工厂读取。 |
| [quick skill] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:100 | 技能编号、等级。先于普通表安装，按顺序取前六个主动技能。等级零按角色等级换算。 |
| [rarity] | 15 | 15 | aicharacter/priest/christian_ronaldo/christian_ronaldo.aic:159 | 角色稀有度字符串，按原有名称校验。 |
| [skill correction] | 144 | 143 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:240 | 按技能编号与浮点倍率修正原始冷却表。 |
| [skill data up] | 1 | 1 | aicharacter/swordman/bhan/bhan.aic:227 | 用公共技能数据修正读取器装入 AI 角色技能所有者。 |
| [skill] | 212 | 212 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:112 | 技能编号、等级。正等级受技能上限约束。两表安装后重算所有零级记录，再应用自定义区间。 |
| [speech on situation] | 203 | 201 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:342 | 按事件和按键索引分组，使用最后一次登记的表。以位置和对象号为种子，按累计概率选取原文气泡。 |
| [summon monster status rate] | 5 | 5 | aicharacter/_weresist/priest/east/body.aic:249 | 首对第一项乘所属 APC 的召唤怪物生命基值，第二项作用于攻击伤害。没有记录时只继承本体伤害倍率。 |
| [targeting bonus] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:254 | 22 个权重和以零分隔的动作状态、异常状态表。首权重 −1 时总分为零，同分保留先登记者。 |
| [think term] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:225 | 角色周期间隔，控制下一次动作决策。 |
| [vision] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:233 | 读取视野参数。 |
| [warlike] | 214 | 214 | aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic:231 | 与本模板 [intelligence] 第一列共用字段，按声明次序覆盖，保留零和负值。 |
