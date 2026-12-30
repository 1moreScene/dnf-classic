/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 圣职者类。
 */
class CNPriest extends IRDCharacter {
	/**
	 * 取得虎袭当前抓取的活动对象。
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function getGrabActiveObject() {}

	/**
	 * 将虎袭抓取的活动对象写入角色。
	 * @param {IRDActiveObject} target - 被抓取的活动对象
	 * @returns {void}
	 */
	function setGrabActiveObject(target) {}

	/**
	 * 返回虎袭使用的事件计时器。
	 * @returns {EventTimer} 没有对应对象时返回 null。
	 */
	function getSmasherEventTimer() {}

	/**
	 * 读取虎袭内部动作阶段。
	 * @returns {integer}
	 */
	function getSmasherState() {}

	/**
	 * 获取跳跃攻击动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function getJumpAttackAni() {}

	/**
	 * 读取虎袭冲刺时限，当前进度另由计时器提供。
	 * @returns {integer}
	 */
	function getSmasherDashTime() {}
}

/**
 * 复仇者类。
 */
class CNAvenger extends CNPriest {
	/**
	 * 判断目标当前能否被抓取。
	 * @param {CNRDObject} target - 要尝试抓取的对象
	 * @returns {boolean}
	 */
	function sq_isGrabable(target) {}

	/**
	 * 判断目标能否被持续控制。
	 * @param {CNRDObject} target - 要检查的对象
	 * @returns {boolean}
	 */
	function sq_isHoldable(target) {}

	/**
	 * 取得碰撞对象的组号。
	 * @param {IRDCollisionObject} object - 要查询身份的碰撞对象
	 * @returns {integer}
	 */
	function sq_getColObjGroup(object) {}

	/**
	 * 取得碰撞对象在组内的标识。
	 * @param {IRDCollisionObject} object - 要查询身份的碰撞对象
	 * @returns {integer}
	 */
	function sq_getColObjId(object) {}

	/**
	 * 获取发送的状态。
	 * @returns {integer} 发送状态
	 */
	function sq_getSendState() {}

	/**
	 * 按下标读取整数向量。
	 * @param {IntVector} data - 状态等操作附带的整数向量
	 * @param {integer} index - 要读取的元素下标
	 * @returns {integer}
	 */
	function sq_getVectorData(data, index) {}

	/**
	 * 修改当前攻击的水平击退力。
	 * @param {integer} backForce - 水平方向作用力
	 * @returns {void}
	 */
	function sq_setCurrentAttackBackForce(backForce) {}

	/**
	 * 修改当前攻击的向上作用力。
	 * @param {integer} upForce - 浮空方向作用力
	 * @returns {void}
	 * @example 示例
	 * obj.sq_setCurrentAttackUpForce(500);
	 */
	function sq_setCurrentAttackUpForce(upForce) {}

	/**
	 * 取得当前状态计时器的经过时间。
	 * @returns {integer} 已过时间
	 */
	function sq_getStateTimer() {}

	/**
	 * 重置当前状态的计时。
	 * @returns {void}
	 */
	function sq_resetStateTimer() {}

	/**
	 * 按粒子配置创建对象粒子生成器。
	 * @param {string} path - 粒子配置文件路径
	 * @returns {CNRDObjectParticleCreater} 没有对应对象时返回 null。
	 */
	function sq_createParticleObject(path) {}

	/**
	 * 设置粒子生成器的位置。
	 * @param {CNRDObjectParticleCreater} creator - 要定位的粒子生成器
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function sq_setParticleSetPos(creator, x, y, z) {}

	/**
	 * 重新启动指定的粒子生成器。
	 * @param {CNRDObjectParticleCreater} creator - 要重启的生成器
	 * @returns {void}
	 */
	function sq_setParticleRestart(creator) {}

	/**
	 * 把粒子生成器关联的对象加入场景。
	 * @param {CNRDObjectParticleCreater} creator - 提供粒子对象的生成器
	 * @returns {void}
	 */
	function sq_setParticleAddObject(creator) {}

	/**
	 * 创建并添加粒子对象。
	 * @param {CNRDObjectParticleCreater} creator - 用于生成对象的粒子生成器
	 * @returns {void}
	 */
	function sq_createAddObjectParticle(creator) {}

	/**
	 * 释放指定粒子生成器。
	 * @param {CNRDObjectParticleCreater} creator - 待释放的粒子生成器
	 * @returns {void}
	 */
	function sq_SAFE_DELETE(creator) {}

	/**
	 * 取得当前动画指定层的动画。
	 * @param {integer} layer - 附层编号
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getLayerCurrentAnimation(layer) {}

	/**
	 * 取得指定动画的一层子动画。
	 * @param {CNRDAnimation} animation - 主动画
	 * @param {integer} layer - 附层编号
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getLayerAnimation(animation, layer) {}

	/**
	 * 取得指定动画对应的附层信息。
	 * @param {CNRDAnimation} animation - 要查询附层信息的动画
	 * @returns {ObjectAniLayer} 没有对应对象时返回 null。
	 */
	function sq_getLayerAnimationInfo(animation) {}

