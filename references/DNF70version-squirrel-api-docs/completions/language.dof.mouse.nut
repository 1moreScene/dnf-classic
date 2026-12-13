/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 鼠标类 */
class IMouse {
	/**
	 * 设置是否可用
	 * @param {boolean} enable

	 */
	function SetEnable(enable) {}
	/**
	 * 锁定鼠标

	 */
	function LockMouseClick() {}
	function Proc() {}
	/**
	 * 判断左键是否按下
	 * @returns {boolean}
	 */
	function IsLBDown() {}
	function SetMouseWheelUp() {}
	/**
	 * 判断鼠标是否抬起
	 * @returns {boolean}
	 */
	function isButtonUpEvent() {}
	/**
	 * 获取鼠标是否可用
	 * @returns {boolean}
	 */
	function GetEnable() {}
	/**
	 * 判断鼠标滚轮是否向下
	 * @returns {boolean}
	 */
	function IsWheelDown() {}
	function SetMouseWheelDown() {}
	/**
	 * @returns {integer} 鼠标事件id
	 */
	function GetMouseTask() {}
	/**
	 * 设置鼠标坐标
	 * @param {integer} x
	 * @param {integer} y
	 */
	function SetPos(x, y) {}
	/**
	 * 解除鼠标锁定
	 */
	function ReleaseMouseClick() {}
	function SetMouseWheelDelta() {}
	function GetLButton() {}
	/**
	 * 判断鼠标滚轮是否向上
	 * @returns {boolean}
	 */
	function IsWheelUp() {}
	/**
	 * 判断左键是否抬起
	 * @returns {boolean}
	 */
	function IsLBUp() {}
	function GetRButton() {}
	/**
	 * 判断右键是否抬起
	 * @returns {boolean}
	 */
	function IsRBUp() {}
	function SetRButton() {}
	/**
	 * 获取鼠标的X坐标
	 * @returns {integer}
	 */
	function GetXPos() {}
	function IsUseDirectInputMouse() {}
	function SetPosBasedOnGameWindow() {}
	function GetMouseWheelDelta() {}
	function SetLButton() {}
	/**
	 * 设置鼠标的偏移量
	 * @param {integer} x
	 * @param {integer} y

	 */
	function SetPosOffset(x, y) {}
	/**
	 * 设置鼠标光标的样式
	 * @param {integer} action
	 */
	function SetMouseTask(action) {}
	/**
	 * 获取鼠标的Y坐标
	 * @returns {integer}
	 */
	function GetYPos() {}
	/**
	 * 判断鼠标是否按下
	 * @returns {boolean}
	 */
	function isButtonDownEvent() {}
	/**
	 * 判断右键是否按下
	 * @returns {boolean}
	 */
	function IsRBDown() {}
	/**
	 * 设置鼠标的Y坐标
	 * @param {integer} y

	 */
	function SetYPos(y) {}
	/**
	 * 设置鼠标的X坐标
	 * @param {integer} x

	 */
	function SetXPos(x) {}
}