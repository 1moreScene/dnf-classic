# .ani 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：78727；解密后总字节数：16265808；带词法诊断文件：0。

本表统计文本标签拼写与位置。`[FLIP TYPE]` 的 1、2、3 分别沿水平、垂直、双轴展开纹理，实例可在运行时覆盖。两种 ANI 的字段、参数与验证范围见 [ANI 格式与证据](../../ani.md)。

内容分类 `binary_ani_error`：103 个文件。示例：

- passiveobject/character/gunner/animation/veiledcut/fastknee2.ani
- passiveobject/actionobject/monster/dimensiongate/bakal/nagor/animation/devilstormloop.ani
- passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/animation/start_pointmark.ani

内容分类 `binary_ani_parsed`：78589 个文件。示例：

- passiveobject/monster/ghoul/animation/skullbombsub.ani
- passiveobject/actionobject/monster/lizard_man/animation/event_thunder_all6.ani
- equipment/character/mage/weapon/spear/beamspeard1/damage1.ani

内容分类 `empty`：13 个文件。示例：

- monster/act8/woodendoll_ng/animation/weapon/swordman_attack2.ani
- monster/newmonsters/blood_an/goblin_chariot/animation/goblin_c/wp/spearattack_w.ani
- monster/newmonsters/blood_an/goblin_chariot/animation/goblin_c/hat/spearattack_h.ani

内容分类 `text_lexed`：22 个文件。示例：

