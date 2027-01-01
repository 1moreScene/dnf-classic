# 两塔的楼层号和地下城标题

楼层号由地图上的 `CNBannerObject` 绘制，随场景投影。右上角的地下城标题属于界面。这两处各有自己的坐标和数据源。

## 本地核对版本

| Citris-60 文件 | SHA-256 |
| --- | --- |
| `raw-exe/DNF.exe`，PE32，映像基址 400000 | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| 原客户端 `Script.pvf` | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 项目宽屏 `Script.pvf` | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| `passiveobject/mapobject/obstacle/dtdeco_banner.obj` | `e2453e0d9408d09f565bbdecabee42221fb8081487652eca25e938954d48f013` |
| `sprite/map/towers/deadtower/banner_bg.img` | `8101e769b0586a7f9b702fb5afd239e22e338ac08e68d97cbd21c0a6e0fd1617` |
| `sprite/map/towers/deadtower/deadtowerback.img` | `90729f51a401a8e7a1064c8be3298b1e5ea8227884bf5c3862af6cea2fb3d839` |

## 从通知到地图挂旗

1. 通知 154 在 429BAF 初始化本次挑战。通知 155 在 429EB0 进入，429EC3 调 BC8250 读 16 位层号，429ECF 读种子。429ED4 至 429EDC 经 403CF0 把选图模块的 +1DC 置为 10。429EE1 至 429EEB 经 404760 把层号存入塔模块的 +130。429EF0 起另取奇偶位处理房间格。层号不能从房间格推算。
2. 地图物件工厂 610710 在 612362 匹配 13F4h，即编号 5108。612394 调 5EF900，经 49C040 构造主体，5EF937 安装 `CNBannerObject` 虚表 D531FC，5EF944 调 61BC00。61BC00 从全局 108BDD8 指向的对象取 +48 的塔模块，读取 +130 的低 16 位。按十进制从个位开始，用各位数字索引物件 +F4 的 `[etc motion]`。
3. 61BC49、61BC83、61BCD5、61BD09、61BD31 均经虚表 +104 调 4A8C30。附层号为 0，纵向偏移为 0。4A8C90 到 4A8CAF 遇到更大层号才在其前面插入，相同层号保留调用次序。4A8CCE 到 4A8CD9 启动附层动画。
4. 虚表 +18 指向 4A6E70。4A6F6B 和 4A6FA3 调 51BE10、51BE50 投影主体位置，后者在 51BE6D 加 120。4A6FE5 在层号非负时结束背面遍历。主体绘制后，4A7269 至 4A72A0 按朝向加减节点 +10 的水平偏移，加上 +14 的垂直偏移并调 AD9230。数字的第七实参为 0，4A8CDE 跳过播放结束时卸下的登记。对象析构 5EF960 经 5EF990 调 61BBE0 空函数后走 43F3A0 共同清理。

| 层号 | 按调用顺序相对于旗面锚点的横向偏移，单位为像素 |
| --- | --- |
| 1 至 9 | 个位 0 |
| 10 至 99 | 个位 +12，十位 −12 |
| 100 至 999 | 个位 +24，十位 0，百位 −24 |
| 0 或大于等于 1000 | 无数字 |

原档与宽屏的 45 张死亡之塔 MAP 和 25 张迷妄之塔 MAP 均各有一个 5108。原档中 30001、30045、31001、31025 的横坐标都为 220。对应宽屏坐标依次为 `(444,-56,0)`、`(444,-58,0)`、`(444,-60,0)`、`(332,-56,0)`。纵坐标由地图相机和 `WORLD_Y_OFFSET` 统一投影。

两塔共用 `map/deadtower/animation/dtdeco_banner_bg.ani`，其帧 10 的画布为 126×110，偏移为 (−63,−60)。同目录的 `dtdeco_banner_0.ani` 至 `dtdeco_banner_9.ani` 分别引用帧 0 至 9，画布 24×34，偏移 (−12,−17)。原包 `sprite_map_towers_deadtower.NPK` 的第 0 项已由 `dungeon-entry-resources.json` 所列的重打包资源第 88 项提供，无须另拷素材。

逐层离屏检查还暴露了背景资源缺口。死亡之塔第 7、11 至 45 层和迷妄之塔第 3、11、17、23 层共 40 张 MAP 的 15 份背景 ANI 使用 `deadtowerback.img`。最早的引用分别是 `map/deadtower/animation/dtclose5.ani` 和 `map/illusiontower/animation/dtclose4.ani`。该图来自同一原包，现有重打包清单仅 `dungeon-pvp-resources.json` 含此项。原先只有决斗场和待机酒馆挂载该清单。现由地下城与决斗场共用的 `SHARED_MAP_RESOURCES` 统一挂载，待机酒馆的独立入口不变。

