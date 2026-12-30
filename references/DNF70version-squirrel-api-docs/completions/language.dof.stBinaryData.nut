/**
 * DNF Squirrel Language
 * @global
 */

/**
 * 二进制数据缓冲区。按写入顺序用相同宽度的读取方法取出数据。
 */
class stBinaryData {
	/**
	 * 获取二进制缓冲区的数据大小。
	 * @returns {integer}
	 */
	function getSize() {}

	/**
	 * 向当前二进制实例写入一个布尔值。
	 * @param {boolean} value - 本次写入的布尔值
	 * @returns {void}
	 */
	function writeBool(value) {}

	/**
	 * 向当前二进制实例写入一个单字节整数。
	 * @param {integer} value - 本次写入的单字节整数
	 * @returns {void}
	 */
	function writeByte(value) {}

	/**
	 * 向当前二进制实例写入一个 16 位整数。
	 * @param {integer} value - 本次写入的16位整数
	 * @returns {void}
	 */
	function writeWord(value) {}

	/**
	 * 向当前二进制实例写入一个 32 位整数。
	 * @param {integer} value - 本次写入的32位整数
	 * @returns {void}
	 */
	function writeDword(value) {}

	/**
	 * 向当前二进制实例写入一个单精度浮点数。
	 * @param {float} value - 本次写入的单精度浮点数
	 * @returns {void}
	 */
	function writeFloat(value) {}

	/**
	 * 从当前二进制实例的当前读取位置取得一个布尔值。
	 * @returns {boolean} 本次读取的布尔值
	 */
	function readBool() {}

	/**
	 * 从当前二进制实例的当前读取位置取得一个单字节整数。
	 * @returns {integer} 本次读取的单字节整数
	 */
	function readByte() {}

	/**
	 * 从当前二进制实例的当前读取位置取得一个 16 位整数。
	 * @returns {integer} 本次读取的16 位整数
	 */
	function readWord() {}

	/**
	 * 从当前二进制实例的当前读取位置取得一个 32 位整数。
	 * @returns {integer} 本次读取的32 位整数
	 */
	function readDword() {}

	/**
	 * 从当前二进制实例的当前读取位置取得一个单精度浮点数。
	 * @returns {float} 本次读取的单精度浮点数
	 */
	function readFloat() {}
}
