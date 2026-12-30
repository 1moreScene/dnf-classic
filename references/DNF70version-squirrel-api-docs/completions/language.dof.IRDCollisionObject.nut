/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 基本碰撞类。
 */
class IRDCollisionObject extends CNRDObject {
	/**
	 * 重置攻击框(常用来实现多段伤害)。
	 * @returns {void}
	 */
	function resetHitObjectList() {}

	/**
	 * 刷新设置状态数据包。
	 * @returns {void}
	 */
	function flushSetStatePacket() {}

	/**
	 * 把状态变化加入待发送队列，提交队列另见 flushSetStatePacket。
	 * @param {integer} state - 请求切换到的状态
	 * @param {IntVector} data - 随状态传递的整数向量
	 * @param {integer} priority - 请求优先级
	 * @param {boolean} force - 强制处理标志
	 * @param {string} name - 标识这次请求的文本
	 * @returns {void}
	 */
	function addSetStatePacket(state, data, priority, force, name) {}

	/**
	 * 发送状态包。
	 * @param {integer} state - 状态
	 * @returns {void}
	 */
	function sendStateOnlyPacket(state) {}

	/**
	 * 发送状态并且传递过去了一个值。
	 * @param {integer} state - 状态id
	 * @param {integer} value - 传值
	 * @returns {void}
	 */
	function sendStatePacket(state, value) {}

	/**
	 * 判断是否为敌人。
	 * @param {IRDCollisionObject} object - 目标对象
	 * @returns {boolean} 是否为敌人
	 */
	function isEnemy(object) {}

	/**
	 * 设置对象跟随过图。
	 * @param {IRDCollisionObject} obj - 被跟随的对象
	 * @returns {void}
	 */
	function setMapFollowParent(obj) {}

	/**
	 * 设置过图跟随类型。
	 * @param {integer} follow - 0不跟随/1跟随
	 * @returns {void}
	 */
	function setMapFollowType(follow) {}

	/**
	 * 设置对象的主人。
	 * @param {IRDCollisionObject} master - 作为主人的碰撞对象
	 * @returns {void}
	 */
	function setMaster(master) {}

	/**
	 * 判断该时间事件是否还存在。
	 * @param {integer} timeEventIndex - 时间事件的自定义编号
	 * @returns {boolean} 是否存在
	 */
	function isExistTimeEvent(timeEventIndex) {}

	/**
	 * 设置按间隔重复触发的时间事件。角色状态使用 onTimeEvent_，被动对象使用 onTimeEvent_po_。
	 * 回调收到对象、事件编号和累计触发次数。返回 true 可在达到计划次数前结束事件。
	 * @param {integer} eventId - 在事件回调中识别事件的编号
	 * @param {integer} interval - 相邻两次触发的间隔
	 * @param {integer} count - 计划触发的次数
	 * @param {boolean} fireImmediately - 为真时立即触发第一次，否则先等待一个间隔
	 * @returns {void}
	 */
	function setTimeEvent(eventId, interval, count, fireImmediately) {}

	/**
	 * 停止时间事件。
	 * @param {integer} timeEventIndex - 时间事件的自定义编号
	 * @returns {void}
	 */
	function stopTimeEvent(timeEventIndex) {}

	/**
	 * 移除所有时间事件。
	 * @returns {void}
	 */
	function removeAllTimeEvent() {}

	/**
	 * 设置受击判定框的启用状态。
	 * @param {boolean} enable - 是否启用受击判定框
	 * @returns {void}
	 */
	function setEnableDamageBox(enable) {}

	/**
	 * 切换攻击判定框的启用状态。
	 * @param {boolean} enabled - 是否启用攻击判定框
	 * @returns {void}
	 */
	function setEnableAttackBox(enabled) {}

	/**
	 * 获取我创造的特效对象。
	 * @param {integer} poId - 特效编号
	 * @param {integer} arrayId - 在数组中的ID号
	 * @returns {CNRDPassiveObject} 没有对应对象时返回 null。
	 */
	function getMyPassiveObject(poId, arrayId) {}

	/**
	 * 获取我创造的特效对象的数量。
	 * @param {integer} po_Index - 特效编号
	 * @returns {integer} 特效对象的数量
	 */
	function getMyPassiveObjectCount(po_Index) {}

	/**
	 * 从自己拥有的指定类型被动对象中随机取得一个。
	 * @param {integer} objectIndex - 被动对象编号
	 * @returns {CNRDPassiveObject} 没有对应对象时返回 null。
	 */
	function getMyPassiveObjectRandom(objectIndex) {}

	/**
	 * 重载 1  `getVar()`
	 * 获取对象的默认脚本变量表。
	 *
	 * 重载 2  `getVar(string name)`
	 * 按名称获取对象的脚本变量表。
	 * - name  变量表名称
	 *
	 * @returns {CSQCommonVarlist} 没有对应对象时返回 null。
	 */
	function getVar(...) {}

	/**
	 * 判断在某个坐标之上。
	 * @param {integer} XPos - X轴坐标
	 * @param {integer} YPos - Y轴坐标
	 * @returns {boolean} 是否在坐标之上
	 */
	function isOverPos(XPos, YPos) {}

	/**
	 * 从对象管理器判断目标是否为可以被伤害状态。
	 * @param {IRDCollisionObject} obj - 目标对象
	 * @returns {boolean} 是否可以被伤害
	 */
	function isInDamagableState(obj) {}

	/**
	 * 判断攻击是否为飞行物对象。
	 * @returns {boolean} 是否为飞行物对象
	 */
	function isMissileObject() {}

	/**
	 * 判断攻击是否为近距离攻击对象。
	 * @returns {boolean}
	 */
	function isMeleeAttack() {}

	/**
	 * 设置对象能否切换状态。
	 * @param {boolean} enabled - 是否启用状态切换
	 * @returns {void}
	 */
	function setEnableChangeState(enabled) {}

	/**
	 * 获取发送的状态。
	 * @returns {integer} 发送状态
	 */
	function getSendState() {}

	/**
	 * 从对象管理器获取对象ID。
	 * @returns {integer} 碰撞对象ID
	 */
	function getCollisionObjectIndex() {}

	/**
	 * 获取对象的阵营。
	 * @returns {integer} 对象的阵营，冒险家：0，怪物：100，中立：200
	 */
	function getTeam() {}

	/**
	 * 把碰撞对象加入已命中对象列表。
	 * @param {IRDCollisionObject} target - 已经命中的碰撞对象
	 * @returns {void}
	 */
	function addHitObject(target) {}
}
