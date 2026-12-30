/**
 * Squirrel Language
 *
 * @package 攻击信息
 * @global
 * @version 3.0.7
 */

/**
 * 攻击信息数据包类。
 * @global
 * @exports
 */
class AttackInfoPacket {
	/**
	 * 固定攻击力数值。
	 * @type {float}
	 */
	power = 0.0

	/**
	 * 百分比攻击力倍率。
	 * @type {integer}
	 */
	powerRate = 0

	/**
	 * 攻击范围倍率。
	 * @type {integer}
	 */
	sizeRate = 0

	/**
	 * 是否使用武器攻击力。
	 * @type {boolean}
	 */
	useWeapon = false

	/**
	 * 异常状态类型编号。
	 * @type {integer}
	 */
	changeStatusType = 0

	/**
	 * 异常状态触发概率。
	 * @type {float}
	 */
	changeStatusProb = 0.0

	/**
	 * 异常状态等级。
	 * @type {float}
	 */
	changeStatusLevel = 0.0

	/**
	 * 异常状态持续时间。
	 * @type {integer}
	 */
	changeStatusDuration = 0

	/**
	 * 异常状态伤害数值。保留 changeStatusdamage 的大小写。
	 * @type {integer}
	 */
	changeStatusdamage = 0

	/**
	 * 攻击的未命中率参数。
	 * @type {float}
	 */
	stuckRate = 0.0

	/**
	 * 击退方式编号。
	 * @type {integer}
	 */
	knockBackType = 0

	/**
	 * 水平方向的击退力。
	 * @type {integer}
	 */
	backForce = 0

	/**
	 * 垂直方向的浮空力。
	 * @type {integer}
	 */
	upForce = 0

	/**
	 * 命中时攻击者与受击者的停顿时间参数。
	 * @type {integer}
	 */
	hitStunTimeAttackerDamager = 0

	/**
	 * 攻击元素属性。
	 * @type {integer}
	 */
	element = 0

	/**
	 * 物理、魔法等攻击类型。
	 * @type {integer}
	 */
	eType = 0
}
