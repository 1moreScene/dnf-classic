/**
 * 角色、状态、技能与界面回调。
 * 以 _ 结尾的声明保留回调前缀，定义脚本函数时把对应名称接在末尾。
 *
 * @package function
 * @global
 * @version 2.2.1
 */

// 角色与地图

/**
 * 检查角色当前与哪个地面物品重叠。
 * `checkOverItemObject_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDItemObject} 与角色重叠的物品对象，没有对应物品时为 null。
 */
function checkOverItemObject_(character) {}

/**
 * 角色初始化脚本加载后，建立该角色使用的脚本数据。
 * `create_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function create_(character) {}

/**
 * 查询当前游戏模式下使用的伤害倍率。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {float} 当前游戏模式的伤害倍率。
 */
function getCurrentModuleDamageRate(character) {}

/**
 * 查询角色是否正骑乘其他对象。
 * `isRidingToObject_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 返回 -1 时直接判为骑乘，其他值继续检查角色当前状态。
 */
function isRidingToObject_(character) {}

/**
 * 检查物品能否使用。
 * `isUsableItem_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} itemIndex - 待使用物品的物品编号
 * @returns {boolean} 是否允许使用该物品。
 */
function isUsableItem_(character, itemIndex) {}

/**
 * 结束地图。
 * `onEndMap_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onEndMap_(character) {}

/**
 * 切换当前角色时，接收新设置的角色对象。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onSetCharacter(character) {}

/**
 * 角色进入副本时执行初始化处理。
 * `onStartDungeon_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onStartDungeon_(character) {}

/**
 * 进入地图。
 * `onStartMap_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onStartMap_(character) {}

/**
 * 在角色的常规更新中执行附加处理。
 * `procAppend_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 本次附加更新的处理结果。
 */
function procAppend_(character) {}

/**
 * 更新角色的前冲动作。
 * `procDash_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function procDash_(character) {}

/**
 * 重置对象。
 * `reset_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function reset_(character) {}

/**
 * 在副本开始时按当前游戏模式和重置条件初始化角色。
 * `resetDungeonStart_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，5 个参数）  `resetDungeonStart_(IRDSQRCharacter character, integer moduleType, integer resetType, boolean keepState, boolean resetSkillUseCount) → integer`
 *
 * 调用形式 2（通用角色逐项通知已登记状态，5 个参数）  `resetDungeonStart_(IRDSQRCharacter character, integer moduleType, integer resetType, boolean keepState, boolean resetSkillUseCount) → void`
 *
 * 调用形式 3（复仇者逐项通知已登记状态，5 个参数）  `resetDungeonStart_(CNAvenger character, integer moduleType, integer resetType, boolean keepState, boolean resetSkillUseCount) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} moduleType - 当前游戏模式编号，与 sq_GetCurrentModuleType 的返回值一致
 * @param {integer} resetType - 副本开始时传入的重置类型，决定角色和已穿戴装备采用的重置分支
 * @param {boolean} keepState - 是否保留角色的部分运行状态。true 跳过常规清理，并保留技能使用次数
 * @param {boolean} resetSkillUseCount - 是否清空按技能编号累计的使用次数，仅在 keepState 为 false 时生效
 * @returns {integer|void} 角色回调读取整数结果，状态回调忽略返回值。
 */
function resetDungeonStart_(character, moduleType, resetType, keepState, resetSkillUseCount) {}

/**
 * 发送设置 HP 的请求前，检查目标 HP 和恢复标志。
 * `sendSetHpPacket_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} hp - 请求设置的目标 HP 值
 * @param {boolean} isRecovery - 是否按恢复处理。true 表示恢复
 * @returns {boolean} 返回 true 继续原生 HP 设置流程，false 跳过该流程。
 */
function sendSetHpPacket_(character, hp, isRecovery) {}

/**
 * 发送设置 MP 的请求前，检查目标 MP 和恢复标志。
 * `sendSetMpPacket_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} mp - 请求设置的目标 MP 值
 * @param {boolean} isRecovery - 是否按恢复处理。true 表示恢复
 * @returns {boolean} 返回 true 继续原生 MP 设置流程，false 跳过该流程。
 */
function sendSetMpPacket_(character, mp, isRecovery) {}

/**
 * 应用异常状态前检查异常类型和等级。
 * `setActiveStatus_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} statusType - 要施加或解除的异常状态类型编号
 * @param {integer} level - 本次设置的异常状态等级，0 用于解除已有状态
 * @returns {integer} 0 跳过后续的原生异常状态处理，非 0 继续处理。
 */
function setActiveStatus_(character, statusType, level) {}

// 状态与定时事件

/**
 * 将切换状态的请求加入队列前，检查目标状态和随附数据。
 * `addSetStatePacket_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} stateId - 本次要进入的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @returns {integer} 返回 -1 时跳过原生入队步骤，其他值继续入队。
 */
function addSetStatePacket_(character, stateId, data) {}

/**
 * 角色切换投掷动作阶段时处理目标投掷状态。
 * `changeTrhowState_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} throwState - 要切换到的投掷动作阶段编号
 * @returns {boolean} true 表示脚本已处理，false 继续原生投掷状态切换。
 */
function changeTrhowState_(character, throwState) {}

