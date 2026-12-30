/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 记录起始时间、暂停状态和经过时间的计时器。
 */
class CNTimer {
	/**
	 * 启动计时器，IsTime() 比较已过时间与设定时限。
	 * @param {integer} duration - 到时阈值，单位为毫秒
	 * @param {integer} elapsed - 启动时传入的初始计时时间
	 * @returns {void}
	 */
	function Start(duration, elapsed) {}

	/**
	 * 重置定时器。
	 * @returns {void}
	 */
	function Reset() {}

	/**
	 * 判断定时器是否启用。
	 * @returns {boolean}
	 */
	function IsEnable() {}

	/**
	 * 设置计时器是否启用。
	 * @param {boolean} enable - 为真时启用计时器
	 * @returns {void}
	 */
	function SetEnable(enable) {}

	/**
	 * 判断定时器是否启动。
	 * @returns {boolean}
	 */
	function IsStart() {}

	/**
	 * 判断已过时间是否达到 Start 传入的时限。
	 * @returns {boolean}
	 */
	function IsTime() {}

	/**
	 * 挂起定时器。
	 * @returns {void}
	 */
	function Suspend() {}

	/**
	 * 判断定时器是否挂起。
	 * @returns {boolean}
	 */
	function IsSuspend() {}

	/**
	 * 读取已过时间。未启用或未启动时返回零，暂停时保持暂停前的值。
	 * @returns {integer} 已经过的毫秒数
	 */
	function Get() {}
}
