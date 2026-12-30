/**
 * Squirrel Language
 *
 * @package map class
 * @global
 * @version 3.0.7
 */

/**
 * 地图类。
 * @global
 * @exports
 */
class CNRDMap {
	/**
	 * 更新移动被动对象对地图 A* 寻路网格的影响。
	 * @param {CNRDPassiveObject} object - 会影响通行范围的被动对象
	 * @param {boolean} remove - 为真时移除该对象的占用区域，否则按对象当前边界更新占用区域
	 * @returns {void}
	 */
	function recalcAStarAttributesByMovableObject(object, remove) {}
}