/**
 * 决定画面滚动时是否采用脚本设置的基准坐标。
 * `getScrollBasisPos_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，1 个参数）  `getScrollBasisPos_(IRDSQRCharacter character) → boolean`
 *
 * 调用形式 2（复仇者状态，1 个参数）  `getScrollBasisPos_(CNAvenger character) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {boolean} true 表示采用脚本设置的画面滚动基准位置。
 */
function getScrollBasisPos_(character) {}

/**
 * 角色完成状态切换后，通知新状态脚本。
 * `onAfterSetState_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，4 个参数）  `onAfterSetState_(IRDSQRCharacter character, integer stateId, IntVector data, boolean resetTimer) → void`
 *
 * 调用形式 2（复仇者状态，4 个参数）  `onAfterSetState_(CNAvenger character, integer stateId, IntVector data, boolean resetTimer) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} stateId - 切换后的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @param {boolean} resetTimer - 是否重置状态计时器。true 从头计时，false 保留原计时
 * @returns {void}
 */
function onAfterSetState_(character, stateId, data, resetTimer) {}

/**
 * 技能效果发生变化时，接收技能编号和对应的二进制数据。
 * `onChangeSkillEffect_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，3 个参数）  `onChangeSkillEffect_(IRDSQRCharacter character, integer skillId, stBinaryData data) → void`
 *
 * 调用形式 2（通用角色状态，3 个参数）  `onChangeSkillEffect_(IRDSQRCharacter character, integer skillId, stBinaryData data) → void`
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 发生效果变化的技能编号
 * @param {stBinaryData} data - 与技能效果变更一起发送的数据，按发送端写入的顺序读取
 * @returns {void}
 */
function onChangeSkillEffect_(character, skillId, data) {}

/**
 * 当前动画播放结束。
 * `onEndCurrentAni_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，1 个参数）  `onEndCurrentAni_(IRDSQRCharacter character) → void`
 *
 * 调用形式 2（复仇者状态，1 个参数）  `onEndCurrentAni_(CNAvenger character) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {void}
 */
function onEndCurrentAni_(character) {}

/**
 * 退出当前状态时，按原状态名通知脚本即将进入的状态。
 * `onEndState_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，2 个参数）  `onEndState_(IRDSQRCharacter character, integer nextStateId) → void`
 *
 * 调用形式 2（复仇者状态，2 个参数）  `onEndState_(CNAvenger character, integer nextStateId) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} nextStateId - 退出本状态后将进入的状态编号
 * @returns {void}
 */
function onEndState_(character, nextStateId) {}

/**
 * 动画进入指定帧时通知当前状态脚本。
 * `onEnterFrame_%s` 的后缀为 pushState 登记的 sklName。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} frameIndex - 刚进入的动画帧索引
 * @returns {void}
 */
function onEnterFrame_(character, frameIndex) {}

/**
 * 当前动画出现关键帧标记时处理该标记。
 * `onKeyFrameFlag_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，2 个参数）  `onKeyFrameFlag_(IRDSQRCharacter character, integer flagIndex) → boolean`
 *
 * 调用形式 2（复仇者状态，2 个参数）  `onKeyFrameFlag_(CNAvenger character, integer flagIndex) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} flagIndex - 当前动画帧携带的关键帧标记值，与动画帧序号分开计数
 * @returns {boolean} true 清除本次关键帧标记，false 保留标记。
 */
function onKeyFrameFlag_(character, flagIndex) {}

/**
 * 更新当前状态。
 * `onProc_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，1 个参数）  `onProc_(IRDSQRCharacter character) → void`
 *
 * 调用形式 2（复仇者状态，1 个参数）  `onProc_(CNAvenger character) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {void}
 */
function onProc_(character) {}

/**
 * 处理当前状态的控制输入。
 * `onProcCon_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，1 个参数）  `onProcCon_(IRDSQRCharacter character) → void`
 *
 * 调用形式 2（复仇者状态，1 个参数）  `onProcCon_(CNAvenger character) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {void}
 */
function onProcCon_(character) {}

/**
 * 进入 pushState 登记的角色状态时初始化该状态。
 * `onSetState_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，4 个参数）  `onSetState_(IRDSQRCharacter character, integer stateId, IntVector data, boolean resetTimer) → void`
 *
 * 调用形式 2（复仇者状态，4 个参数）  `onSetState_(CNAvenger character, integer stateId, IntVector data, boolean resetTimer) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} stateId - 本次要进入的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @param {boolean} resetTimer - 是否重置状态计时器。true 从头计时，false 保留原计时
 * @returns {void}
 */
function onSetState_(character, stateId, data, resetTimer) {}

/**
 * 由 setTimeEvent 设置的定时事件到达触发时间时执行。
 * `onTimeEvent_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，3 个参数）  `onTimeEvent_(IRDSQRCharacter character, integer eventId, integer count) → boolean`
 *
 * 调用形式 2（复仇者状态，3 个参数）  `onTimeEvent_(CNAvenger character, integer eventId, integer count) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} eventId - 调用 setTimeEvent 时指定的事件编号
 * @param {integer} count - 该事件截至本次的累计触发次数
 * @returns {boolean} true 结束并移除该事件。false 在次数未到上限时继续计时。
 */
function onTimeEvent_(character, eventId, count) {}

