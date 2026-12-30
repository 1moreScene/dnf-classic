/**
 * Squirrel Language
 *
 * @package IO
 * @global
 * @version 3.0.7
 */


/**
 * 加载并执行文件，返回执行结果。
 * @param {string($file)} filename 脚本或闭包文件路径
 * @param {boolean} err 编译失败时是否调用编译错误处理器
 * @returns {*}
 */
function dofile(filename, err = false) {}

/**
 * 从文件加载脚本或已序列化的闭包，返回可调用函数。
 * @param {string($file)} filename 脚本或闭包文件路径
 * @param {boolean} err 编译失败时是否调用编译错误处理器
 * @returns {function}
 */
function loadfile(filename, err = false) {}

/**
 * 将闭包序列化到指定文件。
 * @param {string} filename 输出文件路径
 * @param {*} closure 要保存的脚本闭包
 */
function writeclosuretofile(filename, closure) {}

/**
 * 绑定标准错误输出的文件流。
 * @type {file}
 */
stderr <- null;

/**
 * 绑定标准输入的文件流。
 * @type {file}
 */
stdin <- null;

/**
 * 绑定标准输出的文件流。
 * @type {file}
 */
stdout <- null;

/**
 * 通过文件进行流式读写，与 blob 共用内部流接口。
 */
class file {

    /**
     * 取得类型名 "file"。
     * @returns {string}
     */
    function _typeof() {}

    /**
     * 按给定模式打开文件流。
     * - `r` `w` `a` - Read, Write, or Append.
     * - `b` - Binary content.
     * - `+` - Additional functionality depending on the mode.
     * @param {string} filename 文件路径
     * @param {string} mode 打开模式，例如rb表示二进制读取
     */
    constructor(filename, mode) {}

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
