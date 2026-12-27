# 诺伊佩拉61459与第二类事件怪物

本专题调查原1502及斯顿雪域七个地下城的 `[event monster2]` 与61459，未将第一类活动开关套给第二类。来源摘要、原指令区间、逐条字段候选和CPU结果见[独立证据](evidence/noirpera-event2.json)。原客户端仍是 `raw-exe/DNF.exe`，SHA-256为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`；DGN、MOB、ACT沿用本机Citris-60的Script.pvf。

## 来源与触发边界

本机来源配置的参考服为 `references/Citris60-Server`。同版原源码包 `Citris60-Server-src-20261206.zip` 有227个文件，其中164份C#源码、211份可按UTF-8或CP949解码的代码及配置文本，没有EXE或DLL程序集。整个包的文件清单与逐文件摘要已保存；没有构建、运行服务端，也没有读取账号、数据库或存档。

211份文本中有6个文件引用第一类事件怪物，未检出第二类事件标签、61459或「200万大奖」。包内 `VillageSiegeAndEvents.cs:711..724` 只将活动36映射到EventMonsters。`DungeonEntryHandler.cs:790` 从首房即调用 `prepareObjectDrops`，经 `DungeonRoomsHandler.cs:495 → 9..86` 检查该开关，只取 `[event monster]`。详见[首房调用链](bloodhell-events.md)。其房间计划和追加字段不能证明 `[event monster2]` 也由36启用。csproj声明net10.0-windows及发布EXE的构建选项，也不能代替未随包提供的实际程序集。

该负检索只限定上述包及指定文本后缀，不证明另一个服务端发行包、旧活动数据或官方服务器不存在第二类实现。当前没有可复核的第二类开启条件、首次分配时点、房间抽取及掉落配置调用者，61459自动生成仍未接入；没有新增开关、运营编号或强制刷怪条件。

## 原客户端的存储与消费者

`8AB5C0` 为本轮确认的DGN读取真入口，先调用 `49C840` 清理旧数据。两类段有独立的头和20字节条目向量：

| 标签 | 头字段 | 权重累加 | 条目向量 | 原读取分支 |
| --- | --- | --- | --- | --- |
| `[event monster]` | +418、+41C | +420 | +424 | 8AD0A8..8AD1E7 |
| `[event monster2]` | +434、+438 | +43C | +440 | 8ACF69..8AD0A0 |

1502 的第二段原值为 `1,6000 / 61459,1,300,1,1`。两段均通过899580读取双整数头和五整数行，第三列按32位整数加到各自权重字段；8AF910实际复制20字节并推进向量尾指针，8AEAD0检查向量为空。第一类参考服对五列的命名已经明确；第二类仅证实布局相同，布局相同本身不证明触发和掉落语义相同。

原 `8AD081` 和 `8AD1C8` 的规则是：头第一项非零时，累计条目向量不得为空；第一项零允许空表。重复同名段覆盖两项头，但继续追加条目、累加权重，不清掉上一段的向量。16组原CPU回放覆盖原行、次数零空表、正负非零空表、缺头、缺行字段及重复段。执行保留原vector复制和空表判断，仅将脚本词元转换作为输入边界；这不是原客户端进图或运营活动实测。

已扫描原 .text中418、41C、420、424、434、438、43C、440的直接内存操作数，并将候选逐条保存。相同偏移还会出现在虚表、栈变量和其他对象中，不能据此连成DGN链。例如8AB260实际读取另一段 `[additional result]`；919A5F按四个float读取 `[dungeon difficulty reward bonusrate]`；A116AE前方的原日志明确是APC名称索引；A1E031后的原类型诊断是65项IControl数组；B3D38F把+434当作需要虚析构的指针。8B4570构造的保护数值表也有+440。这些候选局部指令和原文字另行保存，不能当成DGN2的生成调用者。当前扫描不覆盖所有调整过基址的别名、整块拷贝及动态调用，因此未将“没有找到其他直接读取”表述为客户端绝无消费者。

## 已接入与验证

现有DGN公共读取器已经保留两类原始声明。本轮修正其两处有原执行依据的差异：非零次数空表必须失败；重复段覆盖头并追加条目。两个标签共用同一个EventMonster读取方法，未增加61459编号分支。

新增Game回归 `noirpera_event2_original_reader` 逐组消费原CPU输出，核对是否接受、最终头、全部条目及权重；`noirpera_event2_original_declaration` 读取完整原1502，核对61728与61459分别属于第一、第二类。原有通知29加载、工厂、末动作及资源挂载仍由现成路径处理；这些接收或受控创建成功不等于第二类活动已触发。

以下命令可以复核读取与来源。

```sh
.venv/bin/python tools/noirpera_event2_evidence.py
.venv/bin/python tests/test_noirpera_event2.py
cargo test --locked --offline -p dnf-game --lib noirpera_event2_
```

Python 原指令回放和来源复核已通过。两个 Rust 读取测试均通过，分别覆盖 16 组原始指令样本及本机完整 DGN。

## 斯顿雪域七份 DGN 的启用边界

按本地原版 Script.pvf 的 WDM、DGN、MAP 核对，原归档的 SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。七份 DGN 的第二类条目均为 `61459,1,300,1,1`。下表为两类段的原始头，第三列没有套用第一类的概率语义。坐标数按地图去重，包含指定房和封印房。

| 地下城 | 第一类头 | 第二类头 | 3 个事件位置的 MAP 数 | 4 个事件位置的 MAP 数 |
|---|---|---|---:|---:|
| 40 山脊 | 1,10000 | 1,8000 | 0 | 12 |
| 41 冰心少年 | 1,1500 | 1,1500 | 0 | 3 |
| 42 利库天井 | 1,10000 | 1,8000 | 4 | 9 |
| 43 白色废墟 | 1,9000 | 1,7000 | 8 | 5 |
| 44 冰雪宫殿 | 1,9000 | 1,7000 | 4 | 6 |
| 45 斯卡萨之巢 | 1,10000 | 1,7000 | 4 | 8 |
| 141 布万加的修炼场 | 1,1000 | 1,1000 | 5 | 11 |

79 份 MAP 均有 `[event monster position]`，均无直接写入的 61459。494E59、4954AB 对通知 29 的原行号大于等于 100 时取余 100 选取事件坐标。坐标可用于处理收包，不能确定由哪一方在何时发送。七份 DGN 中没有找到要求把 61459 当作普通放置、攻击命中召唤或领主阶段召唤的条件。原登记中另有 47 份 DGN 也声明第二类，不能仅从跨地图复用倒推出一个活动编号。

### 参考服的时间和物品

同一参考服压缩包 SHA-256 为 `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d`。CharacterStore.DungeonState.cs 第 16 至 17 行、CharacterStore.EventsAndSiege.cs 第 448 至 449 行、VillageSiegeAndEvents.cs 第 1040 至 1041 行按 `start_time <= now` 且 `end_time = 0` 取活动。VillageSiegeAndEvents.cs 第 722、804 至 805 行只给 36 打开第一类事件效果。ScheduleDataRules.cs 第 49 至 54 行处理地下城和任务开放，包内 `config/open_schedules.etc` 的常驻表为空。两条路径都没有把第二类与某个活动时段相连。此前 211 份文本统计未展开内嵌汉化包。另查 `config/strings_zh_cn.zip` 的全部 20 份文本，仅 monster.txt 将 `event_bak3` 对应为「200万大奖」。这是显示名，不包含生成规则。

原 `monster/newmonsters/eventbak/eventbak3.mob` 的独立掉落为 7595、7597、7598、7600。前后两份 STK 分别是 `spirit_glittering.stk` 和 `amulet_200million.stk`，两者的 `[expiration date]` 都为 1246546800，即 UTC 2009 年 7 月 2 日 15 时。DropAndLootRules.cs 第 426 至 434 行明确举这两件物品为例，并在读取掉落定义时跳过到期物品。这个时间只属于物品，未证实是怪物生成的截止时间。

原归档保留的 `quest/event/09_200_1.qst`、`09_200_2.qst` 要求分别收集 200 个 7595、7600。原 `quest/quest.kor.str` 的 `event_condition_20`、`event_condition_21` 描述打破地下城内的葫芦可得到这些物品，后者还提到每消耗 100 点疲劳发放纪念符。两份 QST 的路径没有在原 quest.lst 登记。未发现消耗疲劳、提交任务或击中其他对象会召唤 61459 的调用者。

### 客户端工厂和破坏表现

全 PE 搜索 61459 的 32 位小端、十进制 ASCII、UTF-16LE 字符串，以及物品截止值的 32 位小端均无匹配。16 位小端 `13 F0` 共十处，分别落在 51FE48、533168、6DC688、6F5528、79AAE8、8DB498、8DEB86、A4FC68、B3BBCB、CF4776 的 E8 或 E9 相对转移位移内。搜索不排除经表项、运行值或间接地址读取编号。

7C22C0 按编号 61459 实际走 7ACF30、CNAIMonster 表 DF48A4，对应 7AD8A0、7AD0C0、7AB4A0。原 MOB 有 `[fixture]`，攻击动作表为空。四档共用的 Event.ai、DestinationSelect.ai、Action.ai 返回 −1，MoveMethod.ai 返回 0。受击音为 R_GOURD_HIT，死亡音为 GHOSTRUN_IN。Die_.act 在帧 0 于 Z 加 60 创建 8889，在帧 1 于 Z 加 70 产生一次 bak2.ptl 和三次 pop.ptl。8889 对应 Boom.obj、FireExplosion.act，后者帧 1 销毁自己。该链没有召唤怪物的指令。可接受的 61459 行、受击和死亡效果仅说明生成后的行为。

`PYTHONPATH=tools:tests .venv/bin/python -m unittest -v test_charnak_event2` 校验七份 DGN 与原件、两类共 14 组对应原读取器、79 份地图、原工厂、物品与参考服。Rust 的 `native_slot_event_declarations` 校验两类声明都可读，并只将第一类交给已有规划器。七个地下城的各张迷宫按最小随机值均得到 61728。当前仍无可复核的第二类启用时段、活动编号、分房或掉落调用链，因此继续保留声明和接收能力，不主动生成 61459。