/**
 * 角色切换状态时接收目标状态及附带数据。
 * `setState_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} stateId - 本次要进入的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @param {boolean} resetTimer - 是否重置状态计时器。true 从头计时，false 保留原计时
 * @returns {integer} 返回整数。脚本执行后仍会继续原生状态切换。
 */
function setState_(character, stateId, data, resetTimer) {}

// 攻击、受击与免疫判定

/**
 * 选择本次命中使用的自定义特效动画文件。
 * `getCustomHitEffectFileName_%s` 的后缀为 pushState 登记的 sklName。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {boolean} followTarget - 命中特效是否随目标移动。回调收到的是调用方传入的当前标志值
 * @returns {string} 命中特效使用的动画文件名。
 */
function getCustomHitEffectFileName_(character, followTarget) {}

/**
 * 根据与本次碰撞相关的对象确定受击方向。
 * `getHitDirection_%s` 的后缀为 pushState 登记的 sklName。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {IRDCollisionObject} object - 参与本次命中方向判定的另一碰撞对象
 * @returns {integer} 本次受击所用的方向值。
 */
function getHitDirection_(character, object) {}

/**
 * 根据原生免疫判定和攻击来源决定免疫类型。
 * `getImmuneType_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} immuneType - 原生逻辑计算的免疫类型
 * @param {IRDCollisionObject} source - 与本次伤害或免疫判定关联的碰撞对象
 * @returns {integer} 最终使用的免疫类型。
 */
function getImmuneType_(character, immuneType, source) {}

/**
 * 在判定免疫类型时调整伤害倍率。
 * `getImmuneTypeDamgeRate_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} damageRate - 本次免疫判定中尚未调整的伤害倍率
 * @param {IRDCollisionObject} source - 与本次伤害或免疫判定关联的碰撞对象
 * @returns {integer} 调整后的伤害倍率，将写回本次免疫判定。
 */
function getImmuneTypeDamgeRate_(character, damageRate, source) {}

/**
 * 基于角色原有的破招判定，决定当前能否被破招。
 * `isCounterState_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {boolean} isCounter - 原生逻辑对当前状态的破招判定结果
 * @returns {boolean} 是否按破招状态处理。
 */
function isCounterState_(character, isCounter) {}

/**
 * 决定当前状态下是否强制执行命中检查。
 * `isForceHitCheck_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，1 个参数）  `isForceHitCheck_(IRDSQRCharacter character) → boolean`
 *
 * 调用形式 2（复仇者状态，1 个参数）  `isForceHitCheck_(CNAvenger character) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {boolean} 是否强制检查命中。
 */
function isForceHitCheck_(character) {}

/**
 * 攻击方处理完本次攻击后收到通知。
 * `onAfterAttack_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，4 个参数）  `onAfterAttack_(IRDSQRCharacter character, IRDCollisionObject target, BoundingBox hitBox, boolean isStuck) → integer`
 *
 * 调用形式 2（通用角色状态，4 个参数）  `onAfterAttack_(IRDSQRCharacter character, IRDCollisionObject target, BoundingBox hitBox, boolean isStuck) → void`
 *
 * 调用形式 3（复仇者状态，3 个参数）  `onAfterAttack_(CNAvenger character, IRDCollisionObject target, BoundingBox hitBox) → void`
 *
 * 复仇者状态回调省略 isStuck。省略该参数与传入 false 含义不同。
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer|void} 角色回调读取整数结果，状态回调忽略返回值。
 */
function onAfterAttack_(character, target, hitBox, isStuck = null) {}

/**
 * 受击方处理完本次攻击后收到通知。
 * `onAfterDamage_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，3 个参数）  `onAfterDamage_(IRDSQRCharacter character, IRDCollisionObject attacker, BoundingBox hitBox) → void`
 *
 * 调用形式 2（复仇者状态，3 个参数）  `onAfterDamage_(CNAvenger character, IRDCollisionObject attacker, BoundingBox hitBox) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} attacker - 实际发起攻击的碰撞对象，可能是角色或被动对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @returns {void}
 */
function onAfterDamage_(character, attacker, hitBox) {}

/**
 * 攻击方处理本次攻击时收到通知。
 * `onAttack_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，4 个参数）  `onAttack_(IRDSQRCharacter character, IRDCollisionObject target, BoundingBox hitBox, boolean isStuck) → integer`
 *
 * 调用形式 2（通用角色状态，4 个参数）  `onAttack_(IRDSQRCharacter character, IRDCollisionObject target, BoundingBox hitBox, boolean isStuck) → void`
 *
 * 调用形式 3（复仇者状态，3 个参数）  `onAttack_(CNAvenger character, IRDCollisionObject target, BoundingBox hitBox) → void`
 *
 * 复仇者状态回调省略 isStuck。省略该参数与传入 false 含义不同。
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer|void} 角色回调读取整数结果，状态回调忽略返回值。
 */
function onAttack_(character, target, hitBox, isStuck = null) {}

/**
 * 攻击方在处理本次攻击前收到通知。
 * `onBeforeAttack_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，4 个参数）  `onBeforeAttack_(IRDSQRCharacter character, IRDCollisionObject target, BoundingBox hitBox, boolean isStuck) → integer`
 *
 * 调用形式 2（通用角色状态，4 个参数）  `onBeforeAttack_(IRDSQRCharacter character, IRDCollisionObject target, BoundingBox hitBox, boolean isStuck) → void`
 *
 * 调用形式 3（复仇者状态，3 个参数）  `onBeforeAttack_(CNAvenger character, IRDCollisionObject target, BoundingBox hitBox) → void`
 *
 * 复仇者状态回调省略 isStuck。省略该参数与传入 false 含义不同。
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer|void} 角色回调读取整数结果，状态回调忽略返回值。
 */
