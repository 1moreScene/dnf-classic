# 0627 全局函数迁移清单

[原始登记、签名与 60 版证据](0627-rust.tsv) · [第二轮逐项核对](globals-review.md) · [模块说明与验证](README.md#全局函数迁移)

下表由 `tools/skill_globals.py` 生成。每个编号只归到一类。

共 359 条登记，269 个同名 Rust 入口。业务 261、内部 3、测试 5、后期 4、无调用 27、缺证 16、脚本适配 43。

业务、内部、测试依次表示在业务源码、公共模块内、测试或示例中检出的直接调用。调用点按源码文本定位，未展开宏或追踪函数指针。仅定义表示未检出调用。原对照列保留迁移时的证据分类。具体参数和支持范围见定义旁的注释。后期、无调用和缺证均未注册同名实现，分别对应后期系统、本版没有对应原调用和证据尚不足。点击编号可查原始登记。

## 动画与绘制

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A988](index.html#A988) | `RGB` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L30) | [batch.rs 行 252](../../crates/client/src/canvas/gpu/batch.rs#L252) |
| [A989](index.html#A989) | `RGBA` | 局部参照 | 内部 | [draw](../../crates/client/src/global/draw.rs#L26) | [draw.rs 行 31](../../crates/client/src/global/draw.rs#L31) |
| [A990](index.html#A990) | `ALPHA` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L34) | [at_spitfire_hud.rs 行 82](../../crates/client/src/actor_view/at_spitfire_hud.rs#L82) |
| [A991](index.html#A991) | `EffectLayerAppendageOnlyBody` | 分散实现 | 缺证 | — | 9A2E60、9A2EB0、9A30B0 共同组装附加效果，前一布尔参数为 1。60 的附加层由异常实例创建，未找到只作用于身体而排除装备的同构开关。 |
| [A992](index.html#A992) | `EffectLayerAppendage` | 分散实现 | 缺证 | — | 同一构造链的对应参数为 0。60 的附加效果可分层绘制，尚无后期整数参数与本版颜色、周期、结束条件的逐项对应。 |
| [A1012](index.html#A1012) | `GetCurrentAnimation` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L19) | [frame_afterimages.rs 行 33](../../crates/game/src/character/action_effects/frame_afterimages.rs#L33) |
| [A1014](index.html#A1014) | `GetCustomAni` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L23) | [runtime_resources.rs 行 393](../../crates/game/src/character/runtime_resources.rs#L393) |
| [A1015](index.html#A1015) | `GetCurrentFrameIndex` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L35) | [damage.rs 行 602](../../crates/game/src/character/damage.rs#L602) |
| [A1024](index.html#A1024) | `CurrentAnimationProc` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L91) | [runtime.rs 行 1087](../../crates/game/src/character/runtime.rs#L1087) |
| [A1038](index.html#A1038) | `GetDelaySum` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L47) | [salvo.rs 行 660](../../crates/game/src/dungeon/battle/salvo.rs#L660) |
| [A1039](index.html#A1039) | `GetCurrentTime` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L51) | [animation.rs 行 378](../../crates/game/src/animation.rs#L378) |
| [A1040](index.html#A1040) | `GetFrameStartTime` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L55) | [motion_player.rs 行 406](../../crates/game/src/character/motion_player.rs#L406) |
| [A1041](index.html#A1041) | `SetFrameDelayTime` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L131) | [animation.rs 行 238](../../crates/game/src/animation.rs#L238) |
| [A1043](index.html#A1043) | `ProcAnimation` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L87) | [appendage.rs 行 438](../../crates/game/src/action/appendage.rs#L438) |
| [A1044](index.html#A1044) | `GetAnimationFrameIndex` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L39) | [draw_change.rs 行 52](../../crates/game/src/action/draw_change.rs#L52) |
| [A1045](index.html#A1045) | `SetAnimationFrameIndex` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L59) | [frame_afterimages.rs 行 50](../../crates/game/src/character/action_effects/frame_afterimages.rs#L50) |
| [A1046](index.html#A1046) | `SetAnimationCurrentTimeByFrame` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L63) | [motion_player.rs 行 571](../../crates/game/src/character/motion_player.rs#L571) |
| [A1050](index.html#A1050) | `SetCustomRotate` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L111) | [throw.rs 行 673](../../crates/game/src/jobs/fighter/throw.rs#L673) |
| [A1054](index.html#A1054) | `GetAniRealImageSize` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L150) | [bounds.rs 行 81](../../crates/game/src/animation/bounds.rs#L81) |
| [A1055](index.html#A1055) | `DeleteAni` | 脚本适配 | 脚本适配 | — | 生命周期由资源持有者与实例处理，不移植脚本裸指针删除接口。 |
| [A1056](index.html#A1056) | `AniLayerListSize` | 分散实现 | 业务 | [animation](../../crates/game/src/global/animation.rs#L115) | [launcher_satellite.rs 行 171](../../crates/game/src/passive_object/launcher_satellite.rs#L171) |
| [A1057](index.html#A1057) | `getAniLayerListObject` | 分散实现 | 业务 | [animation](../../crates/game/src/global/animation.rs#L119) | [launcher_satellite.rs 行 175](../../crates/game/src/passive_object/launcher_satellite.rs#L175) |
| [A1061](index.html#A1061) | `AnimationSetPause` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L71) | [effects.rs 行 140](../../crates/game/src/character/active_status/effects.rs#L140) |
| [A1062](index.html#A1062) | `IsPause` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L75) | [damage.rs 行 319](../../crates/game/src/character/damage.rs#L319) |
| [A1071](index.html#A1071) | `IsEnd` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L79) | [appendage.rs 行 461](../../crates/game/src/action/appendage.rs#L461) |
| [A1072](index.html#A1072) | `AddDrawOnlyAniFromParent` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L182) | [bantu.rs 行 134](../../crates/game/src/dungeon/battle/attack_motion/bantu.rs#L134) |
| [A1089](index.html#A1089) | `setCurrentAnimationFromCutomIndex` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L27) | [basic.rs 行 138](../../crates/game/src/jobs/basic.rs#L138) |
| [A1119](index.html#A1119) | `CreateAnimation` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L15) | [appendage.rs 行 430](../../crates/game/src/action/appendage.rs#L430) |
| [A1152](index.html#A1152) | `drawCurrentFrame` | 分散实现 | 业务 | [draw](../../crates/client/src/global/draw.rs#L63) | [controls.rs 行 1197](../../crates/client/src/controls.rs#L1197) |
| [A1153](index.html#A1153) | `drawCurrentFrameEffect_SIMPLE` | 分散实现 | 业务 | [draw](../../crates/client/src/global/draw.rs#L73) | [actor_view.rs 行 331](../../crates/client/src/actor_view.rs#L331) |
| [A1156](index.html#A1156) | `setClip` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L9) | [actor_view.rs 行 318](../../crates/client/src/actor_view.rs#L318) |
| [A1157](index.html#A1157) | `releaseClip` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L13) | [actor_view.rs 行 334](../../crates/client/src/actor_view.rs#L334) |
| [A1175](index.html#A1175) | `GetGrowAvatarViewControl` | 局部参照 | 缺证 | — | 由 6FC760、7529F0 和 8E25B0 取得外观控制器。60 现有装备层与成长外观组合没有可确认的 +258 控制器读点。 |
| [A1179](index.html#A1179) | `IsSameAni` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L136) | [city_hall.rs 行 204](../../crates/game/src/dungeon/battle/city_hall.rs#L204) |
| [A1184](index.html#A1184) | `GetShadowTypeByAnimation` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L21) | [animation.rs 行 229](../../crates/client/src/animation.rs#L229) |
| [A1215](index.html#A1215) | `AddObjectTarget` | 分散实现 | 业务 | [animation](../../crates/game/src/global/animation.rs#L211) | [draw_change.rs 行 39](../../crates/game/src/action/draw_change.rs#L39) |
| [A1217](index.html#A1217) | `SetAttackBoundingBoxSizeRate` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L141) | [animation.rs 行 80](../../crates/game/src/animation.rs#L80) |
| [A1218](index.html#A1218) | `SetBodyEffect` | 分散实现 | 缺证 | — | 类型转换和 11A5990 分配后绑定双对象。60 已有受体状态层与角色混色，尚无对应双对象效果的解绑和移除链。 |
| [A1219](index.html#A1219) | `SetEnumDrawLayer` | 分散实现 | 业务 | [animation](../../crates/game/src/global/animation.rs#L126) | [advance.rs 行 219](../../crates/game/src/jobs/at_gunner/at_ranger/advance.rs#L219) |
| [A1234](index.html#A1234) | `AddfRotateAngle` | 局部参照 | 测试 | [animation](../../crates/game/src/global/animation.rs#L99) | [tests.rs 行 187](../../crates/game/src/global/tests.rs#L187) |
| [A1235](index.html#A1235) | `SetfRotateAngle` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L103) | [motion_player.rs 行 384](../../crates/game/src/character/motion_player.rs#L384) |
| [A1236](index.html#A1236) | `GetAnifRotateAngle` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L107) | [act.rs 行 733](../../crates/game/src/dungeon/battle/act.rs#L733) |
| [A1237](index.html#A1237) | `GetAniFrameNumber` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L43) | [animation.rs 行 469](../../crates/game/src/animation.rs#L469) |
| [A1256](index.html#A1256) | `DrawSpecificFrame` | 分散实现 | 业务 | [draw](../../crates/client/src/global/draw.rs#L107) | [controls.rs 行 758](../../crates/client/src/controls.rs#L758) |
| [A1257](index.html#A1257) | `DrawSpecificFrameEffect_SIMPLE` | 分散实现 | 业务 | [draw](../../crates/client/src/global/draw.rs#L117) | [controls.rs 行 778](../../crates/client/src/controls.rs#L778) |
| [A1258](index.html#A1258) | `DrawCurrentFrameEffect_SIMPLE` | 分散实现 | 业务 | [draw](../../crates/client/src/global/draw.rs#L83) | [controls.rs 行 1202](../../crates/client/src/controls.rs#L1202) |
| [A1312](index.html#A1312) | `AddLayerAnimation` | 分散实现 | 业务 | [animation](../../crates/game/src/global/animation.rs#L203) | [launcher_laser.rs 行 126](../../crates/game/src/jobs/gunner/launcher_laser.rs#L126) |
| [A1332](index.html#A1332) | `SetParameterOcularSpectrum` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L197) | [at_ranger.rs 行 628](../../crates/game/src/jobs/at_gunner/at_ranger.rs#L628) |
| [A1340](index.html#A1340) | `ChangeDrawLayer` | 分散实现 | 业务 | [draw_order](../../crates/client/src/town/draw_order.rs#L26) | [draw_order.rs 行 73](../../crates/client/src/town/draw_order.rs#L73) |
| [A1346](index.html#A1346) | `Rewind` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L83) | [charge.rs 行 130](../../crates/game/src/character/charge.rs#L130) |

## 音效、粒子与镜头

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A993](index.html#A993) | `GetobjectParticleCreaters` | 局部参照 | 无调用 | — | 仅允许索引 0…52，读全局表 1A5F7E8。现有 PTL 从对象或动作按路径装载，无此编号表，不能用实例顺序代替。 |
| [A1052](index.html#A1052) | `SetSpeedToMoveParticle` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L40) | [braze.rs 行 227](../../crates/game/src/dungeon/battle/braze.rs#L227) |
| [A1067](index.html#A1067) | `SetCNRDObjectParticlePos` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L20) | [particle_scene.rs 行 836](../../crates/game/src/particle_scene.rs#L836) |
| [A1068](index.html#A1068) | `AddParticleObject` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L16) | [spitfire.rs 行 267](../../crates/game/src/jobs/gunner/ammo/spitfire.rs#L267) |
| [A1069](index.html#A1069) | `RestartParticle` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L24) | [dungeon_devices.rs 行 580](../../crates/game/src/passive_object/breakable/dungeon_devices.rs#L580) |
| [A1074](index.html#A1074) | `CreateParticleCreater` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L12) | [action_effects.rs 行 137](../../crates/game/src/character/action_effects.rs#L137) |
| [A1075](index.html#A1075) | `CreateParticleByGlobal` | 局部参照 | 无调用 | — | E31D10、E31FD0 由全局资源选择发射器并创建。缺少 993 所用表和编号来源，普通 PTL 请求已走 A1076。 |
| [A1076](index.html#A1076) | `CreateParticle` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L28) | [particle_scene.rs 行 717](../../crates/game/src/particle_scene.rs#L717) |
| [A1077](index.html#A1077) | `RemoveParticle` | 局部参照 | 无调用 | — | E31D10、E31B50 按字符串和宿主定位发射器。当前按动作更换、实例结束或父对象丢失回收，不具备按名称撤销的调用。 |
| [A1124](index.html#A1124) | `SetShake` | 分散实现 | 业务 | [effects](../../crates/game/src/global/effects.rs#L27) | [strongest.rs 行 542](../../crates/game/src/jobs/fighter/strongest.rs#L542) |
| [A1125](index.html#A1125) | `SetMyShake` | 分散实现 | 业务 | [effects](../../crates/game/src/global/effects.rs#L37) | [passive_object.rs 行 3301](../../crates/game/src/passive_object.rs#L3301) |
| [A1130](index.html#A1130) | `flashScreen` | 公共入口 | 业务 | [effects](../../crates/game/src/global/effects.rs#L22) | [advance.rs 行 187](../../crates/game/src/jobs/at_gunner/at_ranger/advance.rs#L187) |
| [A1131](index.html#A1131) | `addFlashScreen` | 公共入口 | 业务 | [effects](../../crates/game/src/global/effects.rs#L32) | [act.rs 行 1535](../../crates/game/src/dungeon/battle/act.rs#L1535) |
| [A1139](index.html#A1139) | `setFullScreenEffect` | 局部参照 | 缺证 | — | 由字符串创建并经 E38BD0 登记。60 以闪屏、遮罩、动画分别持有，未定位同一种按路径播放的全屏对象及离房条件。 |
| [A1344](index.html#A1344) | `GetParticleInfo` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L8) | [objects.rs 行 22](../../crates/game/src/dungeon/battle/drake/objects.rs#L22) |
| [A1345](index.html#A1345) | `SetObjectBounding` | 局部参照 | 业务 | [particle](../../crates/game/src/global/particle.rs#L46) | [grenade.rs 行 153](../../crates/game/src/passive_object/grenade.rs#L153) |

## 脚本适配

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A994](index.html#A994) | `getVectorSize` | 脚本适配 | 脚本适配 | — | 脚本容器不直接移植。状态参数沿用已有顺序、宽度及空载荷规则。 |
| [A995](index.html#A995) | `IsVectorEmpty` | 脚本适配 | 脚本适配 | — | 脚本容器不直接移植。状态参数沿用已有顺序、宽度及空载荷规则。 |
| [A1003](index.html#A1003) | `IntVectorClear` | 脚本适配 | 脚本适配 | — | 脚本容器不直接移植。状态参数沿用已有顺序、宽度及空载荷规则。 |
| [A1004](index.html#A1004) | `IntVectorPush` | 脚本适配 | 脚本适配 | — | 脚本容器不直接移植。状态参数沿用已有顺序、宽度及空载荷规则。 |
| [A1005](index.html#A1005) | `GetGlobalIntVector` | 脚本适配 | 脚本适配 | — | 脚本容器不直接移植。状态参数沿用已有顺序、宽度及空载荷规则。 |
| [A1006](index.html#A1006) | `GetVectorData` | 脚本适配 | 脚本适配 | — | 脚本容器不直接移植。状态参数沿用已有顺序、宽度及空载荷规则。 |
| [A1066](index.html#A1066) | `printc` | 脚本适配 | 脚本适配 | — | 脚本控制台输出不进入客户端界面。 |
| [A1070](index.html#A1070) | `DeleteParticleCreater` | 脚本适配 | 脚本适配 | — | 核实资源拥有者，释放脚本引用与移除正在运行的实例有别。 |
| [A1222](index.html#A1222) | `RunScript` | 脚本适配 | 脚本适配 | — | 这是脚本绑定或注册行为，60版按已有动作、对象及附加机制分派。 |

## 附加效果与异常

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A996](index.html#A996) | `GetParent` | 局部参照 | 无调用 | — | 读取附加实例 +4，60 的 579077、75BE4B 也写入和读取受体。本项目直接由受体持有附加集合，没有反向查找，来源键不能充当受体。 |
| [A1025](index.html#A1025) | `IsValidActiveStatus` | 公共入口 | 业务 | [status](../../crates/game/src/global/status.rs#L12) | [action.rs 行 143](../../crates/game/src/character/active_status/action.rs#L143) |
| [A1032](index.html#A1032) | `GetAppendageAttacker` | 局部参照 | 业务 | [status](../../crates/game/src/global/status.rs#L65) | [active_status.rs 行 103](../../crates/game/src/character/active_status.rs#L103) |
| [A1058](index.html#A1058) | `SetValid` | 局部参照 | 无调用 | — | 由 +6C 转发。60 的 4712A0、578EC7 对附加实例写 +50 再交管理器回收。当前附加按来源、期限或内容移除，没有先写通用有效位的阶段。 |
| [A1132](index.html#A1132) | `AttractToMe` | 分散实现 | 业务 | [motion](../../crates/game/src/global/motion.rs#L145) | [strongest.rs 行 208](../../crates/game/src/jobs/fighter/strongest.rs#L208) |
| [A1133](index.html#A1133) | `AtrractionForce` | 分散实现 | 业务 | [motion](../../crates/game/src/global/motion.rs#L153) | [objects.rs 行 260](../../crates/game/src/jobs/priest/monk/objects.rs#L260) |
| [A1134](index.html#A1134) | `MoveToAppendageForce` | 分散实现 | 无调用 | — | 经 5CC050 建立位移附加并置 +B3。60 的 ACT 强制定位按动画帧时钟推进，无此附加实例和强制标志。 |
| [A1135](index.html#A1135) | `MoveToAppendage` | 分散实现 | 无调用 | — | 经 5CC050 建立常规位移附加，不置强制位。当前牵引按速度积分，跟随按相对偏移，无按该附加期限到达终点的消费者。 |
| [A1136](index.html#A1136) | `AccelMoveToAppendageForce` | 分散实现 | 无调用 | — | 5CC0D0 的加速位移附加另置 +B3。当前 ACT 曲线没有脚本附加的优先级与强制中断链。 |
| [A1137](index.html#A1137) | `AccelMoveToAppendage` | 分散实现 | 无调用 | — | 5CC0D0 的常规加速附加不置强制位。现有曲线函数只计算位置，不能代为登记和结束附加。 |
| [A1160](index.html#A1160) | `getMyBuffInfoCount` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L69) | [active_status.rs 行 368](../../crates/client/src/game_ui/active_status.rs#L368) |
| [A1176](index.html#A1176) | `CreateChangeStatus` | 分散实现 | 业务 | [status](../../crates/game/src/global/status.rs#L44) | [appendage.rs 行 127](../../crates/game/src/action/appendage.rs#L127) |
| [A1207](index.html#A1207) | `IsSetActiveStatus` | 公共入口 | 业务 | [status](../../crates/game/src/global/status.rs#L17) | [update.rs 行 130](../../crates/game/src/character/active_status/update.rs#L130) |
| [A1208](index.html#A1208) | `sendSetActiveStatusPacket` | 公共入口 | 业务 | [status](../../crates/game/src/global/status.rs#L26) | [active_status.rs 行 595](../../crates/game/src/character/active_status.rs#L595) |
| [A1216](index.html#A1216) | `ReleaseActiveStatus` | 公共入口 | 业务 | [status](../../crates/game/src/global/status.rs#L35) | [update.rs 行 113](../../crates/game/src/character/active_status/update.rs#L113) |
| [A1341](index.html#A1341) | `RemoveChangeStatus` | 分散实现 | 业务 | [status](../../crates/game/src/global/status.rs#L56) | [appendage.rs 行 365](../../crates/game/src/action/appendage.rs#L365) |

## 网络与创建

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A997](index.html#A997) | `BinaryStartWrite` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A998](index.html#A998) | `BinaryWriteBool` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A999](index.html#A999) | `BinaryWriteFloat` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1000](index.html#A1000) | `BinaryWriteWord` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1001](index.html#A1001) | `BinaryWriteByte` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1002](index.html#A1002) | `BinaryWriteDword` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1059](index.html#A1059) | `SetPause` | 局部参照 | 测试 | [state](../../crates/game/src/global/state.rs#L70) | [tests.rs 行 254](../../crates/game/src/global/tests.rs#L254) |
| [A1063](index.html#A1063) | `SendCreatePassiveObjectPacket` | 分散实现 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L116) | [at_launcher.rs 行 138](../../crates/game/src/jobs/at_gunner/at_launcher.rs#L138) |
| [A1064](index.html#A1064) | `SendCreatePassiveObjectPacketFromPassive` | 分散实现 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L128) | [lifecycle.rs 行 684](../../crates/game/src/passive_object/lifecycle.rs#L684) |
| [A1102](index.html#A1102) | `BinaryGetReadSize` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1103](index.html#A1103) | `BinaryGetWord` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1104](index.html#A1104) | `BinaryGetDWord` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1105](index.html#A1105) | `BinaryGetByte` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1106](index.html#A1106) | `BinaryGetFloat` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1129](index.html#A1129) | `isSendTimeOutPacket` | 待核实 | 缺证 | — | 先查会话，经 752880 分支访问 9634C0 或 750E10。没有把这个发包标志定位到 60 的具体消息和复位时机。 |
| [A1196](index.html#A1196) | `SendMessage` | 待核实 | 缺证 | — | 5A3458 立即调用 113F400，113F415 与 113F416 将同一对象的 +4 传给 D5D240。60 版未对齐该消息表及消费者，没有借用网络发包、动作命令或聊天接口。 |
| [A1197](index.html#A1197) | `PostDelayedMessage` | 待核实 | 缺证 | — | 5A347C 调 113F370，经 113F110 写入回调 113F320 和参数，113F363 再调用 D5D240。60 版未确认对应的时间基准、注销清理和处理顺序。 |
| [A1240](index.html#A1240) | `SendCreatePassiveObjectPacketFromPassivePos` | 分散实现 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L51) | [backbone.rs 行 265](../../crates/game/src/passive_object/backbone.rs#L265) |
| [A1241](index.html#A1241) | `SendCreatePassiveObjectPacketPos` | 分散实现 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L39) | [objects.rs 行 160](../../crates/game/src/jobs/at_gunner/at_ranger/objects.rs#L160) |
| [A1242](index.html#A1242) | `SendChangeSkillEffectPacket` | 分散实现 | 业务 | [peer](../../crates/game/src/combat/peer.rs#L17) | [mod.rs 行 354](../../crates/game/src/jobs/gunner/spitfire/c4/mod.rs#L354) |
| [A1260](index.html#A1260) | `BinaryParameterStartWrite` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1261](index.html#A1261) | `BinaryParameterWriteBool` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1262](index.html#A1262) | `BinaryParameterWriteFloat` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1263](index.html#A1263) | `BinaryParameterWriteWord` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1264](index.html#A1264) | `BinaryParameterWriteByte` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1265](index.html#A1265) | `BinaryParameterWriteDword` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1274](index.html#A1274) | `BinaryParameterGetReadSize` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1275](index.html#A1275) | `BinaryParameterGetWord` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1276](index.html#A1276) | `BinaryParameterGetDWord` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1277](index.html#A1277) | `BinaryParameterGetByte` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1278](index.html#A1278) | `BinaryParameterGetFloat` | 脚本适配 | 脚本适配 | — | 脚本通用缓冲区按报文种类拆解。参数区与对象数据区独立，保留实际字节序、宽度和长度检查。 |
| [A1281](index.html#A1281) | `CreatePassiveObjectAfterWarning` | 角色耦合 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L64) | [warning.rs 行 91](../../crates/game/src/passive_object/warning.rs#L91) |
| [A1343](index.html#A1343) | `SendCreatePassiveObjectPacketParticleInfo` | 分散实现 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L136) | [peer.rs 行 236](../../crates/game/src/combat/peer.rs#L236) |

## 空间、运动与地图

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A1007](index.html#A1007) | `getRandomFloat` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L100) | [graphics.rs 行 18](../../crates/game/src/passive_object/apocalypse/graphics.rs#L18) |
| [A1008](index.html#A1008) | `getRandom` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L89) | [backbone.rs 行 287](../../crates/game/src/passive_object/backbone.rs#L287) |
| [A1009](index.html#A1009) | `getRandomUnique` | 局部参照 | 无调用 | — | 入口维护多次取值间保留的候选池，经 8DCD40、7D4B90 抽取。60 已有随机流没有同一批次的初始化与复位调用，不能改变普通随机的耗用顺序。 |
| [A1017](index.html#A1017) | `GetOppositeDirection` | 公共入口 | 业务 | [motion](../../crates/game/src/global/motion.rs#L12) | [action_entry.rs 行 526](../../crates/game/src/character/action_entry.rs#L526) |
| [A1021](index.html#A1021) | `GetDistancePos` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L16) | [passive_object.rs 行 1932](../../crates/game/src/passive_object.rs#L1932) |
| [A1033](index.html#A1033) | `SetCurrentPos` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L46) | [runtime.rs 行 847](../../crates/game/src/character/runtime.rs#L847) |
| [A1034](index.html#A1034) | `setCurrentAxisPos` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L42) | [runtime.rs 行 810](../../crates/game/src/character/runtime.rs#L810) |
| [A1035](index.html#A1035) | `GetUniformVelocity` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L24) | [appendage.rs 行 645](../../crates/game/src/action/appendage.rs#L645) |
| [A1036](index.html#A1036) | `FindLastMovablePos` | 公共入口 | 业务 | [motion](../../crates/game/src/global/motion.rs#L68) | [runtime.rs 行 809](../../crates/game/src/character/runtime.rs#L809) |
| [A1037](index.html#A1037) | `GetAccel` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L28) | [at_mechanic_gseries.rs 行 127](../../crates/game/src/jobs/at_gunner/at_mechanic_gseries.rs#L127) |
| [A1115](index.html#A1115) | `SetZVelocityByHeight` | 公共入口 | 业务 | [motion](../../crates/game/src/global/motion.rs#L64) | [action_entry.rs 行 370](../../crates/game/src/character/action_entry.rs#L370) |
| [A1126](index.html#A1126) | `MoveToNearMovablePos` | 公共入口 | 业务 | [motion](../../crates/game/src/global/motion.rs#L112) | [grab.rs 行 68](../../crates/game/src/character/grab.rs#L68) |
| [A1127](index.html#A1127) | `SimpleMoveToNearMovablePos` | 公共入口 | 业务 | [motion](../../crates/game/src/global/motion.rs#L128) | [grab.rs 行 64](../../crates/game/src/character/grab.rs#L64) |
| [A1165](index.html#A1165) | `GetVelocity` | 分散实现 | 业务 | [motion](../../crates/game/src/global/motion.rs#L52) | [action_entry.rs 行 476](../../crates/game/src/character/action_entry.rs#L476) |
| [A1166](index.html#A1166) | `SetZVelocity` | 分散实现 | 业务 | [motion](../../crates/game/src/global/motion.rs#L60) | [action_entry.rs 行 236](../../crates/game/src/character/action_entry.rs#L236) |
| [A1177](index.html#A1177) | `GetScreenXPos` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L39) | [town.rs 行 735](../../crates/client/src/town.rs#L735) |
| [A1178](index.html#A1178) | `GetScreenYPos` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L43) | [town.rs 行 736](../../crates/client/src/town.rs#L736) |
| [A1187](index.html#A1187) | `GetObjectWeight` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L103) | [damage.rs 行 509](../../crates/game/src/character/damage.rs#L509) |
| [A1188](index.html#A1188) | `GetDuegonIndex` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L135) | [tower.rs 行 172](../../crates/game/src/dungeon/tower.rs#L172) |
| [A1189](index.html#A1189) | `GetMapIndex` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L131) | [battle.rs 行 1674](../../crates/game/src/dungeon/battle.rs#L1674) |
| [A1190](index.html#A1190) | `GetGlobaludpModuleStage` | 分散实现 | 业务 | [stage](../../crates/client/src/global/stage.rs#L13) | [characters.rs 行 896](../../crates/client/src/characters.rs#L896) |
| [A1191](index.html#A1191) | `GetDungeonByStage` | 分散实现 | 业务 | [stage](../../crates/game/src/global/stage.rs#L6) | [dungeon.rs 行 335](../../crates/server/src/dungeon.rs#L335) |
| [A1199](index.html#A1199) | `GetAngleDistanceXPos` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L13) | [objects.rs 行 58](../../crates/game/src/jobs/gunner/mechanic/gseries/objects.rs#L58) |
| [A1200](index.html#A1200) | `IsMovablePosCollisionObject` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L78) | [action.rs 行 189](../../crates/game/src/character/active_status/action.rs#L189) |
| [A1214](index.html#A1214) | `GetDistanceObject` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L106) | [selection.rs 行 517](../../crates/game/src/action/selection.rs#L517) |
| [A1220](index.html#A1220) | `CosTable` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L5) | [objects.rs 行 34](../../crates/game/src/jobs/gunner/mechanic/gseries/objects.rs#L34) |
| [A1221](index.html#A1221) | `SinTable` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L9) | [objects.rs 行 29](../../crates/game/src/jobs/gunner/mechanic/gseries/objects.rs#L29) |
| [A1227](index.html#A1227) | `Atan2` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L68) | [action_effects.rs 行 459](../../crates/game/src/character/action_effects.rs#L459) |
| [A1228](index.html#A1228) | `Abs` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L22) | [selection.rs 行 184](../../crates/game/src/action/selection.rs#L184) |
| [A1229](index.html#A1229) | `GetDistance` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L100) | [control.rs 行 140](../../crates/game/src/dungeon/battle/control.rs#L140) |
| [A1230](index.html#A1230) | `Cos` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L72) | [magma.rs 行 146](../../crates/game/src/dungeon/battle/magma.rs#L146) |
| [A1231](index.html#A1231) | `Sin` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L76) | [visual.rs 行 429](../../crates/game/src/dungeon/battle/knights/visual.rs#L429) |
| [A1232](index.html#A1232) | `ToRadian` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L80) | [attack_motion.rs 行 1160](../../crates/game/src/dungeon/battle/attack_motion.rs#L1160) |
| [A1233](index.html#A1233) | `ToDegree` | 局部参照 | 业务 | [math](../../crates/game/src/global/math.rs#L84) | [sparrow.rs 行 20](../../crates/game/src/dungeon/battle/mechanic_air/sparrow.rs#L20) |
| [A1245](index.html#A1245) | `IsinMapArea` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L123) | [dragon.rs 行 505](../../crates/game/src/jobs/fighter/nen_attack/dragon.rs#L505) |
| [A1282](index.html#A1282) | `GetMap` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L127) | [entry.rs 行 89](../../crates/game/src/dungeon/entry.rs#L89) |
| [A1327](index.html#A1327) | `SetVelocity` | 分散实现 | 业务 | [motion](../../crates/game/src/global/motion.rs#L56) | [damage.rs 行 615](../../crates/game/src/character/damage.rs#L615) |
| [A1334](index.html#A1334) | `GetShuttleValue` | 公共入口 | 业务 | [motion](../../crates/game/src/global/motion.rs#L32) | [charge.rs 行 112](../../crates/game/src/character/charge.rs#L112) |

## 角色与对象

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A1010](index.html#A1010) | `GetState` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L79) | [action_effects.rs 行 219](../../crates/game/src/character/action_effects.rs#L219) |
| [A1016](index.html#A1016) | `GetDirection` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L83) | [frame_afterimages.rs 行 38](../../crates/game/src/character/action_effects/frame_afterimages.rs#L38) |
| [A1018](index.html#A1018) | `GetXPos` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L67) | [action.rs 行 164](../../crates/game/src/character/active_status/action.rs#L164) |
| [A1019](index.html#A1019) | `GetYPos` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L71) | [character_hit.rs 行 554](../../crates/game/src/combat/character_hit.rs#L554) |
| [A1020](index.html#A1020) | `GetZPos` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L75) | [protection.rs 行 158](../../crates/game/src/character/damage/protection.rs#L158) |
| [A1026](index.html#A1026) | `IsMyControlObject` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L87) | [update.rs 行 107](../../crates/game/src/character/active_status/update.rs#L107) |
| [A1042](index.html#A1042) | `GetskillSubState` | 角色耦合 | 缺证 | — | 读取角色 +5460，空角色返回负一。本版 attack_state_code 随职业返回攻击编号或技能编号，缺少统一的技能子状态字段证据。 |
| [A1051](index.html#A1051) | `GetObjectHeight` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L156) | [asura.rs 行 511](../../crates/game/src/jobs/swordman/techniques/asura.rs#L511) |
| [A1053](index.html#A1053) | `SetCurrentDirection` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L163) | [runtime.rs 行 1133](../../crates/game/src/character/runtime.rs#L1133) |
| [A1065](index.html#A1065) | `moveWithParent` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L137) | [particle_scene.rs 行 444](../../crates/game/src/particle_scene.rs#L444) |
| [A1073](index.html#A1073) | `SendDestroyPacketPassiveObject` | 局部参照 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L26) | [passive_object.rs 行 2078](../../crates/game/src/passive_object.rs#L2078) |
| [A1082](index.html#A1082) | `IsInCategory` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L123) | [equipment.rs 行 54](../../crates/game/src/dungeon/battle/equipment.rs#L54) |
| [A1108](index.html#A1108) | `GetObject` | 分散实现 | 业务 | [network](../../crates/game/src/global/network.rs#L20) | [hit_receive.rs 行 157](../../crates/game/src/combat/hit_receive.rs#L157) |
| [A1109](index.html#A1109) | `GetObjectFromUID` | 分散实现 | 无调用 | — | 在场景 +10…+14 的数组内用序号查对象。60 的 4215C0、40FF00 要求有效槽位，当前容器会压缩，实例号不是槽号。 |
| [A1110](index.html#A1110) | `GetCNRDObjectToFlashScreen` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1111](index.html#A1111) | `GetCNRDObjectToCollisionObject` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1112](index.html#A1112) | `GetCNRDObjectToActiveObject` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1113](index.html#A1113) | `GetCNRDObjectToCharacter` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1114](index.html#A1114) | `GetCNRDObjectToSQRCharacter` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1117](index.html#A1117) | `GetGroup` | 分散实现 | 内部 | [network](../../crates/game/src/global/network.rs#L8) | [network.rs 行 17](../../crates/game/src/global/network.rs#L17) |
| [A1118](index.html#A1118) | `GetUniqueId` | 分散实现 | 内部 | [network](../../crates/game/src/global/network.rs#L12) | [network.rs 行 17](../../crates/game/src/global/network.rs#L17) |
| [A1120](index.html#A1120) | `CreatePooledObject` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L162) | [common.rs 行 1744](../../crates/game/src/jobs/common.rs#L1744) |
| [A1121](index.html#A1121) | `CreateDrawOnlyObject` | 局部参照 | 业务 | [animation](../../crates/game/src/global/animation.rs#L171) | [draw_change.rs 行 31](../../crates/game/src/action/draw_change.rs#L31) |
| [A1122](index.html#A1122) | `AddObject` | 局部参照 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L14) | [act.rs 行 1027](../../crates/game/src/dungeon/battle/act.rs#L1027) |
| [A1123](index.html#A1123) | `IsExistObject` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L214) | [zealot.rs 行 1162](../../crates/game/src/dungeon/battle/zealot.rs#L1162) |
| [A1149](index.html#A1149) | `getMyCharacter` | 局部参照 | 业务 | [stage](../../crates/client/src/global/stage.rs#L5) | [characters.rs 行 1679](../../crates/client/src/characters.rs#L1679) |
| [A1150](index.html#A1150) | `getGrowType` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L91) | [targeting.rs 行 71](../../crates/game/src/dungeon/battle/apc/targeting.rs#L71) |
| [A1151](index.html#A1151) | `getJob` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L95) | [equipment.rs 行 123](../../crates/game/src/character/equipment.rs#L123) |
| [A1171](index.html#A1171) | `isSameObject` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L198) | [condition.rs 行 39](../../crates/game/src/dungeon/battle/condition.rs#L39) |
| [A1183](index.html#A1183) | `IsInBattle` | 局部参照 | 业务 | [stage](../../crates/client/src/global/stage.rs#L17) | [characters.rs 行 895](../../crates/client/src/characters.rs#L895) |
| [A1210](index.html#A1210) | `GetMoveParent` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L218) | [particle_scene.rs 行 258](../../crates/game/src/particle_scene.rs#L258) |
| [A1211](index.html#A1211) | `GetPassiveObjectByState` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L233) | [at_launcher.rs 行 175](../../crates/game/src/jobs/at_gunner/at_launcher.rs#L175) |
| [A1223](index.html#A1223) | `GetPassiveObject` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L143) | [skill_on.rs 行 156](../../crates/game/src/character/runtime/skill_on.rs#L156) |
| [A1238](index.html#A1238) | `GetObjectByObjectId` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L242) | [smasher.rs 行 227](../../crates/game/src/jobs/priest/smasher.rs#L227) |
| [A1239](index.html#A1239) | `GetObjectId` | 分散实现 | 业务 | [network](../../crates/game/src/global/network.rs#L16) | [smasher.rs 行 38](../../crates/game/src/dungeon/battle/body_hit/smasher.rs#L38) |
| [A1243](index.html#A1243) | `ObjectToSQRCharacter` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1266](index.html#A1266) | `GetGrade` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L161) | [grab.rs 行 220](../../crates/game/src/dungeon/battle/grab.rs#L220) |
| [A1267](index.html#A1267) | `IsNamed` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L115) | [training.rs 行 23](../../crates/game/src/dungeon/battle/training.rs#L23) |
| [A1268](index.html#A1268) | `IsBoss` | 公共入口 | 业务 | [object](../../crates/game/src/global/object.rs#L119) | [ador.rs 行 226](../../crates/game/src/dungeon/battle/ador.rs#L226) |
| [A1269](index.html#A1269) | `IsHellMonster` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L209) | [grab.rs 行 221](../../crates/game/src/dungeon/battle/grab.rs#L221) |
| [A1270](index.html#A1270) | `IsAiCharacter` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L99) | [player_skill_environment.rs 行 255](../../crates/game/src/character/player_skill_environment.rs#L255) |
| [A1306](index.html#A1306) | `DrawSkillCustomUIOnlyRemainCount` | 分散实现 | 业务 | [effects](../../crates/game/src/global/effects.rs#L42) | [ordnance.rs 行 788](../../crates/game/src/jobs/gunner/ordnance.rs#L788) |
| [A1309](index.html#A1309) | `SetTargetObjectAICharacter` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L253) | [apc.rs 行 1398](../../crates/game/src/dungeon/battle/apc.rs#L1398) |
| [A1310](index.html#A1310) | `GetMyMasterCharacter` | 分散实现 | 业务 | [stage](../../crates/client/src/global/stage.rs#L9) | [characters.rs 行 1654](../../crates/client/src/characters.rs#L1654) |
| [A1315](index.html#A1315) | `GetCNRDObjectToAICharacter` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1316](index.html#A1316) | `CreateAICharacter` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L181) | [apc.rs 行 930](../../crates/game/src/dungeon/battle/apc.rs#L930) |
| [A1317](index.html#A1317) | `CreateCharacter` | 分散实现 | 缺证 | — | 尾调 D129F0，两个整数的职业、外观和初始化含义未与 60 工厂对齐。保留主动角色加载和 APC 创建的不同流程。 |
| [A1320](index.html#A1320) | `GetCNRDObjectToMonster` | 脚本适配 | 脚本适配 | — | Rust通过对象键和类型化借用取得受体，脚本向下转换不直接移植。 |
| [A1326](index.html#A1326) | `IsMyCharacter` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L202) | [summoner_support.rs 行 267](../../crates/game/src/dungeon/battle/summoner_support.rs#L267) |
| [A1328](index.html#A1328) | `GetObjectManagerStage` | 分散实现 | 无调用 | — | 由对象虚表 +64 取得管理器再取 +100。当前 ObjectWorld 由场景持有，没有从对象管理器反向借用场景的消费者。 |

## 状态与时钟

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A1011](index.html#A1011) | `AddSetStatePacketActiveObject` | 公共入口 | 业务 | [state](../../crates/game/src/global/state.rs#L8) | [actions.rs 行 90](../../crates/game/src/character/actions.rs#L90) |
| [A1013](index.html#A1013) | `GetPauseType` | 局部参照 | 业务 | [state](../../crates/game/src/global/state.rs#L44) | [casting.rs 行 375](../../crates/game/src/character/casting.rs#L375) |
| [A1060](index.html#A1060) | `GetDownState` | 局部参照 | 业务 | [state](../../crates/game/src/global/state.rs#L51) | [update.rs 行 116](../../crates/game/src/character/active_status/update.rs#L116) |
| [A1159](index.html#A1159) | `GetObjectWorldTime` | 局部参照 | 业务 | [state](../../crates/game/src/global/state.rs#L63) | [runtime_regeneration.rs 行 45](../../crates/game/src/character/runtime_regeneration.rs#L45) |
| [A1162](index.html#A1162) | `GetJumpUpStartFrame` | 公共入口 | 业务 | [state](../../crates/game/src/global/state.rs#L31) | [action_entry.rs 行 480](../../crates/game/src/character/action_entry.rs#L480) |
| [A1163](index.html#A1163) | `GetJumpDownStartFrame` | 公共入口 | 业务 | [state](../../crates/game/src/global/state.rs#L35) | [action_entry.rs 行 477](../../crates/game/src/character/action_entry.rs#L477) |
| [A1164](index.html#A1164) | `GetJumpLandStartFrame` | 公共入口 | 业务 | [state](../../crates/game/src/global/state.rs#L39) | [action_entry.rs 行 478](../../crates/game/src/character/action_entry.rs#L478) |
| [A1273](index.html#A1273) | `IsPauseTypeWorld` | 局部参照 | 无调用 | — | 该入口比较暂停类型 3。60 现有 PauseKind 为 0、1、2。完全暂停和对象时钟停表不提供这一类型。 |
| [A1307](index.html#A1307) | `AddSetStatePacketCollisionObject` | 公共入口 | 业务 | [state](../../crates/game/src/global/state.rs#L19) | [native_scene.rs 行 77](../../crates/game/src/dungeon/battle/native_scene.rs#L77) |
| [A1335](index.html#A1335) | `GetObjectTime` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L111) | [action_effects.rs 行 186](../../crates/game/src/character/action_effects.rs#L186) |

## 战斗与判定

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A1022](index.html#A1022) | `SetCustomDamageType` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L89) | [grab.rs 行 317](../../crates/game/src/character/grab.rs#L317) |
| [A1023](index.html#A1023) | `SetGrabable` | 分散实现 | 业务 | [state](../../crates/game/src/global/state.rs#L58) | [act.rs 行 646](../../crates/game/src/dungeon/battle/act.rs#L646) |
| [A1027](index.html#A1027) | `GetBoundRect` | 局部参照 | 业务 | [attack](../../crates/game/src/global/attack.rs#L162) | [battle.rs 行 3594](../../crates/game/src/dungeon/battle.rs#L3594) |
| [A1028](index.html#A1028) | `GetActObjectOffsetBoundRect` | 局部参照 | 业务 | [attack](../../crates/game/src/global/attack.rs#L166) | [punisher.rs 行 457](../../crates/game/src/jobs/gunner/punisher.rs#L457) |
| [A1029](index.html#A1029) | `SendHitObjectPacket` | 分散实现 | 业务 | [network](../../crates/game/src/global/network.rs#L53) | [fortress.rs 行 394](../../crates/game/src/dungeon/battle/apc/fortress.rs#L394) |
| [A1030](index.html#A1030) | `SendHitObjectPacketWithNoStuck` | 分散实现 | 业务 | [network](../../crates/game/src/global/network.rs#L73) | [smasher.rs 行 98](../../crates/game/src/dungeon/battle/body_hit/smasher.rs#L98) |
| [A1031](index.html#A1031) | `SendHitObjectPacketByCustomAttackIndex` | 分散实现 | 缺证 | — | 5B0700 创建接触框，5B0713 调 86B7B0。86B83E 按索引正负分流，负数取虚表 +204，非负数另传索引。60 在选取 ATK 后按实际状态发 13h，未证实单次命中传临时索引的分支。 |
| [A1078](index.html#A1078) | `IsGrabable` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L130) | [attached.rs 行 409](../../crates/game/src/dungeon/battle/attack_motion/attached.rs#L409) |
| [A1079](index.html#A1079) | `IsHoldable` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L134) | [character_hit.rs 行 965](../../crates/game/src/combat/character_hit.rs#L965) |
| [A1080](index.html#A1080) | `SetAppendageGrabbed` | 分散实现 | 无调用 | — | 写脚本附加 +E4。现有抓取由持有者与受体绑定维护，没有独立的附加实例抓取标志。 |
| [A1081](index.html#A1081) | `IsAppendageGrabbed` | 分散实现 | 无调用 | — | 读同一 +E4。角色能否被抓、能否拘束和是否正在被持有都不能替代此位。 |
| [A1083](index.html#A1083) | `SetCurrentAttackBonusRate` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L45) | [drop.rs 行 48](../../crates/game/src/dungeon/battle/mechanic_air/drop.rs#L48) |
| [A1084](index.html#A1084) | `SetCurrentAttackPower` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L49) | [damage.rs 行 76](../../crates/game/src/character/active_status/damage.rs#L76) |
| [A1085](index.html#A1085) | `SetAddWeaponDamage` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L53) | [objects.rs 行 390](../../crates/game/src/jobs/mage/summoner_support/objects.rs#L390) |
| [A1086](index.html#A1086) | `GetCurrentAttackBonusRate` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L57) | [equipment_attack.rs 行 135](../../crates/game/src/character/equipment_attack.rs#L135) |
| [A1087](index.html#A1087) | `GetCurrentAttackInfo` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L17) | [dark.rs 行 86](../../crates/game/src/jobs/mage/witch/broom/dark.rs#L86) |
| [A1088](index.html#A1088) | `GetCustomAttackInfo` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L21) | [melee.rs 行 188](../../crates/game/src/jobs/mage/melee.rs#L188) |
| [A1090](index.html#A1090) | `SetCurrentAttackInfo` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L33) | [runtime_resources.rs 行 464](../../crates/game/src/character/runtime_resources.rs#L464) |
| [A1091](index.html#A1091) | `SetCurrentAttackInfoFromCustomIndex` | 分散实现 | 测试 | [attack](../../crates/game/src/global/attack.rs#L37) | [object_runtime.rs 行 262](../../crates/game/examples/object_runtime.rs#L262) |
| [A1092](index.html#A1092) | `ChangeAttackTypeToOpposite` | 待核实 | 测试 | [attack](../../crates/game/src/global/attack.rs#L174) | [tests.rs 行 238](../../crates/game/src/global/tests.rs#L238) |
| [A1093](index.html#A1093) | `GetAttackType` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L61) | [selection.rs 行 56](../../crates/game/src/action/selection.rs#L56) |
| [A1097](index.html#A1097) | `SetCurrentAttacknBackForce` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L69) | [mod.rs 行 82](../../crates/game/src/jobs/fighter/common/single_kick/mod.rs#L82) |
| [A1098](index.html#A1098) | `SetCurrentAttacknUpForce` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L73) | [basic.rs 行 429](../../crates/game/src/jobs/basic.rs#L429) |
| [A1099](index.html#A1099) | `SetCurrentAttackDirection` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L77) | [hit.rs 行 1899](../../crates/game/src/dungeon/battle/hit.rs#L1899) |
| [A1100](index.html#A1100) | `SetCurrentAttackeDamageAct` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L81) | [damage.rs 行 78](../../crates/game/src/character/active_status/damage.rs#L78) |
| [A1101](index.html#A1101) | `SetCurrentAttackeHitStunTime` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L188) | [attack.rs 行 326](../../crates/game/src/attack.rs#L326) |
| [A1107](index.html#A1107) | `AddHitObject` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L126) | [hit_history.rs 行 16](../../crates/game/src/combat/hit_history.rs#L16) |
| [A1116](index.html#A1116) | `GetDefaultAttackInfo` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L29) | [passive_object.rs 行 1922](../../crates/game/src/passive_object.rs#L1922) |
| [A1138](index.html#A1138) | `HoldAndDelayDie` | 局部参照 | 业务 | [state](../../crates/game/src/global/state.rs#L79) | [runtime.rs 行 680](../../crates/game/src/character/runtime.rs#L680) |
| [A1140](index.html#A1140) | `createAttackObjectWithPath` | 局部参照 | 无调用 | — | 经 7EF780、5ACFA0 组装路径驱动的攻击对象。本版工厂以已注册 OBJ 索引和对应创建参数分派，缺少任意两路径的创建请求。 |
| [A1141](index.html#A1141) | `getNewAttackInfoPacket` | 局部参照 | 无调用 | — | 复位 19D0244 等共享数据并写入默认字段。60 直接传递每次攻击副本和真实命中正文，无共享 AttackInfoPacket 的填充和提交者。 |
| [A1142](index.html#A1142) | `createCommonElementalAttack` | 局部参照 | 缺证 | — | 7EF780 后检查对象类型并经多个虚调用构造元素攻击。现有附加伤害、属性攻击和灼伤分开结算，无法证明共用此类攻击对象。 |
| [A1143](index.html#A1143) | `SendHitObjectPacketByAttackInfo` | 分散实现 | 业务 | [network](../../crates/game/src/global/network.rs#L84) | [dispatch.rs 行 258](../../crates/game/src/dungeon/battle/dispatch.rs#L258) |
| [A1155](index.html#A1155) | `GetAbilityConvertRate` | 局部参照 | 业务 | [stage](../../crates/game/src/global/stage.rs#L28) | [character_hit.rs 行 1071](../../crates/game/src/combat/character_hit.rs#L1071) |
| [A1172](index.html#A1172) | `SetChangeStatusIntoAttackInfoWithEtc` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L97) | [blood.rs 行 218](../../crates/game/src/jobs/fighter/brawler/blood.rs#L218) |
| [A1173](index.html#A1173) | `SetChangeStatusIntoAttackInfo` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L105) | [peer.rs 行 426](../../crates/game/src/jobs/priest/exorcist/peer.rs#L426) |
| [A1174](index.html#A1174) | `setAttackInfoType` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L65) | [powder.rs 行 47](../../crates/game/src/jobs/mage/powder.rs#L47) |
| [A1204](index.html#A1204) | `GetCurrentAttackeDamageAct` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L85) | [update.rs 行 120](../../crates/game/src/character/active_status/update.rs#L120) |
| [A1205](index.html#A1205) | `GetAttackInfoHitDelayRateDamager` | 局部参照 | 业务 | [attack](../../crates/game/src/global/attack.rs#L192) | [damage.rs 行 687](../../crates/game/src/character/damage.rs#L687) |
| [A1206](index.html#A1206) | `SetAttackInfoHitDelayRateDamager` | 局部参照 | 业务 | [attack](../../crates/game/src/global/attack.rs#L196) | [attack.rs 行 327](../../crates/game/src/attack.rs#L327) |
| [A1209](index.html#A1209) | `SetAttackInfoForceHitStunTime` | 局部参照 | 缺证 | — | 单独写 +138，区别于 +100、+10C。60 未确认强制僵直覆盖常规停顿和动作恢复的条件。 |
| [A1212](index.html#A1212) | `GetCenterXPos` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L138) | [collision.rs 行 14](../../crates/game/src/collision.rs#L14) |
| [A1213](index.html#A1213) | `GetCenterZPos` | 公共入口 | 业务 | [attack](../../crates/game/src/global/attack.rs#L142) | [collision.rs 行 16](../../crates/game/src/collision.rs#L16) |
| [A1224](index.html#A1224) | `FindShootingTarget` | 分散实现 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L31) | [mechanic.rs 行 248](../../crates/game/src/dungeon/battle/mechanic.rs#L248) |
| [A1225](index.html#A1225) | `GetShootingHorizonAngle` | 局部参照 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L86) | [aim.rs 行 87](../../crates/game/src/passive_object/aim.rs#L87) |
| [A1226](index.html#A1226) | `GetShootingVerticalAngle` | 局部参照 | 业务 | [projectile](../../crates/game/src/global/projectile.rs#L100) | [aim.rs 行 88](../../crates/game/src/passive_object/aim.rs#L88) |
| [A1244](index.html#A1244) | `FindTarget` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L262) | [enhanced.rs 行 174](../../crates/game/src/passive_object/mage/enhanced.rs#L174) |
| [A1250](index.html#A1250) | `AddAttackBox` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L147) | [motion_player.rs 行 508](../../crates/game/src/character/motion_player.rs#L508) |
| [A1251](index.html#A1251) | `ClearAttackBox` | 分散实现 | 业务 | [attack](../../crates/game/src/global/attack.rs#L152) | [motion_player.rs 行 505](../../crates/game/src/character/motion_player.rs#L505) |
| [A1271](index.html#A1271) | `GetAttackBoundRect` | 局部参照 | 业务 | [attack](../../crates/game/src/global/attack.rs#L183) | [launcher_laser.rs 行 57](../../crates/game/src/passive_object/launcher_laser.rs#L57) |
| [A1272](index.html#A1272) | `GetBoundingBoxXSize` | 局部参照 | 业务 | [attack](../../crates/game/src/global/attack.rs#L157) | [collision.rs 行 41](../../crates/game/src/collision.rs#L41) |
| [A1308](index.html#A1308) | `FindEnemyTarget` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L171) | [targeting.rs 行 418](../../crates/game/src/dungeon/battle/targeting.rs#L418) |
| [A1318](index.html#A1318) | `GetWidthObject` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L54) | [animation.rs 行 66](../../crates/client/src/animation.rs#L66) |
| [A1319](index.html#A1319) | `GetHeightObject` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L58) | [animation.rs 行 66](../../crates/client/src/animation.rs#L66) |

## 技能与输入

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A1047](index.html#A1047) | `GetLevelData` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L16) | [native.rs 行 477](../../crates/game/src/character/equipment_effects/attack/native.rs#L477) |
| [A1048](index.html#A1048) | `GetIntData` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L26) | [native.rs 行 476](../../crates/game/src/character/equipment_effects/attack/native.rs#L476) |
| [A1049](index.html#A1049) | `GetSkillLevel` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L11) | [mastery.rs 行 254](../../crates/game/src/character/mastery.rs#L254) |
| [A1094](index.html#A1094) | `GetPower` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L40) | [lantern_runner.rs 行 80](../../crates/game/src/dungeon/battle/lantern_runner.rs#L80) |
| [A1095](index.html#A1095) | `GetAttackBonusRate` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L45) | [drop.rs 行 50](../../crates/game/src/dungeon/battle/mechanic_air/drop.rs#L50) |
| [A1096](index.html#A1096) | `GetSkill` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L6) | [native.rs 行 458](../../crates/game/src/character/equipment_effects/attack/native.rs#L458) |
| [A1144](index.html#A1144) | `IsEnterCommand` | 公共入口 | 业务 | [input](../../crates/game/src/global/input.rs#L8) | [actions.rs 行 27](../../crates/game/src/character/actions.rs#L27) |
| [A1145](index.html#A1145) | `IsDownKey` | 公共入口 | 业务 | [input](../../crates/game/src/global/input.rs#L13) | [common.rs 行 1979](../../crates/game/src/jobs/common.rs#L1979) |
| [A1146](index.html#A1146) | `SetKeyxEnable` | 分散实现 | 业务 | [input](../../crates/game/src/global/input.rs#L33) | [skill_availability.rs 行 280](../../crates/game/src/character/skill_availability.rs#L280) |
| [A1147](index.html#A1147) | `GetKeyxEnable` | 分散实现 | 业务 | [input](../../crates/game/src/global/input.rs#L38) | [command.rs 行 125](../../crates/game/src/command.rs#L125) |
| [A1161](index.html#A1161) | `requestBuySkill` | 分散实现 | 业务 | [learning](../../crates/client/src/game_ui/learning.rs#L30) | [learning.rs 行 327](../../crates/client/src/game_ui/learning.rs#L327) |
| [A1167](index.html#A1167) | `SetAllCommandEnable` | 分散实现 | 业务 | [input](../../crates/game/src/global/input.rs#L43) | [skill_availability.rs 行 242](../../crates/game/src/character/skill_availability.rs#L242) |
| [A1185](index.html#A1185) | `GetBonusRateWithPassive` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L76) | [basic.rs 行 147](../../crates/game/src/jobs/basic.rs#L147) |
| [A1186](index.html#A1186) | `GetPowerWithPassive` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L82) | [skill.rs 行 69](../../crates/game/src/skill.rs#L69) |
| [A1247](index.html#A1247) | `SetStartCoolTime` | 局部参照 | 业务 | [skill](../../crates/game/src/global/skill.rs#L54) | [player.rs 行 1408](../../crates/game/src/jobs/player.rs#L1408) |
| [A1313](index.html#A1313) | `SetEnableKeyInputType` | 局部参照 | 无调用 | — | 以组、开启状态和优先级经 +3C 分派。60 的 B46FB0 检查组禁用，本项目只读组掩码，尚无按优先级成对设置和解除的调用点。 |
| [A1314](index.html#A1314) | `ApplySkillCommand` | 局部参照 | 业务 | [input](../../crates/game/src/global/input.rs#L55) | [runtime.rs 行 946](../../crates/game/src/character/runtime.rs#L946) |
| [A1333](index.html#A1333) | `GetCustomIntDataSize` | 局部参照 | 业务 | [skill](../../crates/game/src/global/skill.rs#L90) | [awakening.rs 行 77](../../crates/game/src/jobs/mage/awakening.rs#L77) |
| [A1336](index.html#A1336) | `IsKey` | 公共入口 | 业务 | [input](../../crates/game/src/global/input.rs#L18) | [input.rs 行 67](../../crates/game/src/input.rs#L67) |
| [A1337](index.html#A1337) | `IsKeyDown` | 公共入口 | 业务 | [input](../../crates/game/src/global/input.rs#L23) | [input.rs 行 147](../../crates/game/src/input.rs#L147) |
| [A1338](index.html#A1338) | `IsKeyUp` | 公共入口 | 测试 | [input](../../crates/game/src/global/input.rs#L28) | [tests.rs 行 151](../../crates/game/src/global/tests.rs#L151) |

## 界面与场景

| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |
|---|---|---|---|---|---|
| [A1128](index.html#A1128) | `isPVPMode` | 局部参照 | 业务 | [stage](../../crates/game/src/global/stage.rs#L23) | [runtime_regeneration.rs 行 71](../../crates/game/src/character/runtime_regeneration.rs#L71) |
| [A1148](index.html#A1148) | `IsFixture` | 分散实现 | 业务 | [object](../../crates/game/src/global/object.rs#L152) | [equipment.rs 行 233](../../crates/game/src/dungeon/battle/equipment.rs#L233) |
| [A1154](index.html#A1154) | `AnimationProc` | 公共入口 | 业务 | [animation](../../crates/game/src/global/animation.rs#L95) | [attack_motion.rs 行 867](../../crates/game/src/dungeon/battle/attack_motion.rs#L867) |
| [A1158](index.html#A1158) | `AddMessage` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L84) | [characters.rs 行 2936](../../crates/client/src/characters.rs#L2936) |
| [A1168](index.html#A1168) | `isDebugMode` | 脚本适配 | 脚本适配 | — | 脚本调试、断点及GM标志不代替服务端权限判断。 |
| [A1169](index.html#A1169) | `isGm` | 脚本适配 | 脚本适配 | — | 脚本调试、断点及GM标志不代替服务端权限判断。 |
| [A1170](index.html#A1170) | `setBreak` | 脚本适配 | 脚本适配 | — | 脚本调试、断点及GM标志不代替服务端权限判断。 |
| [A1180](index.html#A1180) | `GetMouseXPos` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L46) | [control_windows.rs 行 144](../../crates/client/src/control_windows.rs#L144) |
| [A1181](index.html#A1181) | `GetMouseYPos` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L51) | [control_windows.rs 行 144](../../crates/client/src/control_windows.rs#L144) |
| [A1182](index.html#A1182) | `drawToolTip` | 局部参照 | 缺证 | — | 先经 1220590 取文案后调用 4C4690。当前技能说明和物品说明各自排版，没有对应通用提示的全部尺寸、颜色和换行语义。 |
| [A1192](index.html#A1192) | `IsDimensionDungeon` | 待核实 | 业务 | [stage](../../crates/game/src/global/stage.rs#L10) | [dungeon.rs 行 336](../../crates/server/src/dungeon.rs#L336) |
| [A1193](index.html#A1193) | `IsDespairTower` | 待核实 | 后期 | — | 读取地下城 +420。60 无绝望之塔声明和消费者。死亡之塔、异界以及远古地下城各走本版分类。 |
| [A1194](index.html#A1194) | `IsAncientDungeon` | 待核实 | 业务 | [stage](../../crates/game/src/global/stage.rs#L16) | [play.rs 行 1724](../../crates/server/src/dungeon/play.rs#L1724) |
| [A1195](index.html#A1195) | `IsItemRecover` | 局部参照 | 业务 | [status](../../crates/game/src/global/status.rs#L71) | [characters.rs 行 2528](../../crates/client/src/characters.rs#L2528) |
| [A1198](index.html#A1198) | `GetCurrentModuleType` | 局部参照 | 业务 | [stage](../../crates/game/src/global/stage.rs#L32) | [player_skill_environment.rs 行 259](../../crates/game/src/character/player_skill_environment.rs#L259) |
| [A1201](index.html#A1201) | `GetCastTime` | 公共入口 | 业务 | [skill](../../crates/game/src/global/skill.rs#L35) | [at_spitfire.rs 行 40](../../crates/game/src/jobs/at_gunner/at_spitfire.rs#L40) |
| [A1202](index.html#A1202) | `StartDrawCastGauge` | 公共入口 | 业务 | [effects](../../crates/game/src/global/effects.rs#L9) | [awakening.rs 行 305](../../crates/game/src/jobs/priest/crusader/awakening.rs#L305) |
| [A1203](index.html#A1203) | `EndDrawCastGauge` | 公共入口 | 业务 | [effects](../../crates/game/src/global/effects.rs#L17) | [player.rs 行 4818](../../crates/game/src/jobs/player.rs#L4818) |
| [A1246](index.html#A1246) | `AddMessagePrintf` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L94) | [party.rs 行 1671](../../crates/client/src/characters/party.rs#L1671) |
| [A1248](index.html#A1248) | `IsTowerDungeon` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L139) | [dungeon.rs 行 263](../../crates/game/src/dungeon.rs#L263) |
| [A1249](index.html#A1249) | `IsDownHotKeyCreatorCursor` | 待核实 | 后期 | — | 4B31F0 查询缔造者光标专用热键。60 没有该职业的输入模式。 |
| [A1252](index.html#A1252) | `SetExSkillSlotVisible` | 局部参照 | 业务 | [quickslot](../../crates/client/src/game_ui/quickslot.rs#L637) | [quickslot.rs 行 380](../../crates/client/src/game_ui/quickslot.rs#L380) |
| [A1253](index.html#A1253) | `SetSkillSlotPos` | 局部参照 | 业务 | [quickslot](../../crates/client/src/game_ui/quickslot.rs#L647) | [quickslot.rs 行 673](../../crates/client/src/game_ui/quickslot.rs#L673) |
| [A1254](index.html#A1254) | `SetSkillSlotVisible` | 局部参照 | 业务 | [quickslot](../../crates/client/src/game_ui/quickslot.rs#L667) | [quickslot.rs 行 382](../../crates/client/src/game_ui/quickslot.rs#L382) |
| [A1255](index.html#A1255) | `SetSkillSlotEnable` | 局部参照 | 业务 | [quickslot](../../crates/client/src/game_ui/quickslot.rs#L690) | [quickslot.rs 行 437](../../crates/client/src/game_ui/quickslot.rs#L437) |
| [A1259](index.html#A1259) | `DrawSkillIcon` | 公共入口 | 业务 | [quickslot](../../crates/client/src/game_ui/quickslot.rs#L122) | [quickslot.rs 行 482](../../crates/client/src/game_ui/quickslot.rs#L482) |
| [A1279](index.html#A1279) | `IsVisibleCursor` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L115) | [cursor.rs 行 286](../../crates/client/src/cursor.rs#L286) |
| [A1280](index.html#A1280) | `SetVisibleCursor` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L119) | [cursor.rs 行 285](../../crates/client/src/cursor.rs#L285) |
| [A1283](index.html#A1283) | `SetClipCursor` | 局部参照 | 无调用 | — | 经 11CD800 和 558020 获取窗口并更新平台裁剪。项目将视口外指针置空，不请求操作系统限制鼠标移动。 |
| [A1284](index.html#A1284) | `IsClipCursor` | 局部参照 | 无调用 | — | 读取 1A3DEE4 的平台裁剪标志。视口内判定与窗口焦点无法回答光标是否锁在窗口中。 |
| [A1285](index.html#A1285) | `IsMousePtInWindowRect` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L111) | [cursor.rs 行 282](../../crates/client/src/cursor.rs#L282) |
| [A1286](index.html#A1286) | `SetHideFrameCNLabelHyperLink` | 待核实 | 无调用 | — | 调 11C7060 修改 CNLabelHyperLink 的边框选项。本版没有该控件类型和独立边框状态。 |
| [A1287](index.html#A1287) | `GetPopupWindowMainCotrol` | 分散实现 | 无调用 | — | 经 E69080 查窗口，再取虚表 +68 的主控件。60 项目弹窗句柄和场景控件分存，缺少窗口到统一主控件的映射。 |
| [A1288](index.html#A1288) | `GetUISystemChatControl` | 局部参照 | 无调用 | — | 沿 +40、+1A0 到 1058290 按索引查系统聊天子控件。60 按频道记录消息并构建界面，没有等价子控件数组。 |
| [A1289](index.html#A1289) | `SetGlobalChattingVisible` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L77) | [chatting.rs 行 428](../../crates/client/src/game_ui/chatting.rs#L428) |
| [A1290](index.html#A1290) | `GetGlobalChatControl` | 局部参照 | 业务 | [window](../../crates/client/src/global/window.rs#L73) | [characters.rs 行 5612](../../crates/client/src/characters.rs#L5612) |
| [A1291](index.html#A1291) | `GetGlobalMainControl` | 分散实现 | 无调用 | — | 读取当前全局对象 +3C 再取 +8。本版窗口应用持有场景，未设置独立全局主控件对象。 |
| [A1292](index.html#A1292) | `GetStrikerSkillUi` | 局部参照 | 业务 | [effects](../../crates/game/src/global/effects.rs#L61) | [common.rs 行 63](../../crates/game/src/jobs/common.rs#L63) |
| [A1293](index.html#A1293) | `SetEnableControl` | 公共入口 | 业务 | [window](../../crates/client/src/global/window.rs#L9) | [account.rs 行 168](../../crates/client/src/characters/account.rs#L168) |
| [A1294](index.html#A1294) | `SetVisibleControl` | 公共入口 | 业务 | [window](../../crates/client/src/global/window.rs#L13) | [actor_view.rs 行 1207](../../crates/client/src/actor_view.rs#L1207) |
| [A1295](index.html#A1295) | `IsESCClosableWindow` | 分散实现 | 缺证 | — | 逐窗调用虚表 +90。60 按焦点和窗口自身回调处理 Esc，处理事件不必然表示窗口允许关闭，不能以全局关闭结果代替。 |
| [A1296](index.html#A1296) | `IsDraggablePopupWindow` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L59) | [control_windows.rs 行 114](../../crates/client/src/control_windows.rs#L114) |
| [A1297](index.html#A1297) | `IsIgnoreWindowFocusOnOpen` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L17) | [window.rs 行 518](../../crates/client/src/game_ui/window.rs#L518) |
| [A1298](index.html#A1298) | `IsOpenCreatorControlPopupWindows` | 待核实 | 后期 | — | 经 E67B50 和职业条件表判断缔造者控制窗口。60 没有该职业窗口集合。 |
| [A1299](index.html#A1299) | `IsRidingObject` | 待核实 | 缺证 | — | 检查角色 +54D0 是否非空。60 的炮台、载具和抓取有不同持有关系，未证实存在同一骑乘对象字段。 |
| [A1300](index.html#A1300) | `GetStateCashShop` | 公共入口 | 业务 | [window](../../crates/client/src/global/window.rs#L41) | [key_repeat.rs 行 51](../../crates/client/src/characters/key_repeat.rs#L51) |
| [A1301](index.html#A1301) | `IsIgnoreOpenPopupCreator` | 待核实 | 后期 | — | 经 E67B50 后按类型和参数查缔造者弹窗例外。60 无对应职业或弹窗限制表。 |
| [A1302](index.html#A1302) | `IsPopupWindowOpened` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L21) | [discard.rs 行 17](../../crates/client/src/game_ui/discard.rs#L17) |
| [A1303](index.html#A1303) | `GetPopupWindows` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L25) | [window.rs 行 632](../../crates/client/src/game_ui/window.rs#L632) |
| [A1304](index.html#A1304) | `GetRewardState` | 局部参照 | 业务 | [stage](../../crates/client/src/global/stage.rs#L26) | [result.rs 行 306](../../crates/client/src/dungeon/result.rs#L306) |
| [A1305](index.html#A1305) | `GetResultState` | 局部参照 | 业务 | [stage](../../crates/client/src/global/stage.rs#L22) | [result.rs 行 353](../../crates/client/src/dungeon/result.rs#L353) |
| [A1311](index.html#A1311) | `GetCastSpeed` | 局部参照 | 业务 | [object](../../crates/game/src/global/object.rs#L107) | [runtime_resources.rs 行 364](../../crates/game/src/character/runtime_resources.rs#L364) |
| [A1321](index.html#A1321) | `IsIntersectRect` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L141) | [retained.rs 行 1191](../../crates/client/src/canvas/retained.rs#L1191) |
| [A1322](index.html#A1322) | `DrawBox` | 公共入口 | 业务 | [draw](../../crates/client/src/global/draw.rs#L5) | [mobile.rs 行 64](../../crates/client/src/canvas/mobile.rs#L64) |
| [A1323](index.html#A1323) | `DrawLine` | 待核实 | 无调用 | — | 经渲染器 +38 提交线段。现有画布没有同类直线请求，端点覆盖和抗锯齿尚未确认。 |
| [A1324](index.html#A1324) | `PutPixel` | 待核实 | 业务 | [draw](../../crates/client/src/global/draw.rs#L47) | [canvas.rs 行 975](../../crates/client/src/canvas.rs#L975) |
| [A1325](index.html#A1325) | `DrawCircle` | 待核实 | 无调用 | — | 经渲染器 +3C 提交圆形。当前特效和范围标记由 ANI 等资源提供，半径、轮廓和填充方式未与该接口对齐。 |
| [A1329](index.html#A1329) | `GetMainControl` | 分散实现 | 无调用 | — | 读取给定场景 +44，与 A1291 的 +3C、+8 分开。现有场景直接持有控件树，没有该级根控件引用。 |
| [A1330](index.html#A1330) | `IsEnableMove` | 局部参照 | 业务 | [motion](../../crates/game/src/global/motion.rs#L178) | [stick.rs 行 24](../../crates/game/src/character/runtime/stick.rs#L24) |
| [A1331](index.html#A1331) | `OpenPopupWindow` | 分散实现 | 业务 | [window](../../crates/client/src/global/window.rs#L33) | [avatar_drill.rs 行 51](../../crates/client/src/game_ui/avatar_drill.rs#L51) |
| [A1339](index.html#A1339) | `IsInScreenCollisionObject` | 局部参照 | 业务 | [draw](../../crates/client/src/global/draw.rs#L149) | [actor_view.rs 行 970](../../crates/client/src/actor_view.rs#L970) |
| [A1342](index.html#A1342) | `checkModuleType` | 局部参照 | 业务 | [stage](../../crates/game/src/global/stage.rs#L36) | [player.rs 行 3118](../../crates/game/src/jobs/player.rs#L3118) |