	/**
	 * 根据附层信息绘制阴影。
	 * @param {ObjectAniLayer} layerInfo - 动画附层信息
	 * @returns {void}
	 */
	function sq_drawShadowLayerAnimationInfo(layerInfo) {}

	/**
	 * 绘制指定动画当前帧的阴影。
	 * @param {CNRDAnimation} animation - 提供当前帧的动画
	 * @returns {void}
	 */
	function sq_drawCurrentAnimationFrameShadow(animation) {}

	/**
	 * 控制是否绘制动画附层的阴影。
	 * @param {boolean} enabled - 是否绘制附层阴影
	 * @returns {void}
	 */
	function sq_setDrawLayerShadow(enabled) {}

	/**
	 * 获取技能等级。
	 * @param {integer} skillIndex - 技能编号
	 * @returns {integer} 角色技能等级
	 */
	function sq_getSkillLevel(skillIndex) {}

	/**
	 * 重载 1  `sq_getLevelData(integer skillId, integer column, integer level)`
	 * 从技能的等级数据表读取指定等级的列值。
	 * - skillId  技能编号
	 * - column  等级数据列号
	 * - level  指定的技能等级
	 * 返回该等级的列值。
	 *
	 * 重载 2  `sq_getLevelData(integer column)`
	 * 按角色当前技能及其生效等级读取等级数据。
	 * - column  等级数据列号
	 * 返回当前技能的列值。
	 *
	 * @returns {integer}
	 */
	function sq_getLevelData(...) {}

	/**
	 * 重载 1  `sq_getIntData(integer skillId, integer column)`
	 * 读取指定技能的静态数据。
	 * - skillId  技能编号
	 * - column  静态数据列号
	 * 返回指定技能的静态列值。
	 *
	 * 重载 2  `sq_getIntData(integer column)`
	 * 读取角色当前技能的静态数据。
	 * - column  静态数据列号
	 * 返回当前技能的静态列值。
	 *
	 * @returns {integer}
	 */
	function sq_getIntData(...) {}

	/**
	 * 设置动画播放速度比率。
	 * @param {CNRDAnimation} ani - 动画对象
	 * @param {float} speedRate - 播放速度比率
	 * @returns {void}
	 */
	function sq_setAnimationSpeedRate(ani, speedRate) {}

	/**
	 * 按名称取得动画的自动附层。
	 * @param {CNRDAnimation} animation - 主动画
	 * @param {string} name - 要查找的附层名称
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getAutoLayerWorkAnimation(animation, name) {}

	/**
	 * 设置当前攻击数据。
	 * @param {integer} attackInfoIndex - .chr中的[etc attack info]攻击信息
	 * @returns {void}
	 */
	function sq_setCurrentAttackInfo(attackInfoIndex) {}

	/**
	 * 设置当前攻击的百分比攻击力。
	 * @param {integer} rate - 要写入的攻击倍率
	 * @returns {void}
	 */
	function sq_setCurrentAttackBonusRate(rate) {}

	/**
	 * 按当前技能的等级数据设置攻击倍率。
	 * @param {integer} column - 等级数据列号
	 * @returns {void}
	 */
	function sq_setAttackBonusRateByLevelData(column) {}

	/**
	 * 按当前技能的等级数据设置攻击力。
	 * @param {integer} column - 等级数据列号
	 * @returns {integer} 计算得到的攻击力
	 */
	function sq_setPowerByLevelData(column) {}

	/**
	 * 写入当前攻击的攻击力。
	 * @param {integer} power - 要写入的攻击力
	 * @returns {void}
	 */
	function sq_setCurrentAttackPower(power) {}

	/**
	 * 读取指定技能的攻击倍率。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} column - 攻击倍率对应的数据列号
	 * @returns {integer}
	 */
	function sq_getSkillAttackBonusRate(skillId, column) {}

	/**
	 * 重载 1  `sq_setStaticMoveInfo(integer axis, integer speed, integer alternateSpeed, boolean requireInput, integer acceleration, boolean stopAtZero)`
	 * 配置指定轴的两组速度和加速度，方向切换时选择其中一组速度。
	 * - axis  移动轴，0为X、1为Y
	 * - speed  第一组速度
	 * - alternateSpeed  第二组速度
	 * - requireInput  是否要求方向输入，指定非零加速度时此开关被清除
	 * - acceleration  沿移动轴施加的加速度
	 * - stopAtZero  速度和加速度方向相反时，是否设置减速至零的停止计时
	 *
	 * 重载 2  `sq_setStaticMoveInfo(integer axis, integer speed, integer alternateSpeed, boolean requireInput)`
	 * 配置指定轴的两组速度，加速度设为零，关闭减速停止计时。
	 * - axis  移动轴，0为X、1为Y
	 * - speed  第一组速度
	 * - alternateSpeed  第二组速度
	 * - requireInput  是否要求方向输入
	 *
	 * @param {integer} axis - 移动轴，0为X、1为Y
	 * @param {integer} speed - 第一组速度
	 * @param {integer} alternateSpeed - 第二组速度
	 * @param {boolean} requireInput - 是否要求方向输入，指定非零加速度时此开关被清除
	 * @returns {void}
	 */
	function sq_setStaticMoveInfo(axis, speed, alternateSpeed, requireInput, ...) {}