function onBeforeAttack_(character, target, hitBox, isStuck = null) {}

/**
 * 攻击前由被动技能处理本次攻击的对象和判定框。
 * `OnBeforeAttackPassiveSkill_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {boolean} 返回布尔值。后续状态回调的查找不受该值影响。
 */
function OnBeforeAttackPassiveSkill_(character, target, hitBox, isStuck) {}

/**
 * 受击方在处理本次攻击前收到通知。
 * `onBeforeDamage_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，1 个参数）  `onBeforeDamage_(IRDSQRCharacter character) → void`
 *
 * 调用形式 2（通用角色状态，4 个参数）  `onBeforeDamage_(IRDSQRCharacter character, IRDCollisionObject attacker, BoundingBox hitBox, boolean isStuck) → void`
 *
 * 调用形式 3（复仇者状态，3 个参数）  `onBeforeDamage_(CNAvenger character, IRDCollisionObject attacker, BoundingBox hitBox) → void`
 *
 * 角色回调只传角色。状态回调一起传入攻击方和判定框，只有通用角色状态还传入未命中标志。
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} attacker - 实际发起攻击的碰撞对象，可能是角色或被动对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {void}
 */
function onBeforeDamage_(character, attacker = null, hitBox = null, isStuck = null) {}

/**
 * 发生暴击时通知攻击方角色，并区分实际攻击对象与受击对象。
 * `onCriticalHit_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，3 个参数）  `onCriticalHit_(IRDSQRCharacter character, IRDCollisionObject attacker, IRDCollisionObject target) → void`
 *
 * 调用形式 2（复仇者状态，3 个参数）  `onCriticalHit_(CNAvenger character, IRDCollisionObject attacker, IRDCollisionObject target) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} attacker - 实际发起攻击的碰撞对象，可能是角色或被动对象
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @returns {void}
 */
function onCriticalHit_(character, attacker, target) {}

/**
 * 受击方处理本次攻击时收到通知。
 * `onDamage_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，3 个参数）  `onDamage_(IRDSQRCharacter character, IRDCollisionObject attacker, BoundingBox hitBox) → void`
 *
 * 调用形式 2（复仇者状态，3 个参数）  `onDamage_(CNAvenger character, IRDCollisionObject attacker, BoundingBox hitBox) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} attacker - 实际发起攻击的碰撞对象，可能是角色或被动对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @returns {void}
 */
function onDamage_(character, attacker, hitBox) {}

/**
 * 决定是否对指定碰撞对象进行命中检测。
 * `onIsCheckHitCollision_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，2 个参数）  `onIsCheckHitCollision_(IRDSQRCharacter character, IRDCollisionObject object) → boolean`
 *
 * 调用形式 2（复仇者状态，2 个参数）  `onIsCheckHitCollision_(CNAvenger character, IRDCollisionObject object) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {IRDCollisionObject} object - 准备与当前角色进行命中检测的碰撞对象
 * @returns {boolean} 是否对该对象检查命中碰撞。
 */
function onIsCheckHitCollision_(character, object) {}

// 场景对象

/**
 * 调用 callBackAllObject 时，逐个接收场景中符合筛选条件的对象。
 * `onAllCallBack_%s` 的后缀为 pushState 登记的 sklName。
 * 省略筛选值时按 0 处理，遍历全部对象。非零值用于筛选对象类型。
 *
 * 调用形式 1（其余筛选值，包括省略时的 0，3 个参数）  `onAllCallBack_(IRDSQRCharacter character, CNRDObject object, integer callbackId) → boolean`
 *
 * 调用形式 2（筛选值 0x01，3 个参数）  `onAllCallBack_(IRDSQRCharacter character, IRDCollisionObject object, integer callbackId) → boolean`
 *
 * 调用形式 3（筛选值 0x11，3 个参数）  `onAllCallBack_(IRDSQRCharacter character, IRDActiveObject object, integer callbackId) → boolean`
 *
 * 调用形式 4（筛选值 0x21，3 个参数）  `onAllCallBack_(IRDSQRCharacter character, CNRDPassiveObject object, integer callbackId) → boolean`
 *
 * 调用形式 5（筛选值 0x111，3 个参数）  `onAllCallBack_(IRDSQRCharacter character, IRDCharacter object, integer callbackId) → boolean`
 *
 * 调用形式 6（筛选值 0x211，3 个参数）  `onAllCallBack_(IRDSQRCharacter character, IRDMonster object, integer callbackId) → boolean`
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {CNRDObject} object - 本轮遍历到的对象，具体类型由 callBackAllObject 的第三个参数决定
 * @param {integer} callbackId - 调用 callBackAllObject 时传入的回调标识，供脚本区分不同遍历任务
 * @returns {boolean} 本次对象的处理结果。遍历不会因返回 false 而终止。
 */
function onAllCallBack_(character, object, callbackId) {}

