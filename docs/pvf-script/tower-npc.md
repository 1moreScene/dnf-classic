# 两塔的死神德莱弗斯

死亡之塔 11000 的 45 层、迷妄之塔 11001 的 25 层都在 MAP 的 `[NPC]` 中各声明一次 1001。每次进层都使用本层的位置、朝向和一份新的场地动画。进入或清场时的对话由 DGN 单独控制。

## 数据来源

| 本机文件 | SHA-256 |
| --- | --- |
| Citris-60 的 Script.pvf | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 项目宽屏 dnf-client/Script.pvf | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| 参考服 Handlers/Items/CommerceHandlers.cs | `6a01039065c5b6dc1b42bf3488b068e2864e0e00c171f353f7d9d8cc700ab660` |
| 参考服 Handlers/Items/EquipmentDurabilityHandlers.cs | `35c085bab43423994c04a2fef9ebd1665fce4bb29db2cc4c7b8b3a5f3218e6c2` |

两份 PVF 的 `npc/npc.lst`、`npc/drapyus.npc`、`npc/animation/npc_dr.ani`、`itemshop/itemshop.lst`、`itemshop/equipmentshop_deathtower.shp` 正文逐项一致。1001 的 `[field name]` 为 `8::field_name_4160`，`[look around]` 为 0。`[field animation]` 使用 `Map/Npc/Npc_dr.img` 第 0 至 7 帧，循环，每帧 210 毫秒。

按 `map/map.lst` 核查 30001 至 30045、31001 至 31025，均为 `[type] [normal]`，朝左，Z 为 0。两份归档各有 20 种站位。宽屏 MAP 有 8 层 X 不变，32 层 X 加 112，30 层 X 加 224。客户端直接读取宽屏文件，沿用场景相机，不再平移 NPC。

| MAP | 原档 XYZ | 宽屏 XYZ |
| --- | --- | --- |
| 30001 | 335,150,0 | 559,150,0 |
| 30008 | 440,150,0 | 552,150,0 |
| 31025 | 463,152,0 | 575,152,0 |

## 从 MAP 到场地

1. 8EE439–8EE4A9 把 `[normal]`、`[boss]`、`[dummy]` 依次映射到地图 +10h 的 0、1、2。52006E–520142 按 14h 步长读取 +88h 至 +8Ch 的 NPC 表，每行依次为编号、方向、X、Y、Z。5200B3 调 4A4A50，经 4A4DC0、4A4630 实例化。5200CC 调 51F090，域 22h，对象号取行序号。虚表 +C8h、+8Ch 接收朝向与坐标，+1C9h 置 1。
2. 5200E1–520114 仅在 `[boss]` 地图对编号 1000 至 1999 加高 Z 1000。其他情况在 520116–520126 原样交付三轴坐标。项目沿用[普通副本结算](npc.md)到 AA75AD–AA78FB 对应阶段才创建延后的实例。两塔走普通摆放路径，结算时不会再生成一次。
3. 4A4E41 设置 +228h 为 1，4A39BA 跳过透明度插值。物品召唤经 94557F → 4A2600 把 +228h 置 0，写入 +22Ch 的起点，再由 4A39CF–4A3A1F 淡入一秒。4A47B9 安装场地动画，4A47CC–4A47DA 取首帧上沿，4A2F7A 附近使用场地名。4A3A39–4A3A6A 仅场景 1 或场景 3 的 1000 调 4A3110，未据此为场景 10 添加环境音。
4. [首次进图](../../crates/client/src/dungeon.rs)与[换房](../../crates/client/src/dungeon/combat.rs)共用 [map_npcs](../../crates/client/src/dungeon/npc.rs)。进房替换旧场地列表，按原纵坐标排序，用现有动画时钟、渲染与头顶名称。地图实例不发同伴召唤包，不参与攻击、怪物计数和存活计时。开场与清场的 8AD421、A65D10、5514F0 仍由 [tower_dialog](../../crates/pvf/src/town/dungeon.rs) 与[楼层阶段](../../crates/client/src/dungeon/combat/tower.rs)管理，不由场地实例重复触发。

## 点击和交易

- 953B33–953C21 的场景 3、10 先经 51C6E0 查场地目标，51C7BC 调 4A2D10 检查区域。普通频道下，对象域 22h 且编号在 1000 至 1999 时调用 4A3C90(1,1)。4A4E21–4A4E2B 初始化 +1D8h 与 +1DCh，无教学和额外服务时经 4A41CF、4A4476、4A44FB 到 A70EB0。A7103F–A710B2 查角色 0 并在普通频道登记物品店菜单项。故任务人物、教学人物和决斗场装饰可按图绘制，不能借由普通战斗点击打开城镇菜单。
- `drapyus.npc` 只有 `[item shop] 1001`。对应 SHP 的 `[NPC]` 为 1001，类型为 `[weapon shop]`，`[sell item]` 为空，未禁止玩家出售。点击只开菜单。修理仍需进入商店、选中装备或全修并确认，沿用[原有报价和事务](../../crates/server/src/repair.rs)。参考服 EquipmentDurabilityHandlers.cs 第 53–165 行的修理入口无塔内禁令。第 185 行附近的楼层限制属于装备磨损。
- 参考服 CommerceHandlers.cs 第 274–284、458–461 行允许已结束加载且当前层非零时交易。项目[频道](../../crates/server/src/commerce.rs)复用单人和队伍的已加载房间，额外核对当前 MAP 真实可见的 NPC、其物品店角色、SHP 店主与出售权限。命令 24 本身没有商店编号，只能核验本层存在可接受物品的店主。购买仍须命中该店的商品列表，不能借用德利拉的店。普通副本仍要求已通关，城镇规则不变。

## 验证范围

- [test_tower_npc_exe.py](../../tests/test_tower_npc_exe.py) 用隔离 x86 运行原版地图循环、淡入开关和点击分派。地图创建、脚本索引、鼠标命中、场景号、非教学结果和菜单显示入口代入受控数据，核对实际传参。该测试未执行商店绘制或真实交易。
- 客户端测试过滤 `map_npc`。[tower_map_npcs](../../crates/client/src/dungeon/npc_test.rs) 走两座塔首层加载和其余 68 次换层，省去怪物，检查 854×480 实际像素、朝向、独立动画、首层点击事件及结算去重。同文件 `dungeon_map_npc_scope` 在固定地形上替换真实 MAP 的 NPC 表，检查剧情、教学、决斗及首领结算。设置 `DNF_TOWER_NPC_PREVIEW` 为已建目录可输出两塔首末层。
- 服务端测试 [tower_map_shop](../../crates/server/src/commerce_test.rs) 检查进图前、加载中、已加载、换层、店主缺失、首领图待结算、错店与空货架。测试范围为交易资格，不涉及数据库扣款或线上组队实测。
- [test_tower_npc_shop.py](../../tests/test_tower_npc_shop.py) 在隔离 MySQL 和独立回环频道上跑死亡之塔单人、迷妄之塔两人组队。两项均通过。首层加载中拒绝命令 24，加载完成后拒绝错店及空货架购买。玩家出售 3 件 3175，库存从 7 变 4，金币增加 6，数据库与回复一致。组队由非队长操作，队长库存未变。脚本使用协议夹具，未通过真实鼠标操作或公网组队。可设置 `DNF_TEST_SERVER` 指向已构建的服务端，用 `DNF_TEST_PEER_TIMEOUT=120 PYTHONPATH=tools:tests .venv/bin/python -B -m unittest test_tower_npc_exe test_tower_npc_shop` 复查。
