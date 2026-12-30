/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 控件类。
 */
class IControl {
	/**
	 * 检查指定控件是否存在。
	 * @param {IControl} control - 要检查的控件
	 * @returns {boolean}
	 */
	function IsExist(control) {}

	/**
	 * 是否被点击。
	 * @returns {boolean} 是否点击
	 */
	function IsClick() {}

	/**
	 * 是否被双击。
	 * @returns {boolean} 是否双击
	 */
	function IsDoubleClick() {}

	/**
	 * 是否右键点击。
	 * @returns {boolean} 是否右键点击
	 */
	function IsRClick() {}

	/**
	 * 是否处于区域内。
	 * @returns {boolean} 是否处于区域内
	 */
	function IsOver() {}

	/**
	 * 是否处于绝对区域内。
	 * @returns {boolean} 是否处于绝对区域内
	 */
	function IsOverAbsolutely() {}

	/**
	 * 判断鼠标是否悬停在控件上或正在点击控件。
	 * @returns {boolean}
	 */
	function IsOverOrClick() {}

	/**
	 * 是否左键按下。
	 * @returns {boolean} 是否左键按下
	 */
	function IsLBDown() {}

	/**
	 * 是否左键抬起。
	 * @returns {boolean} 是否左键抬起
	 */
	function IsLBUp() {}

	/**
	 * 是否处于右键按下状态。
	 * @returns {boolean} 是否右键按下
	 */
	function IsRBDown() {}

	/**
	 * 是否右键抬起。
	 * @returns {boolean} 是否右键抬起
	 */
	function IsRBUp() {}

	/**
	 * 是否可拖拽。
	 * @returns {boolean} 是否可拖拽
	 */
	function IsDragable() {}

	/**
	 * 是否可见。
	 * @returns {boolean} 是否可见
	 */
	function IsVisible() {}

	/**
	 * 是否可用。
	 * @returns {boolean} 是否可用
	 */
	function IsEnable() {}

	/**
	 * 是否处于高亮状态。
	 * @returns {boolean} 是否高亮
	 */
	function IsHighlight() {}

	/**
	 * 是否获得焦点。
	 * @returns {boolean} 是否获得焦点
	 */
	function IsFocus() {}

	/**
	 * 是否处于拖拽状态。
	 * @returns {boolean} 是否拖拽
	 */
	function IsDrag() {}

	/**
	 * 判断控件是否处于放下状态。
	 * @returns {boolean}
	 */
	function IsDrop() {}

	/**
	 * 是否编辑框获得焦点。
	 * @returns {boolean} 是否编辑框获得焦点
	 */
	function IsEditFocus() {}

	/**
	 * 是否窗口焦点。
	 * @returns {boolean} 是否窗口焦点
	 */
	function IsWindowFocus() {}

	/**
	 * 是否自动重置鼠标检查。
	 * @returns {boolean} 是否自动重置鼠标检查
	 */
	function IsAutoMouseCheckReset() {}

	/**
	 * 设置控件是否可见。
	 * @param {boolean} visible - 是否可见
	 * @returns {void}
	 */
	function SetVisible(visible) {}

	/**
	 * 设置控件是否可用。
	 * @param {boolean} enable - 是否可用
	 * @returns {void}
	 */
	function SetEnable(enable) {}

	/**
	 * 获取控件的X坐标。
	 * @returns {integer} 控件的X坐标
	 */
	function GetXPos() {}

	/**
	 * 获取控件的Y坐标。
	 * @returns {integer} 控件的Y坐标
	 */
	function GetYPos() {}

	/**
	 * 判断父控件是否正在拖动。
	 * @returns {boolean}
	 */
	function IsParentDrager() {}
}