	/**
	 * 根据两种速度类别设置速度。其余基准值固定为 1000、1000，两个倍率均为 1.0。
	 * @param {integer} speedType1 - 第一组速度类别
	 * @param {integer} speedType2 - 第二组速度类别
	 * @returns {void}
	 */
	function sq_setStaticSpeedInfo(speedType1, speedType2) {}

	/**
	 * 设置运动方向和角色朝向。
	 * @param {integer} moveDirection - 移动方向
	 * @param {integer} facing - 角色朝向
	 * @returns {void}
	 */
	function sq_setMoveDirection(moveDirection, facing) {}

	/**
	 * 设置垂直方向的加速度。
	 * @param {integer} acceleration - Z轴加速度
	 * @returns {void}
	 */
	function sq_setZAccel(acceleration) {}

	/**
	 * 停止移动。
	 * @returns {void}
	 */
	function sq_stopMove() {}

	/**
	 * 固定目标Z轴高度。
	 * @returns {void}
	 */
	function sq_ZStop() {}

	/**
	 * 设置当前动画。
	 * @param {integer} animationIndex - 动画文件索引
	 * @returns {void}
	 */
	function sq_setCurrentAnimation(animationIndex) {}

	/**
	 * 判断当前动作是否为给定索引的动画。
	 * @param {integer} index - 要比较的动画索引
	 * @returns {boolean}
	 */
	function sq_isCurrentAnimationIndex(index) {}

	/**
	 * 创建动画。
	 * @param {string} path - 动画路径
	 * @returns {CNRDAnimation} ani对象。没有对应对象时返回 null。
	 */
	function sq_createCNRDAnimation(path) {}

	/**
	 * 用指定动画创建池对象。
	 * @param {CNRDAnimation} animation - 池对象播放的动画
	 * @param {boolean} autoDestroy - 动画播放结束时是否自动销毁对象
	 * @returns {CNRDPooledObject} 没有对应对象时返回 null。
	 */
	function sq_createCNRDPooledObject(animation, autoDestroy) {}

	/**
	 * 将对象加入场景。
	 * @param {CNRDObject} object - 要加入的场景对象
	 * @returns {void}
	 */
	function sq_AddObject(object) {}

	/**
	 * 设置指定对象在场景中的当前位置。
	 * @param {CNRDObject} obj - 要移动的场景对象
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function sq_setCurrentPos(obj, x, y, z) {}

	/**
	 * 按键读取技能脚本中的整数数据。
	 * @param {string} key - 脚本数据键名
	 * @returns {integer}
	 */
	function sq_getSkillScriptDataInt(key) {}

	/**
	 * 由起点、方向和距离计算目标位置。
	 * @param {integer} startPos - 起点坐标
	 * @param {integer} direction - 移动方向
	 * @param {integer} distance - 沿该方向移动的距离
	 * @returns {integer}
	 */
	function sq_getDistancePos(startPos, direction, distance) {}

	/**
	 * 按轴读取当前位置。
	 * @param {integer} axis - 要读取的坐标轴
	 * @returns {integer}
	 */
	function sq_getPos(axis) {}

	/**
	 * 获取角色当前动画的总延迟。
	 * @returns {integer}
	 */
	function sq_getDelaySum() {}

	/**
	 * 获取角色当前朝向。
	 * @returns {integer}
	 */
	function sq_m_getDirection() {}

	/**
	 * 获取指定对象的朝向。
	 * @param {CNRDObject} object - 要查询的对象
	 * @returns {integer}
	 */
	function sq_getObjectDirection(object) {}

	/**
	 * 获取对象状态。
	 * @returns {integer} 状态id
	 */
	function sq_GetSTATE() {}

	/**
	 * 判断技能施放后，是否又按下了技能。
	 * @param {integer} index - 技能编号
	 * @returns {integer} 0只按了一次，1技能施放后又按了一次
	 */
	function sq_IsEnterSkill(index) {}

	/**
	 * 尝试使用技能，会进入技能使用流程，可能触发消耗。
	 * @param {integer} skillId - 要尝试使用的技能编号
	 * @returns {boolean} 使用请求是否成功
	 */
	function sq_IsUseSkill(skillId) {}

	/**
	 * 添加状态包。
	 * @param {integer} stateId - 状态ID
	 * @param {integer} priority - 优先级
	 * @param {boolean} hasSubState - 是否传值(子状态)，false不传值
	 * @returns {void}
	 */
	function sq_addSetStatePacket(stateId, priority, hasSubState) {}

	/**
	 * 取得指定动画的总延迟。
	 * @param {CNRDAnimation} animation - 要计算总时长的动画
	 * @returns {integer}
	 */
	function sq_ani_getDelaySum(animation) {}

	/**
	 * 重载 1  `sq_ani_GetCurrentFrameIndex(CNRDAnimation animation)`
	 * 取得指定动画当前播放的帧号。
	 * - animation  要查询的动画
	 *
	 * 重载 2  `sq_ani_GetCurrentFrameIndex()`
	 * 取得角色当前动画正在播放的帧号。
	 *
	 * @returns {integer}
	 */
	function sq_ani_GetCurrentFrameIndex(...) {}

