/**
 * Squirrel Language
 *
 * @package Squirrel
 * @global
 * @version 3.0.7
 */

// -------------------------------------------------------------------------------------
// Keywords

/**
 * @keyword base
 * @keyword break
 * @keyword case
 * @keyword catch
 * @keyword class
 * @keyword clone
 * @keyword const
 * @keyword constructor
 * @keyword continue
 * @keyword default
 * @keyword delete
 * @keyword else
 * @keyword enum
 * @keyword extends
 * @keyword false
 * @keyword for
 * @keyword foreach
 * @keyword function
 * @keyword if
 * @keyword in
 * @keyword instanceof
 * @keyword local
 * @keyword null
 * @keyword resume
 * @keyword return
 * @keyword static
 * @keyword switch
 * @keyword this
 * @keyword throw
 * @keyword true
 * @keyword try
 * @keyword typeof
 * @keyword while
 * @keyword yield
 */

// -------------------------------------------------------------------------------------
// Global symbols

/**
 * 创建指定长度的数组。
 * @param {integer} size 初始元素个数
 * @param {*} fill 各元素的初始值
 * @returns {array}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function array(size, fill = null) {}

/**
 * 设置处理脚本运行时异常的函数。
 * @param {function} callback 接收错误对象的回调
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 * @example
 * ```
 * seterrorhandler(function (error) {
 *     print(error);
 * });
 * ```
 */
function seterrorhandler(callback) {}

/**
 * 设置脚本调试钩子。
 * @param {function} callback 接收调试事件的回调，传null移除
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 * @example
 * ```
 * setdebughook(function (event, source, line, funcname) {
 *     if (event == 'l') {} // A new line has been executed.
 *     if (event == 'c') {} // A function has been called.
 *     if (event == 'r') {} // A function has returned.
 * });
 * ```
 */
function setdebughook(callback) {}

/**
 * 控制编译时是否生成调试行号。
 * @param {boolean} enable 是否生成调试信息
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function enabledebuginfo(enable) {}

/**
 * 取得保存全局名称的根表。
 * @returns {table}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function getroottable() {}

/**
 * 更换根表并返回原先的根表。
 * @param {table} table 新的根表
 * @returns {table}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function setroottable(table) {}

/**
 * 检查断言，条件不成立时抛出异常。
 *
 * An exception will halt script execution and trigger the `errorhandler`.
 * @param {*} assertion 要检查的条件
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function assert(assertion) {}

/**
 * 向虚拟机配置的输出函数传递内容。
 * @param {*} value 要输出的值
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function print(value) {}

/**
 * 将源码编译为可调用的闭包。
 * @param {string} script 要编译的Squirrel源码
 * @param {string} name 用于定位编译错误的源码名称
 * @returns {function}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function compilestring(script, name = "") {}

/**
 * 请求虚拟机进行垃圾回收。
 * @returns {integer}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function collectgarbage() {}

/**
 * 空操作，忽略传入的参数。
 * @returns {void}
 */
function dummy(...) {}

/**
 * 查询值的类型名称。
 * @param {*} object 要检查的值
 * @raw Does not invoke metamethods.
 * @returns {string}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function type(object) {}

/**
 * 读取指定调用层的栈信息。
 * - `0` - The current function.
 * - `1` - The caller.
 * - `#` - So on, up until main.
 *
 * Levels greater than the main function will return `null`.
 * @param {integer} level 要检查的调用层级
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function getstackinfos(level) {
    return {
        func = "",
        line = 0,
        locals = {},
        src = ""
    };
}

/**
 * 创建一个执行指定闭包的线程。
 *
 * Threads can be suspended mid-execution to return a value to the caller, then resumed later from the point they were suspended.
 * Threads have their own execution stack, global table, and error handler.
 * @param {function} coroutine 新线程的入口函数
 * @returns {Thread}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 * @example
 * ```
 * newthread(function (call_args) {
 *     local wakeup1 = ::suspend("return1");
 *     local wakeup2 = ::suspend("return2");
 *     return "return3";
 * });
 * ```
 */
