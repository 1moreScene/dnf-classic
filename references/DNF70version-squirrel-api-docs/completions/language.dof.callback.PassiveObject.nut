/**
 * 被动对象回调。
 * 以 _ 结尾的声明保留回调前缀，定义脚本函数时把对应名称接在末尾。
 *
 * @package function
 * @global
 * @version 2.2.1
 */

/**
 * 脚本被动对象自身销毁时执行清理。
 * `destroy_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @returns {void}
 */
function destroy_po_(passiveObject) {}

/**
 * 选择本次命中使用的自定义特效动画文件。
 * `getCustomHitEffectFileName_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {boolean} followTarget - 命中特效是否随目标移动。回调收到的是调用方传入的当前标志值
 * @returns {string} 命中特效使用的动画文件名。
 */
function getCustomHitEffectFileName_po_(passiveObject, followTarget) {}

/**
 * 根据与本次碰撞相关的对象确定受击方向。
 * `getHitDirection_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {IRDCollisionObject} object - 参与本次命中方向判定的另一碰撞对象
 * @returns {integer} 本次受击所用的方向值。
 */
function getHitDirection_po_(passiveObject, object) {}

/**
 * 按碰撞对象索引判断被动对象是否应用角色的攻击类型转换。
 * `isApplyConversionSkillPassiveObject_%s` 的后缀为角色的脚本名。
 * 该函数只接收索引，角色名用于组成回调名。
 *
 * @param {integer} collisionIndex - 被动对象的碰撞对象索引，取值与 getCollisionObjectIndex 一致
 * @returns {boolean} 是否为此被动对象应用攻击类型转换。
 */
function isApplyConversionSkillPassiveObject_(collisionIndex) {}

/**
 * 被动对象作为攻击方完成攻击处理后执行。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 返回整数。脚本执行后继续原生的攻击后处理。
 */
function onAfterAttack_PassiveObject(passiveObject, target, hitBox, isStuck) {}

/**
 * 被动对象作为攻击方完成攻击处理后执行。
 * `onAfterAttack_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 返回整数。脚本执行后仍会查找 onAfterAttack_PassiveObject。
 */
function onAfterAttack_po_(passiveObject, target, hitBox, isStuck) {}

/**
 * 被动对象作为攻击方时处理本次攻击。
 *
 * @param {CNRDPassiveObject} passiveObject - 发起攻击的被动对象
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 本次攻击的处理结果。
 */
function onAttack_PassiveObject(passiveObject, target, hitBox, isStuck) {}

/**
 * 被动对象作为攻击方时处理本次攻击。
 * `onAttack_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 返回整数。脚本执行后继续处理被动对象的原生攻击逻辑。
 */
function onAttack_po_(passiveObject, target, hitBox, isStuck) {}

/**
 * 技能效果发生变化时，接收技能编号和对应的二进制数据。
 * `onChangeSkillEffect_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {integer} skillId - 发生效果变化的技能编号
 * @param {stBinaryData} data - 与技能效果变更一起发送的数据，按发送端写入的顺序读取
 * @returns {void}
 */
function onChangeSkillEffect_po_(passiveObject, skillId, data) {}

/**
 * 被动对象收到场景对象的创建通知。
 * `onCreateObject_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {CNRDObject} createdObject - 场景中新创建的对象
 * @returns {void}
 */
function onCreateObject_po_(passiveObject, createdObject) {}

/**
 * 被动对象收到其他场景对象的销毁通知。
 * `onDestroyObject_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {CNRDObject} destroyedObject - 场景中正在销毁的对象
 * @returns {void}
 */
function onDestroyObject_po_(passiveObject, destroyedObject) {}

/**
 * 被动对象的当前动画播放结束时执行。
 * `onEndCurrentAni_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @returns {void}
 */
function onEndCurrentAni_po_(passiveObject) {}

/**
 * 处理被动对象当前动画的关键帧标记。
 * `onKeyFrameFlag_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {integer} flagIndex - 当前动画帧携带的关键帧标记值，与动画帧序号分开计数
 * @returns {boolean} true 清除本次关键帧标记，false 保留标记。
 */
function onKeyFrameFlag_po_(passiveObject, flagIndex) {}

/**
 * 由 setTimeEvent 设置的定时事件到达触发时间时执行。
 * `onTimeEvent_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {integer} eventId - 调用 setTimeEvent 时指定的事件编号
 * @param {integer} count - 该事件截至本次的累计触发次数
 * @returns {boolean} true 结束并移除该事件。false 在次数未到上限时继续计时。
 */
function onTimeEvent_po_(passiveObject, eventId, count) {}

/**
 * 被动对象每次更新时执行附加处理。
 * `procAppend_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @returns {void}
 */
function procAppend_po_(passiveObject) {}

/**
 * 重置脚本被动对象的运行数据。
 * `reset_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @returns {void}
 */
function reset_po_(passiveObject) {}

/**
 * 被动对象收到创建时附带的自定义数据后，按写入顺序读取内容。
 * `setCustomData_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {stBinaryData} data - 创建被动对象时写入的二进制数据，读取类型及顺序需与写入时一致
 * @returns {void}
 */
function setCustomData_po_(passiveObject, data) {}

/**
 * 切换被动对象的状态，只接收对象、状态编号和整数向量。
 * `setState_po_%s` 的后缀为 pushPassiveObj 登记的被动对象脚本名。
 *
 * @param {CNSquirrelPassiveObject} passiveObject - 触发回调的脚本被动对象
 * @param {integer} stateId - 本次要进入的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @returns {void}
 */
function setState_po_(passiveObject, stateId, data) {}
