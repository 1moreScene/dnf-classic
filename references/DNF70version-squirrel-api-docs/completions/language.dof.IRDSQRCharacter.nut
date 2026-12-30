/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * SQR角色类。
 */
class IRDSQRCharacter extends IRDCharacter {
	/**
	 * 请求设置 HP。
	 * @param {integer} hp - 要设置的HP值
	 * @param {boolean} isRecovery - 是否按恢复处理
	 * @param {IRDCollisionObject} obj - 与本次HP变化关联的碰撞对象
	 * @returns {integer} 设置请求的整数结果
	 */
	function sq_SendSetHpPacket(hp, isRecovery, obj) {}

	/**
	 * 发送 MP 设置请求。
	 * @param {integer} mp - 要设置的MP值
	 * @param {boolean} isRecovery - 是否按恢复处理
	 * @returns {void}
	 */
	function sq_SendSetMpPacket(mp, isRecovery) {}

	/**
	 * 判断目标当前能否被抓取。
	 * @param {CNRDObject} target - 要尝试抓取的对象
	 * @returns {boolean}
	 */
	function sq_IsGrabable(target) {}

	/**
	 * 判断目标能否被持续控制。
	 * @param {CNRDObject} target - 要检查的对象
	 * @returns {boolean}
	 */
	function sq_IsHoldable(target) {}

	/**
	 * 取得碰撞对象的组号。
	 * @param {IRDCollisionObject} object - 要查询身份的碰撞对象
	 * @returns {integer}
	 */
	function sq_GetColObjGroup(object) {}

	/**
	 * 取得碰撞对象在组内的标识。
	 * @param {IRDCollisionObject} object - 要查询身份的碰撞对象
	 * @returns {integer}
	 */
	function sq_GetColObjId(object) {}

	/**
	 * 获取发送的状态。
	 * @returns {integer} 发送状态
	 */
	function sq_GetSendState() {}

	/**
	 * 按下标读取整数向量。
	 * @param {IntVector} data - 状态等操作附带的整数向量
	 * @param {integer} index - 要读取的元素下标
	 * @returns {integer}
	 */
	function sq_GetVectorData(data, index) {}

	/**
	 * 修改当前攻击的水平击退力。
	 * @param {integer} backForce - 水平方向作用力
	 * @returns {void}
	 */
	function sq_SetCurrentAttackBackForce(backForce) {}

	/**
	 * 修改当前攻击的向上作用力。
	 * @param {integer} upForce - 浮空方向作用力
	 * @returns {void}
	 * @example 示例
	 * obj.sq_SetCurrentAttackUpForce(500);
	 */
	function sq_SetCurrentAttackUpForce(upForce) {}

	/**
	 * 取得当前状态计时器的经过时间。
	 * @returns {integer} 已过时间
	 */
	function sq_GetStateTimer() {}

	/**
	 * 重置当前状态的计时。
	 * @returns {void}
	 */
	function sq_ResetStateTimer() {}

	/**
	 * 按粒子配置创建对象粒子生成器。
	 * @param {string} path - 粒子配置文件路径
	 * @returns {CNRDObjectParticleCreater} 没有对应对象时返回 null。
	 */
	function sq_CreateParticleObject(path) {}

	/**
	 * 设置粒子生成器的位置。
	 * @param {CNRDObjectParticleCreater} creator - 要定位的粒子生成器
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function sq_SetParticleSetPos(creator, x, y, z) {}

	/**
	 * 重新启动指定的粒子生成器。
	 * @param {CNRDObjectParticleCreater} creator - 要重启的生成器
	 * @returns {void}
	 */
	function sq_SetParticleRestart(creator) {}

	/**
	 * 把粒子生成器关联的对象加入场景。
	 * @param {CNRDObjectParticleCreater} creator - 提供粒子对象的生成器
	 * @returns {void}
	 */
	function sq_SetParticleAddObject(creator) {}

	/**
	 * 创建并添加粒子对象。
	 * @param {CNRDObjectParticleCreater} creator - 用于生成对象的粒子生成器
	 * @returns {void}
	 */
	function sq_CreateAddObjectParticle(creator) {}

	/**
	 * 释放指定的粒子生成器。
	 * @param {CNRDObjectParticleCreater} creator - 需要释放的生成器
	 * @returns {void}
	 */
	function sq_SafeDelete(creator) {}

	/**
	 * 取得当前动画指定层的动画。
	 * @param {integer} layer - 附层编号
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetLayerCurrentAnimation(layer) {}

	/**
	 * 取得指定动画的一层子动画。
	 * @param {CNRDAnimation} animation - 主动画
	 * @param {integer} layer - 附层编号
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetLayerAnimation(animation, layer) {}

	/**
	 * 取得指定动画对应的附层信息。
	 * @param {CNRDAnimation} animation - 要查询附层信息的动画
	 * @returns {ObjectAniLayer} 没有对应对象时返回 null。
	 */
	function sq_GetLayerAnimationInfo(animation) {}

	/**
	 * 根据附层信息绘制阴影。
	 * @param {ObjectAniLayer} layerInfo - 动画附层信息
	 * @returns {void}
	 */
	function sq_DrawShadowLayerAnimationInfo(layerInfo) {}

	/**
	 * 绘制指定动画当前帧的阴影。
	 * @param {CNRDAnimation} animation - 提供当前帧的动画
	 * @returns {void}
	 */
	function sq_DrawCurrentAnimationFrameShadow(animation) {}

