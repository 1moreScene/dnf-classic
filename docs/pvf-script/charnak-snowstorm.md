# 雪山雀瑟与 48053 落雪

布万加的修炼场使用 20607 雪山雀瑟。16018 的类型是 5，任务领主房 16024 是 8，均为 52 级。以下地址来自本地 Citris-60 的 raw-exe/DNF.exe。原始文件和归档成员按 SHA-256 核对。

| 文件 | SHA-256 |
|---|---|
| raw-exe/DNF.exe | 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a |
| aicharacter/priest/snowstorm2/snowstorm2.aic | 7de850dc75024ba88f7274b3eab303e96dc5ac026e77ff6c298dc6e58c107cf0 |
| ai/Action.ai | b7b4a9ad8c9353aa93854d26ce7a64c1a5577f08dae7fae0a14fa00475814b5c |
| ai/Event.ai | 269c95bb13f38946105b8f11f57bfb1f6d5ee69c1ff6d28030c330b8ca51a669 |
| key/2.key | cedc8d280288c501cdbb709fe13c10966157d5841edc8708d0f53f7942d0efd8 |
| passiveobject/common/coldboysnowfall.obj | 1f07d38c53fffd361c6e9540e2cad2df6b6c97c356ca80519eb58d8160c6b4cc |
| passiveobject/common/attackinfo/coldboysnowfall.atk | 395abacd145f6322783569d2a346f3a796763b45edb6469ff59a1c5f1c34bd43 |
| passiveobject/common/animation/snowfall.ani | c93a33408c559e825c3a3bce7e241436432b0f4aba4a21d775071cdd624e7727 |
| sprite/map/stormpass/snowfall.img | 77b13218deda3b303f69840819e7382a691b12449c0ffab8e1285e9fac1d7856 |
| character/swordman/swordman.chr | 0816b325d22c991b9a7faa0c795aeaefc13bcfe6c7ea62ec5783d00bffcc3db3 |
| etc/activestatustable_ex.etc | 432966bd5e6bd0bfba99bbb2ed62dcd6288396e18eb2fae155f3559ec84be049 |

## 2.key 的来源

[AI 与 KEY](ai-act.md) 的 89F18E 至 89F330 按原顺序登记按键流。第 8 项 snowstorm 和第 20 项 attacksnowstorm 都引用 2.key，冷却分别为 5000、600 毫秒。按键序号从零开始，和角色动作状态号分开。4D115C 在周期思考时读取 Action.ai，可返回 1、3、18、x 或 −1。18 的 nanta.key 先按 f，再循环七次 x。这个动作树不选择第 8 项。

攻击方的 4D1463 调 5462A0 处理事件槽 0。54631D 至 54632F 仅在非 STUCK 时将变量 16 写成 1。546491 调 545AA0，Event.ai 在 [attack success] 等于 1 且 [check key cooltime] 为假时返回 attacksnowstorm。542350 调 89A300 按名称定位第 20 项。4D146B 将结果交给 4D0E50，542D70 判断冷却时，等于到期点已能再次使用。4D1091 进入 543700 的按键流执行。这个事件没有限制攻击技能号，普通攻击命中也能触发。这里没有补充尚未实现的职业技能。

## 缺少 key/Dummy.ptl 时的创建语义

本地原归档的 snowstorm2/key/2.key 写明 48053、等级 0、[POS] 0 0 100、[USE MY BASEPOS] 与 [USE MY DIRECTION]。原归档没有该目录的 key/Dummy.ptl。使用其他目录的同名文件会改变出现位置和 15h 报文。

1. 543EB1 至 543ED2 检查当前角色、本机控制及按键流有效性，543F23 起通过 543220 读取五项数值。543F82 至 543FC8 判断非空路径，543360 使用当前 AIC 目录和文件名，以 D0A448 的 %s%s 传给资源管理器 108C680 的 BD8030。文件打开失败沿[同版本 PTL 读取](breakable.md) 的 B402A4、912C64、B402AC、B4066B、BD7C69 返回空指针。
2. 544098 取得当前目标，5440A6 只将等级 −1 替换为目标等级，原 0 保留。5440EC 按 [USE MY DIRECTION] 选择施法者的朝向。54410A 直接检查 PTL 指针。找到文件才走 54428D 及 5442A2 的 [USE MY BASEPOS] 分支。空指针走 544118，按所选朝向计算 X 偏移，取目标 X、Y、Z 加偏移。该 KEY 的原点为目标正上方 100。54427A 至 544280 取按键流持有者调用 4FA3A0。
3. 项目在 [APC 创建和接收](../../crates/game/src/dungeon/battle/apc/creation.rs) 中先对本地 KEY 引用调用同一个目录查询，两端按相同结果选择 15h 编码。报文所有者仍是雪山雀瑟。未命中使用无 PTL 的 StationaryObjectPacket，后续速度由物件类控制。已有 PTL 继续读取、解析并核对运动块。未改变物品投掷和职业技能的读取规则。
4. 原 KEY 的这项通用规则还影响 aicharacter/gunner/flameman/key 下显式空文件名并写有 [USE MY BASEPOS] 的 d.key 和 s.key，分别创建 8369、8368。原程序试验中施法者位于 (573,580,2) 向右，目标位于 (621,570,5) 向左，两者的 X 偏移均为 50。两份空名 KEY 都跳过资源查找，沿目标朝向在 (571,570,5) 创建。这里只核对脚本与共用原程序分支，未实测其所在地图。目录缺失的 KEY 记录保留在资源审计中。

