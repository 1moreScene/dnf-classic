/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 整数向量，可传递状态数据，使用全局向量函数访问。
 */
class IntVector {}

/**
 * 存放脚本变量、向量、计时器和动画等数据的变量表。
 */
class CSQCommonVarlist {
	/**
	 * 读取整数向量中指定位置的值。
	 * @param {integer} index - 从零开始的元素下标
	 * @returns {integer} 该位置保存的整数
	 */
	function get_vector(index) {}

	/**
	 * 清空整数向量。
	 * @returns {void}
	 */
	function clear_vector() {}

	/**
	 * 在整数向量末尾追加一个值。
	 * @param {integer} value - 要追加的整数
	 * @returns {void}
	 */
	function push_vector(value) {}

	/**
	 * 修改整数向量中已有的元素。
	 * @param {integer} index - 从零开始的元素下标
	 * @param {integer} value - 写入该位置的整数
	 * @returns {void}
	 */
	function set_vector(index, value) {}

	/**
	 * 查询整数向量中已有的元素数量。
	 * @returns {integer} 向量长度
	 */
	function size_vector() {}

	/**
	 * 获取对象储存器中指定位置的对象。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {CNRDObject} 对象。没有对应对象时返回 null。
	 */
	function get_obj_vector(index) {}

	/**
	 * 设置对象储存器中指定位置的对象。
	 * @param {integer} index - 下标(从0开始)
	 * @param {CNRDObject} obj - 要设置的对象
	 * @returns {void}
	 */
	function set_obj_vector(index, obj) {}

	/**
	 * 清空对象储存器。
	 * @returns {void}
	 */
	function clear_obj_vector() {}

	/**
	 * 向对象储存器存入对象，数据会按照传入的先后顺序从0开始排列。
	 * @param {CNRDObject} obj - 要传入的对象
	 * @returns {void}
	 */
	function push_obj_vector(obj) {}

	/**
	 * 判断对象是否已保存在对象向量中。
	 * @param {CNRDObject} obj - 要在向量中查找的对象
	 * @returns {boolean}
	 */
	function is_obj_vector(obj) {}

	/**
	 * 查找指定对象在对象向量中的下标。
	 * @param {CNRDObject} object - 要查找的对象
	 * @returns {integer}
	 */
	function get_obj_vector_index(object) {}

	/**
	 * 去除指定对象储存器内一个指定的对象。
	 * @param {CNRDObject} name - 要移除的对象
	 * @returns {void}
	 */
	function remove_obj_vector(name) {}

	/**
	 * 获取ani储存器中已储存的ani。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function get_ani_vector(index) {}

	/**
	 * 修改ani储存器中存入的对象，前提是该数据位中已有储存好的对象。
	 * @param {integer} index - 下标(从0开始)
	 * @param {CNRDAnimation} ani - Ani对象
	 * @returns {void}
	 */
	function set_ani_vector(index, ani) {}

	/**
	 * 清空动画储存器。
	 * @returns {void}
	 */
	function clear_ani_vector() {}

	/**
	 * 向ani储存器存入ani，数据会按照传入的先后顺序从0开始排列。
	 * @param {CNRDAnimation} ani - 要传入的ani
	 * @returns {void}
	 */
	function push_ani_vector(ani) {}

	/**
	 * 按下标读取变量表中的事件计时器。
	 * @param {integer} index - 事件计时器向量的下标
	 * @returns {EventTimer} 对应的事件计时器。没有对应对象时返回 null。
	 */
	function get_timer_vector(index) {}

	/**
	 * 清空定时器储存器。
	 * @returns {void}
	 */
	function clear_timer_vector() {}

	/**
	 * push一个时间储存器。
	 * @returns {void}
	 */
	function push_timer_vector() {}

	/**
	 * 获取动画地图。
	 * @param {string} name - 唯一自定义名称
	 * @param {string($file)} path - Ani对象的全路径
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function GetAnimationMap(name, path) {}

	/**
	 * 获取粒子创建器映射。
	 * @param {string} name - 唯一自定义名称
	 * @param {string($file)} path - Ptl对象的全路径
	 * @param {CNRDObject} obj - 粒子生成器所关联的对象
	 * @returns {CNRDObjectParticleCreater} Ptl对象。没有对应对象时返回 null。
	 */
	function GetparticleCreaterMap(name, path, obj) {}