	/**
	 * 控制是否绘制动画附层的阴影。
	 * @param {boolean} enabled - 是否绘制附层阴影
	 * @returns {void}
	 */
	function sq_SetDrawLayerShadow(enabled) {}

	/**
	 * 获取技能等级。
	 * @param {integer} skillIndex - 技能编号
	 * @returns {integer} 角色技能等级
	 */
	function sq_GetSkillLevel(skillIndex) {}

	/**
	 * 重载 1  `sq_GetLevelData(integer skillId, integer column, integer level)`
	 * 从技能的等级数据表读取指定等级的列值。
	 * - skillId  技能编号
	 * - column  等级数据列号
	 * - level  指定的技能等级
	 * 返回该等级的列值。
	 *
	 * 重载 2  `sq_GetLevelData(integer skillId, integer column)`
	 * 按指定技能的生效等级读取等级数据。
	 * - skillId  技能编号
	 * - column  等级数据列号
	 * 返回生效等级对应的列值。
	 *
	 * 重载 3  `sq_GetLevelData(integer column)`
	 * 按角色当前技能及其生效等级读取等级数据。
	 * - column  等级数据列号
	 * 返回当前技能的列值。
	 *
	 * @returns {integer}
	 */
	function sq_GetLevelData(...) {}

	/**
	 * 重载 1  `sq_GetIntData(integer skillId, integer column)`
	 * 读取指定技能的静态数据。
	 * - skillId  技能编号
	 * - column  静态数据列号
	 * 返回指定技能的静态列值。
	 *
	 * 重载 2  `sq_GetIntData(integer column)`
	 * 读取角色当前技能的静态数据。
	 * - column  静态数据列号
	 * 返回当前技能的静态列值。
	 *
	 * @returns {integer}
	 */
	function sq_GetIntData(...) {}

	/**
	 * 设置动画播放速度比率。
	 * @param {CNRDAnimation} ani - 动画对象
	 * @param {float} speedRate - 播放速度比率
	 * @returns {void}
	 */
	function sq_SetAnimationSpeedRate(ani, speedRate) {}

	/**
	 * 按名称取得动画的自动附层。
	 * @param {CNRDAnimation} animation - 主动画
	 * @param {string} name - 要查找的附层名称
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetAutoLayerWorkAnimation(animation, name) {}

	/**
	 * 应用角色的技能转换设置。
	 * @returns {void}
	 */
	function sq_SetApplyConversionSkill() {}

	/**
	 * 设置当前攻击数据。
	 * @param {integer} attackInfoIndex - .chr中的[etc attack info]攻击信息
	 * @returns {void}
	 */
	function sq_SetCurrentAttackInfo(attackInfoIndex) {}

	/**
	 * 设置当前攻击的百分比攻击力。
	 * @param {integer} rate - 要写入的攻击倍率
	 * @returns {void}
	 */
	function sq_SetCurrentAttackBonusRate(rate) {}

	/**
	 * 按当前技能的等级数据设置攻击倍率。
	 * @param {integer} column - 等级数据列号
	 * @returns {void}
	 */
	function sq_SetAttackBonusRateByLevelData(column) {}

	/**
	 * 按当前技能的等级数据设置攻击力。
	 * @param {integer} column - 等级数据列号
	 * @returns {integer} 计算得到的攻击力
	 */
	function sq_SetPowerByLevelData(column) {}

	/**
	 * 写入当前攻击的攻击力。
	 * @param {integer} power - 要写入的攻击力
	 * @returns {void}
	 */
	function sq_SetCurrentAttackPower(power) {}

	/**
	 * 读取指定技能的攻击倍率。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} column - 攻击倍率对应的数据列号
	 * @returns {integer}
	 */
	function sq_GetSkillAttackBonusRate(skillId, column) {}

	/**
	 * 重载 1  `sq_SetStaticMoveInfo(integer axis, integer speed, integer alternateSpeed, boolean requireInput, integer acceleration, boolean stopAtZero)`
	 * 配置指定轴的两组速度和加速度，方向切换时选择其中一组速度。
	 * - axis  移动轴，0为X、1为Y
	 * - speed  第一组速度
	 * - alternateSpeed  第二组速度
	 * - requireInput  是否要求方向输入，指定非零加速度时此开关被清除
	 * - acceleration  沿移动轴施加的加速度
	 * - stopAtZero  速度和加速度方向相反时，是否设置减速至零的停止计时
	 *
	 * 重载 2  `sq_SetStaticMoveInfo(integer axis, integer speed, integer alternateSpeed, boolean requireInput)`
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
	function sq_SetStaticMoveInfo(axis, speed, alternateSpeed, requireInput, ...) {}

	/**
	 * 设置两组速度类别、基准值和倍率。
	 * @param {integer} speedType1 - 第一组速度类别
	 * @param {integer} speedType2 - 第二组速度类别
	 * @param {integer} base1 - 第一组速度基准
	 * @param {integer} base2 - 第二组速度基准
	 * @param {float} rate1 - 第一组倍率
	 * @param {float} rate2 - 第二组倍率
	 * @returns {void}
	 */
	function sq_SetStaticSpeedInfo(speedType1, speedType2, base1, base2, rate1, rate2) {}

	/**
	 * 设置运动方向和角色朝向。
	 * @param {integer} moveDirection - 移动方向
	 * @param {integer} facing - 角色朝向
	 * @returns {void}
	 */
	function sq_SetMoveDirection(moveDirection, facing) {}

	/**
	 * 设置垂直方向的加速度。
	 * @param {integer} acceleration - Z轴加速度
	 * @returns {void}
	 */
	function sq_SetZAccel(acceleration) {}

