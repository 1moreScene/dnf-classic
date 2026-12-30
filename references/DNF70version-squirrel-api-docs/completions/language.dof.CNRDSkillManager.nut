/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 技能管理器类。
 */
class CNRDSkillManager {
	/**
	 * 设置技能指令检查器。
	 * @param {CNCommandChecker} checker - 用于检查技能输入的对象
	 * @returns {void}
	 */
	function setCommandChecker(checker) {}

	/**
	 * 按槽位和技能编号装入技能。
	 * @param {integer} slot - 目标槽位编号
	 * @param {integer} skillId - 要装入的技能编号
	 * @returns {boolean} 是否装入成功
	 */
	function setSkill(slot, skillId) {}

	/**
	 * 在全部技能槽中查找技能。
	 * @param {integer} skillId - 要查找的技能编号
	 * @returns {integer} 匹配的槽位编号，未找到返回 -1
	 */
	function getSlotNumber(skillId) {}

	/**
	 * 在两排快捷栏中查找技能。检查 0 到 5 及 198 到 203 号槽位。
	 * @param {integer} skillId - 要查找的技能编号
	 * @returns {integer} 快捷槽查找结果
	 */
	function getQuickSlotNumber(skillId) {}

	/**
	 * 在技能管理器中查找空槽。
	 * @returns {integer} 空槽位置
	 */
	function getEmptySlot() {}

	/**
	 * 按下标读取槽位索引映射。
	 * @param {integer} index - 映射表中的下标
	 * @returns {integer} 槽位索引，越界返回 -1
	 */
	function getSlotindex(index) {}

	/**
	 * 获取技能。
	 * @param {integer} slotNumber - 技能快捷栏索引
	 * @returns {CNRDSkill} description。没有对应对象时返回 null。
	 */
	function getSkill(slotNumber) {}

	/**
	 * 逐槽注销技能指令并清除槽内的技能引用。
	 * @returns {void}
	 */
	function reset() {}

	/**
	 * 刷新技能管理器维护的技能树。
	 * @returns {void}
	 */
	function updateSkillTree() {}

	/**
	 * 设置所属角色。
	 * @param {IRDCharacter} chr - 角色对象
	 * @returns {void}
	 */
	function setParent(chr) {}
}
