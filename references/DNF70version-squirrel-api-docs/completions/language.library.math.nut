/**
 * Squirrel Language
 *
 * @package Math
 * @global
 * @version 3.0.7
 */

/**
 * 求整数绝对值。
 * @param {integer} x 输入整数
 * @returns {integer}
 */
function abs(x) {}

/**
 * 求反余弦，结果用弧度表示。
 * @param {float} x 余弦值
 * @returns {float}
 */
function acos(x) {}

/**
 * 求反正弦，结果用弧度表示。
 * @param {float} x 正弦值
 * @returns {float}
 */
function asin(x) {}

/**
 * 求反正切，结果用弧度表示。
 * @param {float} x 正切值
 * @returns {float}
 */
function atan(x) {}

/**
 * 求从原点指向给定点的方向角，结果用弧度表示。
 * @param {float} y 纵坐标
 * @param {float} x 横坐标
 * @returns {float}
 */
function atan2(y, x) {}

/**
 * 取不小于输入值的最小整数。
 * @param {float} x 向上取整的值
 * @returns {float}
 */
function ceil(x) {}

/**
 * 求余弦。
 * @param {float} x 弧度角
 * @returns {float}
 */
function cos(x) {}

/**
 * 计算自然常数 e 的指定次幂。
 * @param {float} x 指数
 * @returns {float}
 */
function exp(x) {}

/**
 * 求浮点数绝对值。
 * @param {float} x 输入数值
 * @returns {float}
 */
function fabs(x) {}

/**
 * 取不大于输入值的最大整数。
 * @param {float} x 向下取整的值
 * @returns {float}
 */
function floor(x) {}

/**
 * 求自然对数。
 * @param {float} x 真数
 * @returns {float}
 */
function log(x) {}

/**
 * 求以十为底的对数。
 * @param {float} x 真数
 * @returns {float}
 */
function log10(x) {}

/**
 * 求指定次幂。
 * @param {float} x 底数
 * @param {float} y 指数
 * @returns {float}
 */
function pow(x, y) {}

/**
 * 生成零到 RAND_MAX 之间的伪随机整数。
 * @returns {integer}
 */
function rand() {}

/**
 * 求正弦。
 * @param {float} x 弧度角
 * @returns {float}
 */
function sin(x) {}

/**
 * 求平方根。
 * @param {float} x 被开方数
 * @returns {float}
 */
function sqrt(x) {}

/**
 * 初始化伪随机数序列。
 * @param {integer} seed 伪随机数种子
 */
function srand(seed) {}

/**
 * 求正切。
 * @param {float} x 弧度角
 * @returns {float}
 */
function tan(x) {}

/** rand 可返回的最大整数。 */
RAND_MAX <- 32767;

/**
 * 单精度圆周率。
 */
PI <- 3.1415927410125732;
