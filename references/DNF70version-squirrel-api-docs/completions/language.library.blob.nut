/**
 * Squirrel Language
 *
 * @package Blob
 * @global
 * @version 3.0.7
 */

/**
 * 取得浮点数对应的整数位模式。
 * @param {float} n 需要读取位模式的浮点数
 * @returns {integer}
 */
function castf2i(n) {}

/**
 * 将整数的位模式解释为浮点数。
 * @param {integer} n 保存浮点位模式的整数
 * @returns {float}
 */
function casti2f(n) {}

/**
 * 交换双字节整数的字节顺序。
 * @param {integer} n 要交换字节的整数
 * @returns {integer}
 */
function swap2(n) {}

/**
 * 交换四字节整数的字节顺序。
 * @param {integer} n 要交换字节的整数
 * @returns {integer}
 */
function swap4(n) {}

/**
 * 交换浮点数的字节顺序。
 * @param {float} n 要交换字节的浮点数
 * @returns {float}
 */
function swapfloat(n) {}

/**
 * 可按字节下标访问的二进制缓冲区，与 file 共用内部流接口。
 *
 * Individual bytes can be accessed using the `[]` operator.
 * @class
 */
class blob {

    /**
     * 取得类型名 "blob"。
     * @returns {string}
     */
    function _typeof() {}

    /**
     * 按下标写入单个字节，越界时抛错。
     * @param {integer} index 从零开始的字节下标
     * @param {integer} value 写入数值，缓冲区仅保存低八位
     * @returns {integer} 原传入值
     */
    function _set(index, value) {}

    /**
     * 按下标读取一个无符号字节，越界时抛错。
     * @param {integer} index 从零开始的字节下标
     * @returns {integer} 取值范围为 0 到 255
     */
    function _get(index) {}

    /**
     * 返回迭代时的下一下标。起始参数为 null 时返回零。
     * @param {integer|null} previous 上一次返回的下标，首次传 null
     * @returns {integer|null} 下一下标，已到末尾时为 null
     */
    function _nexti(previous) {}

    /**
     * 分配二进制缓冲区。允许省略长度。
     * @param {integer} size 初始字节数，非负，省略时为零
     */
    constructor(size = 0) {}

    /**
     * 检查是否到达流的末尾。
     * @returns {*}
     */
    function eos() {}

    /**
     * 提交流中缓冲的写入数据。
     * @returns {*}
     */
    function flush() {}

    /**
     * 取得流的字节长度。
     * @returns {integer}
     */
    function len() {}

    /**
     * 从当前流位置读取字节到新的缓冲区。
     * @param {integer} size 请求读取的字节数
     * @returns {blob}
     */
    function readblob(size) {}

    /**
     * 按指定格式读取一个数值。
     *
     * The return depends on the given type, which can be:
     * - `'l'` - processor dependent 32/64-bit - `integer`
     * - `'i'` - 32-bit number - `integer`
     * - `'s'` - 16-bit signed integer - `integer`
     * - `'w'` - 16-bit unsigned integer - `integer`
     * - `'c'` - 8-bit signed integer - `integer`
     * - `'b'` - 8-bit unsigned integer - `integer`
     * - `'f'` - 32-bit float - `float`
     * - `'d'` - 64-bit float - `float`
     * @param {integer} type 决定数值宽度和符号的格式字符
     * @returns {*}
     */
    function readn(type) {}

    /**
     * 调整二进制缓冲区长度。
     * @param {integer} size 调整后的字节数
     */
    function resize(size) {}

    /**
     * 移动流的读写位置。
     *
     * Origin can be:
     * - `'b'` - The beginning of the stream (default).
     * - `'c'` - The current location.
     * - `'e'` - The end of the stream.
     * @param {integer} offset 相对于基准位置的字节偏移
     * @param {integer} origin 偏移基准，b为开头、c为当前位置、e为末尾
     */
    function seek(offset, origin = 'c') {}

    /**
     * 按两字节一组交换缓冲区内的字节顺序。
     */
    function swap2() {}

    /**
     * 按四字节一组交换缓冲区内的字节顺序。
     */
    function swap4() {}

    /**
     * 取得当前流位置的字节偏移。
     * @return {integer}
     */
    function tell() {}

    /**
     * 将缓冲区内容写入流。
     * @param {blob} src 提供待写入字节的缓冲区
     */
    function writeblob(src) {}

    /**
     * 将数值按指定格式写入流。
     *
     * The format written depends on the given type, which can be:
     * - `'i'` - 32-bit number
     * - `'s'` - 16-bit signed integer
     * - `'w'` - 16-bit unsigned integer
     * - `'c'` - 8-bit signed integer
     * - `'b'` - 8-bit unsigned integer
     * - `'f'` - 32-bit float
     * - `'d'` - 64-bit float
     * @param {*} n 要写入的数值
     * @param {integer} type 决定数值宽度和符号的格式字符
     */
    function writen(n, type) {}
}