	/**
	 * 停止移动。
	 * @returns {void}
	 */
	function sq_StopMove() {}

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
	function sq_SetCurrentAnimation(animationIndex) {}

	/**
	 * 判断当前动作是否为给定索引的动画。
	 * @param {integer} index - 要比较的动画索引
	 * @returns {boolean}
	 */
	function sq_IsCurrentAnimationIndex(index) {}

	/**
	 * 创建动画。
	 * @param {string} path - 动画路径
	 * @returns {CNRDAnimation} ani对象。没有对应对象时返回 null。
	 */
	function sq_CreateCNRDAnimation(path) {}

	/**
	 * 用指定动画创建池对象。
	 * @param {CNRDAnimation} animation - 池对象播放的动画
	 * @param {boolean} autoDestroy - 动画播放结束时是否自动销毁对象
	 * @returns {CNRDPooledObject} 没有对应对象时返回 null。
	 */
	function sq_CreateCNRDPooledObject(animation, autoDestroy) {}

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
	function sq_SetCurrentPos(obj, x, y, z) {}

	/**
	 * 按键读取技能脚本中的整数数据。
	 * @param {string} key - 脚本数据键名
	 * @returns {integer}
	 */
	function sq_GetSkillScriptDataInt(key) {}

	/**
	 * 由起点、方向和距离计算目标位置。
	 * @param {integer} startPos - 起点坐标
	 * @param {integer} direction - 移动方向
	 * @param {integer} distance - 沿该方向移动的距离
	 * @returns {integer}
	 */
	function sq_GetDistancePos(startPos, direction, distance) {}

	/**
	 * 按轴读取当前位置。
	 * @param {integer} axis - 要读取的坐标轴
	 * @returns {integer}
	 */
	function sq_GetPos(axis) {}

	/**
	 * 获取对象的阵营。
	 * @returns {integer} 对象的阵营，冒险家：0，怪物：100，中立：200
	 */
	function sq_GetTeam() {}

	/**
	 * 获取角色当前动画的总延迟。
	 * @returns {integer}
	 */
	function sq_GetDelaySum() {}

	/**
	 * 设置宠物指令时角色发出的声音。
	 * @param {string} soundTag - 声音代码
	 * @returns {void}
	 */
	function sq_SetSoundTagCreatureCommand(soundTag) {}

	/**
	 * 设置MP不足持续按键时角色发出的声音。
	 * @param {string} soundTag - 声音代码
	 * @returns {void}
	 */
	function sq_SetSoundTagLackMp(soundTag) {}

	/**
	 * 设置技能冷却中时按下按键角色发出的声音。
	 * @param {string} soundTag - 声音代码
	 * @returns {void}
	 */
	function sq_SetSoundTagCoolTime(soundTag) {}

	/**
	 * 设置角色死亡时播放的声音标签。
	 * @param {string} soundTag - 声音配置中的标签
	 * @returns {void}
	 */
	function sq_SetSoundTagDie(soundTag) {}

	/**
	 * 设置角色后跳时发出的声音。
	 * @param {string} soundTag - 声音代码
	 * @returns {void}
	 */
	function sq_SetSoundTagBackStepStart(soundTag) {}

	/**
	 * 设置角色投掷物品时发出的声音。
	 * @param {string} soundTag - 声音代码
	 * @returns {void}
	 */
	function sq_SetSoundTagThrowItem(soundTag) {}

	/**
	 * 获取角色当前朝向。
	 * @returns {integer}
	 */
	function sq_GetDirection() {}

	/**
	 * 获取指定对象的朝向。
	 * @param {CNRDObject} object - 要查询的对象
	 * @returns {integer}
	 */
	function sq_GetObjectDirection(object) {}

	/**
	 * 获取对象状态。
	 * @returns {integer} 状态id
	 */
	function sq_GetState() {}

	/**
	 * 判断技能施放后，是否又按下了技能。
	 * @param {integer} index - 技能编号
	 * @returns {integer} 0只按了一次，1技能施放后又按了一次
	 */
	function sq_IsEnterSkill(index) {}

	/**
	 * 检查技能指令末键的输入状态。
	 * @param {integer} skillId - 技能编号
	 * @returns {integer}
	 */
	function sq_IsEnterSkillLastKeyUnits(skillId) {}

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
	function sq_AddSetStatePacket(stateId, priority, hasSubState) {}

	/**
	 * 取得指定动画的总延迟。
	 * @param {CNRDAnimation} animation - 要计算总时长的动画
	 * @returns {integer}
	 */
	function sq_GetDelaySumAnimation(animation) {}

	/**
	 * 重载 1  `sq_GetCurrentFrameIndex(CNRDAnimation animation)`
	 * 取得指定动画当前播放的帧号。
	 * - animation  要查询的动画
	 *
	 * 重载 2  `sq_GetCurrentFrameIndex()`
	 * 取得角色当前动画正在播放的帧号。
	 *
	 * @returns {integer}
	 */
	function sq_GetCurrentFrameIndex(...) {}

	/**
	 * 读取指定动画当前帧的时间。
	 * @param {CNRDAnimation} animation - 要查询的动画
	 * @returns {integer}
	 */
	function sq_GetCurrentFrameTime(animation) {}

	/**
	 * 调整指定动画的播放速度。
	 * @param {CNRDAnimation} animation - 要调速的动画
	 * @param {float} rate - 播放速度倍率
	 * @returns {void}
	 */
	function sq_SetSpeedRate(animation, rate) {}