	/**
	 * 读取指定动画当前帧的时间。
	 * @param {CNRDAnimation} animation - 要查询的动画
	 * @returns {integer}
	 */
	function sq_ani_getCurrentFrameTime(animation) {}

	/**
	 * 调整指定动画的播放速度。
	 * @param {CNRDAnimation} animation - 要调速的动画
	 * @param {float} rate - 播放速度倍率
	 * @returns {void}
	 */
	function sq_ani_setSpeedRate(animation, rate) {}

	/**
	 * 按帧号设置动画当前时间。
	 * @param {CNRDAnimation} animation - 要定位的动画
	 * @param {integer} frameIndex - 目标帧号
	 * @returns {void}
	 */
	function sq_ani_SetCurrentTimeByFrame(animation, frameIndex) {}

	/**
	 * 判断动画是否结束。
	 * @param {CNRDAnimation} ani - 动画对象
	 * @returns {boolean} 如果动画播放完毕 则返回true 如果没有返回false
	 */
	function sq_ani_IsEnd(ani) {}

	/**
	 * 检查动画是否触发指定关键帧标记。
	 * @param {CNRDAnimation} animation - 要查询的动画
	 * @param {integer} flag - 标记编号
	 * @returns {boolean}
	 */
	function sq_ani_isKeyFrameFlag(animation, flag) {}

	/**
	 * 清除动画的关键帧标记。
	 * @param {CNRDAnimation} animation - 要清除标记的动画
	 * @returns {void}
	 */
	function sq_ani_clearKeyFrameFlag(animation) {}

	/**
	 * 让动画回到起始位置。
	 * @param {CNRDAnimation} animation - 要重置的动画
	 * @returns {void}
	 */
	function sq_ani_rewind(animation) {}

	/**
	 * 获取自定义Ani对象。
	 * @param {integer} etcIndex - obj文件中[etc motion]的Ani指向，从0号开始计算
	 * @returns {CNRDAnimation} ani对象。没有对应对象时返回 null。
	 */
	function sq_getCustomAni(etcIndex) {}

	/**
	 * 获取当前动画。
	 * @returns {CNRDAnimation} 当前动画对象。没有对应对象时返回 null。
	 */
	function sq_getCurrentAni() {}

	/**
	 * 按进度在起点值和终点值之间做线性插值。
	 * @param {integer} startValue - 起点值
	 * @param {integer} endValue - 终点值
	 * @param {integer} elapsed - 当前进度或已经过时间
	 * @param {integer} duration - 总进度或总时间
	 * @returns {integer} 换算后的整数值
	 */
	function sq_GetUniformVelocity(startValue, endValue, elapsed, duration) {}

	/**
	 * 沿指定轴从起点向终点逐步检查可移动位置。
	 * @param {integer} axis - 检查的移动轴
	 * @param {integer} startPos - 起点坐标
	 * @param {integer} endPos - 目标坐标
	 * @returns {integer} 最后可到达的位置
	 */
	function sq_findLastMovablePos(axis, startPos, endPos) {}

	/**
	 * 按时间在起始值和目标值之间做变速插值。
	 * @param {integer} start - 起始值
	 * @param {integer} end - 目标值
	 * @param {integer} elapsed - 已经过的时间
	 * @param {integer} duration - 从起始到结束的总时长
	 * @param {boolean} decelerate - 为真时先快后慢，为假时先慢后快
	 * @returns {integer} 当前时间对应的插值
	 */
	function sq_GetAccel(start, end, elapsed, duration, decelerate) {}

	/**
	 * 清除该对象的数组，清除完后 可以重新压入 数据 sq_IntVectPush(5) 提取数据只能从 onSetState_ 回调函数中的 datas中提取 sq_GetVectorData(datas, 0) 可以获得之前压入的5。
	 * @returns {void}
	 */
	function sq_IntVectClear() {}

	/**
	 * 推送一个整数到存储数据组，可以简单理解成一个 数组 但是这个数组只能 在onSetState_下调用 用于在不同生命周期函数中 来回访问。
	 * @param {integer} value - 要推送的整数
	 * @returns {void}
	 */
	function sq_IntVectPush(value) {}

	/**
	 * 判断本脚本对象是否由本机控制。
	 * @returns {boolean}
	 */
	function sq_isMyControlObject() {}

	/**
	 * 角色设置寻找到的新的可以移动的位置(防止卡墙)。
	 * @param {integer} x - 起始寻找的x坐标
	 * @param {integer} y - 起始寻找的y坐标
	 * @param {integer} xRange - 寻找的x坐标范围
	 * @param {integer} yRange - 寻找的y坐标范围
	 * @param {integer} offset - 寻找的偏移
	 * @returns {void}
	 */
	function sq_setfindNearMovablePos(x, y, xRange, yRange, offset) {}

	/**
	 * 获取动画指定帧的起始时间。
	 * @param {CNRDAnimation} animation - 要查询的动画
	 * @param {integer} frameIndex - 帧号
	 * @returns {integer}
	 */
	function sq_ani_GetFrameStartTime(animation, frameIndex) {}

