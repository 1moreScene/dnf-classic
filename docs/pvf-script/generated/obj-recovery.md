# OBJ 严格依赖异常逐文件核对

来源和地址含义见 [OBJ 核对记录](../obj.md)。未登记表示该路径不在当前 passiveobject.lst 中。次数为短时播放装载时记录的引用错误次数，包含重复读取。最后一类发生在推进阶段。

| 编号 | OBJ 路径 | 首次异常 | 原版分支 | 次数 |
|---|---|---|---|---:|
| 未登记 | `passiveobject/actionobject/act8/monster/crokhan/wind_bullet_down.obj` | `PVF path not found: passiveobject/actionobject/act8/monster/crokhan/attackinfo/wind_down.atk` | 4ACC3C | 1 |
| 8835 | `passiveobject/actionobject/breakableobject/obstacle_tong3.obj` | `PVF path not found: passiveobject/actionobject/breakableobject/action/obstacle_tong_throw.act` | AE8B13 | 1 |
| 8402 | `passiveobject/actionobject/common/bomb.obj` | `PVF path not found: passiveobject/actionobject/common/action/bombfly.act` | AE8B13 | 1 |
| 8300 | `passiveobject/actionobject/common/throw_wp.obj` | `advance: path leaves PVF` | B33CD1 | 0 |
| 未登记 | `passiveobject/actionobject/map/dimentiongate/cosmofiend/autotile_safe_l.obj` | `PVF path not found: passiveobject/actionobject/map/dimentiongate/cosmofiend/action/_autotiletrap_poison_stay_l.act` | AE8B13 | 2 |
| 未登记 | `passiveobject/actionobject/map/dimentiongate/cosmofiend/autotile_safe_r.obj` | `PVF path not found: passiveobject/actionobject/map/dimentiongate/cosmofiend/action/_autotiletrap_poison_stay_r.act` | AE8B13 | 2 |
| 未登记 | `passiveobject/actionobject/map/ghosttrain/chiefmong_see.obj` | `PVF path not found: passiveobject/actionobject/map/ghosttrain/action/see_stay.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/map/ghosttrain/chiefmong_see2.obj` | `PVF path not found: passiveobject/actionobject/map/ghosttrain/action/see_stay.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/map/ghosttrain/ghost_boatfixing.obj` | `PVF path not found: passiveobject/actionobject/map/ghosttrain/animation/boatfixing.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/actionobject/map/towerofdespair/banner_down.obj` | `PVF path not found: map/towerofdespair_down/animation/banner.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/actionobject/map/towerofdespair/banner_up.obj` | `PVF path not found: map/towerofdespair_up/animation/banner.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/actionobject/monster/albert/tan.obj` | `passiveobject/actionobject/monster/albert/animation/tan.ani: ANI image path index out of range at 0x112` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/bakal/ashcore/firebreath.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/bakal/ashcore/action/basic.act` | AE8B13 | 2 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/bakal/bakal/oilexp.obj` | `passiveobject/actionobject/monster/dimensiongate/bakal/bakal/animation/expfloornormal.ani: ANI image path index out of range at 0x2b8` | ADB95E | 2 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/bakal/nagor/devilstorm.obj` | `passiveobject/actionobject/monster/dimensiongate/bakal/nagor/animation/devilstormloop.ani: ANI image path index out of range at 0x164` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/coin2.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/coin2.act` | AE8B13 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/coin3.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/coin3.act` | AE8B13 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/blackearth/tiamat/space_cut.obj` | `passiveobject/actionobject/monster/dimensiongate/blackearth/tiamat/animation/space_cut_hrry.ani: ANI image path index out of range at 0x1b4` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/miss.obj` | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/animation/_autotiletrap_dark_stay.ani: ANI truncated at 0xb4, need 2 bytes` | ADB748 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/start_tile.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/master_tile_01.act` | AE8B13 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/start_tile_blue.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/start_tile_purple.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/start_tile_yellow.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/_namgyu/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/miss.obj` | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/animation/_autotiletrap_dark_stay.ani: ANI truncated at 0xb4, need 2 bytes` | ADB748 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/action/master_tile_01.act` | AE8B13 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_blue.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_purple.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_yellow.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/miss.obj` | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/animation/_autotiletrap_dark_stay.ani: ANI truncated at 0xb4, need 2 bytes` | ADB748 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/start_tile.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/master_tile_01.act` | AE8B13 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/start_tile_blue.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/start_tile_purple.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/start_tile_yellow.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/miss.obj` | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/animation/_autotiletrap_dark_stay.ani: ANI truncated at 0xb4, need 2 bytes` | ADB748 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/start_tile.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/action/master_tile_01.act` | AE8B13 | 1 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/start_tile_blue.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/start_tile_purple.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/start_tile_yellow.obj` | `PVF path not found: passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_yellow/action/master_tile_01.act` | AE8B13 | 10 |
| 未登记 | `passiveobject/actionobject/monster/gt9600/gt9600_bullet4.obj` | `PVF path not found: passiveobject/actionobject/monster/gt9600/attackinfo/gt9600_bullet4.atk` | 4ACC3C | 1 |
| 未登记 | `passiveobject/actionobject/monster/haze/enjosipho/floor.obj` | `passiveobject/actionobject/monster/haze/enjosipho/animation/floor.ani: ANI image path index out of range at 0xf8` | ADB95E | 2 |
| 8168 | `passiveobject/actionobject/monster/icestalactite.obj` | `PVF path not found: passiveobject/actionobject/monster/attackinfo/icestalactite.atk` | 4ACC3C | 1 |
| 未登记 | `passiveobject/actionobject/monster/launchfrosthead.obj` | `PVF path not found: passiveobject/actionobject/monster/attackinfo/launchfrosthead.atk` | 4ACC3C | 1 |
| 未登记 | `passiveobject/actionobject/monster/leshphon/dimension_cut.obj` | `passiveobject/actionobject/monster/leshphon/animation/dimension_cut.ani: ANI image path index out of range at 0x278` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/monster/leshphon/dimension_cut2.obj` | `passiveobject/actionobject/monster/leshphon/animation/dimension_cut3.ani: ANI image path index out of range at 0x4dc` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/monster/leshphon/dimension_cut_item.obj` | `passiveobject/actionobject/monster/leshphon/animation/dimension_cut3.ani: ANI image path index out of range at 0x4dc` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/monster/shonan/jin_ilusion.obj` | `PVF path not found: passiveobject/actionobject/monster/shonan/action/jin_ilusion.act` | AE8B13 | 2 |
| 未登记 | `passiveobject/actionobject/spc/4season/fairy_bad.obj` | `passiveobject/actionobject/spc/4season/animation/fairy.ani: ANI image path index out of range at 0x15e` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/spc/4season/fairy_ok.obj` | `passiveobject/actionobject/spc/4season/animation/fairy.ani: ANI image path index out of range at 0x15e` | ADB95E | 1 |
| 未登记 | `passiveobject/actionobject/spc/despair_tower/eltis/eltis_machine.obj` | `passiveobject/actionobject/spc/despair_tower/eltis/animation/eltis_machine_explode.ani: ANI image path index out of range at 0x1b7` | ADB95E | 2 |
| 未登记 | `passiveobject/actionobject/trap/goblinfire/lavapotionfireexplosion.obj` | `PVF path not found: passiveobject/actionobject/trap/goblinfire/animation/lavapotionfireexplosion.ani` | ADE024 | 1 |
| 21023 | `passiveobject/character/fighter/gaiacrasherearthquake.obj` | `PVF path not found: passiveobject/character/fighter/attackinfo/earthquake.atk` | 4ACC3C | 1 |
| 未登记 | `passiveobject/mapobject/obstacle/act3_alter.obj` | `PVF path not found: map/behemoth/animation/act3_alter.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/mapobject/obstacle/act3_bench.obj` | `PVF path not found: map/behemoth/act3_bench.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/mapobject/obstacle/act3_smallwall.obj` | `PVF path not found: map/behemoth/animation/act3_smallwall.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/mapobject/obstacle/act3_vase.obj` | `PVF path not found: map/behemoth/act3_vase.ani` | ADE024 | 1 |
| 721 | `passiveobject/mapobject/obstacle/act3helipad.obj` | `PVF path not found: map/behemoth/animation/helipad.ani` | ADE024 | 1 |
| 820 | `passiveobject/mapobject/obstacle/act4scrock1.obj` | `PVF path not found: map/marpissa/animation/scrock1.ani` | ADE024 | 1 |
| 341 | `passiveobject/mapobject/trap/mineold.obj` | `PVF path not found: passiveobject/mapobject/trap/animation/bombmineready.ani` | ADE024 | 2 |
| 未登记 | `passiveobject/monster/coldboy/gobflybombsub.obj` | `PVF path not found: passiveobject/monster/coldboy/animation/flybombsub.ani` | ADE024 | 1 |
| 未登记 | `passiveobject/monster/spider/skullbomb.obj` | `PVF path not found: passiveobject/monster/spider/animation/cobweb.ani` | ADE024 | 2 |
| 未登记 | `sample/passiveobjectsample.obj` | `PVF path not found: sample/lawn.ani` | ADE024 | 2 |