	/**
	 * 按帧号设置动画当前时间。
	 * @param {CNRDAnimation} animation - 要定位的动画
	 * @param {integer} frameIndex - 目标帧号
	 * @returns {void}
	 */
	function sq_SetCurrentTimeByFrame(animation, frameIndex) {}

	/**
	 * 判断动画是否结束。
	 * @param {CNRDAnimation} ani - 动画对象
	 * @returns {boolean} 如果动画播放完毕 则返回true 如果没有返回false
	 */
	function sq_IsEnd(ani) {}

	/**
	 * 检查动画是否触发指定的关键帧标志。
	 * @param {CNRDAnimation} animation - 要检查的动画实例
	 * @param {integer} index - 关键帧标志编号
	 * @returns {boolean} 对应的标志是否触发
	 */
	function sq_IsKeyFrameFlag(animation, index) {}

	/**
	 * 清除`*.ani` 文件中的[SET FLAG] 标记。
	 * @param {CNRDAnimation} pAni - ani对象
	 * @returns {void}
	 */
	function sq_ClearKeyFrameFlag(pAni) {}

	/**
	 * 重播动画。
	 * @param {CNRDAnimation} ani - 要重播的动画对象
	 * @returns {void}
	 */
	function sq_Rewind(ani) {}

	/**
	 * 获取自定义Ani对象。
	 * @param {integer} etcIndex - `*.obj`文件中[etc motion]的Ani指向，从0号开始计算
	 * @returns {CNRDAnimation} ani对象。没有对应对象时返回 null。
	 */
	function sq_GetCustomAni(etcIndex) {}

	/**
	 * 获取当前动画。
	 * @returns {CNRDAnimation} 当前动画对象。没有对应对象时返回 null。
	 */
	function sq_GetCurrentAni() {}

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
	function sq_FindLastMovablePos(axis, startPos, endPos) {}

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
	 * 判断当前对象是否是控制对象。
	 * @returns {boolean} 是否是控制对象
	 */
	function sq_IsMyControlObject() {}

	/**
	 * 角色设置寻找到的新的可以移动的位置(防止卡墙)。
	 * @param {integer} x - 起始寻找的x坐标
	 * @param {integer} y - 起始寻找的y坐标
	 * @param {integer} xRange - 寻找的x坐标范围
	 * @param {integer} yRange - 寻找的y坐标范围
	 * @param {integer} offset - 寻找的偏移
	 * @returns {void}
	 */
	function sq_SetfindNearMovablePos(x, y, xRange, yRange, offset) {}

	/**
	 * 在给定线段附近寻找可移动位置并更新角色位置。
	 * @param {integer} x1 - 起点横坐标
	 * @param {integer} y1 - 起点纵坐标
	 * @param {integer} x2 - 终点横坐标
	 * @param {integer} y2 - 终点纵坐标
	 * @param {integer} range - 查找范围
	 * @returns {void}
	 */
	function sq_SetfindNearLinearMovablePos(x1, y1, x2, y2, range) {}

	/**
	 * 获取动画指定帧的开始时间。
	 * @param {CNRDAnimation} animation - 要查询的动画
	 * @param {integer} frameIndex - 目标帧号
	 * @returns {integer}
	 */
	function sq_GetFrameStartTime(animation, frameIndex) {}

	/**
	 * 获取Ani距离最近一次操作的当前时间， 角色一直不动 这个时间会一直累加 返回的数值就会越大。
	 * @param {CNRDAnimation} Ani - 需要放入一个动画对象
	 * @returns {integer} 当前时间
	 */
	function sq_GetCurrentTime(Ani) {}

	/**
	 * 开始往po文件的receiveData里面写入数据。
	 * @returns {void}
	 */
	function sq_StartWrite() {}

	/**
	 * 向二进制数据缓冲区写入一个布尔值。
	 * @param {boolean} value - 本次写入的布尔值
	 * @returns {void}
	 */
	function sq_WriteBool(value) {}

	/**
	 * 向二进制数据缓冲区写入一个单精度浮点数。
	 * @param {float} value - 本次写入的单精度浮点数
	 * @returns {void}
	 */
	function sq_WriteFloat(value) {}

	/**
	 * 向二进制数据缓冲区写入一个 16 位整数。
	 * @param {integer} value - 本次写入的16位整数
	 * @returns {void}
	 */
	function sq_WriteWord(value) {}

	/**
	 * 向二进制数据缓冲区写入一个单字节整数。
	 * @param {integer} value - 本次写入的单字节整数
	 * @returns {void}
	 */
	function sq_WriteByte(value) {}

	/**
	 * 向二进制数据缓冲区写入一个 32 位整数。
	 * @param {integer} value - 本次写入的32位整数
	 * @returns {void}
	 */
	function sq_WriteDword(value) {}

	/**
	 * 请求创建被动对象，朝向由角色当前方向取得。
	 * @param {integer} objectIndex - 被动对象编号
	 * @param {integer} level - 对象等级
	 * @param {integer} x - 横向位置参数
	 * @param {integer} y - 纵向位置参数
	 * @param {integer} z - 高度参数
	 * @returns {integer} 原生创建请求的整数结果
	 */
	function sq_SendCreatePassiveObjectPacket(objectIndex, level, x, y, z) {}

	/**
	 * 返回给定方向的反方向。
	 * @param {integer} direction - 原方向
	 * @returns {integer}
	 */
	function sq_GetOppositeDirection(direction) {}

