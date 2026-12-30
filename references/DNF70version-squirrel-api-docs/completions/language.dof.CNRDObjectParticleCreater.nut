/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 粒子运动参数，供粒子生成器和被动对象创建接口使用。
 */
class ParticleInfo {
	/**
	 * 水平发射角。
	 * @type {integer}
	 */
	nHorizonAngle = 0

	/**
	 * 垂直发射角。
	 * @type {integer}
	 */
	nVerticalAngle = 0

	/**
	 * 滚转角。
	 * @type {integer}
	 */
	nRollAngle = 0

	/**
	 * 粒子重力参数。
	 * @type {integer}
	 */
	nGravity = 0

	/**
	 * 是否水平翻转。
	 * @type {boolean}
	 */
	xFlip = false
}

/**
 * 粒子生成器。对象粒子生成器继承该类的定位和运动参数接口。
 */
class CNRDParticleCreater {
	/**
	 * 获取生成器使用的粒子运动参数。
	 * @returns {ParticleInfo} 没有对应对象时返回 null。
	 */
	function getParticleInfo() {}

	/**
	 * 设置粒子生成器的三轴位置。
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function SetPos(x, y, z) {}
}

/**
 * 作用于场景对象的粒子生成器。
 */
class CNRDObjectParticleCreater extends CNRDParticleCreater {
	/**
	 * 重新启动粒子生成器，从指定的时间点开始计时。
	 * @param {integer} elapsed - 起始已用时间（毫秒），传0从头开始，正值会加到重启后的经过时间上
	 * @returns {void}
	 */
	function Restart(elapsed) {}
}