	/**
	 * 读取动画当前播放时间。
	 * @param {CNRDAnimation} animation - 要查询的动画
	 * @returns {integer}
	 */
	function sq_ani_GetCurrentTime(animation) {}

	/**
	 * 为一段新的二进制参数开始写入。
	 * @returns {void}
	 */
	function sq_binaryData_startWrite() {}

	/**
	 * 向二进制数据缓冲区写入一个布尔值。
	 * @param {boolean} value - 本次写入的布尔值
	 * @returns {void}
	 */
	function sq_binaryData_writeBool(value) {}

	/**
	 * 向二进制数据缓冲区写入一个单精度浮点数。
	 * @param {float} value - 本次写入的单精度浮点数
	 * @returns {void}
	 */
	function sq_binaryData_writeFloat(value) {}

	/**
	 * 向二进制数据缓冲区写入一个 16 位整数。
	 * @param {integer} value - 本次写入的16位整数
	 * @returns {void}
	 */
	function sq_binaryData_writeWord(value) {}

	/**
	 * 向二进制数据缓冲区写入一个单字节整数。
	 * @param {integer} value - 本次写入的单字节整数
	 * @returns {void}
	 */
	function sq_binaryData_writeByte(value) {}

	/**
	 * 向二进制数据缓冲区写入一个 32 位整数。
	 * @param {integer} value - 本次写入的32位整数
	 * @returns {void}
	 */
	function sq_binaryData_writeDword(value) {}

	/**
	 * 请求创建被动对象，朝向由角色当前方向取得。
	 * @param {integer} objectIndex - 被动对象编号
	 * @param {integer} level - 对象等级
	 * @param {integer} x - 横向位置参数
	 * @param {integer} y - 纵向位置参数
	 * @param {integer} z - 高度参数
	 * @returns {integer} 原生创建请求的整数结果
	 */
	function sq_p00_sendCreatePassiveObjectPacket(objectIndex, level, x, y, z) {}

	/**
	 * 返回给定方向的反方向。
	 * @param {integer} direction - 原方向
	 * @returns {integer}
	 */
	function sq_getOppositeDirection(direction) {}

	/**
	 * 创建闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_createFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 将红、绿、蓝三个分量合成颜色值。
	 * @param {integer} red - 红色分量
	 * @param {integer} green - 绿色分量
	 * @param {integer} blue - 蓝色分量
	 * @returns {integer}
	 */
	function sq_getRGB(red, green, blue) {}

	/**
	 * 启动屏幕震动。
	 * @param {integer} power - 震动强度参数
	 * @returns {void}
	 */
	function sq_shakeScreen(power) {}

	/**
	 * 为指定对象触发屏幕震动。
	 * @param {CNRDObject} object - 触发震动的对象
	 * @param {integer} power - 震动强度
	 * @param {integer} time - 持续时间
	 * @returns {void}
	 */
	function sq_setShake(object, power, time) {}

	/**
	 * 创建覆盖层闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_covercreateFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 创建底层闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_bottomcreateFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 查询方向输入。
	 * @param {integer} axis - 要查询的方向轴
	 * @returns {integer}
	 */
	function sq_getInputDirection(axis) {}

	/**
	 * 设置方向。
	 * @param {integer} direction - 枚举值
	 * @returns {void}
	 */
	function sq_setDirection(direction) {}

	/**
	 * 设置角色当前实际朝向。
	 * @param {integer} direction - 目标朝向
	 * @returns {void}
	 */
	function sq_setCurrentDirection(direction) {}

	/**
	 * 取得当前脚本角色对应的场景对象。
	 * @returns {CNRDObject} 没有对应对象时返回 null。
	 */
	function sq_getMyObject() {}

	/**
	 * 同时设置角色当前三轴位置。
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function sq_setCurrentAllPos(x, y, z) {}

	/**
	 * 设置角色在指定轴上的位置。
	 * @param {integer} axis - 要修改的坐标轴
	 * @param {integer} position - 该轴上的目标坐标
	 * @returns {void}
	 */
	function sq_setCurrentMyPos(axis, position) {}

	/**
	 * 判断MP是否足够施放指定技能。
	 * @param {integer} skillIndex - 技能ID
	 * @returns {boolean} 是否足够
	 */
	function sq_IsinEnoughMp(skillIndex) {}

	/**
	 * 查询指定角色的技能子状态。
	 * @param {IRDCharacter} character - 要查询的角色
	 * @returns {integer}
	 */
	function sq_getSkillSubState(character) {}

	/**
	 * 设置角色技能子状态。
	 * @param {IRDCharacter} character - 执行技能的角色
	 * @param {integer} subState - 目标子状态编号
	 * @returns {void}
	 */
	function sq_setSkillSubState(character, subState) {}

	/**
	 * 按索引设置当前投掷动作。
	 * @param {integer} index - 投掷动画索引
	 * @returns {void}
	 */
	function sq_setCurrentAnimationThrow(index) {}

	/**
	 * 设置发射动作的播放起始帧。
	 * @param {integer} startFrameIndex - 开始播放的帧号
	 * @returns {void}
	 */
	function sq_setCurrentAnimationShoot(startFrameIndex) {}