	/**
	 * 创建闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_CreateFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 将红、绿、蓝三个分量合成颜色值。
	 * @param {integer} red - 红色分量
	 * @param {integer} green - 绿色分量
	 * @param {integer} blue - 蓝色分量
	 * @returns {integer}
	 */
	function sq_GetRGB(red, green, blue) {}

	/**
	 * 启动屏幕震动。
	 * @param {integer} power - 震动强度参数
	 * @returns {void}
	 */
	function sq_ShakeScreen(power) {}

	/**
	 * 为指定对象触发屏幕震动。
	 * @param {CNRDObject} object - 触发震动的对象
	 * @param {integer} power - 震动强度
	 * @param {integer} time - 持续时间
	 * @returns {void}
	 */
	function sq_SetShake(object, power, time) {}

	/**
	 * 创建覆盖层闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_CoverCreateFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 创建底层闪屏效果。
	 * @param {integer} fadeIn - 淡入时间
	 * @param {integer} hold - 保持时间
	 * @param {integer} fadeOut - 淡出时间
	 * @param {integer} alpha - 透明度
	 * @param {integer} color - 闪屏颜色
	 * @returns {CNFlashScreen} 没有对应对象时返回 null。
	 */
	function sq_BottomCreateFlash(fadeIn, hold, fadeOut, alpha, color) {}

	/**
	 * 查询方向输入。
	 * @param {integer} axis - 要查询的方向轴
	 * @returns {integer}
	 */
	function sq_GetInputDirection(axis) {}

	/**
	 * 设置方向。
	 * @param {integer} direction - 枚举值
	 * @returns {void}
	 */
	function sq_SetDirection(direction) {}

	/**
	 * 设置角色当前实际朝向。
	 * @param {integer} direction - 目标朝向
	 * @returns {void}
	 */
	function sq_SetCurrentDirection(direction) {}

	/**
	 * 取得当前脚本角色对应的场景对象。
	 * @returns {CNRDObject} 没有对应对象时返回 null。
	 */
	function sq_GetMyObject() {}

	/**
	 * 同时设置角色当前三轴位置。
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @param {integer} z - 离地高度
	 * @returns {void}
	 */
	function sq_SetCurrentAllPos(x, y, z) {}

	/**
	 * 设置角色在指定轴上的位置。
	 * @param {integer} axis - 要修改的坐标轴
	 * @param {integer} position - 该轴上的目标坐标
	 * @returns {void}
	 */
	function sq_SetCurrentMyPos(axis, position) {}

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
	function sq_GetSkillSubState(character) {}

	/**
	 * 设置角色技能子状态。
	 * @param {IRDCharacter} character - 执行技能的角色
	 * @param {integer} subState - 目标子状态编号
	 * @returns {void}
	 */
	function sq_SetSkillSubState(character, subState) {}

	/**
	 * 按索引设置当前投掷动作。
	 * @param {integer} index - 投掷动画索引
	 * @returns {void}
	 */
	function sq_SetCurrentAnimationThrow(index) {}

	/**
	 * 设置发射动作的播放起始帧。
	 * @param {integer} startFrameIndex - 开始播放的帧号
	 * @returns {void}
	 */
	function sq_SetCurrentAnimationShoot(startFrameIndex) {}

	/**
	 * 创建附加效果实例，保留客户端的 Appenage 拼写。
	 * @returns {IRDAppendage} 没有对应对象时返回 null。
	 */
	function sq_CreateAppenage() {}

	/**
	 * 检查附加效果是否有效。
	 * @param {IRDAppendage} appendage - 要检查的附加效果
	 * @returns {boolean}
	 */
	function sq_IsAppendageValid(appendage) {}

	/**
	 * 设置附加效果的有效标记。
	 * @param {IRDAppendage} appendage - 待更新的附加效果
	 * @param {boolean} valid - 是否有效
	 * @returns {void}
	 */
	function sq_SetAppendageValid(appendage, valid) {}

	/**
	 * 使活动对象获得限时霸体。
	 * @param {IRDActiveObject} object - 获得霸体的对象
	 * @param {integer} time - 霸体持续时间
	 * @returns {void}
	 */
	function sq_SetSuperArmorUntilTime(object, time) {}

	/**
	 * 添加瞄准标记。
	 * @param {integer} offsetX - 横向偏移
	 * @param {integer} y - 纵向位置
	 * @param {integer} velocityX - 横向速度
	 * @param {integer} velocityY - 纵向速度
	 * @returns {void}
	 */
	function sq_AddAimPointMark(offsetX, y, velocityX, velocityY) {}

	/**
	 * 设置瞄准标记的位置。
	 * @param {integer} offsetX - 横向距离
	 * @param {integer} y - 纵向位置
	 * @returns {void}
	 */
	function sq_SetAimPointMarkPosition(offsetX, y) {}

	/**
	 * 获取瞄准标记的横坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 瞄准点横坐标
	 */
	function sq_GetAimPosX(x, y, finish) {}

	/**
	 * 获取瞄准标记的纵坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 瞄准点纵坐标
	 */
	function sq_GetAimPosY(x, y, finish) {}

	/**
	 * 移除瞄准标记。
	 * @returns {void}
	 */
	function sq_RemoveAimPointMark() {}

	/**
	 * 添加吸引效果的瞄准标记。
	 * @param {integer} x - 横向位置
	 * @param {integer} y - 纵向位置
	 * @param {integer} velocityX - 横向速度
	 * @param {integer} velocityY - 纵向速度
	 * @returns {void}
	 */
	function sq_AddAttractAimPointMark(x, y, velocityX, velocityY) {}

