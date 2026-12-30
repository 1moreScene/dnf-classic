/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 基本AI角色类。
 */
class IRDAICharacter extends IRDCharacter {
	/**
	 * 设置召唤这个 AI 角色的对象。
	 * @param {IRDActiveObject} master - 召唤者
	 * @returns {void}
	 */
	function setSummonMaster(master) {}

	/**
	 * 设置对象的主人。
	 * @param {IRDCollisionObject} master - 作为主人的碰撞对象
	 * @returns {void}
	 */
	function setMaster(master) {}

	/**
	 * 设置 AI 角色的索引。
	 * @param {integer} index - AI角色索引
	 * @returns {void}
	 */
	function setAICharacterIndex(index) {}

	/**
	 * 判断对象是否为 AI 角色。
	 * @returns {boolean}
	 */
	function isAICharacter() {}

	/**
	 * 获取 AI 角色的索引。
	 * @returns {integer}
	 */
	function getAICharacterIndex() {}

	/**
	 * 标记此 AI 角色是否由地图原本配置。
	 * @param {boolean} original - 是否为地图原有角色
	 * @returns {void}
	 */
	function setMapOriginalAICharacter(original) {}
}
