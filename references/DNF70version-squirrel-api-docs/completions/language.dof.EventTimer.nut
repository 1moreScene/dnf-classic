/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 按周期和次数触发的事件计时器。
 */
class EventTimer {
	/**
	 * 配置事件触发周期和次数。
	 * @param {integer} interval - 两次触发之间的时间
	 * @param {integer} maxCount - 最大触发次数
	 * @param {boolean} relaxedCheck - 延迟检查时是否以当前时刻安排下一次触发
	 * @param {boolean} eventOnStart - 开始时是否立即触发一次
	 * @returns {void}
	 */
	function setParameter(interval, maxCount, relaxedCheck, eventOnStart) {}

	/**
	 * 设置相邻两次事件的间隔。
	 * @param {integer} interval - 事件间隔
	 * @returns {void}
	 */
	function setEventTerm(interval) {}

	/**
	 * 设定启动时是否立即触发第一次事件。
	 * @param {boolean} eventOnStart - 为真时在开始时触发
	 * @returns {void}
	 */
	function setEventOnStart(eventOnStart) {}

	/**
	 * 设置允许触发的次数上限。
	 * @param {integer} maxCount - 最大触发次数
	 * @returns {void}
	 */
	function setEventMaxCount(maxCount) {}

	/**
	 * 切换延迟检查时的计时方式。
	 * @param {boolean} relaxedCheck - 是否从本次实际检查时刻重新计算间隔
	 * @returns {void}
	 */
	function setRelaxedCheck(relaxedCheck) {}

	/**
	 * 重置事件计时和已触发次数。
	 * @returns {void}
	 */
	function reset() {}

	/**
	 * 重置事件计时并设置初始延迟。
	 * @param {integer} initDelay - 首次触发前的延迟
	 * @returns {void}
	 */
	function resetInstant(initDelay) {}

	/**
	 * 按传入的时刻检查本次是否触发事件。
	 * @param {integer} time - 用于检查的当前时间
	 * @returns {boolean} 本次是否触发
	 */
	function isOnEvent(time) {}

	/**
	 * 读取相邻事件的时间间隔。
	 * @returns {integer}
	 */
	function getEventTerm() {}

	/**
	 * 读取事件触发次数上限。
	 * @returns {integer}
	 */
	function getEventMaxCount() {}

	/**
	 * 查询是否启用宽松的事件时间检查。
	 * @returns {boolean}
	 */
	function isRelaxedCheck() {}

	/**
	 * 判断事件计时是否已经结束。
	 * @returns {boolean}
	 */
	function isEnd() {}

	/**
	 * 读取上一次触发事件的时间。
	 * @returns {integer}
	 */
	function getLastEventTime() {}

	/**
	 * 读取下一次计划触发的时间。
	 * @returns {integer}
	 */
	function getNextEventTime() {}

	/**
	 * 查询事件计时是否启用。
	 * @returns {boolean}
	 */
	function isEnable() {}
}