## 48053 的耐久、碰撞与效果

610710 在 6191B7 分配 888h 字节，6069D0 经 49C040 完成公共构造，606A07 安装 D9132C，606A16 进入 6BCA70。+87C 保存 15h 的创建参数，+884 保存编号，+880 和 +881 清零。OBJ 不声明 [hp max] 或 [hp destroy]。项目中的耐久为 None。唯一整数 1000 用作下落速度，参数 0 用于决定能否继续派生，均不充当生命值。

- 6BCA8D 将 DCAC54 的 R_SNOW_SLIDE 装入 +7C8，4AAE9F 至 4AAED1 在各实例首次更新时只调用一次 +118。声音由已挂载的 pvp-objects-audio.json 提供。6BCAAE 清除 +538，避免下落受地面阻挡时提前销毁。
- D9132C 的 +194 指向 6BC930。Z 大于零时控制席取整数槽 0，522C00 写垂直速度 −1000。6BC973 落地停速并校正 Z，6BC9C6 和 6BC9CE 经 AD6F00、ADB2A0 定位到第 1 帧。+258 的 4F87CC 在当前帧为 −1 时立即调用 ADABE0，+18 的 4A6EB1 绘制前也调用 ADABE0。项目在 [SnowFall 落地处理](../../crates/game/src/passive_object/warning.rs) 补同帧采样，避免触地瞬间空一帧。
- SnowFall.ani 的第 0 帧原始时长 10000 毫秒，落地时会提前跳出。第 1 至第 6 帧各 100 毫秒。第 0 帧有两个攻击框，第 1、2 帧各一个，其余为消散。6BCA3B 检查动画结束后调用 +170 注销。原图集的七帧由项目现有 dungeon-monster-objects-resources.json 提供。
- 6BC9DD 至 6BCA34 要求控制席、Z 严格小于 395、创建参数大于 0、尚未派生，才经 +2CC 即 4FA8F0 在上方 5 生成一个参数减一的同类。雀瑟的参数为 0，单次只下一块雪。[查理](cold-boy.md) 的同编号物件可由预警以参数 5 创建，两者保持原差异。
- ColdBoySnowFall.atk 声明物理、水属性、伤害系数 50、推开 50、浮空 0、向下攻击，冰冻请求概率 40%、等级 45、持续 3000 毫秒。雀瑟的 AIC 另声明 [attack damage rate] 0.1，项目按物件归属经 [from_attack_source](../../crates/game/src/combat/character_damage.rs) 读取该倍率。最终扣血和冰冻还受攻击方属性、受体防御及异常抗性影响。48045 和 48049 与 48053 共用原类，保留各自 OBJ 中的 ATK 和速度。

## 落雪命中后的冰冻和 0Eh

同一次攻击有两个身份。15h 的所有者是雪山雀瑟，13h 和 14h 的攻击者是碰撞物 48053。0Eh 的施加者是雪山雀瑟，归属字段为空。该差异来自原程序的以下调用。

1. 54427A 取按键流持有者交给 4FA3A0，944CEE 接收 15h。项目 [receive_apc_object](../../crates/game/src/dungeon/battle/apc/creation.rs) 在接收无 PTL 物件时使用已校验的 APC 身份建立创建关系。原来接收席在第一次更新场景前拿不到这项关系。测试要求两席在 15h 处理完就能找到相同的创建者。
2. 普通命中时 4C1BA6 调受体的 +5A0 即 4C0150，先于 4C1CB4 的伤害处理。4C0178 通过碰撞物 +1A8 即 43E3B0 取得 +234 的当前 ATK。4C0230 起遍历三个异常槽，空槽为 18。4C02C6 的对人倍率分支在本地下城模式不生效。4C1DBE 至 4C1E13 的伤害通知保留碰撞物身份，944890 接收 14h。
3. 4C034B 另调碰撞物的 +2B8。48053 的虚表 D9132C 与通用被动物件 D4CB04 都经 43EE30、+198 的 43ED20 取 +528 创建者，再递归调 +2B8。角色和怪物都经 7A7E30 返回自身。4C0372 交给受体 +424 的来源因此是 APC。项目在 [角色受击](../../crates/game/src/combat/character_hit.rs) 中仅当传入攻击角色与物件沿创建关系查得的身份一致时，保留该角色作为 ATK 异常来源。此处未改无角色来源的场地物件、怪物攻击或 ACT 单独请求。
4. 4BA9B0 通过 4A8E70 要求受体由本机控制。对本例的活动来源，523F20 先按冰冻等级减受体等级修正 40%，再加受体智力的百分之一。4BD1F0 经 523C10 查询冰冻抗性，乘以剩余百分比。4BD2B2 至 4BD2E5 取 92B830 的结果对 10000 求余，严格小于最终百分数乘 100 时成功。单精度中间量影响临界值。
5. 成功后 4BAA51 调 +428 的 4BF9E0。4BFA08 再查控制权，4BFA74 和 4BFA8F 从来源 +368(3) 的 +430、+4C0 读冰冻等级和时长加值。4BFAA3 至 4BFAAC 用单精度的 0.01 乘以时长和百分数后截断，零加值的 3000 毫秒也会变成 2999。524430 用修正后的等级差换算时长。此例的概率和时长都按 [共用规则](../../crates/game/src/character/active_status/rules.rs) 先乘以 1 加等级差乘 0.05 的结果，再加等级差乘 0.5。智力和抗性只影响概率。
6. 4BFB12 调 +42C 安装，4BFB20 至 4BFCED 写入并发送 0Eh。施加者写 APC 的 111h 和 UID，归属写 FFFFh、FFFFh，随后写已换算的时长及零项参数。原接收为 943DE0 至 943F99。项目 [组队接收](../../crates/client/src/dungeon/party.rs) 核对目标控制席，[status_source](../../crates/client/src/dungeon/party_hit.rs) 按身份查 APC，角色的 [receive_active_status](../../crates/game/src/character/active_status.rs) 不重复抽取、换算和发送。参见[异常状态与同步](../resources/active-status.md)。

