/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 动画关键帧，供帧效果与图像尺寸查询使用。
 */
class KeyFrame {
	/**
	 * 读取该关键帧的图形效果值。
	 * @returns {integer}
	 */
	function GetGraphicEffect() {}
}

/**
 * 动画类。
 */
class CNRDAnimation {
	/**
	 * 获取某帧的开始时间。
	 * @param {integer} frame - 帧数
	 * @returns {integer}
	 */
	function GetFrameStartTime(frame) {}

	/**
	 * 取得动画当前的关键帧。可通过返回对象的 GetGraphicEffect() 查询图形效果。
	 * @returns {KeyFrame} 当前关键帧。没有对应对象时返回 null。
	 */
	function GetCurrentFrame() {}

	/**
	 * 按层号加入子动画，另见全局 sq_AddLayerAnimation。
	 * @param {integer} layer - 附层编号
	 * @param {CNRDAnimation} animation - 要加入的动画
	 * @param {boolean} layerFlag - 随层号和动画一起保存的附层标记
	 * @param {boolean} reserved - 保留开关，需要传入，当前实现不使用
	 * @returns {void}
	 */
	function addLayerAnimation(layer, animation, layerFlag, reserved) {}

	/**
	 * 获取当前播放的帧索引。
	 * @returns {integer}
	 */
	function GetCurrentFrameIndex() {}

	/**
	 * 重载 1  `getDelaySum(boolean fromCurrent)`
	 * 计算动画延迟之和。
	 * - fromCurrent  为真时从当前帧索引开始累加，为假时走整段时长及播放倍率换算
	 *
	 * 重载 2  `getDelaySum(integer startFrame, integer endFrame)`
	 * 计算一段帧区间的动画延迟之和。
	 * - startFrame  起始帧号
	 * - endFrame  结束帧号
	 *
	 * @returns {integer}
	 */
	function getDelaySum(...) {}

	/**
	 * 设置图片缩放比例。
	 * @param {float} width - 宽度比例
	 * @param {float} height - 高度比例
	 * @returns {void}
	 */
	function setImageRate(width, height) {}

	/**
	 * 以绝对比例调整动画大小。
	 * @param {float} xScale - 横向缩放比例
	 * @param {float} yScale - 纵向缩放比例
	 * @returns {void}
	 */
	function resizeAbsolute(xScale, yScale) {}

	/**
	 * 设置动画暂停状态。
	 * @param {boolean} paused - 是否暂停播放
	 * @returns {void}
	 */
	function SetPause(paused) {}

	/**
	 * 是否暂停。
	 * @returns {boolean}
	 */
	function IsPause() {}

	/**
	 * 设置颜色。
	 * @param {integer} r - 红色值
	 * @param {integer} g - 绿色值
	 * @param {integer} b - 蓝色值
	 * @param {integer} a - 透明度
	 * @returns {void}
	 */
	function setRGBA(r, g, b, a) {}

	/**
	 * 判断ani是否循环播放。
	 * @returns {boolean}
	 */
	function isLoop() {}

	/**
	 * 推进动画的播放状态。
	 * @returns {void}
	 */
	function Proc() {}

	/**
	 * 设置动画是否已结束。
	 * @param {boolean} ended - 结束标记
	 * @returns {void}
	 */
	function setEnd(ended) {}

	/**
	 * 判断ani是否结束播放。
	 * @returns {boolean}
	 */
	function IsEnd() {}

	/**
	 * 设置仅子对象ani大小比率。
	 * @param {float} xRate - x轴大小比率
	 * @param {float} yRate - y轴大小比率
	 * @returns {void}
	 */
	function setImageRateFromOriginalOnlyChild(xRate, yRate) {}

	/**
	 * 设置当前帧的图形效果。
	 * @param {integer} mode - 图形效果模式
	 * @param {integer} color - 效果颜色值
	 * @returns {void}
	 */
	function setCurrentEffect(mode, color) {}

	/**
	 * 设置当前帧的图形效果，不传播到子动画。
	 * @param {integer} mode - 图形效果模式
	 * @param {integer} color - 效果颜色值
	 * @returns {void}
	 */
	function setCurrentEffectNoChild(mode, color) {}

	/**
	 * 按原始图像尺寸设置动画的缩放比例。
	 * @param {float} scaleX - 横向缩放倍率
	 * @param {float} scaleY - 纵向缩放倍率
	 * @returns {void}
	 */
	function setImageRateFromOriginal(scaleX, scaleY) {}

	/**
	 * 开启或清除动画的自定义裁剪区域。
	 * @param {boolean} enabled - 是否启用裁剪
	 * @param {integer} left - 起点横坐标
	 * @param {integer} top - 起点纵坐标
	 * @param {integer} right - 终点横坐标
	 * @param {integer} bottom - 终点纵坐标
	 * @param {boolean} includeLayers - 是否对子动画递归应用
	 * @returns {void}
	 */
	function setCustomClipArea(enabled, left, top, right, bottom, includeLayers) {}

	/**
	 * 获取动画的所属者。
	 * @returns {CNRDObject} 没有对应对象时返回 null。
	 */
	function getAnimationOwner() {}

	/**
	 * 重载 1  `removeLayerAnimation(CNRDAnimation animation)`
	 * 从附层列表移除指定动画实例。
	 * - animation  要移除的动画对象
	 *
	 * 重载 2  `removeLayerAnimation(integer layer)`
	 * 通过整数标识移除动画附层。
	 * - layer  待移除的附层标识
	 *
	 * @param {CNRDAnimation|integer} layer - 待移除的动画实例或附层整数标识
	 * @returns {void}
	 */
	function removeLayerAnimation(layer) {}

