/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 基本被动对象类。
 */
class CNRDPassiveObject extends IRDCollisionObject {
	/**
	 * 读取对象当前状态编号。
	 * @returns {integer}
	 */
	function getState() {}

	/**
	 * 切换被动对象的状态。脚本回调只接收对象、状态编号和参数向量。
	 * @param {integer} state - 目标状态编号
	 * @param {IntVector} data - 状态整数参数向量
	 * @param {boolean} reserved1 - 必传的保留位，基类和脚本被动对象均不使用
	 * @param {boolean} reserved2 - 必传的保留位，基类和脚本被动对象均不使用
	 * @returns {void}
	 */
	function setState(state, data, reserved1, reserved2) {}

	/**
	 * 获取角色。
	 * @returns {IRDCharacter} 角色对象。没有对应对象时返回 null。
	 */
	function getTopCharacter() {}

	/**
	 * 获取被动(特效)对象编号。
	 * @returns {integer}
	 */
	function getPassiveObjectIndex() {}

	/**
	 * 返回对象的全局索引。
	 * @returns {integer} 对象索引
	 */
	function getObjectIndex() {}

	/**
	 * 获取默认的攻击信息。
	 * @returns {AttackInfo} description。没有对应对象时返回 null。
	 */
	function getDefaultAttackInfo() {}

	/**
	 * 取得被动对象的父碰撞对象。
	 * @returns {IRDCollisionObject} 没有对应对象时返回 null。
	 */
	function getParent() {}
}

/**
 * Lua 被动对象。
 */
class CNRDLuaPassiveObject {}

/**
 * SQR被动对象(特效)类。
 */
class CNSquirrelPassiveObject extends CNRDPassiveObject {
	/**
	 * 脚本对象保存的通用变量表。
	 * @type {CSQCommonVarlist}
	 */
	sq_var = null

	/**
	 * 为指定对象触发屏幕震动。
	 * @param {CNRDObject} object - 触发震动的对象
	 * @param {integer} power - 震动强度
	 * @param {integer} time - 持续时间
	 * @returns {void}
	 */
	function sq_setShake(object, power, time) {}

	/**
	 * 判断被动对象是否由本机控制。
	 * @returns {boolean}
	 */
	function sq_isMyControlObject() {}

	/**
	 * 创建覆盖层闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_covercreateFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 取得创建此被动对象的碰撞对象。
	 * @returns {IRDCollisionObject} 没有对应对象时返回 null。
	 */
	function sq_getCreator() {}

	/**
	 * 设置移动粒子的时间参数。
	 * @param {integer} time - 移动粒子的时间值
	 * @returns {void}
	 */
	function sq_SetMoveParticleTime(time) {}

	/**
	 * 设置被动对象移动时使用的粒子配置。
	 * @param {string} path - 粒子配置文件路径
	 * @param {float} horizonAngle - 水平发射角
	 * @param {float} verticalAngle - 垂直发射角
	 * @returns {void}
	 */
	function sq_SetMoveParticle(path, horizonAngle, verticalAngle) {}

	/**
	 * 移除移动的ptl。
	 * @returns {void}
	 */
	function sq_RemoveMoveParticle() {}

	/**
	 * 给被动对象添加粒子生成器。
	 * @param {string} path - 粒子配置文件路径
	 * @returns {void}
	 */
	function sq_AddObjectParticleCreater(path) {}

	/**
	 * 设置对象粒子的时间参数。
	 * @param {integer} time - 对象粒子的时间值
	 * @returns {void}
	 */
	function sq_SetObjectParticleTime(time) {}

	/**
	 * 设置对象粒子的位置。
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function sq_SetObjectParticlePos(x, y, z) {}

	/**
	 * 获取父对象的技能子状态。
	 * @returns {integer}
	 */
	function sq_GetParentSkillSubState() {}

	/**
	 * 获取父对象的技能主状态。
	 * @returns {integer}
	 */
	function sq_GetParentState() {}

	/**
	 * 设置最大攻击次数。
	 * @param {integer} hitCount - 攻击次数
	 * @returns {void}
	 */
	function sq_SetMaxHitCounterPerObject(hitCount) {}

	/**
	 * 寻找首个目标。
	 * @param {integer} start_x - x轴起始点
	 * @param {integer} start_end_x - x轴终止点
	 * @param {integer} y_range - y轴范围
	 * @param {integer} z_range - z轴范围
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function sq_FindFirstTarget(start_x, start_end_x, y_range, z_range) {}

	/**
	 * 寻找下一个目标。
	 * @param {IRDActiveObject} pActiveTarget - 活动类对象
	 * @param {integer} next_x_range - x轴范围
	 * @param {integer} z_range - z轴范围
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function sq_FindNextTarget(pActiveTarget, next_x_range, z_range) {}

	/**
	 * 被动对象的事件计时器。
	 * @type {EventTimer}
	 */
	timer_ = null
}
