/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 包围盒，保存三轴位置与尺寸，用于范围和中心位置查询。
 * 构造重载 1  `BoundingBox()` 创建空判定框。
 * 构造重载 2  `BoundingBox(x, y, z)` 只指定起点，尺寸为零。
 * 构造重载 3  `BoundingBox(x, y, z, sizeX, sizeY, sizeZ)` 指定起点、宽度、纵深和高度。
 */
class BoundingBox {
	/**
	 * 重载 1  `BoundingBox()`
	 * 创建位置和尺寸均为零的判定框。
	 *
	 * 重载 2  `BoundingBox(integer x, integer y, integer z)`
	 * 用指定位置创建判定框，三个方向的尺寸均为零。
	 * - x  起点横坐标
	 * - y  起点纵坐标
	 * - z  起点高度
	 *
	 * 重载 3  `BoundingBox(integer x, integer y, integer z, integer sizeX, integer sizeY, integer sizeZ)`
	 * 指定判定框的起点及沿三条坐标轴延伸的尺寸。
	 * - x  起点横坐标
	 * - y  起点纵坐标
	 * - z  起点高度
	 * - sizeX  沿X轴的宽度
	 * - sizeY  沿Y轴的纵深
	 * - sizeZ  沿Z轴的高度
	 */
	constructor(...) {}

	/**
	 * 检查判定框是否为零。
	 * @returns {boolean}
	 */
	function isZero() {}

	/**
	 * 取得判定框的 X 轴中心。
	 * @returns {integer} 横坐标加宽度的一半后转为整数
	 */
	function getCenterXPos() {}

	/**
	 * 此方法与 getCenterXPos 使用相同的计算，实际返回 X 轴中心。
	 * @returns {integer} 按X分量计算的中心值
	 */
	function getCenterYPos() {}

	/**
	 * 此方法实际返回 X 轴中心。要读取 Z 轴中心可用 sq_GetCenterZPos(box)。
	 * @returns {integer} 按X分量计算的中心值
	 */
	function getCenterZPos() {}
}