/**
 * 收到对象创建通知。
 * `onCreateObject_%s` 的后缀为 pushState 登记的 sklName。
 *
 * 调用形式 1（通用角色状态，2 个参数）  `onCreateObject_(IRDSQRCharacter character, CNRDObject createdObject) → void`
 *
 * 调用形式 2（复仇者状态，2 个参数）  `onCreateObject_(CNAvenger character, CNRDObject createdObject) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {CNRDObject} createdObject - 场景中新创建的对象
 * @returns {void}
 */
function onCreateObject_(character, createdObject) {}

/**
 * 收到对象销毁通知。
 * `onDestroyObject_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，2 个参数）  `onDestroyObject_(IRDSQRCharacter character, CNRDObject destroyedObject) → void`
 *
 * 调用形式 2（通用角色状态，2 个参数）  `onDestroyObject_(IRDSQRCharacter character, CNRDObject destroyedObject) → void`
 *
 * 调用形式 3（复仇者状态，2 个参数）  `onDestroyObject_(CNAvenger character, CNRDObject destroyedObject) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {CNRDObject} destroyedObject - 场景中正在销毁的对象
 * @returns {void}
 */
function onDestroyObject_(character, destroyedObject) {}

// 技能、指令与冷却

/**
 * 判断是否允许用指令发动该技能。
 * `checkCommandEnable_%s` 的后缀为技能编号对应的技能名。
 *
 * 调用形式 1（通用角色技能，1 个参数）  `checkCommandEnable_(IRDSQRCharacter character) → boolean`
 *
 * 调用形式 2（复仇者技能，1 个参数）  `checkCommandEnable_(CNAvenger character) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {boolean} true 表示允许使用该技能的指令。
 */
function checkCommandEnable_(character) {}

/**
 * 判断本次检查的技能能否发动。
 * `checkExecutableSkill_%s` 的后缀为技能编号对应的技能名。
 *
 * 调用形式 1（通用角色技能，1 个参数）  `checkExecutableSkill_(IRDSQRCharacter character) → boolean`
 *
 * 调用形式 2（复仇者技能，1 个参数）  `checkExecutableSkill_(CNAvenger character) → boolean`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {boolean} true 表示可以发动该技能。
 */
function checkExecutableSkill_(character) {}

/**
 * 刷新角色当前可以使用的技能指令。
 * `flushCommandEnable_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 指令可用状态的刷新结果。
 */
function flushCommandEnable_(character) {}

/**
 * 判断当前状态是否允许后跳。
 * `isEnableBackStepState_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {boolean} 当前状态是否允许后跳。
 */
function isEnableBackStepState_(character) {}

/**
 * 使用技能时逐项通知已登记的状态脚本。
 * `onUseSkill_%s` 的后缀为 pushState 登记的 sklName，遍历各登记项时分别调用。
 *
 * 调用形式 1（通用角色逐项通知已登记状态，3 个参数）  `onUseSkill_(IRDSQRCharacter character, integer skillId, integer level) → void`
 *
 * 调用形式 2（复仇者逐项通知已登记状态，3 个参数）  `onUseSkill_(CNAvenger character, integer skillId, integer level) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @param {integer} skillId - 本次使用的技能编号
 * @param {integer} level - 该技能本次使用的等级
 * @returns {void}
 */
function onUseSkill_(character, skillId, level) {}

/**
 * 角色使用技能时，通知被动技能处理本次施放。
 * `onUseSkillPassiveSkill_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 本次使用的技能编号
 * @param {integer} level - 该技能本次使用的等级
 * @returns {void}
 */
function onUseSkillPassiveSkill_(character, skillId, level) {}

/**
 * 按技能编号和当前等级更新被动技能。
 * `ProcPassiveSkill_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 正在处理的被动技能编号
 * @param {integer} level - 角色当前的该技能等级
 * @returns {boolean} 返回布尔值。角色更新循环不据此中断对其他技能的处理。
 */
function ProcPassiveSkill_(character, skillId, level) {}

/**
 * 更新角色技能。
 * `procSkill_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function procSkill_(character) {}

/**
 * 决定是否允许取消当前动作并施放技能。
 * `setEnableCancelSkill_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {boolean} enabled - 本次请求的技能取消开关，true 表示启用
 * @returns {boolean} 实际传给角色的技能取消开关。
 */
function setEnableCancelSkill_(character, enabled) {}

/**
 * 按索引加载技能用到的特效动画。
 * `sq_LoadSkillEffect_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} index - 传给 sq_LoadEffectAnis 的特效动画索引
 * @returns {void}
 */
function sq_LoadSkillEffect_(character, index) {}

/**
 * 开始技能冷却时处理技能编号、等级和冷却时长。
 * 若执行了各状态的冷却回调，此处收到最后一次处理得到的时长。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 进入冷却的技能编号
 * @param {integer} level - 用于计算冷却的技能等级
 * @param {integer} coolTime - 当前冷却时长，单位为毫秒。-1 表示尚未指定时长
 * @returns {integer} 非负值覆盖当前冷却时长，负值保留原值。
 */
function startSkillCoolTime(character, skillId, level, coolTime) {}

