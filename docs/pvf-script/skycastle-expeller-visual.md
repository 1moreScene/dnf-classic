# 天空之城驱逐者的起身与破甲画面

本页使用 Citris-60 1.1.0 的 `raw-exe/DNF.exe`（SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）及 `Script.pvf`（SHA-256 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`）。副本和原始放置行见[天空之城清单](evidence/skycastle-expellers.json)，触发条件及收发流程见[驱逐者的起身与破甲](skycastle-expeller.md)。

## 主体与部件

`80CEC0` 推进入场动作，`80CFE7` 恢复暂停的时钟，`80D034…80D15D` 完成装配、恢复待机、提交声音并设置缩放。六种 MOB 都从 `[etc motion]` 原槽 4 读取一份独立起身动画，共 12 帧，每帧 200 ms。刚开始只画一层正面铠甲。起身动画播放完毕后才画待机主体和其余 EQU 层。

| MOB | 起身 ANI | 该 ANI 实际指定的 IMG | 站立时主体和装备总层数 |
|---|---|---|---:|
| 700 驱逐者 | ExpellerWakeUp.ani | ExpellerWakeUp.img | 7 |
| 701 斧之驱逐者 | AxeExpellerWakeUp.ani | AxeExpellerWakeUp.img | 7 |
| 702 天之驱逐者 | HeavenExpellerWakeUp.ani | ExpellerWakeUp.img | 8 |
| 704 勒格恩 | LegionExpellerWakeUp.ani | LegionExpellerWakeUp.img | 7 |
| 705 侍剑骑兵 | TSMExpellerWakeUp.ani | TSMExpellerWakeUp.img | 7 |
| 50063 阿克雄 | AxionExpellerWakeUp.ani | ExpellerWakeUp.img | 8 |

原包另有 HeavenExpellerWakeUp.img 和 AxionExpellerWakeUp.img。702 的 `813DF3…813E19` 和 50063 的 `814AB9…814AE1` 均调用 `4BF900` 装入槽 4。在已查的构造与起身链中未发现用同名 IMG 替换 ANI 引用的操作。四份实际图集的第 0 帧和第 6 帧解码后像素相同，离屏回放取第 8 帧观察变色。

## 破甲和受击

`80D170`、`80D320` 影响实例图像位置，`4C85B0` 按装备槽卸下部件。700、701 先失去帽子与头部（槽 0、1），再失去护腕（17），最后失去鞋（14）。最后一段保留的各层图像位置 Y 加 40，脚底世界坐标不随贴图移位。原 `80F130` 和 `80FA2E` 从实例 `+3048` 提交粒子，起点 Z 加 65，交给 `520160`。705 非 STUCK 受击可以出现碎片，但保留装备。

| 触发 | PTL | ANI | IMG |
|---|---|---|---|
| 700 破甲、705 命中 | ExpellerBrokenParts.ptl | BrokenParts1、BrokenParts2 | ExpellerShattered1、ExpellerShattered2 |
| 701 破甲 | AxeExpellerBrokenParts.ptl | BrokenParts3 | AxeExpellerShattered |

702 的 HeavenExpellerBrokenParts.ptl 引用 BrokenParts4.ani，来自构造阶段的资源装配。该类关闭破甲，未证实发射路径，未额外重封 HeavenExpellerShattered.img。四份起身图集和两份普通碎片沿用 `dungeon-special-rooms` 和 `dungeon-underfoot`。新补的斧之驱逐者碎片从原 `sprite_monster_soldier_passiveobject.NPK` 选取，IMG SHA-256 为 `67df4e66f1b8fc58be251565a537be00be24153f3afad20b4da56d919144c3b5`。由 `tools/monster_equipment.py` 的粒子引用收集并通过 `dungeon-monster-equipment` 挂载。

`R_EXPELLER_ALIVE` 在原版 audio.xml 中指向 `EXPELLER_ALIVE_01`、`EXPELLER_ALIVE_02`。检查本机原版 46 个 SoundPacks 归档，未见 XML 指定的 `sounds/mon/act2/expelleramb_alive_01.wav` 和 `expelleramb_alive_02.wav`。保留原始标签和缺失记录。路径不同的 `expeller_alive_01.wav`、`expeller_alive_02.wav` 没有用作替代。

`80B715` 所用 `R_EXPELLER_AMB_LOOP` 同样指向未找到的 `expelleramb_01.wav` 至 `expelleramb_04.wav`。包内另有 `expeller_amb_01.wav` 至 `expeller_amb_04.wav`，保留 XML 声明，未自动替换。步行声 `AMOR_AMB_LOOP` 与斧击附加音 `SUPERARMOR` 的声明路径可解析。

## 验证

运行 `.venv/bin/python tests/test_expeller_visual.py -v`。Python 从原 MOB 和 PTL 引用逐帧解码七张 IMG。客户端在 MAP 2203、4605、4607 分别取原始行，保留单个怪物测试接收端时钟。对照左右朝向、起身第 0、8、11 帧及完成后的装备层，逐层检查可见性、图像位置和局部重绘。700、701 通过设置实例 HP 检查三个阶段，705 经一次实际 13h 命中回调检查粒子。单独隐藏目标层或粒子后比较像素。输出在 `artifacts/expeller-visual/render/`。这些画面用于隔离怪物表现，未开启同房动态机关，未与原客户端逐帧比对或在不同设备上联机验收。