	/**
	 * 创建附加效果实例，保留客户端的 Appenage 拼写。
	 * @returns {IRDAppendage} 没有对应对象时返回 null。
	 */
	function sq_createAppenage() {}

	/**
	 * 检查附加效果是否有效。
	 * @param {IRDAppendage} appendage - 要检查的附加效果
	 * @returns {boolean}
	 */
	function sq_isAppendageValid(appendage) {}

	/**
	 * 设置附加效果的有效标记。
	 * @param {IRDAppendage} appendage - 待更新的附加效果
	 * @param {boolean} valid - 是否有效
	 * @returns {void}
	 */
	function sq_setAppendageValid(appendage, valid) {}

	/**
	 * 使活动对象获得限时霸体。
	 * @param {IRDActiveObject} object - 获得霸体的对象
	 * @param {integer} time - 霸体持续时间
	 * @returns {void}
	 */
	function sq_setSuperArmorUntilTime(object, time) {}

	/**
	 * 添加瞄准标记。
	 * @param {integer} offsetX - 横向偏移
	 * @param {integer} y - 纵向位置
	 * @param {integer} velocityX - 横向速度
	 * @param {integer} velocityY - 纵向速度
	 * @returns {void}
	 */
	function sq_addAimPointMark(offsetX, y, velocityX, velocityY) {}

	/**
	 * 设置瞄准标记的位置。
	 * @param {integer} offsetX - 横向距离
	 * @param {integer} y - 纵向位置
	 * @returns {void}
	 */
	function sq_setAimPointMarkPosition(offsetX, y) {}

	/**
	 * 获取瞄准标记的横坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 瞄准点横坐标
	 */
	function sq_getAimPosX(x, y, finish) {}

	/**
	 * 获取瞄准标记的纵坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 瞄准点纵坐标
	 */
	function sq_getAimPosY(x, y, finish) {}

	/**
	 * 移除瞄准标记。
	 * @returns {void}
	 */
	function sq_removeAimPointMark() {}

	/**
	 * 添加吸引效果的瞄准标记。
	 * @param {integer} x - 横向位置
	 * @param {integer} y - 纵向位置
	 * @param {integer} velocityX - 横向速度
	 * @param {integer} velocityY - 纵向速度
	 * @returns {void}
	 */
	function sq_addAttractAimPointMark(x, y, velocityX, velocityY) {}

	/**
	 * 更新吸引效果的瞄准位置。
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @returns {void}
	 */
	function sq_setAttractAimPointMarkPosition(x, y) {}

	/**
	 * 获取吸引瞄准标记的横坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 吸引瞄准点横坐标
	 */
	function sq_getAttractAimPosX(x, y, finish) {}

	/**
	 * 获取吸引瞄准标记的纵坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 吸引瞄准点纵坐标
	 */
	function sq_getAttractAimPosY(x, y, finish) {}

	/**
	 * 移除吸引效果的瞄准标记。
	 * @returns {void}
	 */
	function sq_removeAttractAimPointMark() {}

	/**
	 * 设置吸引瞄准标记对周围目标施加的吸引力。
	 * @param {integer} speedX - 沿X轴吸引的速度
	 * @param {integer} speedY - 沿Y轴吸引的速度
	 * @param {integer} range - 以标记为中心的作用范围
	 * @param {integer} maxHeight - 目标允许的最大离地高度，超过此高度的对象会被跳过
	 * @returns {void}
	 */
	function sq_setAttractAimInfo(speedX, speedY, range, maxHeight) {}

	/**
	 * 按索引取得活动对象。
	 * @param {integer} index - 活动对象索引
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function sq_getActiveObject(index) {}

	/**
	 * 获取当前被抓取的活动对象。
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function sq_getGrabActiveObject() {}

	/**
	 * 获取被动对象。
	 * @param {integer} index - 被动对象索引
	 * @returns {CNSquirrelPassiveObject} 被动对象。没有对应对象时返回 null。
	 */
	function sq_GetPassiveObject(index) {}

	/**
	 * 设置角色的霸体状态。
	 * @param {integer} superArmor - 霸体状态值，对应POD_VAR_SUPERARMOR
	 * @returns {void}
	 */
	function sq_setSuperArmor(superArmor) {}

	/**
	 * 移除指定的霸体效果。
	 * @param {integer} id - 要移除的霸体标识
	 * @returns {void}
	 */
	function sq_removeSuperArmor(id) {}

	/**
	 * 设置视角移动开始。
	 * @param {integer} XPos - X轴坐标
	 * @param {integer} time - 移动时间
	 * @returns {void}
	 */
	function sq_setXScrollStart(XPos, time) {}

	/**
	 * 停止横向镜头滚动。
	 * @param {integer} time - 停止过渡时间，零为立即停止
	 * @returns {void}
	 */
	function sq_setXScrollStop(time) {}

	/**
	 * 开启横向镜头滚动。
	 * @param {integer} offset - 横向位置参数
	 * @param {integer} startTime - 起始阶段时间
	 * @param {integer} holdTime - 中间阶段时间
	 * @param {integer} endTime - 结束阶段时间
	 * @returns {void}
	 */
	function sq_setXScroll(offset, startTime, holdTime, endTime) {}

