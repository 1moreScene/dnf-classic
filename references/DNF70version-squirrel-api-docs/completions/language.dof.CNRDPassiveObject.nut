/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 基本被动对象类 */
class CNRDPassiveObject extends IRDCollisionObject {
	/**
	 * 获取默认的攻击信息
	 * @returns {AttackInfo} description
	 */
	function getDefaultAttackInfo() {}
	/**
	 * 获取角色
	 * @returns {IRDCharacter} 角色对象
	 */
	function getTopCharacter() {}
	/**
	 * @returns {CNRDObject}
	 */
	function getParent() {}
	/**
	 * 获取被动(特效)对象编号
	 * @returns {integer}
	 */
	function getPassiveObjectIndex() {}
	function setState() {}
	/**
	 * 返回对象的全局索引
	 * @returns {integer} 对象索引
	 */
	function getObjectIndex() {}
}

/** SQR被动对象(特效)类 */
class CNSquirrelPassiveObject extends CNRDPassiveObject {
	function sq_getCreator() {}
	/**
	 * 获取父对象的技能主状态
	 * @returns {integer}
	 */
	function sq_GetParentState() {}
	/**
	 * 附加对象粒子生成
	 * @param {string} ptlPath
	 */
	function sq_AddObjectParticleCreater(ptlPath) {}
	/**
	 * 寻找下一个目标
	 * @param {IRDActiveObject} pActiveTarget 活动类对象
	 * @param {integer} next_x_range x轴范围
	 * @param {integer} z_range z轴范围
	 * @returns {CNRDObject}
	 */
	function sq_FindNextTarget(pActiveTarget, next_x_range, z_range) {}
	/**
	 * 设置屏幕震动
	 * @param {CNRDObject} obj
	 * @param {integer} power 震动力度
	 * @param {integer} time 持续时间
	 */
	function sq_setShake(obj,power,time) {}
	/**
	 * 设置粒子对象坐标
	 * @param {integer} x
	 * @param {integer} y
	 * @param {integer} z
	 */
	function sq_SetObjectParticlePos(x, y, z) {}
	/**
	 * 设置最大攻击次数
	 * @param {integer} hitCount 攻击次数
	 */
	function sq_SetMaxHitCounterPerObject(hitCount) {}
	function sq_SetObjectParticleTime() {}
	/**
	 * 移除移动的ptl
	 */
	function sq_RemoveMoveParticle() {}
	function sq_covercreateFlash() {}
	function sq_isMyControlObject() {}
	/**
	 * 寻找首个目标
	 * @param {integer} start_x x轴起始点
	 * @param {integer} start_end_x x轴终止点
	 * @param {integer} y_range y轴范围
	 * @param {integer} z_range z轴范围
	 * @returns {CNRDObject}
	 */
	function sq_FindFirstTarget(start_x, start_end_x, y_range, z_range) {}
	/**
	 * 设置对象移动Ptl
	 * @param {string} path
	 * @param {integer} horizonAngle 水平角度
	 * @param {integer} verticalAngle 垂直角度
	 */
	function sq_SetMoveParticle(path, horizonAngle, verticalAngle) {}
	function sq_SetMoveParticleTime() {}
	/**
	 * 获取父对象的技能子状态
	 * @returns {integer}
	 */
	function sq_GetParentSkillSubState() {}

	/** @type {CSQCommonVarlist} */
	sq_var = 0
	/** @type {EventTimer} */
	timer_ = 0
}