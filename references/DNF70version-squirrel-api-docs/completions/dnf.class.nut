/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 场景中的物品对象。
 */
class CNRDItemObject extends CNRDObject {}

/**
 * 场景中的虚拟角色对象。
 */
class CNRDVirtualCharacter extends CNRDObject {}

/**
 * 念气环绕对象。
 */
class CNATSpiralNen {}

/**
 * 用于显示瞄准位置的场景对象。
 */
class CNAimPointMark extends CNRDObject {}

/**
 * 物品实例，区别于场景中的 CNRDItemObject。
 */
class IRDItem {}

/**
 * 地下城对象，可通过 sq_GetDungeonByStage 取得。
 */
class CNRDDungeon {}

/**
 * 图像接口，由 CNImagePackEx.GetImage 返回。
 */
class IImage {}

/**
 * 图像包，按图像索引获取图像。
 */
class CNImagePackEx {
	/**
	 * 从图像包中取得指定图像。
	 * @param {integer} index - 图像在包中的索引
	 * @returns {IImage} 相应图像。没有对应对象时返回 null。
	 */
	function GetImage(index) {}
}