- monster/newmonsters/goblin/action_sample/animation/title.ani
- monster/newmonsters/goblin/action_sample/animation/coinptl.ani
- monster/newmonsters/goblin/action_sample/animation/attack1.ani

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [ATTACK BOX] | 3 | 2 | monster/newmonsters/goblin/action_sample/animation/attack1.ani:27 | 见文本 ANI 结构统计 |
| [DAMAGE BOX] | 46 | 10 | monster/newmonsters/goblin/action_sample/animation/attack1.ani:7 | 见文本 ANI 结构统计 |
| [DELAY] | 82 | 22 | monster/newmonsters/goblin/action_sample/animation/title.ani:7 | 见文本 ANI 结构统计 |
| [FRAME MAX] | 22 | 22 | monster/newmonsters/goblin/action_sample/animation/title.ani:2 | 见文本 ANI 结构统计 |
| [FRAME000] | 22 | 22 | monster/newmonsters/goblin/action_sample/animation/title.ani:4 | 见文本 ANI 结构统计 |
| [FRAME001] | 17 | 17 | monster/newmonsters/goblin/action_sample/animation/title.ani:9 | 见文本 ANI 结构统计 |
| [FRAME002] | 9 | 9 | monster/newmonsters/goblin/action_sample/animation/title.ani:14 | 见文本 ANI 结构统计 |
| [FRAME003] | 9 | 9 | monster/newmonsters/goblin/action_sample/animation/title.ani:19 | 见文本 ANI 结构统计 |
| [FRAME004] | 9 | 9 | monster/newmonsters/goblin/action_sample/animation/title.ani:24 | 见文本 ANI 结构统计 |
| [FRAME005] | 6 | 6 | monster/newmonsters/goblin/action_sample/animation/title.ani:29 | 见文本 ANI 结构统计 |
| [FRAME006] | 4 | 4 | monster/newmonsters/goblin/action_sample/animation/title.ani:34 | 见文本 ANI 结构统计 |
| [FRAME007] | 4 | 4 | monster/newmonsters/goblin/action_sample/animation/title.ani:39 | 见文本 ANI 结构统计 |
| [FRAME008] | 4 | 4 | monster/newmonsters/goblin/action_sample/animation/title.ani:44 | 见文本 ANI 结构统计 |
| [FRAME009] | 4 | 4 | monster/newmonsters/goblin/action_sample/animation/title.ani:49 | 见文本 ANI 结构统计 |
| [FRAME010] | 1 | 1 | monster/newmonsters/goblin/action_sample/animation/title.ani:54 | 见文本 ANI 结构统计 |
| [FRAME011] | 1 | 1 | monster/newmonsters/goblin/action_sample/animation/title.ani:59 | 见文本 ANI 结构统计 |
| [IMAGE POS] | 90 | 22 | monster/newmonsters/goblin/action_sample/animation/title.ani:6 | 见文本 ANI 结构统计 |
| [IMAGE ROTATE] | 9 | 9 | monster/newmonsters/goblin/action_sample/animation/overturn.ani:6 | 见文本 ANI 结构统计 |
| [IMAGE] | 90 | 22 | monster/newmonsters/goblin/action_sample/animation/title.ani:5 | 见文本 ANI 结构统计 |
| [INTERPOLATION] | 28 | 10 | monster/newmonsters/goblin/action_sample/animation/coinptl.ani:7 | 见文本 ANI 结构统计 |
| [LOOP] | 3 | 3 | monster/newmonsters/goblin/action_sample/animation/title.ani:1 | 见文本 ANI 结构统计 |
| [SHADOW] | 1 | 1 | monster/newmonsters/goblin/action_sample/animation/coinptl.ani:1 | 全局默认开启。帧内的 0 或 1 从进入该帧开始切换阴影，未声明时沿用实例状态。见[角色投影](../../../resources/options.md#角色阴影和地面倒影)。 |

## 文本 ANI

扫描 22 个文本 ANI，22 个完整解析，共 90 帧，0 个记录格式诊断。词法分类 `text_lexed` 与结构统计分开保存，详见上级 `inventory.json` 的 `text_ani`。

## 二进制 ANI

扫描 78692 个二进制 ANI；78589 个完整解析并重编码逐字节一致，103 个记录格式诊断；已解析帧数 394403。

编号和载荷布局的同版本 EXE 证据见 [ani.md](../../ani.md)。浮点数保留原始 IEEE 754 位，参数顺序和重复记录均保留。

| 区段 | 编号 | 原始标签 | 次数 | 文件数 | 首个位置（原始字节偏移） |
| --- | --- | --- | ---: | ---: | --- |
| box | 0x0E | [DAMAGE BOX] | 53259 | 10557 | monster/newmonsters/goblinkingdom/kinggalok/animation/shirts/stay.ani:0x42 |
| box | 0x0F | [ATTACK BOX] | 19193 | 4410 | passiveobject/monster/ghoul/animation/skullbombsub.ani:0x2F |
| frame | 0x0A | [INTERPOLATION] | 20835 | 6762 | monster/bantu/bmlanimation/beastaura/upline-t.ani:0x51 |
| frame | 0x0B | [GRAPHIC EFFECT] | 73221 | 12772 | passiveobject/actionobject/monster/lizard_man/animation/event_thunder_all6.ani:0x56 |
| frame | 0x0C | [DELAY] | 390808 | 78502 | passiveobject/monster/ghoul/animation/skullbombsub.ani:0x71 |
| frame | 0x0D | [DAMAGE TYPE] | 14115 | 2214 | equipment/character/gunner/at_custom/skill_subweaponstuckdown/aerialknee.ani:0x85 |
| frame | 0x10 | [PLAY SOUND] | 446 | 373 | creature/rat_female/animation/speedup.ani:0x42 |
| frame | 0x11 | [PRELOAD] | 18 | 6 | passiveobject/mapobject/trap/animation/vehemoswen1_damage.ani:0x5C |
| frame | 0x17 | [SET FLAG] | 11 | 7 | passiveobject/actionobject/monster/agamemnon/animation/exp/atnenguardexplosionbase.ani:0xF5 |
| frame | 0x18 | [FLIP TYPE] | 902 | 102 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/animation/drive_ee1.ani:0x65 |
| frame | 0x19 | [LOOP START] | 7 | 7 | passiveobject/actionobject/monster/dimensiongate/blackearth/berias/animation/landing1_e.ani:0x48 |
| frame | 0x1A | [LOOP END] | 7 | 7 | passiveobject/actionobject/monster/dimensiongate/blackearth/berias/animation/landing1_e.ani:0xB6 |
| frame | 0x1B | [CLIP] | 45 | 12 | passiveobject/actionobject/monster/chiefsars/animation/tomb_chain_destroy.ani:0x6A |
| frame | 0x07 | [IMAGE RATE] | 30394 | 6724 | passiveobject/actionobject/monster/lizard_man/animation/event_thunder_all6.ani:0x4C |
| frame | 0x08 | [IMAGE ROTATE] | 14898 | 6536 | equipment/character/gunner/avatar/pants/pants_d/overturn.ani:0x57 |
| frame | 0x09 | [RGBA] | 36069 | 8745 | monster/bantu/bmlanimation/beastaura/upline-t.ani:0x4B |
| global | 0x00 | [LOOP] | 13984 | 13984 | equipment/character/mage/avatar/hair/hair_a/rest.ani:0x43 |
| global | 0x01 | [SHADOW] | 13530 | 13530 | passiveobject/actionobject/monster/lizard_man/animation/event_thunder_all6.ani:0x3B |
| global | 0x12 | [SPECTRUM] | 123 | 123 | monster/newmonsters/aradman/grim_yorkshire/animation/attack.ani:0x24 |
| global | 0x03 | [COORD] | 9 | 9 | monster/newmonsters/heaven/mechanicgiselle/zx_5_gamma/animation/laser.ani:0x44 |

所有格式诊断保留路径、条目 SHA-256 和错误位置，见上级 `inventory.json` 的 `binary_ani.errors`；这些条目不计作已支持，也不自动修复或套用其他版本布局。
