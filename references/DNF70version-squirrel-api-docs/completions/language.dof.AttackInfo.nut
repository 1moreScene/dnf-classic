/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 攻击信息类 */
class AttackInfo {
	function setAttackType() {}
	/**
	 * @param {integer} element
	 * @example 示例
	 * local attackInfo = sq_GetCurrentAttackInfo(obj);
	 * attackInfo.setElement(ENUM_ELEMENT_LIGHT);
	 */
	function setElement(element) {}
	function isValidElement() {}
}