function newthread(coroutine) {}

/**
 * 挂起当前线程，等待外部唤醒。
 *
 * Returns the value provided by the subsequent Thread `wakeup` call that resumes the coroutine.
 * @param {*} value 挂起时交给调用方的值
 * @returns {*}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
function suspend(value = null) {}

// -------------------------------------------------------------------------------------

/**
 * 内置的 Squirrel 版本字符串。
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
const _version_ = "Squirrel 2.1.1 stable";

/**
 * 单个 Squirrel 字符占用的字节数。
 * - `1` - ASCII builds.
 * - `2` - UNICODE builds.
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
const _charsize_ = 2;

/**
 * Squirrel 整数占用的字节数。
 * - `4` - 32bit builds.
 * - `8` - 64bit builds.
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2365
 */
const _intsize_ = 4;

// -------------------------------------------------------------------------------------

/**
 * @alias Integer
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2621
 */
class IntegerLiteral {
    /**
     * 将当前值转换为浮点数。
     * @returns {float}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2621
     */
    function tofloat() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2621
     */
    function tostring() {}

    /**
     * 将当前值转换为整数。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2621
     */
    function tointeger() {}

    /**
     * 将数值转换为单个字符组成的字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2621
     */
    function tochar() {}

    /**
     * 取得指向当前值的弱引用。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2621
     */
    function weakref() {}
}

// -------------------------------------------------------------------------------------

/**
 * @alias Float
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2685
 */
class FloatLiteral {
    /**
     * 将当前值转换为浮点数。
     * @returns {float}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2685
     */
    function tofloat() {}

    /**
     * 将当前值转换为整数。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2685
     */
    function tointeger() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2685
     */
    function tostring() {}

    /**
     * 将数值转换为单个字符组成的字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2685
     */
    function tochar() {}

    /**
     * 取得指向当前值的弱引用。
     * @returns {float}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2685
     */
    function weakref() {}
}

// -------------------------------------------------------------------------------------

/**
 * @alias Boolean
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2749
 */
class BooleanLiteral {

    /**
     * 将布尔值转为整数后用作字符编码。
     * @returns {string} 对应字符组成的字符串
     */
    function tochar() {}

    /**
     * 将当前值转换为浮点数。
     * - `1.0` for true
     * - `0.0` for false
     * @returns {float}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2749
     */
    function tofloat() {}

    /**
     * 将当前值转换为整数。
     * - `1` for true
     * - `0` for false
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2749
     */
    function tointeger() {}

    /**
     * 将当前值转换为字符串。
     * - `"true"` for true
     * - `"false"` for false
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2749
     */
    function tostring() {}

    /**
     * 取得指向当前值的弱引用。
     * @returns {boolean}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2749
     */
    function weakref() {}
}

// -------------------------------------------------------------------------------------

/**
 * @alias String
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
 */
class StringLiteral {
    /**
     * 取得字符串长度。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function len() {}

    /**
     * 将当前值转换为整数。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function tointeger() {}

    /**
     * 将当前值转换为浮点数。
     * @returns {float}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function tofloat() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function tostring() {}

    /**
     * 截取指定下标区间，结束位置不包含在结果中。
     *
     * Negative indexes are calculated from the end of the string.
     * @param {integer} start 起始下标
     * @param {integer} end 结束下标，省略时取至末尾
     * @throws Error if index out of range.
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function slice(start = 0, end = 0) {}

    /**
     * 查找子串并返回匹配位置。
     * @param {string} substring 要查找的子串
     * @param {integer} start 开始查找的下标
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function find(substring, start = 0) {}

    /**
     * 将字符串中的字母转换为小写。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function tolower() {}

    /**
     * 将字符串中的字母转换为大写。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function toupper() {}

    /**
     * 取得指向当前值的弱引用。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2819
     */
    function weakref() {}
}

// -------------------------------------------------------------------------------------

/**
 * @alias Table
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
 */
