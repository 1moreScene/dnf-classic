/**
 * Squirrel Language
 *
 * @package String
 * @global
 * @version 3.0.7
 */

/**
 * 根据格式串和实参构造字符串。
 * @param {string} value 包含格式说明的字符串
 * @param {...} args 与各格式说明对应的值
 * @returns {string}
 * @example
 * ```
 * format("%5s,%c,%.1f,%d", "abc", 'd', 12.34, 56);
 * // "  abc,d,12.3,56"
 * ```
 */
function format(value, ...) {}


/**
 * 删除字符串开头的空白。
 * @param {string} value 要处理的字符串
 * @returns {string}
 */
function lstrip(value) {}

/**
 * 删除字符串末尾的空白。
 * @param {string} value 要处理的字符串
 * @returns {string}
 */
function rstrip(value) {}

/**
 * 按分隔字符切分字符串。
 *
 * Empty substrings are omitted from the result, as such an empty array may be returned.
 * @param {string} value 要切分的字符串
 * @param {string} separators 可充当分隔符的字符集合
 * @returns {array(string)}
 * @example
 * ```
 * split("a,b;,c", ",;");
 * // ["a","b","c"]
 * ```
 */
function split(value, separators) {}

/**
 * 删除字符串首尾空白。
 * @param {string} value 要处理的字符串
 * @returns {string}
 */
function strip(value) {}

// -------------------------------------------------------------------------------------

/**
 * 用于匹配、搜索和捕获字符串的正则表达式类。
 */
class regexp {

    /**
     * 取得类型名 "regexp"。
     * @returns {string}
     */
    function _typeof() {}

    /**
     * 获取正则表达式匹配器中的子表达式计数。
     * @returns {integer} 匹配器记录的子表达式数量
     */
    function subexpcount() {}

    /**
     * 根据正则表达式创建匹配器。
     * @param {string} pattern 正则表达式文本
     */
    constructor(pattern) {}

    /**
     * 取得完整匹配及捕获组的起止下标。
     * @param {string} value 待搜索的字符串
     * @param {integer} start 开始搜索的字符下标
     * @example
     * ```
     * regexp("(a) *(b) *(c)").capture("a b c");
     * // [
     * //     { begin = 0, end = 5 }, // the entire match range
     * //     { begin = 0, end = 1 }, // a
     * //     { begin = 2, end = 3 }, // b
     * //     { begin = 4, end = 5 }  // c
     * // ]
     * ```
     */
    function capture(value, start = 0) {
        return [{ begin = 0, end = 0 }];
    }

    /**
     * 检查整个字符串是否匹配正则表达式。
     * @param {string} value 待匹配的字符串
     * @returns {boolean}
     */
    function match(value) {}

    /**
     * 在字符串中查找匹配区间。
     * @param {string} value 待搜索的字符串
     * @param {integer} start 起始字符下标
     * @example
     * ```
     * regexp("b").search("a b c");
     * // { begin: 2, end: 3 }
     * ```
     */
    function search(value, start = 0) {
        return { begin = 0, end = 0 };
    }
}
