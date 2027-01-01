# 客户端 IMG 总表与发布检查

[client-img.tsv](client-img.tsv) 按 IMG 虚拟路径排序。查图时可直接搜索文件名。每行列出加载方式、清单或内嵌源码、NPK 相对路径及 **IMG 正文** SHA-256。同名图在不同场景有多个提供者时保留多行，便于查明首次进入某个场景要带哪份清单。总表随 Git 保存，实际图包按[全量资源重建说明](rebuild.md)从原版生成。开发目录中的历史包另列在[资源总表](rebuild/resources.tsv)中。

首轮的 1,092 个路径逐项列在 [IMG 引用审查表](client-img-review.tsv)。表中保留未采用的声明、实际调用者和原包索引，可按结论筛选。发布所需的全部图集仍以统一总表为准。

## 使用

在项目根目录使用装有开发依赖的 Python。

| 任务 | 命令 |
| --- | --- |
| 从原版一次重建包括宽屏 PVF 在内的所有资源 | `python tools/rebuild_resources.py --client /path/to/Citris-60` |
| 检查重建后的资源、脚本依赖及 Rust 引用 | `python tools/verify_client_resources.py` |
| 单独核对图包及编译时内嵌的宽屏补图 | `python tools/client_images.py` |
| 检查实际解包目录里的外部图包 | `python tools/client_images.py --installed /path/to/dnf-client` |
| 从本机 Citris-60、项目 PVF 和源码重查引用 | `python tools/audit_client_images.py` |
| 从本机 Citris-60 重建本轮物件图包及 JSON | `python tools/battle_object_resources.py` |
| 按需重封图包、更新对应 JSON 后重新生成总表 | `python tools/client_images.py --write` |

