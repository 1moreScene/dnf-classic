/**
 * Squirrel Language
 *
 * @package ObjectManager method
 * @global
 * @version 3.0.7
 */

/**
 * 管理场景对象，提供坐标换算、拾取检测和碰撞对象查询。
 * @global
 * @exports
 */
class CNRDObjectManager {
	/**
	 * 获取碰撞对象的数量。
	 * @returns {integer} 碰撞对象的数量
	 */
	function getCollisionObjectNumber() {}

	/**
	 * 将屏幕横坐标换算为场地横坐标。
	 * @param {integer} screenX - 屏幕横坐标，例如鼠标横坐标
	 * @param {integer} drawLayer - 选择水平滚动偏移的绘制层
	 * @returns {integer} 场地横坐标
	 */
	function getFieldXPos(screenX, drawLayer) {}

	/**
	 * 从屏幕纵坐标和高度换算场地纵坐标。
	 * @param {integer} screenY - 屏幕纵坐标
	 * @param {integer} height - 换算时加上的高度偏移
	 * @param {integer} drawLayer - 选择纵向滚动偏移的绘制层
	 * @returns {integer} 场地纵坐标
	 */
	function getFieldYPos(screenY, height, drawLayer) {}

	/**
	 * 从屏幕纵坐标和场地纵坐标反推高度。
	 * @param {integer} screenY - 屏幕纵坐标
	 * @param {integer} fieldY - 对象在场地中的纵坐标
	 * @param {integer} drawLayer - 选择纵向滚动偏移的绘制层
	 * @returns {integer} 离地高度
	 */
	function getFieldZPos(screenY, fieldY, drawLayer) {}

	/**
	 * 判断碰撞对象所在位置是否满足拾取指定物品的条件。
	 * @param {IRDCollisionObject} actor - 尝试拾取的对象
	 * @param {CNRDItemObject} item - 待拾取的场景物品
	 * @returns {boolean}
	 */
	function isValidGetItemPos(actor, item) {}

	/**
	 * 从对象管理器获取场地的物品对象。
	 * @param {integer} IMouseX - 鼠标X轴坐标
	 * @param {integer} IMouseY - 鼠标Y轴坐标
	 * @returns {CNRDItemObject} 返回场地的物品对象。没有对应对象时返回 null。
	 */
	function getMeetItemObject(IMouseX, IMouseY) {}

	/**
	 * 按索引取得场景中的碰撞对象。
	 * @param {integer} index - 碰撞对象数组中从零开始的下标
	 * @returns {IRDCollisionObject} 对应对象，越界时为 null
	 */
	function getCollisionObject(index) {}
}