	/**
	 * 更新吸引效果的瞄准位置。
	 * @param {integer} x - 横坐标
	 * @param {integer} y - 纵坐标
	 * @returns {void}
	 */
	function sq_SetAttractAimPointMarkPosition(x, y) {}

	/**
	 * 获取吸引瞄准标记的横坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 吸引瞄准点横坐标
	 */
	function sq_GetAttractAimPosX(x, y, finish) {}

	/**
	 * 获取吸引瞄准标记的纵坐标。
	 * @param {integer} x - 未找到标记时使用的横坐标
	 * @param {integer} y - 未找到标记时使用的纵坐标
	 * @param {boolean} finish - 是否让找到的标记停止移动并切换到结束动画
	 * @returns {integer} 吸引瞄准点纵坐标
	 */
	function sq_GetAttractAimPosY(x, y, finish) {}

	/**
	 * 移除吸引效果的瞄准标记。
	 * @returns {void}
	 */
	function sq_RemoveAttractAimPointMark() {}

	/**
	 * 设置吸引瞄准标记对周围目标施加的吸引力。
	 * @param {integer} speedX - 沿X轴吸引的速度
	 * @param {integer} speedY - 沿Y轴吸引的速度
	 * @param {integer} range - 以标记为中心的作用范围
	 * @param {integer} maxHeight - 目标允许的最大离地高度，超过此高度的对象会被跳过
	 * @returns {void}
	 */
	function sq_SetAttractAimInfo(speedX, speedY, range, maxHeight) {}

	/**
	 * 按索引取得活动对象。
	 * @param {integer} index - 活动对象索引
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function sq_GetActiveObject(index) {}

	/**
	 * 获取当前被抓取的活动对象。
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function sq_GetGrabActiveObject() {}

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
	function sq_SetSuperArmor(superArmor) {}

	/**
	 * 移除指定的霸体效果。
	 * @param {integer} id - 要移除的霸体标识
	 * @returns {void}
	 */
	function sq_RemoveSuperArmor(id) {}

	/**
	 * 设置视角移动开始。
	 * @param {integer} XPos - X轴坐标
	 * @param {integer} time - 移动时间
	 * @returns {void}
	 */
	function sq_SetXScrollStart(XPos, time) {}

	/**
	 * 停止横向镜头滚动。
	 * @param {integer} time - 停止过渡时间，零为立即停止
	 * @returns {void}
	 */
	function sq_SetXScrollStop(time) {}

	/**
	 * 开启横向镜头滚动。
	 * @param {integer} offset - 横向位置参数
	 * @param {integer} startTime - 起始阶段时间
	 * @param {integer} holdTime - 中间阶段时间
	 * @param {integer} endTime - 结束阶段时间
	 * @returns {void}
	 */
	function sq_SetXScroll(offset, startTime, holdTime, endTime) {}

	/**
	 * 取得指定投掷动作的蓄力动画。
	 * @param {integer} index - 投掷动作索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetThrowChargeAni(index) {}

	/**
	 * 取得指定投掷动作的释放动画。
	 * @param {integer} index - 投掷动作索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetThrowShootAni(index) {}

	/**
	 * 获取前冲动画。
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function sq_GetDashAni() {}

	/**
	 * 获取休息动画。
	 * @returns {CNRDAnimation} 休息动画对象。没有对应对象时返回 null。
	 */
	function sq_GetRestAni() {}

	/**
	 * 获取前冲攻击动画。
	 * @returns {CNRDAnimation} 前冲攻击动画对象。没有对应对象时返回 null。
	 */
	function sq_GetDashAttackAni() {}

	/**
	 * 获取拾取物品动画。
	 * @returns {CNRDAnimation} Ani对象。没有对应对象时返回 null。
	 */
	function sq_GetGetItemAni() {}

	/**
	 * 获取施放Buff动画。
	 * @returns {CNRDAnimation} Buff动画对象。没有对应对象时返回 null。
	 */
	function sq_GetBuffAni() {}

	/**
	 * 获取普攻动画。
	 * @param {integer} index - 普攻序号
	 * @returns {CNRDAnimation} Ani对象。没有对应对象时返回 null。
	 */
	function sq_GetAttackAni(index) {}

	/**
	 * 获取待机动画。
	 * @returns {CNRDAnimation} 待机动画对象。没有对应对象时返回 null。
	 */
	function sq_GetStayAni() {}

	/**
	 * 获取移动动画。
	 * @returns {CNRDAnimation} 移动动画对象。没有对应对象时返回 null。
	 */
	function sq_GetMoveAni() {}

	/**
	 * 获取坐下动画。
	 * @returns {CNRDAnimation} 动画对象。没有对应对象时返回 null。
	 */
	function sq_GetSitAni() {}

	/**
	 * 按受击动作索引取得受击动画。
	 * @param {integer} index - 受击动作索引
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetDamageAni(index) {}

	/**
	 * 获取倒地动画。
	 * @returns {CNRDAnimation} 下蹲动画对象。没有对应对象时返回 null。
	 */
	function sq_GetDownAni() {}

	/**
	 * 取得翻转动作的动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetOverturnAni() {}

	/**
	 * 获取`跳跃`的动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetJumpAni() {}

	/**
	 * 获取`跳跃攻击`的动画。
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetJumpAttackAni() {}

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
	function sq_GetJumpAttackInfo() {}

	/**
	 * 获取跳跃起跳时的开始帧。
	 * @returns {integer}
	 */
	function sq_GetJumpUpStartFrame() {}

