# TWN、城镇 MAP、TIL 与场景 OBJ 外观声明

本次依据固定 `raw-exe/DNF.exe`（SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`、基址 `0x00400000`）读取契约实现城镇场景。该 EXE 是本地清理候选文件；静态证据不证明未经修改的发行程序行为，也不替代运行原客户端的比较。

机器记录和逐指令记录见 [town-exe.json](../resources/evidence/town-exe.json)、[town-exe.txt](../resources/evidence/town-exe.txt)，使用 `python tools/town_evidence.py --check` 核对。运行时直接读取 `dnf-client/Script.pvf`，没有提取脚本目录或写入新的地图声明。

## TWN

`Town::parse` 支持本版本全部 TWN 标签；`town/town.lst` 保持原编号与路径关系。`0x9203B0` 解析区域记录；`0x411616..0x41168B` 从选角响应读取城镇编号，按有序区域表找到第一个类型为 `[gate]` 的区域。

| 标签 | 参数 |
| --- | --- |
| `[name]` | 一个文本或字符串表引用 |
| `[entering title]` | 相对于当前 TWN 目录的 ANI 路径。标题原点放在 (320, 240) |
| `[cutscene image]` | 相对于 `sprite/` 的 IMG 路径和一个整数帧号。城镇下的 MAP 共用这份[入城过场](../resources/town-areas.md#入城过场)声明 |
| `[dungeon what must be cleared]` | 一个整数 |
| `[area]` … `[/area]` | 区域编号、MAP 路径、可选的反引号 `[minimap rect]`/`[/minimap rect]` 及四整数矩形、区域类型、后续整数参数 |

区域类型保留 `[normal]`、`[gate]`、`[fishing place]`、`[pub]`、`[dungeon gate]`、`[safe zone against a]`、`[safe zone against b]`。类型字符串有反引号，与段落标签不同。登录使用 `[gate]` 的两个坐标。`[dungeon gate]` 的首个参数是 [WDM](wdm.md) 编号。过门后的实际位置通过目标地图反向记录求得。

## MAP

`Map::parse` 共用下列城镇和场景记录，未知标签返回错误。地下城归属、通道、起始区域、怪物和特殊模式记录见[地下城 MAP](dungeon-map.md)。[全量标签清单](generated/types/map.md)保留词法统计。

| 标签 | 参数 |
| --- | --- |
| `[player number]` | 两个整数 |
| `[pvp start area]` | 十二个整数 |
| `[pvp practice start area]` | 八个整数，保留练习区域声明 |
| `[shadow type]` | 一个带反引号的原始值，此版本城镇中为 `[mirror]` |
| `[guild agit entrance info]` | 六整数一组，以 `[/guild agit entrance info]` 结束。目标区域查找会访问此表 |
| `[type]` | 一个原始类型字符串 |
| `[tile]`、`[extended tile]` | 相对 TIL 路径列表，分别用对应闭合标签结束 |
| `[far sight scroll]`、`[middle sight scroll]`、`[near sight scroll]` | 一个横向滚动百分比整数；`0x8F5600` 的默认值均为 100 |
| `[background animation]` | 每行含 ANI 路径、层类型、层内位置，以对应闭合标签结束。`0x8EE833` 仅将 `[below]` 判为下层 |
| `[animation]` | 每行：ANI 路径、层类型、X、Y、Z，`[/animation]` 结束 |
| `[town movable area]` | 每行六个整数，保留区域矩形和目标城镇/区域编号 |
| `[virtual movable area]` | 每行四个整数 |
| `[passive object]` | 每行对象编号、X、Y、Z |
| `[NPC]` | 每行 NPC 编号、方向字符串、X、Y、Z |
| `[sound]` | 声音名称列表 |
| `[map name]` | 文本或字符串表引用 |

`0x899760` 的层类型为 `[close]`、`[normal]`、`[bottom]`、`[closeback]`、`[middleback]`、`[distantback]`、`[cover]`。公共绘制顺序、相机和对象生命周期见[房间场景](../resources/seria-room.md)。运行时消费普通和扩展图块、背景动画平铺、MAP 动画、被动对象初始外观、通行区域和门。NPC、声音、练习和镜面阴影声明保留。坐标、绘制和网络消费者见[城镇区域、门和地下城选择](../resources/town-areas.md)。

### 背景动画的横向平铺

`0x4911EC..0x491218` 用首帧 IMG 画布宽乘横向缩放，得到每条背景声明固定的平铺周期。`0x48FC50` 按层和上下顺序取出动画与周期，先在 `0x48FCEA` 调用 `0xADABE0` 更新动画。`0x48FD1B..0x48FD70` 取当前帧的横向位移与缩放相乘，叠加该层滚动余数，从左边界起按周期调用 `0xAD9230`，直到下一列左边界达到 640。各列共用当前帧，移动镜头时仍由同一条 MAP 声明继承播放时间。静态证据见[区间摘要](../resources/evidence/town-area-exe.json)和 REA 记录 `ev_671a936f8bc6f5f5a198addad516659f849e53a1847f373eb34dc32b6bbd997e`。

`map/commonanimation/` 下的 `fog.ani`、`pfog.ani`、`fogmild.ani` 和 `fogsub.ani` 在 40 秒内从 0 插值到 −640。只按首帧决定列数会在动画左移时漏画右边的下一列。`python tests/test_map_background.py` 读取 PVF 并在决斗场和地下城地图上对比局部重绘与独立平铺的整帧像素，未运行原版客户端逐帧比对。

同一 PVF 的 `fogmove70.ani` 在 100 秒内从 0 移到 −600，也使用 640 宽的 `Fog.img`。每列共用同一插值位置，保留脚本指定的循环终点。另有上下移动的海面渐变和改变缩放的远景，均用首帧周期。`tests/test_map_background.py` 扫描项目宽屏 PVF 中 1,908 份 MAP 的 2,966 条背景声明，按 ANI、图层、上下位置和滚动率合并为 159 组可加载配置，选取本机 Citris-60 的 79 个 IMG 在临时包离屏验证。29 份未登记 MAP 的 57 条声明缺失 ANI，涉及 `map/odesa`、`map/deadtower/sample`、`map/hendonmyre/jap_replace` 和两份 `mapsample.map`。测试检查这些缺失引用未进入当前 MAP、TWN 登记范围。

### 逐块摆放的远景和中景

`0x51F380` 按 `[animation]` 各行的层、X、Y、Z 创建独立对象，见[城镇指令记录](../resources/evidence/town-exe.txt)。以下为项目针对原始坐标错位的显示修正，未在原版 EXE 中证实自动纠偏。只调整本地绘制锚点，PVF、声明顺序、实例数量和生命周期不变。

| MAP | 核对依据 | 显示修正 |
| --- | --- | --- |
| `golemtower/(2,1)2008.map` | 同组 `(4,1)2015.map` 的 SCloud，54 秒横移 631。IMG 画布宽 640，裁剪后宽 631 | 内部锚点 (255,200) → (253,201) |
| `sepa/n2012.map`、`sepa/hell_sepalow.map`、`sepa/n2211.map` | 同组 `b2201.map` 的 DCloud，52,644 毫秒横移 640，裁剪后宽 640。这三份 MAP 未列入当前地图表 | 前两份 (859,198) → (910,200)，后一份 (1557,204) → (1550,200) |
| `charnakridge/5610.map` | 上方画布高 999、Y 为 −100。下方三块以 721 为间距，Y 加世界原点为 779 + 120 = 899，与上方底边一致 | 两端 (124,774)、(2885,779) 对齐到 (0,779)、(2884,779) |

横移云层只在同层同 ANI、移动距离与像素宽一致、首尾及其余锚点确定唯一内部偏差时修正。上下接合的静态远景另需上下画布等宽、下方中间列和上方边界一致。测试分别比较正常云层排布和扩展地图底部的实际像素。普通摆件和独立前景不按此规则平铺。

## TIL

`Tile::parse` 支持本版本全部三个标签，原路径与重复图像记录保持不变。

| 标签 | 参数 |
| --- | --- |
| `[IMAGE]` | IMG 路径、整数帧号；允许重复与空路径 |
| `[tile type]` | `[basic]` 或 `[extended]`；缺省 `[basic]` |
| `[pass type]` | 十四列整数记录，按原始顺序保留 |

`0x8EB890` 每行先读一个整数，再读十三个；`0x4918C0` 按普通图块数量乘 224 计算横向范围。实际十份 TWN 均通过；1777 份 TIL 中 1776 份完整，`passiveobject/mapobject/pathgate/act7/dayfield/tile/downdoor.til` 的原始通行整数为 198 个，不能组成十四列完整记录。该条目明确失败，不补零或忽略，固定摘要和诊断见 [town-script-diagnostics.json](evidence/town-script-diagnostics.json)。它不在赛利亚房间引用链中。

`pvf-tool town-verify dnf-client/Script.pvf` 遍历全部 TWN/TIL，打印诊断并在存在诊断时返回非零；自动化测试核对已知诊断的路径、错误和原始正文摘要，新增差异继续失败。

## OBJ 外观记录

`ObjectVisuals::parse` 支持本次场景对象使用的 `[layer]`、`[basic motion]`、`[string data]`/`[/string data]`、`[int data]`/`[/int data]`、`[name]`。这是外观声明范围，不是完整 OBJ 语义支持。

整数列表与字符串列表的关系由对象类型决定，不能全局套用。`0x610710` 中编号 690 的分支创建 `CNGuildAgitEntrance`；其 `0x61DCD0` 以每个字符串对应两个整数读取动画附件。第一整数为模式：初始创建模式 0、1，模式 2 等待公会入口状态改变；第二整数进入公共动画变化参数，不当作 ANI 帧号。当前两个启用路径都没有变化占位符。

`0x61DB00` 初始关闭，`0x61DC80` 查询 `0x577300` 后通过 `0x61DBA0` 改变附件。运行时只消费当前无公会世界会话的初始关闭外观；公会网络、访问条件、开门切换及传送结算未实现。未知对象类型返回错误，不套用编号 690 的语义。

## 城镇门的教程对话

- `etc/tutorialinfo.etc` 的 `[tutorial info]` 依次包含编号、位置、对话数、标题和对应数量的对话文本引用（`0xA7BFD7`）。`[stamina recover dialog]` 按顺序保存文本引用。
- `etc/dialogwindowimageindex.etc` 的 `[npc image index pair]`、`[apc image index pair]` 和 `[monster image index pair]` 各含一个 IMG 路径和一组有符号整数对（`0xA13F09`）。各段以对应的结束标签收尾。教程 19 的 `<npc::1>` 指向 NPC 图集第 0 帧，显示时去掉前缀（`0xA10F58`、`0xA11380`）。
