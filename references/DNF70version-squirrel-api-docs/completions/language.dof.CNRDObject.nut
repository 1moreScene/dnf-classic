/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 场景对象的基类，提供坐标、动画和声音等操作。
 */
class CNRDObject {
	/**
	 * 是我控制的对象。
	 * @returns {boolean}
	 */
	function isMyControlObject() {}

	/**
	 * 获取对象的x轴坐标。
	 * @returns {integer} 对象的x轴坐标
	 */
	function getXPos() {}

	/**
	 * 获取对象的y轴坐标。
	 * @returns {integer} y轴坐标
	 */
	function getYPos() {}

	/**
	 * 获取Z轴位置。
	 * @returns {integer} Z轴位置
	 */
	function getZPos() {}

	/**
	 * 获取对象方向。
	 * @returns {integer} 对象方向
	 */
	function getDirection() {}

	/**
	 * 设置对象的方向。
	 * @param {integer} direction - 要设置的方向(常量)
	 * @returns {void}
	 */
	function setDirection(direction) {}

	/**
	 * 设置对象的方向。
	 * @param {integer} direction - 要设置的方向(常量)
	 * @returns {void}
	 */
	function setCurrentDirection(direction) {}

	/**
	 * 设置场景对象的有效标记。
	 * @param {boolean} valid - 为假时标记对象失效
	 * @returns {void}
	 */
	function setValid(valid) {}

	/**
	 * 判断当前对象是否有效。
	 * @returns {boolean} 是否有效
	 */
	function isValid() {}

	/**
	 * 获取当前Ani对象。
	 * @returns {CNRDAnimation} Ani对象。没有对应对象时返回 null。
	 */
	function getCurrentAnimation() {}

	/**
	 * 获取自定义Ani对象。
	 * @param {integer} etcIndex - 动画索引
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function getCustomAnimation(etcIndex) {}

	/**
	 * 从对象上移除指定的附层动画。
	 * @param {CNRDAnimation} animation - 需要移除的附层动画
	 * @returns {void}
	 */
	function removeLayerAnimation(animation) {}

	/**
	 * 设置对象的自定义旋转角度。
	 * @param {boolean} enabled - 是否启用自定义旋转
	 * @param {float} angle - 要应用的旋转角度
	 * @returns {void}
	 */
	function setCustomRotate(enabled, angle) {}

	/**
	 * 获取对象高度。
	 * @returns {integer} 返回对象高度
	 */
	function getObjectHeight() {}

	/**
	 * 设置对象高度。
	 * @param {integer} height - 高度值
	 * @returns {void}
	 */
	function setObjectHeight(height) {}

	/**
	 * 设置绘制图层。
	 * @param {integer} layer - Enum 值
	 * @returns {void}
	 */
	function setDrawLayer(layer) {}

	/**
	 * 按标签播放对象音效。stopSound按组停播，循环音效另按优先级清理。
	 * @param {string} xmlTag - 音频配置中的声音标签
	 * @param {integer} soundGroup - 当前对象的音效分组，供stopSound匹配
	 * @param {integer} channelValue - 随播放请求保存在通道中的整数，普通音效传0，分组停播和循环清理均不使用此值
	 * @param {integer} delay - 播放前等待的毫秒数，非正值立即播放
	 * @param {integer} loopPriority - 声音标签的循环清理优先级，动画清理时停止优先级不高于1的循环音效，对象清理时上限为2
	 * @returns {void}
	 */
	function playSound(xmlTag, soundGroup, channelValue, delay, loopPriority) {}

	/**
	 * 停止当前对象同一分组中正在播放或等待播放的音效。
	 * @param {integer} soundGroup - 播放时指定的音效分组
	 * @returns {void}
	 */
	function stopSound(soundGroup) {}

	/**
	 * 设置对象当前播放的动画。
	 * @param {CNRDAnimation} animation - 要切换到的动画实例
	 * @returns {void}
	 */
	function setCurrentAnimation(animation) {}

	/**
	 * 获取对象管理器。
	 * @returns {CNRDObjectManager} 对象管理器。没有对应对象时返回 null。
	 */
	function getObjectManager() {}

	/**
	 * 判断是否应用了自定义角度。
	 * @returns {boolean} 是否应用了自定义角度
	 */
	function isApplyCustomRotate() {}

	/**
	 * 获取当前自定义的角度值。
	 * @returns {float} 当前自定义的角度值
	 */
	function getCustomRotateAngle() {}

	/**
	 * 发送对象销毁请求。直接销毁活动对象可能影响击杀判定。
	 * @param {boolean} force - 是否跳过发送前的对象归属检查
	 * @returns {void}
	 */
	function sendDestroyPacket(force) {}

	/**
	 * 取得对象的计时器。读取经过时间可调用返回对象的 Get()。
	 * @returns {CNTimer} 对象计时器
	 */
	function getObjectTimer() {}

	/**
	 * 判断当前Ani指向值是否为我输入的值。
	 * @param {integer} animationIndex - 指向值
	 * @returns {boolean}
	 */
	function isCurrentAnimationIndex(animationIndex) {}

	/**
	 * 获取对象的默认动画。
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function getDefaultAnimation() {}

	/**
	 * 判断当前动画是否为默认动画。
	 * @returns {boolean}
	 */
	function isCurrentAnimationDefault() {}

