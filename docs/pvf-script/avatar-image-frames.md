# 装扮变化图集的帧号越界

死亡之塔第 14 层的魔法师 APC 使用 51111 号帽子。该图集有 146 帧，有效下标到 145。原包和项目中的这一条 IMG 完全一致。

## 文件与来源

版本采用[赫拉调查](monster-fire-animation.md#本地证据范围)列出的同一组 Citris-60 EXE、原 PVF 和宽屏 PVF。以下 AIC、EQU、LAY、ANI 在两份 PVF 中字节相同。

| 位置 | SHA-256 |
| --- | --- |
| `aicharacter/magician/smilas_students/smilas_students.aic` | `473c099f0ec9bd6c0fddf3df50c323d5d490d5ce00d978853ffc0245cb6fc364` |
| `equipment/character/mage/avatar/cap/aiahat_smila.equ` | `fef460e8a77d29ce9f4e80e78ab97dc9056ec495a7c7e25f56d1f31af46fe8fe` |
| `equipment/character/mage.lay` | `8d53b5955106e5e4555ad9ca3a23846b2d9c2be38711da6be02e79a0ea554f91` |
| `equipment/character/mage/avatar/cap/cap_c/buff.ani` | `20adf9cd3e059c49a9adc085ae7a5cef48fc0e64791e03c56b1d6aab1c3a095b` |
| `sprite/character/mage/equipment/avatar/cap/mg_cap0400c.img` | `208649d24e9e0d22dd7c092c66260fd2c9325cd7a6a38bd21a7741d6bea39e80` |
| `sprite/interface/base.img` | `5e6a3534fe754814dc7c8bf56f9f454d475778a3d09a432f3dfa1bff2b72ed9e` |

`map/deadtower/014f.map` 的 `[ai character]` 指定 15204。原 AIC 在 `[equipment]` 中列出 51111。EQU 的 `[variation]` 为 4、0，`[layer variation]` 为 2500、`cap_c`，引用 mage.lay。其 `[buff motion]` 走 `%s/Buff.ani`，图名 `Character/Mage/Equipment/Avatar/cap/mg_cap%02d%02dc.img` 代入后指向上表的 IMG。原包 `sprite_character_mage_equipment_avatar_cap.NPK` 零基条目 7，重包 `avatar_equ_sprite_character_mage_equipment_avatar_cap.npk` 条目 6。原包另有 `_mask1`，该 ANI 没有引用它。

| cap_c 动作 | 超出 IMG 的图号，按 ANI 出现次序 |
| --- | --- |
| Buff | 146 |
| Wink2 | 146 |
| Whip | 148、149、150、151、152、153、154 |
| ChangeBellatrixCast | 146、146 |

## 同版原程序

1. 4404DF 调 BB2720 创建图像管理器，BB2758 和 4404F6 使 116B2B4 与 1087280 指向同一对象。440526 以 D1ADDC 的 `Sprite/Interface/Base.img` 调 BB1E90，登记在索引 3，见[公共图像表](../resources/cursor-dispatch.md#baseimg-的使用者)。
2. 40E0BF 至 40E103 经 BB1670 取得管理器 +98。索引 3 可用时，40E0E6 压入 5Bh，40E0EA 调 BB1B10 取图包，40E0F1 调 BB0130 取 Base.img 的第 91 帧，再经 BB1650 写入 +98。该帧是 24×24 的原始图像。
3. 二进制 ANI 在 ADBD55 到 ADBD58 写入图号，ADBE26 至 ADBE34 调 `nengine::CNImagePackEx::GetImage` 并写回图像指针。AD8252 至 AD8268 更换图包时也先请求 BB0220，再取同一个 GetImage。BB024C 至 BB0251 会停止越界的预加载请求。
4. GetImage 的 BAC6E7 至 BAC6FB 取帧表首尾地址差除以 16，按无符号比较。有效帧经 BB07E0 返回该帧图像。越界时只在首次记录索引错误，BAC77C 至 BAC782 经 BB1620 返回管理器 +98 的图像。ADBEAA 继续读取原位置与帧参数。AD95AE 经 AD5C70 按当前帧图像和原锚点绘制。该处理不会改变动作的总帧数或延时。

## 项目路径与验证

[房间 APC](../../crates/client/src/dungeon/combat.rs)由 `prepare_apc` 读取实际穿戴，交给 `ActorView::prepare` 与 [AppearanceMotion](../../crates/client/src/appearance.rs) 展开 LAY。[Assets::varied_animation](../../crates/client/src/assets.rs)对含变化参数的图像先代入再查询 IMG 帧数。变体的视觉帧越界时使用 Base.img 第 91 帧，首个动作读过的帧数可供同一图集其他动作复用。动作时间仍通过 4DBD90 对应的延时复制和 `sync_equipment_layer` 推进。原 ANI、共享图像和命中帧不改写。严格的 IMG 读取接口仍报告未打包、校验错误、解析失败和直接请求越界。

[Python 隔离测试](../../tests/test_tower_actor_frames.py)把模拟图像指针放入实际长度的驻留帧表，执行 40E0BF 至 40E108、完整 BAC6E0 和 ADBE26 至 ADBE36，检查 144、145、146、148、154、−1，最后回到 145。只模拟了外部临界区和已有纹理，未执行原版磁盘或图形设备。[宽屏回放](../../crates/client/src/dungeon/tower_actor_test.rs)从第 14 层实际出场表建立战场，指定该 APC 进入 Buff 动作，核对 144、145、146 三帧的选择、位置、时间和场景提交。该定位不能单凭报错图号确定用户当时触发了哪一项技能。

本次 `test_get_image` 与 `mage_avatar_frame` 均通过。三个动作帧都成功提交至 854×480 画布，图像依次为原帽子第 144、145 帧和公共图像第 91 帧。重读原 ANI 的第三帧仍为 146，直接请求此帽子的第 146 帧仍能检出越界。设置 `DNF_TOWER_ACTOR_PREVIEW` 指向已有目录可保留 `mage-0.png` 至 `mage-2.png`。

[地图出场回归](../../crates/client/src/dungeon/apc/views_test.rs)的 `ai_map_views` 也通过了。该测试取 89 种已登记的静态 APC 各自首次出现的地图记录，以 `RoomCombat::load` 核对建房和外观准备。逐帧绘制仅对上面的 15204 做了专项验证。