	/**
	 * 获取跳跃下落开始帧。
	 * @returns {integer} 跳跃下落开始帧
	 */
	function sq_GetJumpDownStartFrame() {}

	/**
	 * 取得跳跃落地阶段的起始帧号。
	 * @returns {integer}
	 */
	function sq_GetJumpLandStartFrame() {}

	/**
	 * 返回攻击取消起始帧列表的条目数。
	 * @returns {integer}
	 */
	function sq_GetAttackCancelStartFrameSize() {}

	/**
	 * 按索引取得可以取消攻击的起始帧。
	 * @param {integer} index - 攻击取消帧表的下标
	 * @returns {integer}
	 */
	function sq_GetAttackCancelStartFrame(index) {}

	/**
	 * 取得冲刺攻击结束滑动的帧号。
	 * @returns {integer}
	 */
	function sq_GetDashAttackSlideStopFrame() {}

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
	function sq_GetDefaultAttackInfo(index) {}

	/**
	 * 获取`前冲攻击`的攻击信息。
	 * @returns {AttackInfo} 没有对应对象时返回 null。
	 */
	function sq_GetDashAttackInfo() {}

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
	function sq_GetSkillPower(skillIndex, sklDataIndex) {}

	/**
	 * 取得计入攻击倍率后的技能攻击力。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} powerColumn - 攻击力数据列号
	 * @param {integer} rateColumn - 攻击倍率数据列号
	 * @returns {integer}
	 */
	function sq_GetSkillPowerWithAttackBonusRate(skillId, powerColumn, rateColumn) {}

	/**
	 * 判断是否允许后跳。
	 * @returns {boolean} 是否允许后跳
	 */
	function sq_IsEnableBackStepState() {}

	/**
	 * 判断是否为我的角色。
	 * @returns {boolean} 是否为我的角色
	 */
	function sq_IsMyCharacter() {}

	/**
	 * 添加百分比伤害加成。
	 * @param {integer} skillIndex - 技能编号
	 * @param {integer} skillLevelDataIndex - 技能动态数据号位
	 * @returns {void}
	 */
	function sq_AddPassiveSkillAttackBonusRate(skillIndex, skillLevelDataIndex) {}

	/**
	 * 移除指定被动技能提供的攻击倍率加成。
	 * @param {integer} skillId - 被动技能编号
	 * @returns {void}
	 */
	function sq_RemovePassiveSkillAttackBonusRate(skillId) {}

	/**
	 * 按技能数据和被动加成设置攻击力。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} state - 技能状态
	 * @param {integer} dataType - 选择静态数据或等级数据
	 * @param {integer} column - 数据起始列号
	 * @param {float} rate - 攻击倍率
	 * @returns {void}
	 */
	function sq_SetAttackPowerWithPassive(skillId, state, dataType, column, rate) {}

	/**
	 * 按技能等级数据和被动修正计算攻击力。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} state - 技能状态
	 * @param {integer} column - 等级数据列号
	 * @param {integer} dilution - 稀释参数
	 * @param {float} rate - 倍率
	 * @returns {integer}
	 */
	function sq_GetPowerWithPassive(skillId, state, column, dilution, rate) {}

	/**
	 * 获取百分比类的伤害数据(其他职业用)。
	 * @param {integer} Skill - 技能编号
	 * @param {integer} skillState - 技能状态
	 * @param {integer} customValue - 对应SKL文件动态数据位号
	 * @param {float} ratio - 数值的增幅倍率
	 * @returns {integer} 取对应技能文件内位号的数值在乘以增幅倍率得到的值。
	 */
	function sq_GetBonusRateWithPassive(Skill, skillState, customValue, ratio) {}

	/**
	 * 计算被动效果修正后的攻击倍率。
	 * @param {integer} skillId - 参与计算的技能编号
	 * @param {integer} state - 技能状态
	 * @param {float} rate - 增幅倍率
	 * @returns {float}
	 */
	function sq_GetPassiveAttackRate(skillId, state, rate) {}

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
	 * 设置倒下浮空帧。
	 * @param {integer} frameIndex - 帧索引
	 * @returns {void}
	 */
	function sq_SetDownUpFrame(frameIndex) {}

	/**
	 * 设置倒下躺地上帧。
	 * @param {integer} frameIndex - 帧索引
	 * @returns {void}
	 */
	function sq_SetDownDownFrame(frameIndex) {}

	/**
	 * 设置倒下反弹向上帧。
	 * @param {integer} frameIndex - Ani中的帧数
	 * @returns {void}
	 */
	function sq_SetDownBounceUpFrame(frameIndex) {}

	/**
	 * 设置倒下反弹倒下帧。
	 * @param {integer} frameIndex - Ani中的帧数
	 * @returns {void}
	 */
	function sq_SetDownBounceDownFrame(frameIndex) {}

	/**
	 * 设置倒下躺地帧。
	 * @param {integer} frameIndex - Ani中的帧数
	 * @returns {void}
	 */
	function sq_SetDownLieFrame(frameIndex) {}

	/**
	 * 设置跳跃起跳帧。
	 * @param {integer} frameIndex - Ani中的帧数
	 * @returns {void}
	 */
	function sq_JumpUpStartFrame(frameIndex) {}

	/**
	 * 设置跳跃下落阶段的起始帧。
	 * @param {integer} frameIndex - 下落起始帧号
	 * @returns {void}
	 */
	function sq_JumpDownStartFrame(frameIndex) {}