/**
 * 开始技能冷却时处理技能编号、等级和冷却时长。
 * `startSkillCoolTime_%s` 的后缀为 pushState 登记的 sklName，遍历各登记项时分别调用。
 * 未指定冷却时长且找到了技能时，以 getCoolTime 的计算值开始，每个状态的返回值传给下一个状态。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 进入冷却的技能编号
 * @param {integer} level - 用于计算冷却的技能等级
 * @param {integer} coolTime - 当前冷却时长，单位为毫秒。-1 表示尚未指定时长
 * @returns {integer} 交给后续冷却计算的时长，单位为毫秒。
 */
function startSkillCoolTime_(character, skillId, level, coolTime) {}

/**
 * 检查角色是否收回觉醒技能。
 * `takingAwakenSkillBack_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {boolean} 脚本需返回布尔值。该回调执行后，调用方直接返回 true。
 */
function takingAwakenSkillBack_(character) {}

/**
 * 在原生技能使用逻辑执行后接收施放前取得的同一组参数。
 * `useSkill_after_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 本次使用的技能编号
 * @param {boolean} consumeMp - 是否检查并扣除本次施放所需的 MP
 * @param {boolean} checkItems - 是否检查施放所需的物品并准备消耗清单
 * @param {float} mpRate - 施放前按技能编号查询的 MP 消耗倍率，来自 getSkillMpRate
 * @returns {boolean} 施放后的脚本处理结果。技能使用是否成功由原生调用决定。
 */
function useSkill_after_(character, skillId, consumeMp, checkItems, mpRate) {}

/**
 * 在原生技能使用逻辑执行前读取本次施放参数和 MP 消耗倍率。
 * `useSkill_before_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} skillId - 本次使用的技能编号
 * @param {boolean} consumeMp - 是否检查并扣除本次施放所需的 MP
 * @param {boolean} checkItems - 是否检查施放所需的物品并准备消耗清单
 * @param {float} mpRate - 施放前按技能编号查询的 MP 消耗倍率，来自 getSkillMpRate
 * @returns {boolean} 施放前的脚本处理结果。原生逻辑仍会继续执行。
 */
function useSkill_before_(character, skillId, consumeMp, checkItems, mpRate) {}

// 动画、帧、音效与绘制

/**
 * 在角色主体之前或之后绘制附加内容。
 * `drawAppend_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {boolean} isFront - 绘制层次。false 在主体之前绘制后层，true 在主体之后绘制前层
 * @param {integer} x - 绘制基准点的屏幕 X 坐标
 * @param {integer} y - 绘制基准点的屏幕 Y 坐标
 * @returns {integer} 返回整数。脚本执行后仍会继续原生附加绘制。
 */
function drawAppend_(character, isFront, x, y) {}

/**
 * 按攻击段数取得普通攻击动画。
 * `getAttackAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} attackIndex - 普通攻击的段索引
 * @returns {CNRDAnimation} 普通攻击动画。
 */
function getAttackAni_(character, attackIndex) {}

/**
 * 查询指定攻击段从哪一帧开始允许取消。
 * `getAttackCancelStartFrame_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} attackIndex - 普通攻击的段索引
 * @returns {integer} 该段攻击允许取消的起始帧索引。
 */
function getAttackCancelStartFrame_(character, attackIndex) {}

/**
 * 查询普通攻击可取消起始帧表的条目数。
 * `getAttackCancelStartFrameSize_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 可查询的攻击段数。
 */
function getAttackCancelStartFrameSize_(character) {}

/**
 * 取得增益技能动画。
 * `getBuffAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 增益技能动画。
 */
function getBuffAni_(character) {}

/**
 * 取得受击动画。
 * `getDamageAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} damageIndex - 受击动作的动画索引
 * @returns {CNRDAnimation} 受击动画。
 */
function getDamageAni_(character, damageIndex) {}

/**
 * 取得前冲动画。
 * `getDashAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 前冲动画。
 */
function getDashAni_(character) {}

/**
 * 取得前冲攻击动画。
 * `getDashAttackAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 前冲攻击动画。
 */
function getDashAttackAni_(character) {}

/**
 * 取得前冲攻击信息。
 * `getDashAttackInfo_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {AttackInfo} 前冲攻击的攻击信息。
 */
function getDashAttackInfo_(character) {}

/**
 * 取得前冲攻击停止滑动帧。
 * `getDashAttackSlideStopFrame_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 前冲攻击停止滑动的帧索引。
 */
function getDashAttackSlideStopFrame_(character) {}

/**
 * 取得指定攻击段使用的默认攻击信息。
 * `getDefaultAttackInfo_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} attackIndex - 普通攻击的段索引
 * @returns {AttackInfo} 对应攻击段的攻击信息。
 */
function getDefaultAttackInfo_(character, attackIndex) {}

/**
 * 取得倒地动画。
 * `getDownAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 倒地动画。
 */
function getDownAni_(character) {}

/**
 * 取得拾取物品动画。
 * `getGetItemAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 拾取物品动画。
 */
function getGetItemAni_(character) {}

/**
 * 取得跳跃动画。
 * `getJumpAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 跳跃动画。
 */
function getJumpAni_(character) {}

/**
 * 取得跳跃攻击动画。
 * `getJumpAttackAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 跳跃攻击动画。
 */
function getJumpAttackAni_(character) {}

/**
 * 取得跳跃攻击信息。
 * `getJumpAttackInfo_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {AttackInfo} 跳跃攻击的攻击信息。
 */