	/**
	 * 找到附近可移动的位置(X轴)。
	 * @param {integer} X1 - 预计的X轴位置
	 * @param {integer} Y1 - 预计的Y轴位置
	 * @param {integer} X2 - 当前的X轴位置
	 * @param {integer} Y2 - 当前的Y轴位置
	 * @param {integer} range - 调整的范围
	 * @returns {integer}
	 */
	function sq_findNearLinearMovableXPos(X1, Y1, X2, Y2, range) {}

	/**
	 * 寻找一个可以移动的y坐标。
	 * @param {integer} startX - 起始x坐标
	 * @param {integer} startY - 起始y坐标
	 * @param {integer} endX - 结束x坐标
	 * @param {integer} endY - 结束y坐标
	 * @param {integer} offset - 偏移量
	 * @returns {integer} 可移动的y坐标
	 */
	function sq_findNearLinearMovableYPos(startX, startY, endX, endY, offset) {}

	/**
	 * 重载 1  `sq_PlaySound(string xmlTag)`
	 * 使用默认分组 −1 播放对象音效。
	 * - xmlTag  音频配置中的声音标签
	 *
	 * 重载 2  `sq_PlaySound(string xmlTag, integer soundGroup)`
	 * 使用指定分组播放对象音效。
	 * - xmlTag  音频配置中的声音标签
	 * - soundGroup  当前对象的音效分组，传给stopSound可停止同组音效
	 *
	 * @param {string} xmlTag - 音频配置中的声音标签
	 * @returns {void}
	 * @example 示例
	 * ```
	 * obj.sq_PlaySound("SM_BLOODBOOM_01")
	 * ```
	 * @example 示例
	 * ```
	 * obj.sq_PlaySound("SM_BLOODBOOM_01",3711)
	 * ```
	 */
	function sq_PlaySound(xmlTag, ...) {}

	/**
	 * 计算本对象与目标对象之间的距离。
	 * @param {CNRDObject} target - 距离计算的另一端
	 * @param {boolean} adjustY - 纵向距离的处理选项
	 * @returns {integer}
	 */
	function getDistance(target, adjustY) {}

	/**
	 * 重载 1  `getAngle(integer x1, integer y1, integer x2, integer y2, boolean adjustY)`
	 * 由起点和终点坐标计算夹角。
	 * - x1  起点横坐标
	 * - y1  起点纵坐标
	 * - x2  终点横坐标
	 * - y2  终点纵坐标
	 * - adjustY  纵向距离的处理选项
	 *
	 * 重载 2  `getAngle(CNRDObject target, boolean adjustY)`
	 * 计算本对象指向目标的角度。
	 * - target  目标对象
	 * - adjustY  纵向距离的处理选项
	 *
	 * @returns {float}
	 */
	function getAngle(...) {}

	/**
	 * 按角度和距离求横向落点。
	 * @param {integer} x - 起点横坐标
	 * @param {integer} angle - 投影角度
	 * @param {integer} distance - 投影距离
	 * @param {integer} direction - 横向方向，零为减去投影量，非零为加上
	 * @returns {integer}
	 */
	function getAngleDistanceXPos(x, angle, distance, direction) {}

	/**
	 * 按角度和距离求纵向落点。
	 * @param {integer} y - 起点纵坐标
	 * @param {integer} angle - 投影角度
	 * @param {integer} distance - 投影距离
	 * @param {boolean} skipScale - 是否跳过纵向比例换算
	 * @returns {integer}
	 */
	function getAngleDistanceYPos(y, angle, distance, skipScale) {}

	/**
	 * 获取对象与我的X轴距离。
	 * @param {CNRDObject} target - 目标计算对象
	 * @returns {integer} 返回对象与我的X轴距离
	 */
	function getXDistance(target) {}

	/**
	 * 获取对象与我的Y轴距离。
	 * @param {CNRDObject} target - 目标计算对象
	 * @returns {integer} 距离
	 */
	function getYDistance(target) {}

	/**
	 * 获取主状态值。
	 * @returns {integer} 主状态值
	 */
	function getState() {}

	/**
	 * 判断目标是否为指定类型。
	 * @param {integer} objectType - 对象类型的数值：OBJECTTYPE_ACTIVE <- 17 // 活动的对象
	 * @returns {boolean} 是否为指定类型
	 */
	function isObjectType(objectType) {}

	/**
	 * 添加自定义Ani。
	 * @param {CNRDAnimation} animation - 动画对象
	 * @returns {void}
	 */
	function addCustomAnimation(animation) {}

	/**
	 * 设置对象的描边效果。
	 * @param {boolean} enabled - 是否绘制描边
	 * @param {integer} color - 包含透明度的描边颜色，可用sq_RGBA构造
	 * @param {boolean} blink - 是否闪烁
	 * @param {integer} stroke - 描边厚度
	 * @returns {void}
	 */
	function setCustomOutline(enabled, color, blink, stroke) {}

	/**
	 * 设置对象可见性。
	 * @param {boolean} visible - 是否可见
	 * @returns {void}
	 */
	function setObjectVisiblity(visible) {}

	/**
	 * 设置当前位置。
	 * @param {integer} x - X轴
	 * @param {integer} y - Y轴
	 * @param {integer} z - Z轴
	 * @returns {void}
	 */
	function setCurrentPos(x, y, z) {}
}
