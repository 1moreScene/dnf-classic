/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 攻击信息类。
 */
class AttackInfo {
	/**
	 * 写入攻击类型。
	 * @param {integer} attackType - 攻击类型编号
	 * @returns {void}
	 */
	function setAttackType(attackType) {}

	/**
	 * 检查指定元素属性能否用于本次攻击。
	 * @param {integer} element - 元素属性编号
	 * @returns {boolean}
	 */
	function isValidElement(element) {}

	/**
	 * 是否忽略 Die Hard 的攻击标记。
	 * @type {boolean}
	 */
	isIgnoreDieHard_ = false

	/**
	 * 设置攻击的元素属性。
	 * @param {integer} element - 元素属性编号
	 * @returns {void}
	 * @example 示例
	 * local attackInfo = sq_GetCurrentAttackInfo(obj);
	 * attackInfo.setElement(ENUM_ELEMENT_LIGHT);
	 */
	function setElement(element) {}
}