	/**
	 * 设置跳跃落地阶段的起始帧。
	 * @param {integer} frameIndex - 落地起始帧号
	 * @returns {void}
	 */
	function sq_JumpLandStartFrame(frameIndex) {}

	/**
	 * 设置普攻取消帧。
	 * @param {integer} frameIndex - 帧索引
	 * @returns {void}
	 */
	function sq_AddAttackCancelStartFrame(frameIndex) {}

	/**
	 * 将动画加入角色的状态附层列表。
	 * @param {integer} layerIndex - 状态动画的附层编号
	 * @param {CNRDAnimation} animation - 要添加的动画
	 * @param {integer} offsetX - 附层横向偏移，按动画接口推断
	 * @param {integer} offsetY - 附层纵向偏移，按动画接口推断
	 * @returns {void}
	 */
	function sq_AddStateLayerAnimation(layerIndex, animation, offsetX, offsetY) {}

	/**
	 * 设置自定义的被击动画效果。
	 * @param {string($file)} AniPath - Ani对象的全路径
	 * @returns {void}
	 */
	function sq_setCustomHitEffectFileName(AniPath) {}

	/**
	 * 设置技能装填记录及其图标。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} iconIndex - 图标索引
	 * @param {integer} count - 初始数量
	 * @param {integer} cooldown - 装填间隔
	 * @returns {CNSkillLoad} 没有对应对象时返回 null。
	 */
	function sq_AddSkillLoad(skillId, iconIndex, count, cooldown) {}

	/**
	 * 删除技能负载。
	 * @param {integer} skillIndex - 技能索引
	 * @returns {void}
	 */
	function sq_RemoveSkillLoad(skillIndex) {}

	/**
	 * 获取角色的技能装填记录。
	 * @param {integer} skillId - 技能编号
	 * @returns {CNSkillLoad} 没有对应对象时返回 null。
	 */
	function sq_GetSkillLoad(skillId) {}

	/**
	 * 启动指定技能的冷却计时。脚本全局回调 `startSkillCoolTime(character, skillId, level, coolTime)` 另接收角色对象并返回整数。
	 * @param {integer} skillId - 技能编号
	 * @param {integer} level - 计算冷却时间时使用的技能等级
	 * @param {integer} duration - 指定冷却时长，传-1时按角色和技能等级计算
	 * @returns {void}
	 */
	function startSkillCoolTime(skillId, level, duration) {}

	/**
	 * 切换指定角色的投掷状态。
	 * @param {integer} state - 要进入的投掷状态
	 * @param {IRDCharacter} character - 执行投掷的角色
	 * @returns {void}
	 */
	function sq_ChangeThrowState(state, character) {}

	/**
	 * 播放移动音效。
	 * @returns {void}
	 */
	function sq_PlayMoveSound() {}

	/**
	 * 处理角色的冲刺动作。
	 * @returns {void}
	 */
	function sq_ProcDash() {}

	/**
	 * 加载指定索引的特效动画。
	 * @param {integer} index - 特效动画索引
	 * @returns {void}
	 */
	function sq_LoadEffectAnis(index) {}

	/**
	 * 加载技能特效动画。
	 * @param {integer} skillIndex - 技能索引
	 * @param {string} path - 动画文件路径
	 * @returns {void}
	 */
	function sq_LoadSkillEffectAni(skillIndex, path) {}

	/**
	 * 检查普通攻击是否可用。
	 * @returns {boolean}
	 */
	function isEnableBasicAttack() {}

	/**
	 * 设置普通攻击的可用状态。
	 * @param {boolean} enabled - 是否允许普通攻击
	 * @returns {void}
	 */
	function setEnableBasicAttack(enabled) {}

	/**
	 * 重载 1  `callBackAllObject(CNRDObject object, integer callbackId)`
	 * 遍历场景中的对象，逐个调用当前状态的 `onAllCallBack_%s`，不按类型筛选。
	 * - object  调用时的对象参数，回调接收的是当前遍历到的对象
	 * - callbackId  原样传给回调的第三个参数
	 *
	 * 重载 2  `callBackAllObject(CNRDObject object, integer callbackId, integer objectType)`
	 * 先按类型筛选对象，再调用同一回调。筛选值决定回调第二个参数的类型。
	 * - object  调用时的对象参数
	 * - callbackId  原样传给回调的第三个参数
	 * - objectType  0 不筛选，0x01 碰撞对象，0x11 活动对象，0x21 被动对象，0x111 角色，0x211 怪物
	 *
	 * @param {CNRDObject} object - 调用时保留的对象参数
	 * @param {integer} callbackId - 脚本区分不同遍历任务的标识
	 * @returns {void}
	 */
	function callBackAllObject(object, callbackId, ...) {}

	/**
	 * 推送脚本文件。
	 * @param {string($file("sqr"))} path - 脚本文件路径
	 * @returns {void}
	 */
	function pushScriptFiles(path) {}

	/**
	 * 为指定职业登记状态脚本。进入和退出状态时，分别按登记名查找 onSetState_ 和 onEndState_ 回调。
	 * @param {integer} job - 职业编号常量
	 * @param {string($file("sqr"))} filePath - 文件路径
	 * @param {string} sklName - 状态回调后缀，例如登记 EnableFinishAttack 后，进入该状态时查找 onSetState_EnableFinishAttack
	 * @param {integer} state - 用于查找该脚本的状态编号
	 * @param {integer} skillIndex - 技能编号(可以填-1，代表不指定特定的某个技能)
	 * @returns {void}
	 */
	function pushState(job, filePath, sklName, state, skillIndex) {}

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
