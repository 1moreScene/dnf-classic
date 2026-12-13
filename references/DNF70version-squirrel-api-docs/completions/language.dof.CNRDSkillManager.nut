/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 技能管理器类 */
class CNRDSkillManager {
	/**
	 * 获取技能槽位数量
	 * @param {integer} skillIndex - 技能索引
	 * @returns {integer} 技能槽位数量
	 */
	function getSlotNumber(skillIndex) {}
	/**
	 * 设置所属角色
	 * @param {IRDSQRCharacter} chr - 角色对象
	 */
	function setParent(chr) {}
	function getSlotindex() {}
	/**
	 * 设置按键检查器
	 * @param {CNRDCommandChecker} cmdChecker - 按键检查器对象
	 */
	function setCommandChecker(cmdChecker) {}
	function setSkill() {}
	function getQuickSlotNumber() {}
	function reset() {}
	function updateSkillTree() {}
	/**
	 * 获取技能
	 * @param {integer} slotNumber 技能快捷栏索引
	 * @returns {CNRDSkill} description
	 */
	function getSkill(slotNumber) {}
	function getEmptySlot() {}
}