class ObjectExpression {
    /**
     * 取得表的槽位数量。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function len() {}

    /**
     * 直接按键读取槽位，跳过委托查找。
     * @param {*} key 要读取的键
     * @raw Does not employ delegation.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function rawget(key) {}

    /**
     * 直接写入槽位。
     *
     * Creates a new slot if one does not exist.
     * @param {*} key 要写入的键
     * @param {*} value 新的槽值
     * @raw Does not employ delegation.
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function rawset(key, value) {}

    /**
     * 删除指定键对应的槽位。
     * @param {*} key 要删除的键
     * @raw Does not employ delegation.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function rawdelete(key) {}

    /**
     * 检查自身是否含有给定键。
     * @param {*} key 要查找的键
     * @raw Does not employ delegation.
     * @returns {boolean}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function rawin(key) {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e2931
     */
    function tostring() {}
}

// -------------------------------------------------------------------------------------

/**
 * @alias Array
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
 */
class ArrayExpression {
    /**
     * 取得数组元素个数。
     * @returns {integer}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function len() {}

    /**
     * 在数组末尾追加一个元素。
     * @param {*} item 要追加的值
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function append(item) {}

    /**
     * 将一个元素压入数组末尾。
     * @param {*} item 要压入的值
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function push(item) {}

    /**
     * 将另一数组的元素依次追加到末尾。
     * @param {array} items 提供待追加元素的数组
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function extend(items) {}

    /**
     * 移除并返回数组末尾元素。
     * @throws Error if array empty.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function pop() {}

    /**
     * 读取数组末尾元素，保留该元素。
     * @throws Error if array empty.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function top() {}

    /**
     * 在指定下标插入元素。
     * @param {integer} index 插入位置
     * @param {*} item 新元素的值
     * @throws Error if index out of range.
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function insert(index, item) {}

    /**
     * 移除指定下标的元素。
     * @param {integer} index 要移除的元素下标
     * @throws Error if index out of range.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function remove(index) {}

    /**
     * 改变数组长度。
     * @param {integer} size 新元素个数
     * @param {*} fill 扩展时新增元素的初始值
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function resize(size, fill = null) {}

    /**
     * 对数组进行原地排序。
     * @param {function} compare 比较两个元素的回调，省略时按默认顺序排序
     * @throws Error if array empty.
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     * @example
     * ```
     * local arr = [2, 4, 3, 1];
     * arr.sort(function (a, b) {
     *     if (a < b) return -1;
     *     if (a > b) return 1;
     *     return 0;
     * });
     * // arr = [1, 2, 3, 4]
     * ```
     */
    function sort(compare = null) {}

    /**
     * 反转当前数组的元素顺序。
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function reverse() {}

    /**
     * 截取指定下标区间，结束位置不包含在结果中。
     *
     * Negative indexes are calculated from the end of the array.
     * @param {integer} start 起始下标
     * @param {integer} end 结束下标，省略时取至末尾
     * @throws Error if index out of range.
     * @returns {array}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function slice(start = 0, end = 0) {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3053
     */
    function tostring() {}
}

// -------------------------------------------------------------------------------------

/**
 * @alias Function
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
 */
class FunctionDeclaration {
    /**
     * 在指定环境调用闭包。
     * @param {*} env 调用时的接收者环境
     * @param {*} ...args 传给闭包的其余实参
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function call(env, ...) {}

    /**
     * 在指定环境受保护地调用闭包。
     * @param {*} env 调用时的接收者环境
     * @param {*} ...args 传给闭包的其余实参
     * @protectedCall Does not invoke the error callback on failure.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function pcall(env, ...) {}

    /**
     * 用数组提供调用闭包所需的环境及实参。
     * @param {array} args 首项为接收者，后续项为调用实参
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function acall(args) {}

    /**
     * 用数组提供实参，受保护地调用闭包。
     * @param {array} args 首项为接收者，后续项为调用实参
     * @protectedCall Does not invoke the error callback on failure.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function pacall(args) {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function tostring() {}

    /**
     * 取得绑定了接收者环境的闭包。
     * @param {*} env 要绑定的表、类或实例
     * @returns {function}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function bindenv(env) {}

    /**
     * 读取闭包的参数和来源等信息。
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
     */
    function getinfos() {
        return {
            defparams = [],
            name = "",
            native = false,
            parameters = [""],
            src = "",
            varargs = 0
        };
    }
}

