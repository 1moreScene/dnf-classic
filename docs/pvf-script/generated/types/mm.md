# .mm 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：4；解密后总字节数：24008；带词法诊断文件：0。

四份 MM 由 MiniMap 读取。区域投影和名称查询的使用范围见[底栏菜单和窗口](../../../resources/hud-navigation.md)。

内容分类 `text_lexed`：4 个文件。示例：

- region/minimap/warfare.mm
- region/minimap/arad.mm
- region/minimap/heaven.mm

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/area] | 75 | 4 | region/minimap/warfare.mm:31 | 结束 `[area]` 段。 |
| [/image] | 3 | 3 | region/minimap/warfare.mm:8 | 结束 `[image]` 段。 |
| [/job] | 76 | 3 | region/minimap/arad.mm:904 | 结束 `[job]` 段。 |
| [/npc] | 80 | 4 | region/minimap/warfare.mm:125 | 结束 `[npc]` 段。 |
| [/role] | 69 | 4 | region/minimap/warfare.mm:124 | 结束 `[role]` 段。 |
| [/shop] | 76 | 3 | region/minimap/arad.mm:905 | 结束 `[shop]` 段。 |
| [/town] | 12 | 4 | region/minimap/warfare.mm:116 | 结束 `[town]` 段。 |
| [/world] | 23 | 3 | region/minimap/arad.mm:754 | 结束 `[world]` 段。 |
| [area] | 75 | 4 | region/minimap/warfare.mm:12 | 城镇内的区域，包含编号、类型、两个矩形和零到多个 NPC 坐标。 |
| [background] | 3 | 3 | region/minimap/warfare.mm:5 | 背景 IMG 路径和帧号。 |
| [image] | 3 | 3 | region/minimap/warfare.mm:1 | 地图与背景两组图像，旧的 etc/minimap.mm 没有此段。 |
| [index] | 190 | 4 | region/minimap/warfare.mm:10 | 所属城镇、区域、地下城地点或 NPC 的整数编号。区域编号在所属城镇内使用。 |
| [job] | 76 | 3 | region/minimap/arad.mm:898 | 商店的职业编号列表，保留原顺序。 |
| [level] | 99 | 3 | region/minimap/arad.mm:748 | 地下城地点或商店的两个等级值，未用于开放判定。 |
| [map] | 3 | 3 | region/minimap/warfare.mm:2 | 区域地图 IMG 路径和帧号。 |
| [name] | 80 | 4 | region/minimap/warfare.mm:120 | NPC 的名称文本或字符串引用，用于名称查询与悬停。 |
| [npc] | 168 | 4 | region/minimap/warfare.mm:27 | 区域内为 NPC 编号和横纵坐标，顶层则为名称、职责、商店及技能记录。 |
| [point] | 23 | 3 | region/minimap/arad.mm:751 | 地下城地点在地图图层上的横纵坐标。 |
| [project rect] | 75 | 4 | region/minimap/warfare.mm:22 | 地图投影的两个端点，按横纵坐标排列。 |
| [real rect] | 75 | 4 | region/minimap/warfare.mm:17 | 场景坐标的两个端点，按各轴相对位置投影到 `[project rect]`，角色和 NPC 共用。 |
| [role] | 69 | 4 | region/minimap/warfare.mm:122 | NPC 的职责字符串列表。 |
| [shop] | 76 | 3 | region/minimap/arad.mm:893 | 商店编号，后接等级与职业列表。 |
| [skill] | 20 | 3 | region/minimap/arad.mm:919 | NPC 技能项按原顺序读取。0 至 5 对应职业编号，6 为通用技能，7 为偷学技能，其他值原样保留。 |
| [town] | 12 | 4 | region/minimap/warfare.mm:9 | 城镇编号与各区域记录。 |
| [type] | 75 | 4 | region/minimap/warfare.mm:15 | 区域的整数类型，保存原值，枚举含义待核对。 |
| [world] | 23 | 3 | region/minimap/arad.mm:745 | 地下城地点的编号、等级与地图坐标。编号索引 WDM，按其地下城列表匹配已接任务目标。 |