	/**
	 * 读取整个对象向量的元素数量。
	 * @returns {integer}
	 */
	function get_obj_vector_size() {}

	/**
	 * 按名字查询已保存的附加效果。
	 * @param {string} name - 附加效果的查找键
	 * @returns {CNSquirrelAppendage} 没有对应对象时返回 null。
	 */
	function GetAppendageMap(name) {}

	/**
	 * 将附加效果保存到按名字查找的表中。
	 * @param {CNSquirrelAppendage} appendage - 要保存的附加效果
	 * @param {string} name - 保存时使用的键
	 * @returns {void}
	 */
	function PushAppendageMap(appendage, name) {}

	/**
	 * 根据下标获取存储器中的timer对象。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {CNTimer} timer对象。没有对应对象时返回 null。
	 */
	function get_ct_vector(index) {}

	/**
	 * 清空定时器储存器。
	 * @returns {void}
	 */
	function clear_ct_vector() {}

	/**
	 * push一个时钟储存器。
	 * @returns {void}
	 */
	function push_ct_vector() {}

	/**
	 * 在变量表的指定位置保存布尔值。
	 * @param {integer} index - 布尔值的存储下标
	 * @param {boolean} value - 要保存的布尔值
	 * @returns {void}
	 */
	function setBool(index, value) {}

	/**
	 * 在变量表的指定位置保存整数。
	 * @param {integer} index - 整数的存储下标
	 * @param {integer} value - 要保存的整数
	 * @returns {void}
	 */
	function setInt(index, value) {}

	/**
	 * 在变量表的指定位置保存浮点数。
	 * @param {integer} index - 浮点数的存储下标
	 * @param {float} value - 要保存的浮点数
	 * @returns {void}
	 */
	function setFloat(index, value) {}

	/**
	 * 写入指定槽位的对象引用。
	 * @param {integer} index - 存储对象的槽号
	 * @param {CNRDObject} value - 要保存的对象
	 * @returns {void}
	 */
	function setObject(index, value) {}

	/**
	 * 设置附属物(将目标储存为附属物对象)。
	 * @param {integer} index - 下标
	 * @param {IRDAppendage} appendageObj - Apd对象
	 * @returns {void}
	 */
	function setAppendage(index, appendageObj) {}

	/**
	 * 获取附属物。
	 * @param {integer} index - var 中按顺序取的索引
	 * @returns {IRDAppendage} 没有对应对象时返回 null。
	 */
	function getAppendage(index) {}

	/**
	 * 获取储存器指定数据位的布尔值。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {boolean} 布尔值
	 */
	function getBool(index) {}

	/**
	 * 获取储存器指定数据位的整数。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {integer} 整数值
	 */
	function getInt(index) {}

	/**
	 * 获取储存器指定数据位的浮点数。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {float} 浮点数值
	 */
	function getFloat(index) {}

	/**
	 * 获取对象。
	 * @param {integer} index - 下标索引
	 * @returns {CNRDObject} 对象。没有对应对象时返回 null。
	 */
	function getObject(index) {}

	/**
	 * 取出指定位置的碰撞对象。
	 * @param {integer} index - 保存位置的下标
	 * @returns {IRDCollisionObject} 没有对应对象时返回 null。
	 */
	function getCollision(index) {}

	/**
	 * 取出指定位置的活动对象。
	 * @param {integer} index - 保存位置的下标
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function getActive(index) {}

	/**
	 * 设置Ani。
	 * @param {integer} index - 下标
	 * @param {CNRDAnimation} animation - Ani对象
	 * @returns {void}
	 */
	function setAnimation(index, animation) {}

	/**
	 * 根据下标获取存储器中的动画对象。
	 * @param {integer} index - 下标(从0开始)
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function getAnimation(index) {}

	/**
	 * 删除指定下标保存的指针。
	 * @param {integer} index - 待清除的位置
	 * @returns {void}
	 */
	function deletePointer(index) {}
}