以下取原 Swordman.chr 未转职成长，原 4D429E 至 4D445C、4DD440 至 4DE3C0 算得智力，初始冰冻抗性为零。装备加值为零，来源为 52 级。表中每个区间都包含两端，分别测试最大成功值及其后一位。冰冻抗性 100 时抽到 0 也失败。这里的抗性指异常抗性，和水属性抗性分开。

| 受体等级 | 智力 | 冰冻抗性 0 的成功余数 | 冰冻抗性 50 的成功余数 | 冰冻时长（毫秒） |
|---|---|---|---|---|
| 45 | 122 | 0 至 4122 | 0 至 2061 | 2999 |
| 52 | 141 | 0 至 2390 | 0 至 1195 | 1945 |
| 60 | 163 | 0 至 413 | 0 至 206 | 742 |

[原程序夹具](../../tests/reference_charnak_snowstorm.py) 用 8A19D0 安装原 ATK，执行 4C0150 到发送 0Eh 的分派。夹具提供控制权、属性存储、类型转换结果和随机输入，在 +42C 安装及网络写入处记录参数。另用两层创建关系、直接角色、带召唤者的怪物和断开的创建关系对照。装备槽输入等级加 2、时长加 25% 时，45 级受体仍先按 45 级判概率，成功后得到 47 级、4124 毫秒。怪物的 +2B8 不追到 +2BC 的召唤者。断开创建关系时，原程序此例发空来源、空归属，概率仍为 40%，时长为 3000 毫秒。以上对照只验证原接口，不代表逐件实装装备、实际召唤战斗或所有无归属物件都已验证。

## 验证边界

`PYTHONPATH=tools:tests .venv/bin/python -m unittest -v test_charnak_snowstorm` 包含原归档逐字节核对、原 IMG 解码、隔离执行 54631D、542D70 与 543EB1、PTL 打开失败、工厂与落雪更新、定位后的判交及首次声音。原程序夹具隔离文件系统、坐标访问、动画时钟和发包接口，分别输入资源查找失败和成功的指针。542D70 直接输入角色时钟，核对上次使用后第 599、600、601 毫秒的冷却结果。

[客户端回放](../../crates/client/src/dungeon/apc/snowstorm_test.rs) 使用 16018 和 16024 的原始 APC 行，单独保留雪山雀瑟，等待正式普攻碰撞和 13h 成功回调产生 15h，不指定攻击槽或 KEY。对端验证创建者、坐标、错席与重发，检查独立物件的耐久、ATK、逐帧攻击框、声音次数和结束回收。两个房间还在第 1 帧首次出现时各放一个未受前一拳保护影响的站立角色，走 attempt_player_hit 和 receive_attack_hit，确认该帧以落雪自身身份判交并扣血。

两个房间分别把该 13h 重放给 13 个独立受体。用固定时钟与随机种子在正式命中特效抽取后命中上表六组临界值的两侧，另测 60 级抗性 100、余数 0。无论是否冰冻，都检查实际 HP 减少与 14h。冰冻成功时对照 0Eh 正文、受体控制席拒收自身请求、观察席拒绝错误施加者，再验证观察席对 13h 不自行扣血或冰冻，接收正确 0Eh 后只安装一次。该项在进程内调用角色接收接口，未通过真实跨设备连接传输 0Eh。

[冷却测试](../../crates/game/src/dungeon/battle/apc/charnak/snowstorm_test.rs) 单独输入有固定时间的 13h 接触，用独立攻击历史建立六次攻击。200 毫秒成功时启动第 20 项，799 毫秒命中不重复创建，800 毫秒命中再次创建，1400 毫秒 STUCK 不启动，1401 毫秒成功恢复。第 8 项始终未启动。尚未进行真人听感、原客户端逐帧比较及自然抽样频率统计。