	/**
	 * 取得指定投掷动作的蓄力动画。
	 * @param {integer} index - 投掷动作索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getThrowChargeAni(index) {}

	/**
	 * 取得指定投掷动作的释放动画。
	 * @param {integer} index - 投掷动作索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getThrowShootAni(index) {}

	/**
	 * 获取前冲动画。
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function sq_getDashAni() {}

	/**
	 * 获取休息动画。
	 * @returns {CNRDAnimation} 休息动画对象。没有对应对象时返回 null。
	 */
	function sq_getRestAni() {}

	/**
	 * 获取前冲攻击动画。
	 * @returns {CNRDAnimation} 前冲攻击动画对象。没有对应对象时返回 null。
	 */
	function sq_getDashAttackAni() {}

	/**
	 * 获取拾取物品动画。
	 * @returns {CNRDAnimation} Ani对象。没有对应对象时返回 null。
	 */
	function sq_getGetItemAni() {}

	/**
	 * 获取施放Buff动画。
	 * @returns {CNRDAnimation} Buff动画对象。没有对应对象时返回 null。
	 */
	function sq_getBuffAni() {}

	/**
	 * 获取普攻动画。
	 * @param {integer} index - 普攻序号
	 * @returns {CNRDAnimation} Ani对象。没有对应对象时返回 null。
	 */
	function sq_getAttackAni(index) {}

	/**
	 * 获取待机动画。
	 * @returns {CNRDAnimation} 待机动画对象。没有对应对象时返回 null。
	 */
	function sq_getStayAni() {}

	/**
	 * 获取移动动画。
	 * @returns {CNRDAnimation} 移动动画对象。没有对应对象时返回 null。
	 */
	function sq_getMoveAni() {}

	/**
	 * 获取坐下动画。
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function sq_getSitAni() {}

	/**
	 * 按受击动作索引取得受击动画。
	 * @param {integer} index - 受击动作索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getDamageAni(index) {}

	/**
	 * 获取倒地动画。
	 * @returns {CNRDAnimation} 下蹲动画对象。没有对应对象时返回 null。
	 */
	function sq_getDownAni() {}

	/**
	 * 取得翻转动作的动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getOverturnAni() {}

	/**
	 * 获取`跳跃`的动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getJumpAni() {}

	/**
	 * 获取`跳跃攻击`的动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_getJumpAttackAni() {}

	/**
	 * 取得指定段的攻击动画。
	 * @param {integer} index - 攻击段索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function getAttackAni(index) {}

	/**
	 * 获取`跳跃攻击`的攻击信息。
	 * @returns {AttackInfo} 没有对应对象时返回 null。
	 */
	function sq_getJumpAttackInfo() {}

	/**
	 * 获取跳跃起跳时的开始帧。
	 * @returns {integer}
	 */
	function sq_getJumpUpStartFrame() {}

	/**
	 * 获取跳跃下落开始帧。
	 * @returns {integer} 跳跃下落开始帧
	 */
	function sq_getJumpDownStartFrame() {}

	/**
	 * 取得跳跃落地阶段的起始帧号。
	 * @returns {integer}
	 */
	function sq_getJumpLandStartFrame() {}

	/**
	 * 返回攻击取消起始帧列表的条目数。
	 * @returns {integer}
	 */
	function sq_getAttackCancelStartFrameSize() {}

	/**
	 * 按索引取得可以取消攻击的起始帧。
	 * @param {integer} index - 攻击取消帧表的下标
	 * @returns {integer}
	 */
	function sq_getAttackCancelStartFrame(index) {}

	/**
	 * 取得冲刺攻击结束滑动的帧号。
	 * @returns {integer}
	 */
	function sq_getDashAttackSlideStopFrame() {}

	/**
	 * 设置攻击时X轴速度滑动速度(不按方向键的)。
	 * @param {integer} speed - 速度值
	 * @returns {void}
	 */
	function setAttackXVelocity(speed) {}

	/**
	 * 设置攻击时X轴速度滑动加速度(不按方向键的)。
	 * @param {integer} speedValue - 速度值
	 * @returns {void}
	 */
	function setAttackXAccel(speedValue) {}

	/**
	 * 设置攻击时X轴速度滑动速度(按方向键的)。
	 * @param {integer} speed - 速度值
	 * @returns {void}
	 */
	function setAttackXVelocityFast(speed) {}

	/**
	 * 设置攻击时X轴速度滑动速度率(按方向键的)。
	 * @param {integer} speed - 速度值
	 * @returns {void}
	 */
	function setAttackXAccelFast(speed) {}

	/**
	 * 取得指定索引的默认攻击信息。
	 * @param {integer} index - 默认攻击信息索引
	 * @returns {AttackInfo} 没有对应对象时返回 null。
	 */
	function sq_getDefaultAttackInfo(index) {}

	/**
	 * 设置是否允许取消当前动作并衔接技能。
	 * @param {boolean} enabled - 是否允许技能取消
	 * @returns {void}
	 */
	function sq_SetEnableCancelSkill(enabled) {}

