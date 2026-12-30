/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 鼠标类。
 */
class IMouse {
	/**
	 * 读取鼠标左键状态。
	 * @returns {integer}
	 */
	function GetLButton() {}

	/**
	 * 读取鼠标右键状态。
	 * @returns {integer}
	 */
	function GetRButton() {}

	/**
	 * 获取鼠标的X坐标。
	 * @returns {integer}
	 */
	function GetXPos() {}

	/**
	 * 获取鼠标的Y坐标。
	 * @returns {integer}
	 */
	function GetYPos() {}

	/**
	 * 设置鼠标横坐标。
	 * @param {integer} x - 目标横坐标
	 * @returns {void}
	 */
	function SetXPos(x) {}

	/**
	 * 设置鼠标纵坐标。
	 * @param {integer} y - 目标纵坐标
	 * @returns {void}
	 */
	function SetYPos(y) {}

	/**
	 * 设置鼠标位置偏移。
	 * @param {integer} x - 横向偏移
	 * @param {integer} y - 纵向偏移
	 * @returns {void}
	 */
	function SetPosOffset(x, y) {}

	/**
	 * 按游戏窗口坐标设置鼠标位置。
	 * @param {integer} x - 窗口内横坐标
	 * @param {integer} y - 窗口内纵坐标
	 * @returns {void}
	 */
	function SetPosBasedOnGameWindow(x, y) {}

	/**
	 * 设置鼠标左键状态。
	 * @param {integer} state - 左键状态值
	 * @returns {void}
	 */
	function SetLButton(state) {}

	/**
	 * 设置鼠标右键状态。
	 * @param {integer} state - 右键状态值
	 * @returns {void}
	 */
	function SetRButton(state) {}

	/**
	 * 处理鼠标消息，更新指针位置、按键和滚轮状态。
	 * @param {integer} message - 窗口鼠标消息编号
	 * @param {integer} wParam - 鼠标消息的按键状态，滚轮消息的高16位给出滚动量
	 * @param {integer} lParam - 坐标消息的低16位为横坐标，高16位为纵坐标，均按有符号数读取
	 * @returns {void}
	 */
	function Proc(message, wParam, lParam) {}

	/**
	 * 设置鼠标位置。
	 * @param {integer} x - 目标横坐标
	 * @param {integer} y - 目标纵坐标
	 * @returns {void}
	 */
	function SetPos(x, y) {}

	/**
	 * 锁定鼠标。
	 * @returns {void}
	 */
	function LockMouseClick() {}

	/**
	 * 解除鼠标锁定。
	 * @returns {void}
	 */
	function ReleaseMouseClick() {}

	/**
	 * 设置滚轮向上滚动的标记。
	 * @param {boolean} up - 是否向上滚动
	 * @returns {void}
	 */
	function SetMouseWheelUp(up) {}

	/**
	 * 设置滚轮向下滚动的标记。
	 * @param {boolean} down - 是否向下滚动
	 * @returns {void}
	 */
	function SetMouseWheelDown(down) {}

	/**
	 * 设置鼠标滚轮的变化量。
	 * @param {integer} delta - 滚轮增量
	 * @returns {void}
	 */
	function SetMouseWheelDelta(delta) {}

	/**
	 * 设置鼠标指针当前任务。
	 * @param {integer} action - 光标任务或样式编号
	 * @returns {void}
	 */
	function SetMouseTask(action) {}

	/**
	 * 设置鼠标是否启用。
	 * @param {boolean} enabled - 是否允许鼠标输入
	 * @returns {void}
	 */
	function SetEnable(enabled) {}

	/**
	 * 判断左键是否按下。
	 * @returns {boolean}
	 */
	function IsLBDown() {}

	/**
	 * 判断左键是否抬起。
	 * @returns {boolean}
	 */
	function IsLBUp() {}

	/**
	 * 判断鼠标是否按下。
	 * @returns {boolean}
	 */
	function isButtonDownEvent() {}

	/**
	 * 判断鼠标是否抬起。
	 * @returns {boolean}
	 */
	function isButtonUpEvent() {}

	/**
	 * 判断右键是否按下。
	 * @returns {boolean}
	 */
	function IsRBDown() {}

	/**
	 * 判断右键是否抬起。
	 * @returns {boolean}
	 */
	function IsRBUp() {}

	/**
	 * 查询鼠标是否使用 DirectInput。
	 * @returns {boolean}
	 */
	function IsUseDirectInputMouse() {}

	/**
	 * 判断鼠标滚轮是否向上。
	 * @returns {boolean}
	 */
	function IsWheelUp() {}

	/**
	 * 判断鼠标滚轮是否向下。
	 * @returns {boolean}
	 */
	function IsWheelDown() {}

	/**
	 * 获取鼠标是否可用。
	 * @returns {boolean}
	 */
	function GetEnable() {}

	/**
	 * 读取鼠标滚轮的变化量。
	 * @returns {integer}
	 */
	function GetMouseWheelDelta() {}

	/**
	 * 获取当前鼠标任务编号。
	 * @returns {integer}
	 */
	function GetMouseTask() {}
}