/**
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
 */
class FunctionExpression extends FunctionDeclaration {}

/**
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3310
 */
class MethodDefinition extends FunctionDeclaration {}

/**
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e1514
 */
class LambdaExpression extends FunctionDeclaration {}

// -------------------------------------------------------------------------------------
/**
 * @alias Class
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
 */
class ClassDeclaration {
    /**
     * 直接创建类实例，无需调用脚本构造器。
     * @raw Does not invoke the constructor.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
     */
    function instance() {}

    /**
     * 读取类或类成员的属性。
     * @param {string} member 成员名，传null表示类本身
     * @returns {table}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
     */
    function getattributes(member) {}

    /**
     * 设置类或类成员的属性。
     * @param {string} member 成员名，传null表示类本身
     * @param {table} attributes 新的属性值
     * @returns {table}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
     */
    function setattributes(member, attributes) {}

    /**
     * 检查自身是否含有给定键。
     * @param {*} key 要查找的键
     * @raw Does not employ delegation.
     * @returns {boolean}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
     */
    function rawin(key) {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
     */
    function tostring() {}
}

/**
 * @alias Class
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3416
 */
class ClassExpression extends ClassDeclaration {}

// -------------------------------------------------------------------------------------

/**
 * @lends
 * @ignore
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3540
 */
class Instance {
    /**
     * 取得实例所属的类。
     * @returns {class}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3540
     */
    function getclass() {}

    /**
     * 检查自身是否含有给定键。
     * @param {*} key 要查找的键
     * @raw Does not employ delegation.
     * @returns {boolean}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3540
     */
    function rawin(key) {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3540
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3540
     */
    function tostring() {}
}

// -------------------------------------------------------------------------------------

/**
 * @ignore
 * @type {Generator}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3616
 */
class Generator {
    /**
     * 取得生成器当前的执行状态。
     * - `"running"` - The generator is currently running.
     * - `"suspended"` - The generator has yielded.
     * - `"dead"` - The generator has returned.
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3616
     */
    function getstatus() {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3616
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3616
     */
    function tostring() {}
}

// -------------------------------------------------------------------------------------
/**
 * @ignore
 * @type {Thread}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3656
 */
class Thread {

    /**
     * 启动线程的入口函数。
     * @param {*} ...args 传给线程入口函数的实参
     * @throws Error if Thread is suspended.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3656
     */
    function call(...) {}

    /**
     * 恢复已挂起的线程。
     * @param {*} arg 恢复时传给挂起点的值
     * @throws Error if Thread is idle.
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3656
     */
    function wakeup(arg = null) {}

    /**
     * 取得线程当前的执行状态。
     * - `"running"` - The coroutine is currently running.
     * - `"suspended"` - The coroutine has been suspended.
     * - `"idle"` - The coroutine has not started, or has completed.
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3656
     */
    function getstatus() {}

    // NOTE: Tests show thread weakref's return the thread itself
    // http://www.squirrel-lang.org/doc/squirrel3.html#d0e2615

    /**
     * 取得指向当前值的弱引用。
     * @returns {Thread}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3656
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3656
     */
    function tostring() {}
}

// -------------------------------------------------------------------------------------

/**
 * @ignore
 * @type {Weakref}
 * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3732
 */
class Weakref {
    /**
     * 取回弱引用指向的对象，已回收时得到 null。
     * @returns {*}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3732
     */
    function ref() {}

    /**
     * 取得指向当前值的弱引用。
     *
     * Weak references allow objects to be used without influencing their lifetime.
     *
     * When the object is destroyed the weak reference is set to `null`.
     * @returns {Weakref}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3732
     */
    function weakref() {}

    /**
     * 将当前值转换为字符串。
     * @returns {string}
     * @version Squirrel_3.0.7 http://www.squirrel-lang.org/doc/squirrel3.html#d0e3732
     */
    function tostring() {}
}