function getJumpAttackInfo_(character) {}

/**
 * 取得跳跃下降起始帧。
 * `getJumpDownStartFrame_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 下落阶段的起始帧索引。
 */
function getJumpDownStartFrame_(character) {}

/**
 * 取得落地起始帧。
 * `getJumpLandStartFrame_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 落地阶段的起始帧索引。
 */
function getJumpLandStartFrame_(character) {}

/**
 * 取得跳跃上升起始帧。
 * `getJumpUpStartFrame_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 跳跃上升阶段的起始帧索引。
 */
function getJumpUpStartFrame_(character) {}

/**
 * 取得移动动画。
 * `getMoveAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 移动动画。
 */
function getMoveAni_(character) {}

/**
 * 取得翻身动作使用的动画。
 * `getOverturnAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 翻身动作使用的动画。
 */
function getOverturnAni_(character) {}

/**
 * 取得休息动画。
 * `getRestAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 休息动画。
 */
function getRestAni_(character) {}

/**
 * 取得蹲伏动作使用的动画。
 * `getSitAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 蹲伏动作使用的动画。
 */
function getSitAni_(character) {}

/**
 * 取得站立待机动画。
 * `getStayAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {CNRDAnimation} 站立待机动画。
 */
function getStayAni_(character) {}

/**
 * 按投掷动作索引取得蓄力阶段的动画。
 * `getThrowChargeAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} throwIndex - 对应的投掷动画索引
 * @returns {CNRDAnimation} 蓄力阶段的动画。
 */
function getThrowChargeAni_(character, throwIndex) {}

/**
 * 按投掷动作索引取得出手阶段的动画。
 * `getThrowShootAni_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} throwIndex - 对应的投掷动画索引
 * @returns {CNRDAnimation} 出手阶段的动画。
 */
function getThrowShootAni_(character, throwIndex) {}

/**
 * 播放前冲攻击音效。
 * `playDashAttackSound_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 0 继续播放角色默认前冲攻击音效，非 0 跳过该音效。
 */
function playDashAttackSound_(character) {}

/**
 * 角色移动时播放对应的动作音效。
 * `playMoveSound_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function playMoveSound_(character) {}

/**
 * 在绘制角色之前更新绘制所需的数据。
 * `prepareDraw_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，1 个参数）  `prepareDraw_(IRDSQRCharacter character) → integer`
 *
 * 调用形式 2（复仇者状态，1 个参数）  `prepareDraw_(CNAvenger character) → void`
 *
 * @param {IRDSQRCharacter|CNAvenger} character - 触发回调的角色，复仇者路径传入 CNAvenger
 * @returns {integer|void} 角色回调读取整数结果，状态回调忽略返回值。
 */
function prepareDraw_(character) {}

/**
 * 角色切换当前动画时接收新的动画对象。
 * `setCurrentAnimation_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {CNRDAnimation} animation - 本次设置为当前动画的对象
 * @returns {void}
 */
function setCurrentAnimation_(character, animation) {}

/**
 * 创建角色脚本数据后，初始化各动作的帧索引。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {integer} 帧索引初始化结果。
 */
function sq_InitFrameIndices(character) {}

// 窗口、鼠标与自定义界面

/**
 * 绘制角色自定义界面。
 * `drawCustomUI_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function drawCustomUI_(character) {}

/**
 * 绘制主界面上的角色自定义内容。
 * `drawMainCustomUI_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function drawMainCustomUI_(character) {}

/**
 * 游戏窗口重新激活时通知角色脚本。
 * `onActiveWindow_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} activation - 窗口激活消息的激活方式，取消息参数的低 16 位
 * @returns {void}
 */
function onActiveWindow_(character, activation) {}

/**
 * 关闭弹窗。
 * `onClosePopupWindow_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} windowId - 触发事件的弹窗类型编号
 * @param {integer} windowIndex - 该类型下的弹窗实例索引，用于区分同类弹窗
 * @returns {void}
 */
function onClosePopupWindow_(character, windowId, windowIndex) {}

/**
 * 游戏窗口失去激活状态时通知角色脚本。
 * `onInActiveWindow_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onInActiveWindow_(character) {}

/**
 * 鼠标左键在角色界面上松开时接收指针坐标。
 * `onLButtonUpCharacter_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} mouseX - 鼠标指针的 X 坐标
 * @param {integer} mouseY - 鼠标指针的 Y 坐标
 * @returns {void}
 */
function onLButtonUpCharacter_(character, mouseX, mouseY) {}

/**
 * 按下鼠标左键。
 * `onMouseLeftButtonDown_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onMouseLeftButtonDown_(character) {}

/**
 * 松开鼠标左键。
 * `onMouseLeftButtonUp_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onMouseLeftButtonUp_(character) {}

/**
 * 鼠标在角色界面上移动时接收指针坐标。
 * `onMouseMoveCharacter_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} mouseX - 鼠标指针的 X 坐标
 * @param {integer} mouseY - 鼠标指针的 Y 坐标
 * @returns {void}
 */
function onMouseMoveCharacter_(character, mouseX, mouseY) {}