生成总表后检查 Git 差异，同步更新[重建配方与验收基线](rebuild.md#维护配方)，再运行完整校验。迁移不完整时先补齐缺少的资源和 JSON。常规校验不会写回总表。构建检查读取项目中的固定 EXE 和总表，无需访问原客户端。完整来源比对使用 `config/sources.local.json` 或 `CITRIS_CLIENT`。

来源比对会在 `artifacts/img-audit/` 生成三份文件。

- `references.tsv` 按每个引用单独列出来源 NPK 与原始条目索引、脚本及采集清单、装备编号或 Rust 文件行号。
- `candidates.tsv` 只列来源存在、项目未打包的路径，每张图一行。直接见于已登记脚本的排在前面，便于逐个查入口。
- `summary.json` 按路径去重，记录扫描范围及例外。只见清单的图仍保留。格式串、间接引用和脚本是否有游戏入口还需要检查调用者。

## 本次核对结果

| 读取方式 | NPK 数 | IMG 条目数 | 读取位置 |
| --- | ---: | ---: | --- |
| 普通挂载 | 624 | 6,288 | `Assets::open`、`PreparedManifest::parse` 从 NPK 实际目录登记 |
| 装扮和装备按需读取 | 154 | 21,179 | `Assets::load_avatar_image` 使用两份 `*-runtime.json` 的路径和摘要 |
| 内嵌补图 | 3 | 24 | [assets.rs](../../crates/client/src/assets.rs) 的 `include_bytes!`，与同名原图分开 |

214 份图包清单提供 27,200 个不同的外部 IMG 路径。256 个路径有多个提供者，同名正文全部一致。内嵌图的 24 个路径与原图重叠，安装时无需再复制这三个 NPK。总表共 27,491 条。同名外部 IMG 必须同正文，同一普通清单内或两份按需清单之间出现重复路径仍报错。虚拟路径只折叠斜杠和 ASCII 大小写。

[EX多尼尔](../pvf-script/zepplin-cannon.md) 的弹体和两种机体的离场特效补入 1 个包、5 个 IMG，共 39 帧。[商城礼包预览](../pvf-script/cash-shop.md#商品图标与礼包说明) 从两个原包补入 1 个包、7 个 IMG，共 442 帧。称号和表情补入 2 个包、67 个 IMG，共 555 帧。[可强化袖珍罐](../pvf-script/consumable-uses.md#两类袖珍罐)从 `sprite_interface.NPK` 的第 43 项补入 `danjin_gambling_window.img` 共 11 帧，沿用 `game-ui-resources.json` 和原有图包。下列首次发行暂存和全量扫描的数字均为补入前的结果。

### 修复及验证

- **合并后复核。** 交易、个人商店、公会勋章、势力战和决斗练习的 9 份清单已经被客户端引用，原总表缺少其 12 个包、22 条 IMG 记录，导致空目录重建和发行暂存报错。补齐后用 `npk-tool scan` 扫描实际暂存的 778 个外部图包，27,467 个 IMG、4,060,438 帧元数据和 1,354 个像素样本全部通过。未逐帧比对画面。
- **整组遗失。** 旧检查遍历已有 JSON，固定必需列表未覆盖其中 108 份图包清单。隔离目录同时省略 `character-resources.json`、`avatar-equipment-runtime.json`、`equipment-runtime.json`、`dungeon-tower.json` 及其 157 个 NPK，旧检查通过。现在以仓库总表独立核对每个提供者，还校验整包、实际目录和逐项正文。上述故障及单独移走 `premium_sprite_interface.npk` 都会在启动前报告。
- **直接进决斗场。** 原决斗场自带 MAP，绕过了地下城装图。无魔道学者的房间用驱魔师斗志技能 89 可复现 `IMG not packaged: sprite/character/common/customui/frame.img`。现在 [战斗公共清单](../../crates/client/src/dungeon.rs) 挂载计数表盘，[决斗场](../../crates/client/src/dungeon/pvp.rs)、地下城和修炼场共用地图物件及技能所需图包。黑洞的持续层和女机械 G-0 的导弹落地层共用 `dungeon-death-actions`，精灵发光装备、斩击及破片还用到 `dungeon-event`、`dungeon-gbl`、`dungeon-special-rooms` 和 `dungeon-underfoot`。首次调整相对原决斗场无条件加载组，多核对 9 个现有图包，共 18,255,908 字节。未复制第二套素材。
- **先读装备再挂场景。** `sprite/item/fieldimage.img`、`sprite/item/weapon/swordman/sswd.img` 和 `sprite/character/mage/equipment/weapon/spear/mg_spear0301d.img` 同时存在于装备和场景图包。原先倒换加载次序会报 `ambiguous mounted IMG`。现在保留已核验的按需图摘要，缓存淘汰后仍按同一规则比较。测试还改动了待挂载图的摘要，确认不同内容继续被拒绝。
- **发行暂存。** [通用暂存](../../tools/package_desktop.py) 与 [Windows Inno Setup](../../tools/package_windows.py) 按总表选图包，复制后从暂存目录重读。Windows 和非 Windows 两种暂存均得到 755 个已声明图包。开发目录另有 63 个旧包，涉及的 1,579 个路径均有当前提供者。原通用暂存还会带入其中 55 个，现减少 499,640,673 字节。未删除开发目录文件。Android、OHOS 使用同一暂存入口。
- **独立读取。** 项目 `npk-tool scan` 在实际暂存的 `ImagePacks2` 中解析 27,195 个 IMG、4,056,811 帧元数据，取 1,310 个像素样本。三个内嵌 NPK 另验 24 个 IMG、27 帧和 3 个样本。两次扫描均无错误。这不覆盖逐帧像素、完整安装或实体设备游玩。

### 来源与可达性

本次读取本机 Citris-60 的 703 个 ImagePacks2 归档，按[版本记录](../versions/README.md)校验原包或已登记的维护版本。原包中同名的多条记录按包名和索引分别比较。27,198 个外部 IMG 的正文摘要与来源一致。另 2 张 `pvp_tournament02.img` 和 `revision.img` 由仓库已有的 `pvp_90cn.npk` 提供，Citris-60 无对应路径，本次没有引入其他版本的新素材。

- 固定 EXE 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。NPK 读取依据见 [0x00B81BB0、0x00B82430](npk-img.md)。
- 项目宽屏 `Script.pvf` 的 SHA-256 为 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`，共 140,175 条。按二进制 ANI 路径表和脚本文本扫描，另用 CHR、LAY、EQU 展开装备变化。13 份空 ANI 与 22 份文本样例无法按二进制表解析，均未在当前采集清单登记。文本样例另按文本扫描。`stringtable.bin` 没有作为脚本解析。`ChannelScript.pvf` 是独立频道表。
- Rust 字面路径及开场漫画、导航菜单、四向施法头像框、MOB 死亡图集共 198 种，全部有提供者。普通装备展开 2,420 种，全部具备。装扮展开 19,079 种，其中 202 种在原包也不存在，与 `avatar-equipment-runtime.json` 登记的缺失项相符。
- 首轮全 PVF 有 1,092 个字面 IMG 路径在原包存在、在当时的图包未登记。新增 33 个后，重新扫描剩余 1,059 个。其中直接见于现有图包清单所列脚本的有 11 个。10 个为 [技能预加载](../../crates/game/src/skill.rs)字段，当前未找到由这些字段请求绘制的路径。另一个是 `npcface03.img` 的小、大头像，商店和任务手册取 `faces[2]` 的弹出头像。清单已登记的 ANI 未发现原包有图而项目缺图的字面路径。556 种含变化参数的模板单列，不能按字面当作文件。
- 原包也缺少的已登记引用涉及[怪物的两个图集](../pvf-script/evidence/monster-missing-assets.tsv) `engineer_light.img`、`silverman.img`。另有[两份装备动作的无扩展名路径](../pvf-script/hellparty-resources.md) `Monster/CosmoFiend/v`。这些路径不计入已打包数。

首轮 1,092 个候选按 IMG 在 `sprite/` 下的首级目录分组。每个路径只计一次，同一图集可供多份脚本引用。

| 目录 | map | character | creature | monster | interface | common | item | temp | pet | worldmap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 路径数 | 400 | 152 | 146 | 128 | 114 | 84 | 61 | 4 | 2 | 1 |

## 逐项审查与补包

先从原包路径与每个直接引用的脚本出发，反查登记编号、动作与附层、创建者、死亡或销毁时的后继。再按客户端实际走的槽位、变化参数、加载组和播放条件取舍。特别检查了 2,732 个 KEY、214 个 AIC、7,568 个 ACT、2,321 个 PTL 及 1,908 个 MAP。1,354 份登记 MAP 的物件摆放可解析，另有 14 份未登记旧样例按原文核对。角色和通用目录另查了装备变体、APC、技能预载与特效分级表。

**补入 33 张。** [采集器](../../tools/battle_object_resources.py) 从 138 份声明及动画追到 38 张图，5 张已有提供者。其余 33 张从 15 个 Citris-60 来源 NPK 选取，沿用 `collect_maps` 和维护脚本重封。项目宽屏 MAP 12013 的坐标和原档不同，两版逐一展开后的依赖一致。没有改动原版目录、PVF、怪物摆放、地狱派对概率或技能效果。

| 实际入口 | 新图数 | 脚本、消费者与限制 |
| --- | ---: | --- |
| 地狱派对 APC 5613 | 4 | MAP 60020、60026、60029 第 2 波第 33 组。a.key、spiresub.key 创建 8092、8093，粒子复用 Belzebuite 的吐息、雷电和粒子图。 |
| 地狱派对 APC 25624 | 2 | MAP 60033、60034、60035 第 2 波第 55 组。jump、combo、follow 创建 8088，主体和末动作引用飞蝠与销毁粒子。 |
| APC 613、10302 | 2 | BlueFace2 的 f/g/h 创建 8065。FlameMan 的 s/d 请求 8368、8369，动作主体取飞瓶第 3 帧。后者有自毁条件，未确认可见时长。 |
| 直接装入指定 MAP | 6 | 232 的石塔，12013 的花丛，12009 的石块及 12001 等地图的石像破坏粒子。DGN 3 迷宫未选中该图，DGN 100 不走普通入口。 |
| 地图物件 | 4 | 1 号工厂的烟、21 号地裂、847 的门、1065 的主体和消失动画。21 号有主体，`MapObject::create` 不再读取字符串表的幽灵粒子。 |
| 临时武器和符文柱 | 8 | 1086 换武器，创建 51324 至 51326。见下文。 |
| 飞行、落地与销毁 | 7 | 30017、30101 的两种蛛网各两张。60004、60006 在销毁时分别创建 60005、60007，新增三张。60007 未切换至两个额外动作。 |

APC 链沿 [地狱派对分组](../../crates/pvf/src/town/hellparty.rs)、[战斗更新](../../crates/client/src/dungeon/combat.rs) 和 [spawn_key、create_object](../../crates/game/src/dungeon/battle/apc/creation.rs) 到 `ObjectDefinition::load`，核对 AIC 的 `[limit passiveobject]` 及已有 APC 回放的请求。地图和战斗对象经 [MapObject::create](../../crates/client/src/map_objects.rs)、[物件工厂](../../crates/game/src/passive_object/factory.rs) 和 [销毁处理](../../crates/game/src/passive_object/lifecycle.rs) 核对。19 张图已有独立分支，可在指定物件或换装测试中使用，仍未证实普通游戏中的自然生成。

**首轮余下 1,059 张。** 当时其中 1,038 张没有使用该图的消费者。例如 23 张塔楼插图只保留在 MAP 的 `map_loading_image_path` 字段，过场读取 DGN 指定的 `cutscene_image`。附魔保留卡片大图名称，窗口取材料名称和控件。首次审查只跟踪了商城的试穿模型，后续已核实并接入礼包预览窗。后续经独立入口确认了 66 张称号与表情图，现已更新审查表。另有 18 张仅可在通用物件示例中指定编号，未找到游戏内的创建者。OBJ 8850 的 3 张 Queen_Soul 自定义动作图，强制推进到 4,980 毫秒仍未切入该动作。这 21 张保留为未确认入口，暂不打包。

**发行和迁移。** [公共地图挂载组](../../crates/client/src/dungeon.rs) 新增 `dungeon-object-layers-resources.json`。新 NPK 共 450,073 字节，文件名里的 SHA-256 为 `ccaebd6bf454caebda145963877a3f91d534ae9ad441d51dceed89de6fc83421`。生成目录按项目规则被 Git 忽略，换机需要一同迁移清单和图包，或用上方采集器重建。发布校验同时核对 138 个脚本的摘要和实际挂载组。移走整份清单及 NPK 的故障模拟已被拦截。

### 称号、气球与聊天表情

按 [201 个称号的逐项记录](../pvf-script/evidence/title-resources.tsv) 核对 EQU、主动画、图标、气球与表情。主动画和图标沿用现有装备清单。两份增量清单由[原包核对工具](../../tools/title_resources_audit.py)从本机 Citris-60 选择条目。IMG 沿用原始名称与正文，脚本仍直接读取 PVF。

| 清单 | 原包与选择 | 调用位置 |
| --- | --- | --- |
| `title-extra-resources.json` | `sprite_item_title.NPK` 中 57 张，545 帧。气球 52 张，GradeB、GradeC、GradeD、PowerUpParty 各 1 张，突破极限 1 张 | [角色称号与气球](../../crates/client/src/appearance/title.rs) |
| `emoticon-resources.json` | `sprite_interface_emoticon.NPK` 中 10 张，10 帧。表情 31 至 39 各一张，另有共用底图 | [称号聊天表情](../../crates/client/src/game_ui/emoticon.rs) |

- 26032「突破极限」的原词条为 Limit Breakthrough。ANI 写 `limit_breakthrough.img`，原包第 98 项实际为 `limit_breakthoguh.img`，正文 SHA-256 为 `ea3c8466f057e14a67b07b06af390c616dd40601c55364295a054fad538c1e08`。首帧字形可辨「己の限界を超えた者」。图集画布 86×16，0 至 15 帧逐一吻合脚本请求，末帧为空帧。项目在增量清单 `image_aliases` 明确登记这一对拼写，仅指向同包已校验的原图。未证实原版程序也会修正该拼写。该项不属于首轮 1,092 个同路径候选。
- `etc/titleballooninfo.etc` 共 47 行，54 个编号。50 个注册称号引用 73 份不同 ANI。未注册的 26096 至 26099 共用另外四份 ANI，原包缺少 `warrior_arad_jp_neko.img` 和 `warrior_arad_jp_daruma.img`。保留原表，不生成对应装备。
- 主动画越界的 26067、26119、26149 沿用原始帧号和延时，运行时越界图像使用 `town-player-resources.json` 已提供的 `sprite/interface/base.img` 第 91 帧。该帧为 24×24 红叉。26495 的两份同名 ANI 正文均与本版头布局不符，原包未发现 `welcome_of_seria.img`，图标 `title.img` 第 546 帧也超出原图集 181 帧。另八份 EQU 未声明主动画。

使用 `python tools/title_resources_audit.py --check` 对照原档及项目副本。仅有重建目录时，`python tests/test_title_resources.py` 核查项目脚本、所有增量帧、已挂载音效和审查记录。

### 1086 的换装和符文柱

[罪恶布法罗安佩特 1086](../pvf-script/monster-ai-899.md) 的 [换装和柱体](../../crates/game/src/dungeon/battle/rune.rs) 在退出攻击时使用三份临时装备与 51324 至 51326 三个对象。按 7E0FE0、7E0630 至 7E0787 的既有证据追到 EQU、OBJ、ANI 和图层消费者，已从原包补齐 **8 个 IMG** 并核对实际引用帧。

| 来源 NPK | 已补入的图集 |
| --- | --- |
| `sprite_monster_crimebuffalo_equipment.NPK` | `crimebuffaloartifacterblack.img`、`crimebuffaloartifacterblue.img`、`crimebuffaloartifactergold.img` |
| `sprite_monster_crimebuffalo_crimebuffaloartifacter.NPK` | `artifacterblackrune.img`、`artifacterbluerune.img`、`artifactergoldrune.img`、`magiccircle_glow.img`、`stack_glow.img` |

检查 1,908 份 MAP 中出现该编号的记录，未找到该怪物的地图摆放或已证实的召唤入口。现有逻辑测试能强制生成。本次只补充已有分支使用的图集。未改出生和声音，关联的 `R_ATI_STICK` 声音仍未登记。另有 [702 的破甲碎片](../pvf-script/skycastle-expeller-visual.md) 只确认构造时缓存，未确认播放。

## 回归

- [物件图包检查](../../tests/test_battle_object_resources.py) 核对 1,092 行判定、完整 KEY 的创建请求和 33 张 IMG 的全部 267 帧，动画实际引用 201 个不同的图集帧。新增 IMG 的正文与原包一致。
- 独立构造 `ObjectWorld` 并按 0、16、32、100、500 毫秒取样。8065、8088、8092、8093 进入对应的主体动画，8368、8369 分别进入 Command1、Command2。30017、30101 到 32 毫秒时由飞行换到落地。此时主动销毁 60004、60006，观察到 60005、60007 的主体。51324 至 51326 各有两条发光附层。以上没有覆盖完整的 APC 对局和销毁条件。
- [物件与指定地图测试](../../crates/client/src/dungeon/object_images_test.rs) 用共享地图清单读取新增图的实际帧。独立地图测试先按正常入城流程装入城镇资源，再以 `Canvas::desktop()` 绘制 232、12013、12009 和 12001。省略入城清单时，232 的草丛会缺少 `town-area-resources.json` 已提供的 `grass1mirkwood.img`。没有为此重复打包。

- [Python 图包故障测试](../../tests/test_client_images.py) 和 [Windows 暂存测试](../../tests/test_windows_staging.py) 检查整组丢失、未登记条目、摘要错误、重复和安装文件差异。
- [读取顺序](../../crates/client/src/assets_test.rs) 和 [决斗场](../../crates/client/src/dungeon/pvp/team_render_test.rs) 的回归用全新 Assets。斗志表盘经实际场景绘制，其余 8 条 ANI 经决斗装图后逐帧读取，未逐一施放技能。修炼场和余次界面复查使用 `Canvas::desktop()` 宽屏画布。
