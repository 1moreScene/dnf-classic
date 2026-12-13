/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 基本碰撞类 */
class IRDCollisionObject extends CNRDObject {
	/**
	 * 判断攻击是否为近距离攻击对象
	 * @returns {boolean}
	 */
	function isMeleeAttack() {}
	/**
	 * 发送状态并且传递过去了一个值
	 * @param {integer} state 状态id
	 * @param {integer} value 传值
	 */
	function sendStatePacket(state, value) {}
	function setMaster() {}
	/**
	 * 判断攻击是否为飞行物对象
	 * @returns {boolean} 是否为飞行物对象
	 */
	function isMissileObject() {}
	/**
	 * 获取矢量
	 * @param {string} name 唯一字符串标识名称
	 * @returns {CSQCommonVarlist}
	 */
	function getVar(name = "") {}
	/**
	 * 获取对象的阵营
	 * @returns {integer} 对象的阵营，冒险家：0，怪物：100，中立：200
	 */
	function getTeam() {}
	/**
	 * 从对象管理器获取对象ID
	 * @returns {integer} 碰撞对象ID
	 */
	function getCollisionObjectIndex() {}
	/**
	 * 发送状态包
	 * @param {integer} state 状态
	 */
	function sendStateOnlyPacket(state) {}
	function getMyPassiveObjectRandom() {}
	/**
	 * 设置开启受击框
	 * @param {boolean} enable 是否启用
	 */
	function setEnableDamageBox(enable) {}
	/**
	 * 获取我创造的特效对象的数量
	 * @param {integer} po_Index 特效编号
	 * @returns {integer} 特效对象的数量
	 */
	function getMyPassiveObjectCount(po_Index) {}
	/**
	 * 设置一个时间事件
	 * @param {integer} timeIndex 时间事件的自定义编号
	 * @param {integer} timeInterval 事件触发间隔
	 * @param {integer} timeCount 事件触发次数
	 * @param {boolean} bool true(立即触发)、false(先冷却一次再触发)
	 */
	function setTimeEvent(timeIndex, timeInterval, timeCount, bool) {}
	/**
	 * 移除所有时间事件
	 */
	function removeAllTimeEvent() {}
	/**
	 * 设置完成击打
	 * @param {CNRDObject} damager
	 */
	function addHitObject(damager) {}
	/**
	 * 获取发送的状态
	 * @returns {integer} 发送状态
	 */
	function getSendState() {}
	/**
	 * 设置改变状态开启或关闭(锁定状态)
	 * @param {boolean} bool true(锁定)/false(不锁定)
	 */
	function setEnableChangeState(bool) {}
	/**
	 * 设置过图跟随类型
	 * @param {integer} follow - 0不跟随/1跟随
	 */
	function setMapFollowType(follow) {}
	/**
	 * 从对象管理器判断目标是否为可以被伤害状态
	 * @param {CNRDObject} obj 目标对象
	 * @returns {boolean} 是否可以被伤害
	 */
	function isInDamagableState(obj) {}
	/**
	 * 停止时间事件
	 * @param {integer} timeEventIndex - 时间事件的自定义编号
	 * @returns {boolean} 是否成功停止时间事件
	 */
	function stopTimeEvent(timeEventIndex) {}
	/**
	 * 判断在某个坐标之上
	 * @param {integer} XPos X轴坐标
	 * @param {integer} YPos Y轴坐标
	 * @returns {boolean} 是否在坐标之上
	 */
	function isOverPos(XPos, YPos) {}
	/**
	 * 判断是否为敌人
	 * @param {CNRDObject} object - 目标对象
	 * @returns {boolean} 是否为敌人
	 */
	function isEnemy(object) {}
	function setEnableAttackBox() {}
	/**
	 * 重置攻击框(常用来实现多段伤害)
	 */
	function resetHitObjectList() {}
	/**
	 * 刷新设置状态数据包
	 */
	function flushSetStatePacket() {}
	/**
	 * 添加状态包
	 * @param {integer} subState - 子状态
	 * @param {any} data - 状态数据
	 * @param {integer} state - 状态
	 * @param {boolean} isSend - 是否发送
	 * @param {string} name - 描述
	 */
	function addSetStatePacket(subState, data, state, isSend, name) {}
	/**
	 * 获取我创造的特效对象
	 * @param {integer} poId 特效编号
	 * @param {integer} arrayId 在数组中的ID号
	 * @returns {CNSquirrelPassiveObject} po对象
	 */
	function getMyPassiveObject(poId, arrayId) {}
	/**
	 * 判断该时间事件是否还存在
	 * @param {integer} timeEventIndex - 时间事件的自定义编号
	 * @returns {boolean} 是否存在
	 */
	function isExistTimeEvent(timeEventIndex) {}
	/**
	 * 设置对象跟随过图
	 * @param {CNRDObject} obj - 被跟随的对象
	 */
	function setMapFollowParent(obj) {}
}