/**
 * 按下鼠标右键。
 * `onMouseRightButtonDown_%s` 的后缀可取角色脚本名或 `pushState` 登记的 `sklName`，按下列调用形式区分。
 *
 * 调用形式 1（角色回调，1 个参数）  `onMouseRightButtonDown_(IRDSQRCharacter character) → void`
 *
 * 调用形式 2（通用角色状态，1 个参数）  `onMouseRightButtonDown_(IRDSQRCharacter character) → void`
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onMouseRightButtonDown_(character) {}

/**
 * 松开鼠标右键。
 * `onMouseRightButtonUp_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @returns {void}
 */
function onMouseRightButtonUp_(character) {}

/**
 * 打开弹窗。
 * `onOpenPopupWindow_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {integer} windowId - 触发事件的弹窗类型编号
 * @param {integer} windowIndex - 该类型下的弹窗实例索引，用于区分同类弹窗
 * @returns {void}
 */
function onOpenPopupWindow_(character, windowId, windowIndex) {}

/**
 * 更新技能商店时处理商店控件。
 * `onProcSkillShop_%s` 的后缀为角色的脚本名。
 *
 * @param {IRDSQRCharacter} character - 触发回调的脚本角色
 * @param {IControl} control - 本次更新的技能商店界面控件
 * @returns {void}
 */
function onProcSkillShop_(character, control) {}

// 技能商店

/**
 * 在技能商店处理学习技能或退还技能等级的请求。
 *
 * 调用形式 1（单次学习，refund 固定为 0，amount 取低 8 位，5 个参数）  `requestBuy(IRDCharacter character, CNRDSkill skill, integer skillId, integer refund, integer amount) → boolean`
 *
 * 调用形式 2（批量处理，原数量为负时 refund 为 1，amount 取绝对值，5 个参数）  `requestBuy(IRDCharacter character, CNRDSkill skill, integer skillId, integer refund, integer amount) → boolean`
 *
 * @param {IRDCharacter} character - 本次操作所属的角色
 * @param {CNRDSkill} skill - 本次操作的技能对象
 * @param {integer} skillId - 该技能在角色技能表中的编号
 * @param {integer} refund - 整数标记。0 表示学习，1 表示退还
 * @param {integer} amount - 本次增减的技能等级数，方向由 refund 表示
 * @returns {boolean} 返回布尔值。该值不决定技能是否成功学会，批量处理也不会据此停止。
 */
function requestBuy(character, skill, skillId, refund, amount) {}

/**
 * 向技能商店请求退还已学的技能等级。
 *
 * @param {IRDCharacter} character - 本次操作所属的角色
 * @param {CNRDSkill} skill - 本次操作的技能对象
 * @param {integer} skillId - 该技能在角色技能表中的编号
 * @param {integer} amount - 申请退还的技能等级数，取数量的低 8 位
 * @returns {boolean} 返回布尔值。调用方不根据该值撤销退还请求。
 */
function requestRefund(character, skill, skillId, amount) {}

// 瞄准标记

/**
 * 为瞄准标记处理自定义动画。
 *
 * @param {CNAimPointMark} mark - 当前瞄准标记对象
 * @param {IRDCharacter} character - 使用瞄准标记的角色
 * @returns {boolean} 是否已由脚本处理瞄准标记动画。
 */
function CNAimPointMarkCustomAnimation(mark, character) {}

/**
 * 创建瞄准标记时，为指定角色提供标记动画。
 *
 * @param {IRDCharacter} character - 本次操作所属的角色
 * @returns {CNRDAnimation} 瞄准标记使用的动画对象。
 */
function CreateAimPointMark(character) {}

/**
 * 判断瞄准标记是否可以移到指定位置。
 *
 * @param {CNAimPointMark} mark - 当前瞄准标记对象
 * @param {IRDCharacter} character - 使用瞄准标记的角色
 * @param {integer} x - 准备移动到的场景 X 坐标
 * @param {integer} y - 准备移动到的场景 Y 坐标
 * @returns {boolean} true 表示允许移动到指定位置。
 */
function isMovablePos_CNAimPointMark(mark, character, x, y) {}

// 外观绘制

/**
 * 在虚拟角色主体绘制前后添加自定义绘制内容。
 *
 * @param {integer} job - 虚拟角色的基础职业编号
 * @param {integer} growType - 该职业的转职编号
 * @param {integer} x - 绘制基准点的屏幕 X 坐标
 * @param {integer} y - 绘制基准点的屏幕 Y 坐标
 * @param {boolean} isFront - 绘制层次。false 在主体之前绘制后层，true 在主体之后绘制前层
 * @param {boolean} isOpaque - 角色绘制颜色的透明度分量是否为 255，即完全不透明
 * @returns {void}
 */
function drawAppend_VirtualCharacter(job, growType, x, y, isFront, isOpaque) {}

/**
 * 绘制虚拟角色时按职业和转职选择外观动画。
 *
 * @param {integer} job - 虚拟角色的基础职业编号
 * @param {integer} growType - 该职业的转职编号
 * @param {integer} x - 绘制基准点的屏幕 X 坐标
 * @param {integer} y - 绘制基准点的屏幕 Y 坐标
 * @param {boolean} isFront - 绘制层次。false 在主体之前绘制后层，true 在主体之后绘制前层
 * @param {boolean} isOpaque - 角色绘制颜色的透明度分量是否为 255，即完全不透明
 * @returns {void}
 */
function drawGrowAvatarAniType(job, growType, x, y, isFront, isOpaque) {}
