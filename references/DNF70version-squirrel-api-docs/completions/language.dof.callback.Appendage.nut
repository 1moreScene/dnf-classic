/**
 * 附加效果与光环回调。
 * 以 _ 结尾的声明保留回调前缀，定义脚本函数时把对应名称接在末尾。
 *
 * @package function
 * @global
 * @version 2.2.1
 */

// 附加效果脚本初始化

/**
 * 加载附加效果脚本后调用。用 appendage.sq_AddFunctionName 将事件键绑定到处理函数名。
 * 例如 `appendage.sq_AddFunctionName("proc", "updateEffect")` 将更新事件交给 `updateEffect(appendage)`。
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function sq_AddFunctionName(appendage) {}

/**
 * 附加效果脚本完成事件登记后调用，用于初始化效果及关联动画。
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function sq_AddEffect(appendage) {}

// 通过 CNSquirrelAppendage.sq_AddFunctionName 绑定的事件

/**
 * 在承载者的前层或后层绘制附加效果。
 * 事件键为 `drawAppend`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("drawAppend", "drawAppend")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {boolean} isFront - 绘制层次。false 在主体之前绘制后层，true 在主体之后绘制前层
 * @param {integer} x - 绘制基准点的屏幕 X 坐标
 * @param {integer} y - 绘制基准点的屏幕 Y 坐标
 * @param {boolean} isLeft - 绘制时是否朝左，按对象朝向与向右的方向值比较得到
 * @returns {void}
 */
function drawAppend(appendage, isFront, x, y, isLeft) {}

/**
 * 由附加效果调整免疫判定使用的伤害倍率。
 * 事件键为 `getImmuneTypeDamageRate`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("getImmuneTypeDamageRate", "getImmuneTypeDamageRate")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {integer} damageRate - 本次免疫判定中尚未调整的伤害倍率
 * @param {IRDCollisionObject} source - 与本次伤害或免疫判定关联的碰撞对象
 * @returns {integer} 写回本次免疫判定的伤害倍率。
 */
function getImmuneTypeDamageRate(appendage, damageRate, source) {}

/**
 * 决定本次是否绘制附加效果的附层。
 * 事件键为 `isDrawAppend`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("isDrawAppend", "isDrawAppend")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {boolean} true 允许继续绘制，false 跳过本次附加绘制。
 */
function isDrawAppend(appendage) {}

/**
 * 检查附加效果是否应当结束。
 * 事件键为 `isEnd`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("isEnd", "isEnd")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {boolean} true 表示附加效果应当结束。
 */
function isEnd(appendage) {}

/**
 * 应用 HP 伤害时调整本次扣除量。
 * 事件键为 `onApplyHpDamage`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onApplyHpDamage", "onApplyHpDamage")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {integer} damage - 本次准备从承载者 HP 中扣除的伤害值
 * @param {IRDCollisionObject} source - 与本次伤害或免疫判定关联的碰撞对象
 * @returns {integer} 调整后应当扣除的 HP 数量。
 */
function onApplyHpDamage(appendage, damage, source) {}

/**
 * 承载者或归属于承载者的对象发起攻击时，处理本次攻击。
 * 事件键为 `onAttackParent`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onAttackParent", "onAttackParent")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {IRDCollisionObject} attacker - 实际发起攻击的碰撞对象，可能是角色或被动对象
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {void}
 */
function onAttackParent(appendage, attacker, target, hitBox, isStuck) {}

/**
 * 附加效果自身的状态编号发生变化时，接收切换前后的状态和参数。
 * 事件键为 `onChangeState`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onChangeState", "onChangeState")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {integer} previousStateId - 附加效果切换前的状态编号
 * @param {integer} stateId - 附加效果即将进入的状态编号
 * @param {IntVector} data - 调用附加效果 setState 时传入的整数向量
 * @returns {void}
 */
function onChangeState(appendage, previousStateId, stateId, data) {}

/**
 * 承载者受到攻击时处理攻击来源和判定框。
 * 事件键为 `onDamageParent`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onDamageParent", "onDamageParent")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {IRDCollisionObject} attacker - 实际发起攻击的碰撞对象，可能是角色或被动对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {void}
 */
function onDamageParent(appendage, attacker, hitBox, isStuck) {}

