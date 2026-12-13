/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

class EventTimer {
	/**
	 * @returns {integer}
	 */
	function getLastEventTime() {}
	/**
	 * @param {integer} int1
	 * @param {integer} int2
	 */
	function setParameter(int1,int2) {}
	/**
	 * @returns {boolean}
	 */
	function isRelaxedCheck() {}
	/**
	 * @returns {boolean}
	 */
	function isEnable() {}
	/**
	 * @param {integer} time
	 * @returns {boolean}
	 */
	function isOnEvent(time) {}
	/**
	 * @returns {integer}
	 */
	function getEventTerm() {}
	/**
	 * @returns {boolean}
	 */
	function isEnd() {}
	function setEventTerm() {}
	function setRelaxedCheck() {}
	/**
	 * @param {boolean}
	 */
	function setEventOnStart(bool) {}
	function reset() {}
	/**
	 * @returns {integer}
	 */
	function getNextEventTime() {}
	/**
	 * @returns {integer}
	 */
	function getEventMaxCount() {}
	/**
	 * @param {integer} initDelay
	 */
	function resetInstant(initDelay) {}
	function setEventMaxCount() {}
}