	/**
	 * 获取技能经过面板加成后的固伤值。
	 * @param {integer} skillIndex - 技能索引
	 * @param {integer} sklDataIndex - Skl技能数据号位
	 * @returns {integer} 技能经过面板加成后的固伤值
	 */
	function sq_getSkillPower(skillIndex, sklDataIndex) {}

	/**
	 * 判断是否允许后跳。
	 * @returns {boolean} 是否允许后跳
	 */
	function sq_isEnableBackStepState() {}

	/**
	 * 判断是否为我的角色。
	 * @returns {boolean} 是否为我的角色
	 */
	function sq_isMyCharacter() {}

	/**
	 * 添加百分比伤害加成。
	 * @param {integer} skillIndex - 技能编号
	 * @param {integer} skillLevelDataIndex - 技能动态数据号位
	 * @returns {void}
	 */
	function sq_addPassiveSkillAttackBonusRate(skillIndex, skillLevelDataIndex) {}

	/**
	 * 移除指定被动技能提供的攻击倍率加成。
	 * @param {integer} skillId - 被动技能编号
	 * @returns {void}
	 */
	function sq_removePassiveSkillAttackBonusRate(skillId) {}

	/**
	 * 按技能数据和被动加成设置攻击力。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} state - 技能状态
	 * @param {integer} dataType - 选择静态数据或等级数据
	 * @param {integer} column - 数据起始列号
	 * @param {float} rate - 攻击倍率
	 * @returns {void}
	 */
	function sq_setAttackPowerWithPassive(skillId, state, dataType, column, rate) {}

	/**
	 * 按技能等级数据和被动修正计算攻击力。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} state - 技能状态
	 * @param {integer} column - 等级数据列号
	 * @param {integer} dilution - 稀释参数
	 * @param {float} rate - 倍率
	 * @returns {integer}
	 */
	function sq_getPowerWithPassive(skillId, state, column, dilution, rate) {}

	/**
	 * 获取百分比类的伤害数据(其他职业用)。
	 * @param {integer} Skill - 技能编号
	 * @param {integer} skillState - 技能状态
	 * @param {integer} customValue - 对应SKL文件动态数据位号
	 * @param {float} ratio - 数值的增幅倍率
	 * @returns {integer}
	 */
	function sq_getBonusRateWithPassive(Skill, skillState, customValue, ratio) {}

	/**
	 * 计算被动效果修正后的攻击倍率。
	 * @param {integer} skillId - 参与计算的技能编号
	 * @param {integer} state - 技能状态
	 * @param {float} rate - 增幅倍率
	 * @returns {float}
	 */
	function sq_getPassiveAttackRate(skillId, state, rate) {}

	/**
	 * 判断是否允许按下按键。
	 * @param {integer} skillId - 技能id
	 * @returns {boolean} 是否允许按下按键
	 */
	function sq_IsCommandEnable(skillId) {}

	/**
	 * 设置镜头滚动的目标位置。
	 * @param {integer} x - 镜头跟随点的场地横坐标
	 * @param {integer} y - 镜头跟随点的场地纵坐标
	 * @param {integer} z - 镜头跟随点的离地高度
	 * @returns {void}
	 */
	function sq_SetCameraScrollPosition(x, y, z) {}

	/**
	 * 重载 1  `getVar()`
	 * 获取对象的默认脚本变量表。
	 *
	 * 重载 2  `getVar(string name)`
	 * 按名称获取对象的脚本变量表。
	 * - name  变量表名称
	 *
	 * @returns {CSQCommonVarlist} 没有对应对象时返回 null。
	 */
	function getVar(...) {}

	/**
	 * 推送脚本文件。
	 * @param {string($file("sqr"))} path - 脚本文件路径
	 * @returns {void}
	 */
	function pushScriptFiles(path) {}

	/**
	 * 为复仇者登记状态脚本。进入和退出状态时，分别按登记名查找 onSetState_ 和 onEndState_ 回调。
	 * @param {string($file("sqr"))} filePath - 文件路径
	 * @param {string} sklName - 状态回调名称中接在下划线后的脚本名
	 * @param {integer} state - 用于查找该脚本的状态编号
	 * @param {integer} skillIndex - 技能编号(可以填-1，代表不指定特定的某个技能)
	 * @returns {void}
	 */
	function pushState(filePath, sklName, state, skillIndex) {}

	/**
	 * 按被动对象编号登记脚本。对象创建后按脚本名查找 setCustomData_po_、setState_po_ 等回调。
	 * @param {string($file("sqr"))} path - 脚本路径(相对于sqr目录的相对路径)
	 * @param {integer} index - `passiveobject.lst` 中注册的索引编号
	 * @returns {void}
	 */
	function pushPassiveObj(path, index) {}

	/**
	 * 取得脚本角色的静态变量表。
	 * @returns {CSQCommonVarlist} 没有对应对象时返回 null。
	 */
	function getStaticVar() {}

	/**
	 * 登记附加效果使用的两个脚本字符串。
	 * @param {string} key - 附加效果的登记键
	 * @param {string} path - 关联的脚本路径
	 * @returns {void}
	 */
	function pushAppendage(key, path) {}

	/**
	 * 角色脚本使用的事件计时器。
	 * @type {EventTimer}
	 */
	sq_timer_ = null
}