/**
 * 附加效果收到场景对象销毁通知时检查是否需要失效。
 * 事件键为 `onDestroyObject`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onDestroyObject", "onDestroyObject")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {CNRDObject} destroyedObject - 场景中正在销毁的对象
 * @returns {boolean} 被销毁对象为承载者时，返回 true 会使附加效果失效。
 */
function onDestroyObject(appendage, destroyedObject) {}

/**
 * 附加效果结束时清理运行数据和关联对象。
 * 事件键为 `onEnd`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onEnd", "onEnd")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function onEnd(appendage) {}

/**
 * 处理附加效果承载者当前动画的关键帧标记。
 * 事件键为 `onParentKeyFrameFlag`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onParentKeyFrameFlag", "onParentKeyFrameFlag")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {integer} flagIndex - 承载者当前动画中的关键帧标记值
 * @returns {boolean} true 清除承载者的当前关键帧标记，false 保留。
 */
function onParentKeyFrameFlag(appendage, flagIndex) {}

/**
 * 设置承载者的 HP 时调整目标值。
 * 事件键为 `onSetHp`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onSetHp", "onSetHp")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {integer} hp - 请求设置的目标 HP 值
 * @param {IRDCollisionObject} source - 与本次 HP 变更相关的碰撞对象
 * @returns {integer} 返回 -1 保留原目标值，其他值作为新的目标 HP。
 */
function onSetHp(appendage, hp, source) {}

/**
 * 处理附加效果来源对象当前动画的关键帧标记。
 * 事件键为 `onSourceKeyFrameFlag`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onSourceKeyFrameFlag", "onSourceKeyFrameFlag")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @param {integer} flagIndex - 来源对象当前动画中的关键帧标记值
 * @returns {boolean} true 清除来源对象的当前关键帧标记，false 保留。
 */
function onSourceKeyFrameFlag(appendage, flagIndex) {}

/**
 * 附加效果开始生效时初始化运行数据。
 * 事件键为 `onStart`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onStart", "onStart")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function onStart(appendage) {}

/**
 * 承载者进入新地图时更新附加效果。
 * 事件键为 `onStartMap`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onStartMap", "onStartMap")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function onStartMap(appendage) {}

/**
 * 附加效果的有效时间届满时执行。绑定时保留 Vaild 的拼写。
 * 事件键为 `onVaildTimeEnd`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("onVaildTimeEnd", "onVaildTimeEnd")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function onVaildTimeEnd(appendage) {}

/**
 * 在绘制附加效果前准备动画和位置数据。
 * 事件键为 `prepareDraw`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("prepareDraw", "prepareDraw")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function prepareDraw(appendage) {}

/**
 * 附加效果存续期间随对象更新执行。
 * 事件键为 `proc`。处理函数名可自定，以下示例使用同名函数。
 * `appendage.sq_AddFunctionName("proc", "proc")`
 *
 * @param {CNSquirrelAppendage} appendage - 当前附加效果实例
 * @returns {void}
 */
function proc(appendage) {}

// 光环回调

/**
 * 目标脱离光环作用时，移除该目标上的光环效果。
 * `disableAuraEffect_%s` 的后缀为 sq_AddSquirrelAuraMaster 的 name。
 *
 * @param {CNSquirrelAuraMaster} aura - 正在处理目标的脚本光环管理对象
 * @param {IRDActiveObject} target - 当前接受光环判定或效果的活动对象
 * @returns {void}
 */
function disableAuraEffect_(aura, target) {}

/**
 * 目标进入光环作用范围后，对目标启用光环效果。
 * `enableAuraEffect_%s` 的后缀为 sq_AddSquirrelAuraMaster 的 name。
 *
 * @param {CNSquirrelAuraMaster} aura - 正在处理目标的脚本光环管理对象
 * @param {IRDActiveObject} target - 当前接受光环判定或效果的活动对象
 * @returns {void}
 */
function enableAuraEffect_(aura, target) {}

/**
 * 对候选目标执行光环范围判定。
 * `isInAuraRange_%s` 的后缀为 sq_AddSquirrelAuraMaster 的 name。
 *
 * @param {CNSquirrelAuraMaster} aura - 正在处理目标的脚本光环管理对象
 * @param {IRDActiveObject} target - 当前接受光环判定或效果的活动对象
 * @returns {boolean} true 表示目标在光环作用范围内。
 */
function isInAuraRange_(aura, target) {}
