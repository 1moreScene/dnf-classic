/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 基本怪物类。
 */
class IRDMonster extends IRDActiveObject {
	/**
	 * 设置对象的主人。
	 * @param {IRDCollisionObject} master - 作为主人的碰撞对象
	 * @returns {void}
	 */
	function setMaster(master) {}

	/**
	 * 用 A* 寻路移动到指定位置。
	 * @param {integer} x - 终点横坐标
	 * @param {integer} y - 终点纵坐标
	 * @returns {void}
	 */
	function changeAI_MoveSpecificPos_WithAStar(x, y) {}
}