[DungeonEntry::start_floor](../../crates/game/src/dungeon/tower.rs) 先验证楼层顺序和地图编号。[首房](../../crates/client/src/dungeon.rs)与[换层](../../crates/client/src/dungeon/combat.rs)共用 `MapScene::load_entry`，通过 `ObjectScene` 把已接受的层号交给普通行和特殊行。[MapObject::create](../../crates/client/src/map_objects.rs) 解析同一 OBJ 的主体和数字 ANI，沿用 [MapScene](../../crates/client/src/town.rs) 的排序、投影、透明度和场景生命周期。换层重建物件，数字没有独立的碰撞或网络编号。未收到层号的地图预览只载入旗面。

## 右上标题和难度

* A542C1 在模块 3 进入 A4AFC0。A4B547 至 A4B565 在逻辑坐标 (438,0) 绘制图集槽 24 的 `interface/minimap.img` 第 2 帧。A4B5AF 至 A4B5D0 经 4935D0、438ED0 取标题，在 (480,6) 绘字，颜色参数 FFA7C1CC。A4C69A 处设置宽 200、居中、描边。A546C4 至 A546DC 在模块 6、7 分别进入 A498B0、A4A080，A49908 和 A4A0BC 起把同一帧裁到顶部 24 像素。
* A54359 的模块 10 分支在开关 29 允许时经 43FBD0 调 54CA00。54CA80 至 54CAFC 核对任务类型、地下城和难度，按限时秒数减去经过的毫秒数，显示任务倒计时。此分支没有读塔模块的当前层号。尚未确认原版模块 10 另有调用同一标题底图或再绘层号的入口。
* 按项目要求，两塔右上角沿用[单房标题](../../crates/client/src/dungeon/minimap.rs)，以地图按钮的纵坐标 23 为当前裁剪下边界，与[标题文字](../../crates/client/src/characters/channel.rs)一起贴右。无迷宫时省去圆框、房间、玩家标记与地图开关。该宽屏处理与已确认的原版地图楼层数字分别验证。
* B230DA 至 B230FD 取选中行的地下城编号。B07940 判定 `11000 ≤ id < 12000`，成立时 B23106 至 B2311A 禁止两侧难度按钮，否则 B2311B 至 B2317B 按队长、当前档和解锁上限判断。原档 15 份 WDM 的 57 个不同编号中只有 11000、11001 在此区间。教学地下城 10000 经 4353FF 直达。
* 438ED0 对 1 至 3 取 D1153C、D11558、D11574 的难度名，0 取 D0A648 空串。438F08 至 438F11 仅在难度名非空时选择 D11728 的分隔符。项目保留可选档副本的中文四档译名。[选图](../../crates/client/src/worldmap.rs)和[入场](../../crates/game/src/dungeon.rs)共用 `worldmap_difficulty`。标题读取 `selected_difficulty()`，无选档入口只显示名称。有选档但角色尚未解锁下一档则保留“普通”。协议和战斗继续使用原始难度数值。

## 验证范围

使用 Python 和 Unicorn 复用[隔离映像加载器](../../tests/reference_physics_exe.py)，在私有映像内执行 61BC00 至返回。以测试值提供 402180 读取结果和十个动画地址，记录虚表 +104 的十个入参。0 至 1000 以及 65535 共 1002 组均符合上表，包括 10 的个位 0、100 的连续两个 0 和 101 的中间 0。此项只核对原版取位和挂载参数。

[宽屏用例](../../crates/client/src/dungeon/tower_hud_test.rs) 通过选图、通知 154、155 和地图装载，在 `Canvas::desktop()` 的 854×480 画布绘制两座塔全部 70 层，逐层核对主图、附层、锚点和标题裁剪，另取各塔第 1、9、10 和末层检查隐藏数字前后的像素变化。可将 `DNF_TOWER_HUD_PREVIEW` 指向空目录导出两座塔第 10 层的地图和标题底板。该项使用空怪物表，完整入场和战斗验证范围另见[两塔与联机](apc-tower-network.md)。

另用 [Python IMG 读取器](../../tests/reference_npk.py) 解码原包的 A1R5G5B5 像素，按 MAP 锚点、[宽屏相机](../../tests/viewport.py)、ANI 偏移和 IMG 裁剪起点，在 RGB PNG 中逐个核对数字不透明像素。完整客户端回放 `artifacts/tower-entry-fixed` 中死亡之塔首两层的锚点为 (444,64)，迷妄之塔为 (444,60)。两塔首层各 278 个、第二层各 350 个像素与原图相符。离屏用例导出的第 10 层地图中，死亡之塔和迷妄之塔的锚点分别为 (332,64) 和 (444,64)，两张图十位各 278 个、个位各 431 个像素也全部匹配。此结果只覆盖指定帧的数字区域。

选图、标题、迷宫、练习场和两塔共 7 项通过。调整共享资源挂载后另用同一测试程序复查地图物件、静态场景和决斗场冷启动 4 项，全部通过。

```sh
RUST_MIN_STACK=33554432 cargo test --locked --offline -p dnf-client --lib -- tower_floor_banners localized_dungeon_titles minimap_room_history training_design worldmap:: --test-threads=1
RUST_MIN_STACK=33554432 cargo test --locked --offline -p dnf-client --lib -- object_layer_images object_layer_registered_maps cold_pvp_counted_gauge cold_pvp_shared_skill_images --test-threads=1
```