	/**
	 * 设置区间循环次数并递归传给子动画。
	 * @param {integer} count - 循环次数
	 * @param {boolean} option - 递归时原样传递的开关，未见按此值分支
	 * @returns {void}
	 */
	function setRangeLoopCount(count, option) {}

	/**
	 * 读取区间循环的次数。
	 * @returns {integer}
	 */
	function getRangeLoopCount() {}

	/**
	 * 切换动画的循环播放。
	 * @param {boolean} loop - 是否循环
	 * @returns {void}
	 */
	function setLoop(loop) {}

	/**
	 * 取得最后一个 ALS 附层对象。
	 * @returns {CNRDObject} 没有对应对象时返回 null。
	 */
	function getLastAlsObject() {}

	/**
	 * 获取当前时间(未验证)。
	 * @returns {integer}
	 */
	function getCurrentTime() {}

	/**
	 * 获取动画指定帧应用速度变化后的delay(例如攻速)。
	 * @param {integer} index - 帧编号
	 * @returns {integer}
	 */
	function getDelayBySpeedRate(index) {}

	/**
	 * 缩放动画的判定框。
	 * @param {float} scale - 缩放比例
	 * @param {integer} mode - 选择判定框缩放算法的模式
	 * @param {integer} index - 缩放范围的索引参数
	 * @returns {void}
	 */
	function applyBoundingBoxRate(scale, mode, index) {}

	/**
	 * 切换当前播放帧。
	 * @param {integer} frameIndex - 目标帧号
	 * @returns {void}
	 */
	function setCurrentFrame(frameIndex) {}

	/**
	 * 设置当前帧ID。
	 * @param {integer} frameID - 帧ID
	 * @returns {void}
	 */
	function setCurrentFrameWithChildLayer(frameID) {}

	/**
	 * 设置动画播放速度率，参数值越大越快 越小越慢。
	 * @param {float} rate - 速度
	 * @returns {void}
	 */
	function setSpeedRate(rate) {}

	/**
	 * 设置或移除动画效果层。
	 * @param {boolean} enabled - true启用，false移除
	 * @param {integer} effectType - 效果类型编号，8沿用当前帧的效果类型
	 * @param {boolean} useTint - 是否叠加指定颜色，帧和效果均为类型2时开启此项会跳过重复绘制
	 * @param {integer} rgb - 启用着色时使用的颜色，可用sq_RGB构造
	 * @param {integer} alphaColor - 提供效果层透明度的颜色值，取最高8位作为Alpha，保留帧自身的RGB
	 * @param {boolean} oneShot - true在绘制一次后移除效果层，false保留
	 * @param {boolean} includeLayers - 是否对子动画递归应用
	 * @returns {void}
	 */
	function setEffectLayer(enabled, effectType, useTint, rgb, alphaColor, oneShot, includeLayers) {}

	/**
	 * 修改指定帧的延迟。
	 * @param {integer} frameIndex - 帧号
	 * @param {integer} delay - 帧延迟
	 * @param {boolean} includeChildren - 是否递归修改附层动画
	 * @returns {void}
	 */
	function setFrameDelay(frameIndex, delay, includeChildren) {}

	/**
	 * 设置当前旋转角。
	 * @param {float} angle - 旋转角度
	 * @returns {void}
	 */
	function setCurrentRotate(angle) {}

	/**
	 * 设置动画是否始终忽略其他玩家的特效透明度倍率。
	 * @param {boolean} ignore - 是否强制忽略倍率
	 * @returns {void}
	 */
	function setNeverApplyAnotherPlayersEffectAlphaRate(ignore) {}

	/**
	 * 设置动画是否应用其他玩家的特效透明度倍率。
	 * @param {boolean} apply - 是否应用倍率
	 * @returns {void}
	 */
	function setIsApplyAnotherPlayersEffectAlphaRate(apply) {}

	/**
	 * 按比例调整动画大小。
	 * @param {float} scale - 缩放比例
	 * @returns {void}
	 */
	function resize(scale) {}

	/**
	 * 更改子层的大小。
	 * @param {float} sizeRate - 比率
	 * @returns {void}
	 */
	function resizeWithChild(sizeRate) {}

	/**
	 * 按下标读取动画的布尔标记。
	 * @param {integer} index - 标记下标
	 * @returns {boolean}
	 */
	function isBoolArray(index) {}

	/**
	 * 写入动画的布尔标记。
	 * @param {integer} index - 标记下标
	 * @param {boolean} value - 写入的标记值
	 * @returns {void}
	 */
	function setBoolArray(index, value) {}

	/**
	 * 按倍率缩放动画的攻击判定框。
	 * @param {float} sizeRate - 攻击框缩放倍率，1表示原始大小
	 * @param {boolean} adjustByFrame - 为真时结合帧内原有比例换算，否则直接应用倍率
	 * @returns {void}
	 */
	function setAttackBoundingBoxSizeRate(sizeRate, adjustByFrame) {}

	/**
	 * 读取指定附层的动画。
	 * @param {integer} layer - 附层编号
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function getLayerAnimation(layer) {}

	/**
	 * 设置自动层级动画比例(慢慢变大)。
	 * @param {float} rate - 增长比例,需要除以100.0
	 * @returns {void}
	 */
	function setAutoLayerWorkAnimationAddSizeRate(rate) {}

	/**
	 * 按方向取得关键帧图像相对锚点的范围。
	 * @param {KeyFrame} frame - 待测量的关键帧
	 * @param {integer} direction - 测量方向，0与1为一对，2与3为另一对
	 * @param {boolean} includeFlip - 发生相应方向的翻转时，是否同时测量反方向并取较小值
	 * @returns {integer} 该方向的图像边界值
	 */
	function getRealImageSize(frame, direction, includeFlip) {}
}

/**
 * 对象的动画附层信息，可传给阴影绘制接口。
 */
class ObjectAniLayer {}
