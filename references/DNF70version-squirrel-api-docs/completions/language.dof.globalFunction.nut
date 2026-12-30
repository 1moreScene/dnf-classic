/**
 * Squirrel Language
 *
 * @package function
 * @global
 * @version 2.2.1
 */

/**
 * 将红、绿、蓝三个分量打包为不透明颜色。
 * @param {integer} red - 红色分量的低8位
 * @param {integer} green - 绿色分量的低8位
 * @param {integer} blue - 蓝色分量的低8位
 * @returns {integer} 按 0xFFBBGGRR 排列的整数
 */
function sq_RGB(red, green, blue) {}

/**
 * 将红、绿、蓝和透明通道打包为颜色。
 * @param {integer} red - 红色分量的低8位
 * @param {integer} green - 绿色分量的低8位
 * @param {integer} blue - 蓝色分量的低8位
 * @param {integer} alpha - 透明通道的低8位
 * @returns {integer} 按 0xAABBGGRR 排列的整数
 */
function sq_RGBA(red, green, blue, alpha) {}

/**
 * 保留指定透明通道并将三个颜色通道置为白色。
 * @param {integer} alpha - 写入最高字节的透明通道值
 * @returns {integer} 按 0xAAFFFFFF 排列的整数
 */
function sq_ALPHA(alpha) {}

/**
 * 为对象本体设置带时间变化的效果层，不含技能附层。
 * @param {CNRDObject} obj - 显示效果的对象
 * @param {integer} rgba - 效果颜色
 * @param {integer} opacity - 可见度，范围0至255
 * @param {integer} fadeIn - 渐入时间，单位为毫秒
 * @param {integer} duration - 保持时间，单位为毫秒
 * @param {integer} fadeOut - 渐出时间，单位为毫秒
 * @returns {void}
 */
function sq_EffectLayerAppendageOnlyBody(obj, rgba, opacity, fadeIn, duration, fadeOut) {}

/**
 * 在对象上添加具有渐入、保持与渐出阶段的图层效果。
 * @param {CNRDObject} object - 作用对象
 * @param {integer} color - 图层颜色
 * @param {integer} alpha - 透明度
 * @param {integer} fadeIn - 淡入时间
 * @param {integer} hold - 保持时间
 * @param {integer} fadeOut - 淡出时间
 * @returns {void}
 */
function sq_EffectLayerAppendage(object, color, alpha, fadeIn, hold, fadeOut) {}

/**
 * 按索引取得对象粒子生成器。
 * @param {integer} index - 生成器索引
 * @returns {CNRDObjectParticleCreater} 没有对应对象时返回 null。
 */
function sq_GetobjectParticleCreaters(index) {}

/**
 * 获取整数向量中的元素数量。
 * @param {IntVector} vector - 要查询的整数向量
 * @returns {integer}
 */
function sq_getVectorSize(vector) {}

/**
 * 判断整数向量是否为空。
 * @param {IntVector} vector - 要查询的整数向量
 * @returns {boolean}
 */
function sq_IsVectorEmpty(vector) {}

/**
 * 取得附加效果所在的活动对象。
 * @param {CNLuaAppendage} appendage - 要查询受体的Lua附加效果
 * @returns {IRDActiveObject} 没有对应对象时返回 null。
 */
function sq_GetParent(appendage) {}

/**
 * 开始对二进制写入参数 一般用于创建被动对象前传递参数用的。
 * @returns {void}
 */
function sq_BinaryStartWrite() {}

/**
 * 向二进制数据缓冲区写入一个布尔值。
 * @param {boolean} value - 本次写入的布尔值
 * @returns {void}
 */
function sq_BinaryWriteBool(value) {}

/**
 * 向二进制数据缓冲区写入一个单精度浮点数。
 * @param {float} value - 本次写入的单精度浮点数
 * @returns {void}
 */
function sq_BinaryWriteFloat(value) {}

/**
 * 向二进制数据缓冲区写入一个 16 位整数。
 * @param {integer} value - 本次写入的16位整数
 * @returns {void}
 */
function sq_BinaryWriteWord(value) {}

/**
 * 向二进制数据缓冲区写入一个单字节整数。
 * @param {integer} value - 本次写入的单字节整数
 * @returns {void}
 */
function sq_BinaryWriteByte(value) {}

/**
 * 向二进制数据缓冲区写入一个 32 位整数。
 * @param {integer} value - 本次写入的32位整数
 * @returns {void}
 */
function sq_BinaryWriteDword(value) {}

/**
 * 清空整数向量中已有的元素。
 * @param {IntVector} vector - 要清空的向量，可由sq_GetGlobalIntVector取得
 * @returns {void}
 */
function sq_IntVectorClear(vector) {}

/**
 * 在整数向量末尾追加一个值。
 * @param {IntVector} vector - 要写入的整数向量
 * @param {integer} value - 追加的整数
 * @returns {void}
 */
function sq_IntVectorPush(vector, value) {}

/**
 * 取得供脚本组装状态数据等参数的全局整数向量。
 * @returns {IntVector} 共享的整数向量。没有对应对象时返回 null。
 */
function sq_GetGlobalIntVector() {}

/**
 * 读取整数向量中的一项，例如状态回调收到的数据。
 * @param {IntVector} vector - 要读取的整数向量
 * @param {integer} index - 目标元素的下标
 * @returns {integer} 指定位置的整数
 */
function sq_GetVectorData(vector, index) {}

/**
 * 用随机整数乘以系数得到浮点数。上界为零或上下界相等时返回零。
 * @param {integer} lower - 取余后加上的下界
 * @param {integer} upper - 与下界之差用作除数
 * @param {float} scale - 乘在整数结果上的倍率
 * @returns {float}
 */
function sq_getRandomFloat(lower, upper, scale) {}

/**
 * 取给定闭区间中的随机整数。
 * @param {integer} min - 范围下限，包含此值
 * @param {integer} max - 范围上限，包含此值
 * @returns {integer} 当上限不大于下限时直接返回下限
 */
function sq_getRandom(min, max) {}

/**
 * 从共享候选池随机取出一个整数。候选池为空时，用给定范围重新填充。
 * @param {boolean} reset - 是否先清空已有候选池
 * @param {integer} min - 填充范围下限，包含此值
 * @param {integer} max - 填充范围上限，不包含此值
 * @returns {integer} 抽取的整数
 */
function sq_getRandomUnique(reset, min, max) {}

/**
 * 取得活动对象的当前状态编号。
 * @param {IRDActiveObject} obj - 被查询的活动对象
 * @returns {integer}
 */
function sq_GetState(obj) {}

/**
 * 将状态切换请求加入活动对象的队列并立即提交。
 * @param {IRDActiveObject} obj - 要切换状态的活动对象
 * @param {integer} state - 目标状态编号
 * @param {IntVector} data - 随状态传递的整数向量
 * @param {integer} priority - 提交状态请求的整数优先级
 * @returns {void}
 */
function sq_AddSetStatePacketActiveObject(obj, state, data, priority) {}

/**
 * 获取当前的Ani。
 * @param {CNRDObject} obj - 要读取当前动画的对象
 * @returns {CNRDAnimation} 当前的Ani对象。没有对应对象时返回 null。
 */
function sq_GetCurrentAnimation(obj) {}

/**
 * 获取暂停类型。
 * @param {CNRDObject} obj - 要读取暂停类型的对象
 * @returns {integer} 暂停类型
 */
function sq_GetPauseType(obj) {}

/**
 * 获取自定义动画。
 * @param {IRDCharacter} obj - 目标对象
 * @param {integer} etcIndex - 索引
 * @returns {CNRDAnimation} 自定义动画对象。没有对应对象时返回 null。
 */
function sq_GetCustomAni(obj, etcIndex) {}

/**
 * 获取对象当前动画的帧号。
 * @param {CNRDObject} object - 提供当前动画的对象
 * @returns {integer}
 */
function sq_GetCurrentFrameIndex(object) {}

/**
 * 获取当前对象朝向。
 * @param {CNRDObject} obj - 要读取朝向的对象
 * @returns {integer} 方向(0:左, 1:右)
 */
function sq_GetDirection(obj) {}

/**
 * 获取相反方向。
 * @param {integer} direction - 当前方向(通过obj.getDirection())
 * @returns {integer}
 */
function sq_GetOppositeDirection(direction) {}

/**
 * 获取X轴坐标。
 * @param {CNRDObject} obj - 要读取横坐标的对象
 * @returns {integer}
 */
function sq_GetXPos(obj) {}

/**
 * 获取Y坐标。
 * @param {CNRDObject} obj - 目标对象
 * @returns {integer} Y坐标
 */
function sq_GetYPos(obj) {}

/**
 * 获取Z轴坐标。
 * @param {CNRDObject} obj - 要读取离地高度的对象
 * @returns {integer} 当前对象Z轴坐标的值
 */
function sq_GetZPos(obj) {}

/**
 * 获取两点之间的距离。
 * @param {integer} startPos - 起始点
 * @param {integer} direction - 方向
 * @param {integer} targetPos - 目标点
 * @returns {integer} 两点之间的距离
 */
function sq_GetDistancePos(startPos, direction, targetPos) {}

/**
 * 设置碰撞对象的自定义伤害类型。
 * @param {IRDCollisionObject} obj - 要修改的碰撞对象
 * @param {boolean} enabled - 是否使用自定义伤害类型
 * @param {integer} damageType - 伤害类型编号
 * @returns {void}
 */
function sq_SetCustomDamageType(obj, enabled, damageType) {}

/**
 * 设置活动对象能否被抓取。
 * @param {IRDActiveObject} obj - 要修改的活动对象
 * @param {boolean} grabable - 为真时允许被抓取
 * @returns {void}
 */
function sq_SetGrabable(obj, grabable) {}

/**
 * 推进指定动画的播放状态。
 * @param {CNRDAnimation} animation - 要更新的动画
 * @returns {void}
 */
function sq_CurrentAnimationProc(animation) {}

/**
 * 判断对象是否处于某异常状态中。
 * @param {IRDActiveObject} obj - 要检查异常状态的活动对象
 * @param {integer} activeStatus - 异常状态代码
 * @returns {boolean}
 */
function sq_IsValidActiveStatus(obj, activeStatus) {}

/**
 * 判断是否是我控制的对象。
 * @param {CNRDObject} obj - 目标对象
 * @returns {boolean} true(是我控制的对象)/false(不是我控制的对象)
 */
function sq_IsMyControlObject(obj) {}

/**
 * 用三个坐标构造判定框，其余三个分量为零。
 * @param {integer} x - 横向分量
 * @param {integer} y - 纵向分量
 * @param {integer} z - 高度分量
 * @returns {BoundingBox}
 */
function sq_GetBoundRect(x, y, z) {}

/**
 * 构造相对碰撞对象偏移的判定框。
 * @param {IRDCollisionObject} object - 作为位置基准的碰撞对象
 * @param {integer} x - 横向偏移
 * @param {integer} y - 纵向偏移
 * @param {integer} z - 高度偏移
 * @returns {BoundingBox}
 */
function sq_GetActObjectOffsetBoundRect(object, x, y, z) {}

/**
 * 发送一次攻击命中给目标。
 * @param {CNRDObject} obj - 对象(攻击方)
 * @param {CNRDObject} enemy - 受击对象(受攻击方)
 * @param {integer} hintXPos - 受击对象的命中位置X坐标(int)
 * @param {integer} hintYPos - 受击对象的命中位置Y坐标(int)
 * @param {integer} hintZPos - 受击对象的命中位置Z坐标(int)
 * @returns {void}
 */
function sq_SendHitObjectPacket(obj, enemy, hintXPos, hintYPos, hintZPos) {}

/**
 * 向目标发送一次不会Miss的攻击。
 * @param {CNRDObject} obj - 对象(攻击方)
 * @param {CNRDObject} enemy - 受到攻击的对象(受攻击方)
 * @param {integer} hintXPos - 受到攻击对象的命中位置X坐标(int)
 * @param {integer} hintYPos - 受到攻击对象的命中位置Y坐标(int)
 * @param {integer} hintZPos - 受到攻击对象的命中位置Z坐标(int)
 * @returns {void}
 */
function sq_SendHitObjectPacketWithNoStuck(obj, enemy, hintXPos, hintYPos, hintZPos) {}

/**
 * 用指定的自定义攻击索引发送命中请求。
 * @param {CNRDObject} attacker - 发起攻击的对象
 * @param {integer} attackIndex - 自定义攻击信息索引
 * @param {CNRDObject} target - 受到攻击的对象
 * @param {integer} x - 命中点横向位置
 * @param {integer} y - 命中点纵向位置
 * @param {integer} z - 命中点高度
 * @returns {void}
 */
function sq_SendHitObjectPacketByCustomAttackIndex(attacker, attackIndex, target, x, y, z) {}

/**
 * 从附加效果取得攻击者角色。
 * @param {CNLuaAppendage} appendage - 记录攻击者的Lua附加效果
 * @returns {IRDCharacter} 没有对应对象时返回 null。
 */
function sq_GetAppendageAttacker(appendage) {}

/**
 * 设置当前位置。
 * @param {CNRDObject} obj - 要重新定位的对象
 * @param {integer} x - X轴
 * @param {integer} y - Y轴
 * @param {integer} z - Y轴
 * @returns {void}
 */
function sq_SetCurrentPos(obj, x, y, z) {}

/**
 * 按轴向设置对象的当前坐标。
 * @param {CNRDObject} obj - 对象(攻击方)
 * @param {integer} xyz - `0:X轴` `1:Y轴` `2:Z轴`
 * @param {integer} Pos - 坐标位置
 * @returns {void}
 */
function sq_setCurrentAxisPos(obj, xyz, Pos) {}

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
 * 沿指定轴逐步寻找对象可以移动到的最后位置。
 * @param {IRDCollisionObject} object - 要检查移动的碰撞对象
 * @param {integer} axis - 移动轴
 * @param {integer} startPos - 起点坐标
 * @param {integer} endPos - 终点坐标
 * @returns {integer}
 */
function sq_FindLastMovablePos(object, axis, startPos, endPos) {}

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
 * 获取指定动画的总延迟。
 * @param {CNRDAnimation} animation - 要计算总时长的动画
 * @returns {integer}
 */
function sq_GetDelaySum(animation) {}

/**
 * 获取animation的当前时间。
 * @param {CNRDAnimation} ani - 动画对象
 * @returns {integer} 当前时间
 */
function sq_GetCurrentTime(ani) {}

/**
 * 获取动画帧开始时间。
 * @param {CNRDAnimation} animation - 动画对象
 * @param {integer} frameIndex - 帧索引
 * @returns {integer} 帧开始时间
 */
function sq_GetFrameStartTime(animation, frameIndex) {}

/**
 * 设置某一帧的延迟时间。
 * @param {CNRDAnimation} animation - Ani对象(需要先获取到当前的Ani返回结果)
 * @param {integer} frameIndex - 需要调整的帧数
 * @param {integer} delayTime - 需要调整的帧数延迟毫秒
 * @returns {void}
 */
function sq_SetFrameDelayTime(animation, frameIndex, delayTime) {}

/**
 * 读取角色的技能子状态。
 * @param {IRDCharacter} character - 要查询的角色
 * @returns {integer}
 */
function sq_GetskillSubState(character) {}

/**
 * 推进指定动画的播放状态。
 * @param {CNRDAnimation} animation - 要更新的动画
 * @returns {void}
 */
function sq_ProcAnimation(animation) {}

/**
 * 获取当前ani正在播放的帧号。
 * @param {CNRDAnimation} animation - Ani对象
 * @returns {integer} 当前运行的帧号
 */
function sq_GetAnimationFrameIndex(animation) {}

/**
 * 设置当前动画帧索引。
 * @param {CNRDAnimation} animation - Ani对象
 * @param {integer} aniIndex - Ani帧号
 * @returns {void}
 */
function sq_SetAnimationFrameIndex(animation, aniIndex) {}

/**
 * 把动画播放时间定位到指定帧的起始时间。
 * @param {CNRDAnimation} animation - 要调整的动画
 * @param {integer} frameIndex - 目标帧号
 * @param {boolean} includeLayers - 是否把关联动画也分别定位到同一帧号
 * @returns {void}
 */
function sq_SetAnimationCurrentTimeByFrame(animation, frameIndex, includeLayers) {}

/**
 * 取得指定角色的技能并按给定等级读取等级数据。
 * @param {IRDCharacter} character - 技能所属角色
 * @param {integer} skillId - 技能编号
 * @param {integer} column - 等级数据列号
 * @param {integer} level - 指定技能等级
 * @returns {integer} 角色为空返回 -1，未取得技能时返回零
 */
function sq_GetLevelData(character, skillId, column, level) {}

/**
 * 取得指定角色的技能并读取静态数据。
 * @param {IRDCharacter} character - 技能所属角色
 * @param {integer} skillId - 技能编号
 * @param {integer} column - 静态数据列号
 * @returns {integer} 角色为空返回 -1，未取得技能时返回零
 */
function sq_GetIntData(character, skillId, column) {}

/**
 * 获取人物技能等级。
 * @param {IRDCharacter} obj - 目标对象
 * @param {integer} skillIndex - 技能编号
 * @returns {integer} 角色技能等级
 */
function sq_GetSkillLevel(obj, skillIndex) {}

/**
 * 设置自定义旋转。
 * @param {CNRDObject} obj - 目标对象
 * @param {float} angle - 旋转角度
 * @returns {void}
 */
function sq_SetCustomRotate(obj, angle) {}

/**
 * 获取对象高度。
 * @param {CNRDObject} obj - 目标对象
 * @returns {integer} 对象高度
 */
function sq_GetObjectHeight(obj) {}

/**
 * 设置粒子特效的移动速度。
 * @param {CNRDObject} obj - 特效对象
 * @param {integer} moveType - 移动类型 0：x坐标 1：y坐标 2：z坐标
 * @param {integer} speed - 速度值
 * @returns {void}
 */
function sq_SetSpeedToMoveParticle(obj, moveType, speed) {}

/**
 * 设置当前方向。
 * @param {CNRDObject} pooledObj - 要改变朝向的对象
 * @param {integer} direction - 方向
 * @returns {void}
 */
function sq_SetCurrentDirection(pooledObj, direction) {}

/**
 * 取得当前动画的实际图像尺寸分量。
 * @param {CNRDAnimation} animation - 要测量的动画
 * @param {integer} dimension - 需要取得的尺寸分量
 * @returns {integer}
 */
function sq_GetAniRealImageSize(animation, dimension) {}

/**
 * 删除Ani指向文件。
 * @param {CNRDAnimation} animation - Ani对象
 * @returns {void}
 */
function sq_DeleteAni(animation) {}

/**
 * 计算当前时装图层的数量。
 * @param {CNRDAnimation} animation - Ani对象
 * @returns {integer} 当前时装图层的数量
 */
function sq_AniLayerListSize(animation) {}

/**
 * 获取当前时装图层的对象。
 * @param {CNRDAnimation} animation - Ani对象
 * @param {integer} LayerNum - 图层对象编号
 * @returns {CNRDAnimation} 返回对应的图层对象。没有对应对象时返回 null。
 */
function sq_getAniLayerListObject(animation, LayerNum) {}

/**
 * 设置 Lua 附加效果的有效状态。
 * @param {CNLuaAppendage} appendage - 要设置的附加效果
 * @param {boolean} valid - 是否有效
 * @returns {void}
 */
function sq_SetValid(appendage, valid) {}

/**
 * 设置对象的暂停状态。
 * @param {CNRDObject} obj - 目标对象
 * @param {integer} PAUSETYPE_OBJECT - 暂停类型
 * @param {integer} pauseTime - 暂停时间
 * @returns {void}
 */
function sq_SetPause(obj, PAUSETYPE_OBJECT, pauseTime) {}

/**
 * 获取活动对象的倒地阶段。
 * @param {IRDActiveObject} object - 要查询状态的活动对象
 * @returns {integer}
 */
function sq_GetDownState(object) {}

/**
 * 暂停或恢复指定动画。
 * @param {CNRDAnimation} animation - 要操作的动画
 * @param {boolean} paused - 是否暂停
 * @returns {void}
 */
function sq_AnimationSetPause(animation, paused) {}

/**
 * 判断指定动画当前是否暂停。
 * @param {CNRDAnimation} animation - 要查询的动画
 * @returns {boolean}
 */
function sq_IsPause(animation) {}

/**
 * 请求创建指定等级和朝向的被动对象。
 * @param {IRDCollisionObject} object - 创建被动对象的来源
 * @param {integer} objectIndex - 被动对象编号
 * @param {integer} level - 被动对象等级
 * @param {integer} x - 横向位置参数
 * @param {integer} y - 纵向位置参数
 * @param {integer} z - 高度参数
 * @param {integer} direction - 创建时的朝向
 * @returns {integer}
 */
function sq_SendCreatePassiveObjectPacket(object, objectIndex, level, x, y, z, direction) {}

/**
 * 请求创建指定等级和朝向的被动对象。
 * @param {CNRDObject} object - 创建被动对象的来源
 * @param {integer} objectIndex - 被动对象编号
 * @param {integer} level - 被动对象等级
 * @param {integer} x - 横向位置参数
 * @param {integer} y - 纵向位置参数
 * @param {integer} z - 高度参数
 * @param {integer} direction - 创建时的朝向
 * @returns {integer}
 */
function sq_SendCreatePassiveObjectPacketFromPassive(object, objectIndex, level, x, y, z, direction) {}

/**
 * 子对象跟随父对象。
 * @param {CNRDObject} obj - 跟随对象(父对象)
 * @param {CNRDObject} pooledObj - 对象(子对象、被设置跟随者)
 * @returns {void}
 */
function sq_moveWithParent(obj, pooledObj) {}

/**
 * 打印调试信息。
 * @param {string} value - 要打印的值
 * @returns {void}
 */
function printc(value) {}

/**
 * 调整对象粒子生成器的位置。
 * @param {CNRDObjectParticleCreater} creator - 要定位的生成器
 * @param {integer} x - 横坐标
 * @param {integer} y - 纵坐标
 * @param {integer} z - 离地高度
 * @returns {void}
 */
function sq_SetCNRDObjectParticlePos(creator, x, y, z) {}

/**
 * 附加一个粒子(ptl)对象。
 * @param {CNRDObject} obj - 接收粒子生成器的对象
 * @param {CNRDObjectParticleCreater} particleCreater - 粒子创建事件
 * @returns {void}
 */
function sq_AddParticleObject(obj, particleCreater) {}

/**
 * 重新启动对象粒子生成器。
 * @param {CNRDObjectParticleCreater} creator - 要重启的生成器
 * @returns {void}
 */
function sq_RestartParticle(creator) {}

/**
 * 删除对象粒子生成器。
 * @param {CNRDObjectParticleCreater} creator - 待删除的生成器
 * @returns {void}
 */
function sq_DeleteParticleCreater(creator) {}

/**
 * 判断动画是否播放结束。
 * @param {CNRDAnimation} ani - ani对象
 * @returns {boolean} 如果动画播放完毕 则返回true 如果没有返回false
 */
function sq_IsEnd(ani) {}

/**
 * 从父对象绘制纯Ani图像对象。
 * @param {CNRDObject} obj - 作为动画定位参照的父对象
 * @param {string($file)} aniRoute - Ani文件在PVF内的全路径
 * @param {integer} X - X轴坐标(int)
 * @param {integer} Y - Y轴坐标(int)
 * @param {integer} Z - Z轴坐标(int)
 * @returns {CNRDObject} 没有对应对象时返回 null。
 */
function sq_AddDrawOnlyAniFromParent(obj, aniRoute, X, Y, Z) {}

/**
 * 在自身po内摧毁被动对象。
 * @param {CNRDPassiveObject} obj - 请求销毁的被动对象
 * @returns {void}
 */
function sq_SendDestroyPacketPassiveObject(obj) {}

/**
 * 读取粒子配置并为对象创建生成器。
 * @param {IRDCollisionObject} object - 关联的碰撞对象
 * @param {string} path - 粒子配置文件路径
 * @returns {CNRDObjectParticleCreater} 没有对应对象时返回 null。
 */
function sq_CreateParticleCreater(object, path) {}

/**
 * 使用全局粒子配置创建粒子。
 * @param {integer} particleType - 全局粒子类型
 * @param {CNRDObject} obj - 粒子所属对象
 * @param {integer} x - 创建点横坐标
 * @param {integer} y - 创建点纵坐标
 * @param {integer} z - 创建点高度
 * @param {boolean} follow - 坐标是否跟随创建者
 * @param {integer} interval - 相邻两次生成间隔，单位为毫秒
 * @param {integer} maxDuration - 持续生成的最长时间
 * @param {integer} count - 创建数量
 * @returns {void}
 */
function sq_CreateParticleByGlobal(particleType, obj, x, y, z, follow, interval, maxDuration, count) {}

/**
 * 创建粒子效果。
 * @param {string($file)} path - 粒子效果路径
 * @param {CNRDObject} obj - 目标对象
 * @param {integer} xOffset - X轴偏移
 * @param {integer} yOffset - Y轴偏移
 * @param {integer} zOffset - Z轴偏移
 * @param {boolean} follow - 是否跟随对象移动
 * @param {integer} interval - 创建间隔
 * @param {integer} maxDuration - 最大存在时间
 * @param {integer} maxCount - 最大创建次数
 * @returns {void}
 */
function sq_CreateParticle(path, obj, xOffset, yOffset, zOffset, follow, interval, maxDuration, maxCount) {}

/**
 * 移除粒子效果(该函数存在问题，会将同一个顶级父类创建的所有粒子效果一并移除)。
 * @param {string($file)} aniRoute - Ani文件在PVF内的全路径
 * @param {CNRDObject} obj - 粒子效果所属的对象
 * @returns {void}
 */
function sq_RemoveParticle(aniRoute, obj) {}

/**
 * 判断对象是否可抓取。
 * @param {CNRDObject} attacker - 攻击者对象
 * @param {CNRDObject} damager - 被打对象
 * @returns {boolean}
 */
function sq_IsGrabable(attacker, damager) {}

/**
 * 判断是否可控制。
 * @param {CNRDObject} obj - 目标对象
 * @param {CNRDObject} damager - 被打对象
 * @returns {boolean} true(是)/false(否)
 */
function sq_IsHoldable(obj, damager) {}

/**
 * 修改附加效果中的抓取标志。
 * @param {CNLuaAppendage} appendage - 要更新的Lua附加效果
 * @param {boolean} grabbed - 是否已被抓取
 * @returns {void}
 */
function sq_SetAppendageGrabbed(appendage, grabbed) {}

/**
 * 查询附加效果中的抓取标志。
 * @param {CNLuaAppendage} appendage - 要查询的Lua附加效果
 * @returns {boolean}
 */
function sq_IsAppendageGrabbed(appendage) {}

/**
 * 判断对象是否属于某种族类型
 * CATEGORY_TRIBE_HUMAN <- 0
 * CATEGORY_TRIBE_BEAST <- 1
 * @param {CNRDObject} obj - 需要检查种族分类的对象
 * @param {integer} category - 种族类型
 * @returns {boolean} true/false
 */
function sq_IsInCategory(obj, category) {}

/**
 * 设置当前百分比攻击力
 * 比如你基础精通 是141 加成率 10%=24%提升 20%=48%提升 25%=60%提升 就是 201
 * @param {AttackInfo} attackInfo - 攻击信息
 * @param {integer} attackRate - 攻击加成率,25 则是增加25%伤害
 * @returns {void}
 */
function sq_SetCurrentAttackBonusRate(attackInfo, attackRate) {}

/**
 * 设置攻击信息中的固定攻击力。
 * @param {AttackInfo} attackInfo - 要修改的攻击信息
 * @param {integer} power - 新的固定攻击力数值
 * @returns {void}
 */
function sq_SetCurrentAttackPower(attackInfo, power) {}

/**
 * 设置攻击是否计入武器伤害。
 * @param {AttackInfo} attackInfo - 要修改的攻击信息
 * @param {boolean} enabled - 是否计入武器伤害
 * @returns {void}
 */
function sq_SetAddWeaponDamage(attackInfo, enabled) {}

/**
 * 获取当前攻击百分比。
 * @param {IRDCollisionObject} obj - 提供当前攻击倍率的碰撞对象
 * @returns {integer} 当前攻击百分比
 */
function sq_GetCurrentAttackBonusRate(obj) {}

/**
 * 获取当前攻击数据(即Atk文件数据)。
 * @param {IRDCollisionObject} obj - 正在执行攻击的碰撞对象
 * @returns {AttackInfo} 没有对应对象时返回 null。
 */
function sq_GetCurrentAttackInfo(obj) {}

/**
 * 按自定义攻击序号取得碰撞对象的攻击信息。
 * @param {IRDCollisionObject} obj - 要读取攻击信息的碰撞对象
 * @param {integer} index - 自定义攻击信息索引
 * @returns {AttackInfo} 没有对应对象时返回 null。
 */
function sq_GetCustomAttackInfo(obj, index) {}

/**
 * 从自定义索引处设置Ani动画。
 * @param {IRDCollisionObject} obj - 需要更换动画的碰撞对象
 * @param {integer} aniCustomIndex - `*.chr` 中的[etc motion] 下的路径索引
 * @returns {void}
 */
function setCurrentAnimationFromCutomIndex(obj, aniCustomIndex) {}

/**
 * 设置当前攻击数据。
 * @param {IRDCollisionObject} obj - 目标对象
 * @param {AttackInfo} attackInfo - 攻击信息
 * @returns {void}
 */
function sq_SetCurrentAttackInfo(obj, attackInfo) {}

/**
 * 从自定义索引处设置攻击数据(即Atk文件数据)。
 * @param {IRDCollisionObject} obj - 需要切换攻击信息的碰撞对象
 * @param {integer} customIndex - 自定义索引
 * @returns {void}
 */
function sq_SetCurrentAttackInfoFromCustomIndex(obj, customIndex) {}

/**
 * 改变攻击类型为相反的属性(即物攻改魔攻)。
 * @param {AttackInfo} attackInfo - 攻击信息
 * @returns {void}
 */
function sq_ChangeAttackTypeToOpposite(attackInfo) {}

/**
 * 获取攻击类型。
 * @param {AttackInfo} attackInfo - Atk数据文件
 * @returns {integer} 0(物攻)/1(魔攻)/2(固伤)
 */
function sq_GetAttackType(attackInfo) {}

/**
 * 按技能数据计算攻击力。
 * @param {CNRDSkill} skill - 用于计算的技能实例
 * @param {integer} dataIndex - 攻击力数据索引
 * @param {integer} adjustment - 数值修正项，传-65535时跳过修正，否则将计算值乘以100再除以max(1,100+此值)
 * @returns {integer} 计算后的整数攻击力，技能为空时返回-1
 */
function sq_GetPower(skill, dataIndex, adjustment) {}

/**
 * 获取百分比攻击力。
 * @param {CNRDSkill} skill - 技能对象
 * @param {integer} skillLeveDataIndex - 技能动态数据号位，0号开始计算
 * @param {float} damageRate - 技能伤害计算倍率，1.0时为基准值
 * @returns {integer} 百分比攻击力
 */
function sq_GetAttackBonusRate(skill, skillLeveDataIndex, damageRate) {}

/**
 * 按技能编号获取到技能。
 * @param {IRDCharacter} obj - 技能所属的角色
 * @param {integer} skillIndex - 技能编号(int)
 * @returns {CNRDSkill} 技能对象。没有对应对象时返回 null。
 */
function sq_GetSkill(obj, skillIndex) {}

/**
 * 设置当前攻击的击退力。
 * @param {AttackInfo} attackInfo - Atk数据文件
 * @param {integer} backForce - 击退力
 * @returns {void}
 */
function sq_SetCurrentAttacknBackForce(attackInfo, backForce) {}

/**
 * 设置当前攻击的浮空力。
 * @param {AttackInfo} attackInfo - Atk数据文件
 * @param {integer} upForce - 浮空力
 * @returns {void}
 */
function sq_SetCurrentAttacknUpForce(attackInfo, upForce) {}

/**
 * 设置当前攻击信息中的攻击方向。
 * @param {AttackInfo} attackInfo - 要修改的攻击信息
 * @param {integer} direction - 攻击方向
 * @returns {void}
 */
function sq_SetCurrentAttackDirection(attackInfo, direction) {}

/**
 * 设置当前攻击敌人受击反馈动作
 * 0/受击无反馈
 * 1/僵直
 * 2/倒下
 * 3/除人形护甲外僵直
 * @param {AttackInfo} attackInfo - Atk数据文件(要先获取到该次攻击的Attackinfo)
 * @param {integer} damageAct - 反馈模式(int)
 * @returns {void}
 */
function sq_SetCurrentAttackeDamageAct(attackInfo, damageAct) {}

/**
 * 设置攻击命中后敌人强制僵直时间。
 * @param {AttackInfo} attackInfo - Atk数据文件
 * @param {integer} stunTime - 僵直时间/毫秒
 * @returns {void}
 */
function sq_SetCurrentAttackeHitStunTime(attackInfo, stunTime) {}

/**
 * 获取二进制数据缓冲区已经读取的长度。
 * @returns {integer}
 */
function sq_BinaryGetReadSize() {}

/**
 * 从二进制数据缓冲区的当前读取位置取得一个 16 位整数。
 * @returns {integer} 本次读取的16 位整数
 */
function sq_BinaryGetWord() {}

/**
 * 从二进制数据缓冲区的当前读取位置取得一个 32 位整数。
 * @returns {integer} 本次读取的32 位整数
 */
function sq_BinaryGetDWord() {}

/**
 * 从二进制数据缓冲区的当前读取位置取得一个单字节整数。
 * @returns {integer} 本次读取的单字节整数
 */
function sq_BinaryGetByte() {}

/**
 * 从二进制数据缓冲区的当前读取位置取得一个单精度浮点数。
 * @returns {float} 本次读取的单精度浮点数
 */
function sq_BinaryGetFloat() {}

/**
 * 设置完成击打(可以使得一个对象在并未对一个目标进行攻击时，就判定自身已打击过该对象
 * 如果对一个不能重置攻击框的目标使用，会导致该对象无法打击被传入的敌人)
 * @param {IRDCollisionObject} obj - 目标对象
 * @param {IRDCollisionObject} damager - 敌人对象
 * @returns {void}
 */
function sq_AddHitObject(obj, damager) {}

/**
 * 按分组编号和唯一标识查找场景对象。
 * @param {CNRDObject} obj - 提供查找范围的场景对象
 * @param {integer} group - 要查找的对象组编号
 * @param {integer} uniqueId - 目标在该组内的唯一标识
 * @returns {CNRDObject} 没有对应对象时返回 null。
 */
function sq_GetObject(obj, group, uniqueId) {}

/**
 * 按 UID 查找场景对象。
 * @param {CNRDObject} object - 提供查找环境的对象
 * @param {integer} uid - 待查对象的唯一标识
 * @returns {CNRDObject} 没有对应对象时返回 null。
 */
function sq_GetObjectFromUID(object, uid) {}

/**
 * 基础类对象转为Flash屏幕对象。
 * @param {CNRDObject} obj - 基础类对象
 * @returns {CNFlashScreen} Flash屏幕对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToFlashScreen(obj) {}

/**
 * 将基础类对象转换到碰撞类对象。
 * @param {CNRDObject} obj - 基础类对象
 * @returns {IRDCollisionObject} 碰撞类对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToCollisionObject(obj) {}

/**
 * 将基础类对象转换到活动类对象。
 * @param {CNRDObject} obj - 目标对象
 * @returns {IRDActiveObject} 活动对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToActiveObject(obj) {}

/**
 * 将基础类对象转换到角色类对象。
 * @param {CNRDObject} obj - 基础类对象
 * @returns {IRDCharacter} 角色类对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToCharacter(obj) {}

/**
 * 将基础类对象转换到SQR角色类对象。
 * @param {CNRDObject} obj - 基础类对象
 * @returns {IRDSQRCharacter} SQR角色类对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToSQRCharacter(obj) {}

/**
 * 按目标高度设置垂直速度。
 * @param {CNRDObject} object - 要改变垂直速度的对象
 * @param {integer} height - 目标高度
 * @returns {void}
 */
function sq_SetZVelocityByHeight(object, height) {}

/**
 * 获取被动对象默认的攻击信息。
 * @param {CNRDPassiveObject} object - 提供攻击信息的被动对象
 * @returns {AttackInfo} 没有对应对象时返回 null。
 */
function sq_GetDefaultAttackInfo(object) {}

/**
 * 获取对象组
 * OBJECTTYPE_ACTIVE <- 17 // 活动的对象
 * OBJECTTYPE_CHARACTER <- 273 // 角色或apc
 * OBJECTTYPE_MONSTER <- 529 // 怪物
 * @param {CNRDObject} obj - 目标对象
 * @returns {integer} 对象组
 */
function sq_GetGroup(obj) {}

/**
 * 获取对象该局游戏内的唯一编号。
 * @param {CNRDObject} obj - 目标对象
 * @returns {integer} 唯一编号
 */
function sq_GetUniqueId(obj) {}

/**
 * 创建一个Ani对象,该函数需要搭配其他函数才能完整的生成出一个ani图形对象，具体操作请自行搜索官方nut实例。
 * @param {string} name - 组名，一般为空(" ")
 * @param {string($file)} aniRoute - Ani文件在PVF内的全路径 如："Character/Priest/animation/Back.ani"
 * @returns {CNRDAnimation} animation对象。没有对应对象时返回 null。
 */
function sq_CreateAnimation(name, aniRoute) {}

/**
 * 用动画创建池对象。
 * @param {CNRDAnimation} animation - 要播放的动画
 * @param {boolean} autoDestroy - 动画结束后是否自动销毁对象
 * @returns {CNRDPooledObject} 创建的池对象。没有对应对象时返回 null。
 */
function sq_CreatePooledObject(animation, autoDestroy) {}

/**
 * 在指定绘制层上创建仅用于显示动画的对象。
 * @param {CNRDObject} obj - 提供场景的对象
 * @param {string($file)} path - 动画文件在PVF中的路径
 * @param {integer} drawLayer - 对象所在的绘制层
 * @param {boolean} autoDestroy - 动画结束后是否自动销毁对象
 * @returns {CNRDObject} 创建的绘制对象。没有对应对象时返回 null。
 */
function sq_CreateDrawOnlyObject(obj, path, drawLayer, autoDestroy) {}

/**
 * 将子对象加入场景。父对象与子对象位于同一绘制层时，可指定两者在绘制列表中的先后顺序。
 * @param {CNRDObject} parent - 提供对象管理器和插入位置的父对象
 * @param {CNRDObject} child - 要加入场景的子对象
 * @param {integer} childType - 子对象类型编号
 * @param {boolean} beforeParent - 为真时插到父对象之前，否则插到其后，找不到父对象时追加到层末尾
 * @returns {void}
 */
function sq_AddObject(parent, child, childType, beforeParent) {}

/**
 * 判断对象是否为一个实际的活物。
 * @param {CNRDObject} obj - 判断者
 * @param {CNRDObject} enemyobj - 被判断者
 * @returns {boolean} true(是活物 如：怪物、apc等)/false(如草、木、建筑木桶等)
 */
function sq_IsExistObject(obj, enemyobj) {}

/**
 * 设置全局震动。
 * @param {CNRDObject} obj - 提供震屏效果位置的对象
 * @param {integer} Power - 震动的幅度
 * @param {integer} time - 震动的时间
 * @returns {void}
 */
function sq_SetShake(obj, Power, time) {}

/**
 * 设置一个只有自己能看到的震动。
 * @param {CNRDObject} obj - 使用对象
 * @param {integer} shakeRate - 震动幅度
 * @param {integer} shakeTime - 震动持续时间/毫秒
 * @returns {void}
 */
function sq_SetMyShake(obj, shakeRate, shakeTime) {}

/**
 * 尝试移动到目标点。高度无效或附近找不到可移动点时，改用备用坐标。
 * @param {CNRDObject} obj - 要移动的对象
 * @param {integer} targetX - 目标横坐标
 * @param {integer} targetY - 目标纵坐标
 * @param {integer} targetZ - 目标高度
 * @param {integer} fallbackX - 备用横坐标
 * @param {integer} fallbackY - 备用纵坐标
 * @param {integer} fallbackZ - 备用高度
 * @param {integer} range - 在目标点附近查找的最大偏移
 * @param {integer} searchMode - 搜索顺序，-1逐圈搜索，0先沿X轴扫描，1先沿Y轴扫描
 * @param {integer} step - 每次扩大搜索范围的步长，需大于零
 * @returns {void}
 */
function sq_MoveToNearMovablePos(obj, targetX, targetY, targetZ, fallbackX, fallbackY, fallbackZ, range, searchMode, step) {}

/**
 * 移动到最近可以移动的位置。
 * @param {CNRDObject} obj - 使用对象
 * @param {integer} Range - 条件生效范围
 * @returns {void}
 */
function sq_SimpleMoveToNearMovablePos(obj, Range) {}

/**
 * 判断是否在pvp模式。
 * @returns {boolean} true(在pvp模式)/false(不在pvp模式)
 */
function sq_isPVPMode() {}

/**
 * 检查是否已经发送超时数据包。
 * @returns {boolean}
 */
function sq_isSendTimeOutPacket() {}

/**
 * 设置闪屏。
 * @param {CNRDObject} obj - 使用对象
 * @param {integer} startTime - 开始出现时的时间/毫秒
 * @param {integer} existTime - 持续存在的时间/毫秒
 * @param {integer} endTime - 消失的时间/毫秒
 * @param {integer} visibility - 闪屏可见度(0-255)
 * @param {integer} rgba - 闪屏的颜色(sq_RGB(255, 255, 255))
 * @param {integer} graphicEffect - 图像的显示模式
 * @param {integer} drawLayer - 图像的绘制图层
 * @returns {CNFlashScreen} CNFlashScreen。没有对应对象时返回 null。
 */
function sq_flashScreen(obj, startTime, existTime, endTime, visibility, rgba, graphicEffect, drawLayer) {}

/**
 * 添加闪屏对象(先获得一个闪屏对象，然后再次发动另外的闪屏参数)。
 * @param {CNFlashScreen} flashScreenObj - 闪屏对象
 * @param {integer} startTime - 开始出现时的时间/毫秒
 * @param {integer} stayTime - 持续存在的时间/毫秒
 * @param {integer} endTime - 消失的时间/毫秒
 * @param {integer} alpha - 闪屏透明度(0-255)
 * @param {integer} RGB - 闪屏的颜色(sq_RGB(255, 255, 255))
 * @param {integer} graphicEffect - 图像的显示模式
 * @param {integer} drawLayer - 图像的绘制图层
 * @returns {void}
 */
function sq_addFlashScreen(flashScreenObj, startTime, stayTime, endTime, alpha, RGB, graphicEffect, drawLayer) {}

/**
 * 吸附到我周边(该函数要配合setAppendage使用，不然无法销毁)。
 * @param {CNRDObject} obj - 发起者
 * @param {integer} capture - 吸附范围
 * @param {integer} toMeDis - 吸附完成时与发起者的距离
 * @param {integer} attractPower - 吸附力
 * @returns {CNAttractionForceAura} 没有对应对象时返回 null。
 */
function sq_AttractToMe(obj, capture, toMeDis, attractPower) {}

/**
 * 将目标吸引到来源附近的指定位置。来源转向时结束吸引。两轴同时移动时，各轴速度按设定值的80%计算。
 * @param {CNRDObject} source - 吸引点的参照对象
 * @param {CNRDObject} target - 受吸引的活动对象
 * @param {boolean} followDirection - 保留的朝向标志，脚本接口无论传true还是false都按来源朝向计算横向偏移
 * @param {integer} offsetX - 相对来源的横向偏移，朝左时取反
 * @param {integer} offsetY - 相对来源的纵向偏移
 * @param {float} speedX - 沿X轴的速度，每秒移动的坐标单位数
 * @param {float} speedY - 沿Y轴的速度，每秒移动的坐标单位数
 * @param {boolean} showDust - 是否每隔200毫秒检查目标高度，在地面上时按目标的扬尘类型生成粒子
 * @returns {IRDAppendage} 控制吸引过程的附加效果。没有对应对象时返回 null。
 */
function sq_AtrractionForce(source, target, followDirection, offsetX, offsetY, speedX, speedY, showDust) {}

/**
 * 通过附加效果让目标向参考对象的相对位置移动。
 * @param {CNRDObject} target - 被移动的对象
 * @param {CNRDObject} source - 移动效果来源
 * @param {CNRDObject} anchor - 目的位置的参考对象
 * @param {integer} x - 横向偏移
 * @param {integer} y - 纵向偏移
 * @param {integer} z - 高度偏移
 * @param {integer} duration - 移动持续时间
 * @param {boolean} force - 强制移动开关
 * @param {IRDAppendage} appendage - 关联的主附加效果
 * @returns {void}
 */
function sq_MoveToAppendageForce(target, source, anchor, x, y, z, duration, force, appendage) {}

/**
 * 通过附加效果让目标向参考对象的相对位置移动。
 * @param {CNRDObject} target - 被移动的对象
 * @param {CNRDObject} source - 移动效果来源
 * @param {CNRDObject} anchor - 目的位置的参考对象
 * @param {integer} x - 横向偏移
 * @param {integer} y - 纵向偏移
 * @param {integer} z - 高度偏移
 * @param {integer} duration - 移动持续时间
 * @param {boolean} force - 强制移动开关
 * @param {IRDAppendage} appendage - 关联的主附加效果
 * @returns {void}
 */
function sq_MoveToAppendage(target, source, anchor, x, y, z, duration, force, appendage) {}

/**
 * 通过附加效果让目标加速或减速移向相对位置。
 * @param {CNRDObject} target - 被移动的对象
 * @param {CNRDObject} source - 移动效果来源
 * @param {CNRDObject} anchor - 目的位置的参考对象
 * @param {integer} x - 横向偏移
 * @param {integer} y - 纵向偏移
 * @param {integer} z - 高度偏移
 * @param {integer} duration - 移动持续时间
 * @param {boolean} force - 移动方式开关
 * @param {IRDAppendage} appendage - 关联的主附加效果
 * @param {boolean} acceleration - 加减速方式开关
 * @returns {void}
 */
function sq_AccelMoveToAppendageForce(target, source, anchor, x, y, z, duration, force, appendage, acceleration) {}

/**
 * 通过附加效果让目标加速或减速移向相对位置。
 * @param {CNRDObject} target - 被移动的对象
 * @param {CNRDObject} source - 移动效果来源
 * @param {CNRDObject} anchor - 目的位置的参考对象
 * @param {integer} x - 横向偏移
 * @param {integer} y - 纵向偏移
 * @param {integer} z - 高度偏移
 * @param {integer} duration - 移动持续时间
 * @param {boolean} force - 移动方式开关
 * @param {IRDAppendage} appendage - 关联的主附加效果
 * @param {boolean} acceleration - 加减速方式开关
 * @returns {void}
 */
function sq_AccelMoveToAppendage(target, source, anchor, x, y, z, duration, force, appendage, acceleration) {}

/**
 * 对目标施加控制，可将死亡推迟到附加效果解除时。解除控制时根据目标状态和可用动作选择受击、倒地或恢复站立。
 * @param {CNRDObject} target - 受控的活动对象
 * @param {CNRDObject} source - 施加控制的碰撞对象
 * @param {boolean} hold - 是否让目标进入并保持被控制状态（状态9）
 * @param {boolean} delayDie - 是否在致死时将HP维持在1，解除时再置为0
 * @param {boolean} forceHitReaction - 解除控制时是否允许地面目标也进入受击或倒地分支，关闭时仍可处理空中受击
 * @param {integer} knockback - 解除控制时的横向击退力度，负值反转方向
 * @param {integer} launch - 解除控制时的垂直击飞力度，地面目标受击时传非正值走落地受击分支
 * @param {integer} direction - 控制期间目标的朝向，4表示保留原朝向
 * @param {IRDAppendage} appendage - 与本次控制关联的附加效果，可传null
 * @returns {void}
 */
function sq_HoldAndDelayDie(target, source, hold, delayDie, forceHitReaction, knockback, launch, direction, appendage) {}

/**
 * 设置全屏-屏幕动画效果。
 * @param {CNRDObject} obj - 关联全屏效果的对象
 * @param {string($file)} aniRoute - Ani文件在PVF内的全路径
 * @returns {void}
 */
function sq_setFullScreenEffect(obj, aniRoute) {}

/**
 * 根据动画和攻击信息文件创建攻击对象。
 * @param {CNRDObject} obj - 发起攻击的对象
 * @param {string($file)} animationPath - 动画文件在PVF中的路径
 * @param {string($file)} attackPath - 攻击信息文件在PVF中的路径
 * @param {boolean} percentage - 是否使用百分比攻击力
 * @param {integer} power - 攻击力数值
 * @param {integer} sizeRate - 攻击范围倍率
 * @param {integer} x - 创建点横坐标
 * @param {integer} y - 创建点纵坐标
 * @param {integer} z - 创建点高度
 * @returns {void}
 */
function sq_createAttackObjectWithPath(obj, animationPath, attackPath, percentage, power, sizeRate, x, y, z) {}

/**
 * 获取新的攻击信息数据(它只是一个数据的合集，需要外加许多参数进去)。
 * @returns {AttackInfoPacket} 攻击信息数据包。没有对应对象时返回 null。
 */
function sq_getNewAttackInfoPacket() {}

/**
 * 在指定位置创建属性攻击。
 * @param {CNRDObject} obj - 产生攻击的对象
 * @param {integer} elementalType - 元素属性编号
 * @param {integer} x - 横坐标
 * @param {integer} y - 纵坐标
 * @param {integer} z - 高度
 * @param {AttackInfoPacket} newAttackInfo - 用于创建攻击的攻击信息数据包
 * @returns {void}
 */
function sq_createCommonElementalAttack(obj, elementalType, x, y, z, newAttackInfo) {}

/**
 * 发送一个带有攻击信息的附加伤害(白字)。
 * @param {CNRDObject} obj - 目标对象
 * @param {CNRDObject} damager - 受攻击对象
 * @param {AttackInfoPacket} newAttackInfo - 攻击信息
 * @returns {void}
 */
function sq_SendHitObjectPacketByAttackInfo(obj, damager, newAttackInfo) {}

/**
 * 判断是否按下了指定按键。
 * @param {IRDCharacter} obj - 主体对象
 * @param {integer} keynum - 按键编号
 * @returns {boolean} true(按下)/false(未按下)
 */
function sq_IsEnterCommand(obj, keynum) {}

/**
 * 检查角色的映射按键是否按下。角色强制输入命中时直接返回真。
 * @param {IRDCharacter} character - 受检查的角色
 * @param {integer} key - 角色按键映射表中的编号，取值0至10
 * @param {boolean} pressedOnly - true只检测刚按下的瞬间，false在持续按住时也返回真
 * @returns {boolean} 按键是否满足检测条件
 */
function sq_IsDownKey(character, key, pressedOnly) {}

/**
 * 设置指定角色按键是否可用。
 * @param {IRDCharacter} character - 接受输入的角色
 * @param {integer} key - 角色按键编号
 * @param {boolean} enabled - 是否允许使用该按键
 * @returns {void}
 */
function sq_SetKeyxEnable(character, key, enabled) {}

/**
 * 检测键值是否打开。
 * @param {IRDCharacter} obj - 主体对象
 * @param {integer} keynum - 按键编号
 * @returns {boolean} 是否打开
 */
function sq_GetKeyxEnable(obj, keynum) {}

/**
 * 判断对象是否为组合体。
 * @param {CNRDObject} obj - 目标对象
 * @returns {boolean} true(是组合体)/false(不是组合体)
 */
function sq_IsFixture(obj) {}

/**
 * 获取本机角色。
 * @returns {IRDCharacter} 没有对应对象时返回 null。
 */
function sq_getMyCharacter() {}

/**
 * 获取人物的转职职业。
 * @param {IRDCharacter} obj - 目标对象
 * @returns {integer} 职业编号
 */
function sq_getGrowType(obj) {}

/**
 * 获取人物职业(鬼剑士，魔法师等等)。
 * @param {IRDCharacter} obj - 目标对象
 * @returns {integer} 返回对应职业的常量编号
 */
function sq_getJob(obj) {}

/**
 * 在指定位置绘制动画当前帧。
 * @param {CNRDAnimation} animation - 要绘制的动画
 * @param {integer} x - 绘制横坐标
 * @param {integer} y - 绘制纵坐标
 * @param {boolean} flip - 是否翻转绘制
 * @returns {void}
 */
function sq_drawCurrentFrame(animation, x, y, flip) {}

/**
 * 使用简化效果绘制当前帧，效果开关固定为开启。
 * @param {CNRDAnimation} animation - 要绘制的动画
 * @param {integer} x - 绘制横坐标
 * @param {integer} y - 绘制纵坐标
 * @param {integer} color - 效果颜色
 * @param {integer} alpha - 透明度
 * @returns {void}
 */
function sq_drawCurrentFrameEffect_SIMPLE(animation, x, y, color, alpha) {}

/**
 * 对ani对象进行处理(一般和sq_drawCurrentFrame一起使用)。
 * @param {CNRDAnimation} ani - ani对象
 * @returns {void}
 */
function sq_AnimationProc(ani) {}

/**
 * 读取碰撞对象的能力转换倍率。
 * @param {IRDCollisionObject} object - 能力所属的对象
 * @param {integer} abilityType - 能力类型编号
 * @returns {float}
 */
function sq_GetAbilityConvertRate(object, abilityType) {}

/**
 * 设置绘制裁剪矩形。对左、上边界取零下限，对右、下边界分别取 800、600 上限。
 * @param {integer} left - 矩形左边界
 * @param {integer} top - 矩形上边界
 * @param {integer} right - 矩形右边界
 * @param {integer} bottom - 矩形下边界
 * @returns {void}
 */
function setClip(left, top, right, bottom) {}

/**
 * 结束当前绘制区域的裁剪。
 * @returns {void}
 */
function releaseClip() {}

/**
 * 发送内部消息。
 * @param {integer} MessageNum - exe字符串编号
 * @returns {void}
 */
function sq_AddMessage(MessageNum) {}

/**
 * 取得对象使用的世界计时器。
 * @param {CNRDObject} object - 要查询计时器的场景对象
 * @returns {CNTimer} 世界计时器实例。没有对应对象时返回 null。
 */
function sq_GetObjectWorldTime(object) {}

/**
 * 获取我的buff当前数量。
 * @returns {integer} 当前buff数量
 */
function sq_getMyBuffInfoCount() {}

/**
 * 请求购买技能。
 * @param {integer} skillIndex - 技能编号
 * @param {integer} upOrDown - 0为加 1为减
 * @param {integer} num - 加减的等级数量
 * @returns {void}
 */
function sq_requestBuySkill(skillIndex, upOrDown, num) {}

/**
 * 取得跳跃上升阶段的起始帧。
 * @param {IRDActiveObject} object - 执行跳跃的活动对象
 * @returns {integer}
 */
function sq_GetJumpUpStartFrame(object) {}

/**
 * 取得跳跃下落阶段的起始帧。
 * @param {IRDActiveObject} object - 执行跳跃的活动对象
 * @returns {integer}
 */
function sq_GetJumpDownStartFrame(object) {}

/**
 * 取得跳跃落地阶段的起始帧。
 * @param {IRDActiveObject} object - 执行跳跃的活动对象
 * @returns {integer}
 */
function sq_GetJumpLandStartFrame(object) {}

/**
 * 按轴读取对象的移动速度。
 * @param {CNRDObject} obj - 被查询的场景对象
 * @param {integer} axis - 轴编号，0为X、1为Y、2为Z
 * @returns {float} 对应轴上的速度
 */
function sq_GetVelocity(obj, axis) {}

/**
 * 设置Z轴速度。
 * @param {CNRDObject} obj - 要设置垂直速度的对象
 * @param {integer} speed - 移动速度(int)
 * @param {integer} acceleration - 移动加速度(int)
 * @returns {void}
 */
function sq_SetZVelocity(obj, speed, acceleration) {}

/**
 * 设置角色所有技能指令的可用状态。
 * @param {IRDCharacter} character - 接收指令的角色
 * @param {boolean} enabled - 是否允许输入技能指令
 * @returns {void}
 */
function sq_SetAllCommandEnable(character, enabled) {}

/**
 * 判断当前是否处于调试模式。
 * @returns {boolean} 处于调试模式时为真
 */
function isDebugMode() {}

/**
 * 判断当前角色是否具有 GM 标志。
 * @returns {boolean}
 */
function isGm() {}

/**
 * 触发调试断点。
 * @param {boolean} enabled - 为真时执行断点指令，为假时直接返回
 * @returns {void}
 */
function setBreak(enabled) {}

/**
 * 判断两个对象是否相同。
 * @param {CNRDObject} obj1 - 对象1
 * @param {CNRDObject} obj2 - 对象2
 * @returns {boolean} true(相同)/false(不同)
 */
function isSameObject(obj1, obj2) {}

/**
 * 设置攻击信息中指定槽位的异常状态，并提供两项附加数据。
 * @param {AttackInfo} attackInfo - 待修改的攻击信息
 * @param {integer} slot - 异常状态槽位，取0、1或2
 * @param {integer} status - 异常状态类型编号
 * @param {integer} probability - 触发概率
 * @param {integer} level - 异常状态等级
 * @param {integer} duration - 持续时间
 * @param {integer} extra1 - 该状态的第一项附加数据
 * @param {integer} extra2 - 该状态的第二项附加数据
 * @returns {void}
 */
function sq_SetChangeStatusIntoAttackInfoWithEtc(attackInfo, slot, status, probability, level, duration, extra1, extra2) {}

/**
 * 设置攻击信息中指定槽位的异常状态。
 * 异常状态编号
 * ACTIVESTATUS_SLOW <- 0 減速
 * ACTIVESTATUS_STONE <- 7 石化
 * ACTIVESTATUS_SLEEP <- 8 睡眠
 * ACTIVESTATUS_CURSE <- 4 詛咒
 * ACTIVESTATUS_WEAPON_BREAK <- 10 破武器
 * ACTIVESTATUS_HASTE <- 12 加速
 * ACTIVESTATUS_BLESS <- 13 祝福
 * ACTIVESTATUS_ELEMENT <- 14 元素
 * ACTIVESTATUS_FREEZE <- 1 冰凍
 * ACTIVESTATUS_POISON <- 2 中毒
 * ACTIVESTATUS_STUN <- 3 眩暈
 * ACTIVESTATUS_BLIND <- 5 失明
 * ACTIVESTATUS_LIGHTNING <- 6 感電
 * ACTIVESTATUS_BURN <- 9 灼傷
 * ACTIVESTATUS_BLEEDING <- 11 出血
 * ACTIVESTATUS_CONFUSE <- 15 混亂
 * ACTIVESTATUS_HOLD <- 16 禁錮
 * ACTIVESTATUS_ARMOR_BREAK <- 17 破甲
 * ACTIVESTATUS_MAX <- 18
 * @param {AttackInfo} attackInfo - 待修改的攻击信息
 * @param {integer} slot - 异常状态槽位，取0、1或2
 * @param {integer} status - 异常状态类型编号
 * @param {integer} probability - 触发概率
 * @param {integer} level - 异常状态等级
 * @param {integer} duration - 持续时间
 * @returns {void}
 */
function sq_SetChangeStatusIntoAttackInfo(attackInfo, slot, status, probability, level, duration) {}

/**
 * 设置攻击类型。
 * @param {CNRDObject} obj - 主体对象
 * @param {integer} eType - 0物理/1魔法/2绝对/独立伤害
 * @returns {void}
 */
function sq_setAttackInfoType(obj, eType) {}

/**
 * 获取当前是否已打开[显示转职装扮]。
 * @param {IRDCollisionObject} obj - 主体对象
 * @returns {boolean} true/关闭 false/开启
 */
function sq_GetGrowAvatarViewControl(obj) {}

/**
 * 创建调整能力值的附加效果。
 * @param {integer} changeStatusType - 要调整的能力值类型
 * @param {boolean} percentage - 为真时按百分比调整，为假时直接加减
 * @param {float} value - 调整数值
 * @param {integer} duration - 效果持续时间
 * @returns {CNSimpleChangeStatus} 创建的属性调整效果。没有对应对象时返回 null。
 */
function sq_CreateChangeStatus(changeStatusType, percentage, value, duration) {}

/**
 * 获取对象的屏幕X坐标。
 * @param {CNRDObject} obj - 要换算屏幕横坐标的对象
 * @returns {integer} 屏幕X坐标
 */
function sq_GetScreenXPos(obj) {}

/**
 * 获取对象的屏幕Y坐标。
 * @param {CNRDObject} object - 目标对象
 * @returns {integer} 屏幕Y坐标
 */
function sq_GetScreenYPos(object) {}

/**
 * 判断是否为相同的Ani。
 * @param {CNRDAnimation} A_Ani - A目标Ani文件
 * @param {CNRDAnimation} B_Ani - B目标Ani文件
 * @returns {boolean} true(相同)/false(不同)
 */
function sq_IsSameAni(A_Ani, B_Ani) {}

/**
 * 获取鼠标在屏幕X坐标。
 * @returns {integer} 鼠标在屏幕X轴坐标
 */
function sq_GetMouseXPos() {}

/**
 * 获取鼠标在屏幕Y坐标。
 * @returns {integer} 鼠标在屏幕Y轴坐标
 */
function sq_GetMouseYPos() {}

/**
 * 以指定坐标为锚点绘制文本提示框。
 * @param {integer} x - 锚点横坐标
 * @param {integer} y - 锚点纵坐标
 * @param {integer} color - 文字颜色
 * @param {integer} reserved - 必传的保留整数，绘制时不读取
 * @param {integer} anchor - 提示框锚点，1至3为下沿左中右，4至6为中线左中右，7至9为上沿左中右
 * @param {integer} textId - 要显示的文本编号
 * @param {integer} frameStyle - 边框样式，0和1使用不同图块，其他值不绘制边框
 * @param {integer} wrapWidth - 每行文字的最大像素宽度
 * @param {boolean} clampToScreen - 是否将提示框限制在800×600的界面坐标范围内
 * @returns {void}
 */
function sq_drawToolTip(x, y, color, reserved, anchor, textId, frameStyle, wrapWidth, clampToScreen) {}

/**
 * 判断是否在战斗中。
 * @returns {boolean}
 */
function sq_IsInBattle() {}

/**
 * 从ani动画获取到阴影类型。
 * @returns {integer} 阴影类型
 */
function sq_GetShadowTypeByAnimation() {}

/**
 * 取得计入被动效果的技能攻击倍率。
 * @param {IRDCollisionObject} object - 参与计算的对象
 * @param {integer} skillId - 技能编号
 * @param {integer} state - 技能状态
 * @param {integer} column - 技能数据列号
 * @param {float} rate - 增幅倍率
 * @returns {integer}
 */
function sq_GetBonusRateWithPassive(object, skillId, state, column, rate) {}

/**
 * 按被动修正计算技能攻击力，内部调用角色的 sq_GetPowerWithPassive 所用目标。
 * @param {IRDCollisionObject} object - 参与计算的碰撞对象
 * @param {integer} skillId - 技能编号
 * @param {integer} state - 技能状态
 * @param {integer} column - 等级数据列号
 * @param {integer} dilution - 稀释参数
 * @param {float} rate - 倍率
 * @returns {integer}
 */
function sq_GetPowerWithPassive(object, skillId, state, column, dilution, rate) {}

/**
 * 获取对象的重量。
 * @param {IRDActiveObject} obj - 目标对象
 * @returns {integer} 对象的重量
 */
function sq_GetObjectWeight(obj) {}

/**
 * 读取地下城编号，保留 Duegon 的注册拼写。
 * @param {CNRDDungeon} dungeon - 要查询的地下城
 * @returns {integer}
 */
function sq_GetDuegonIndex(dungeon) {}

/**
 * 获取Map编号。
 * @param {CNRDStage} stage - 全局平台对象
 * @returns {integer} index
 */
function sq_GetMapIndex(stage) {}

/**
 * 获取全局平台对象。
 * @returns {CNRDStage} 没有对应对象时返回 null。
 */
function sq_GetGlobaludpModuleStage() {}

/**
 * 取得关卡关联的地下城。
 * @param {CNRDStage} stage - 所在关卡
 * @returns {CNRDDungeon} 没有对应对象时返回 null。
 */
function sq_GetDungeonByStage(stage) {}

/**
 * 返回地下城的异界判定值。
 * @param {CNRDDungeon} dungeon - 要检查的地下城
 * @returns {integer} 整数形式的判定结果
 */
function sq_IsDimensionDungeon(dungeon) {}

/**
 * 判断是否为绝望之塔。
 * @param {CNRDDungeon} dungeon - 副本对象
 * @returns {boolean} true(是)/false(否)
 */
function sq_IsDespairTower(dungeon) {}

/**
 * 判断是否为远古副本。
 * @param {CNRDDungeon} dungeon - 副本对象
 * @returns {boolean}
 */
function sq_IsAncientDungeon(dungeon) {}

/**
 * 判断指定编号物品是否为回复HP类道具。
 * @param {integer} itemIndex - 物品编号
 * @returns {boolean} 是否为回复HP类道具
 */
function sq_IsItemRecover(itemIndex) {}

/**
 * 向指定对象发送效果消息。
 * @param {CNRDObject} object - 接收消息的对象
 * @param {integer} messageType - 效果消息类型
 * @param {integer} enabled - 启用或取消效果的控制值
 * @param {integer} data - 由具体消息类型解释的附加数据
 * @returns {void}
 */
function sq_SendMessage(object, messageType, enabled, data) {}

/**
 * 延迟投递对象效果消息。
 * @param {CNRDObject} object - 接收消息的对象
 * @param {integer} messageType - 效果消息类型
 * @param {integer} enabled - 启用或取消效果的控制值
 * @param {integer} data - 消息附加数据
 * @param {integer} delay - 投递前等待的时间
 * @returns {void}
 */
function sq_PostDelayedMessage(object, messageType, enabled, data, delay) {}

/**
 * 获取当前模式类型
 * MODULE_TYPE_SELECT_DUNGEON <- 2 副本选择界面
 * MODULE_TYPE_MAIN_GAME <- 3 副本
 * @returns {integer} 当前模式类型
 */
function sq_GetCurrentModuleType() {}

/**
 * 按角度和距离求横向落点。
 * @param {integer} x - 起点横坐标
 * @param {integer} angle - 投影角度
 * @param {integer} distance - 投影距离
 * @param {integer} direction - 横向方向，零为减去投影量，非零为加上
 * @returns {integer}
 */
function sq_GetAngleDistanceXPos(x, angle, distance, direction) {}

/**
 * 判断碰撞对象在可移动位置。
 * @param {IRDCollisionObject} collisionObject - 碰撞类对象
 * @param {integer} posX - 当前的X轴坐标
 * @param {integer} posY - 当前的Y轴坐标
 * @returns {boolean}
 */
function sq_IsMovablePosCollisionObject(collisionObject, posX, posY) {}

/**
 * 获取技能的施放时间(读条)。
 * @param {IRDCharacter} obj - 判断对象
 * @param {integer} skillIndex - 技能编号
 * @param {integer} skillLevel - 技能等级
 * @returns {integer} 施放时间
 */
function sq_GetCastTime(obj, skillIndex, skillLevel) {}

/**
 * 开始绘制技能施放进度条。按速度折算时，显示时长为基础时长乘以 1000 再除以当前动作速度。动作速度为零时显示时长为零。
 * @param {IRDCollisionObject} object - 正在施放的碰撞对象
 * @param {integer} duration - 基础读条时间（毫秒）
 * @param {boolean} scaleBySpeed - true按动作速度折算，false直接使用基础时长
 * @returns {void}
 */
function sq_StartDrawCastGauge(object, duration, scaleBySpeed) {}

/**
 * 结束绘制技能的施放读条。
 * @param {IRDCollisionObject} obj - 施法进度条所属对象
 * @returns {void}
 */
function sq_EndDrawCastGauge(obj) {}

/**
 * 获取当前打击的损伤反馈类型(可能恒定返回-1)。
 * 0/受击无反馈 1/僵直 2/倒地 3/除人类敌人外僵直
 * @param {AttackInfo} attackerInfo - 攻击者的Attackinfo对象
 * @returns {integer} 当前打击的损伤反馈类型
 */
function sq_GetCurrentAttackeDamageAct(attackerInfo) {}

/**
 * 获取打击敌人僵直时间比率。
 * @param {AttackInfo} attackerInfo - 攻击者的Attackinfo对象
 * @returns {float} 僵直时间比率
 */
function sq_GetAttackInfoHitDelayRateDamager(attackerInfo) {}

/**
 * 设置打击敌人僵直时间比率。
 * @param {AttackInfo} attackerInfo - 攻击者的Attackinfo
 * @param {float} rate - 僵直时间比率
 * @returns {void}
 */
function sq_SetAttackInfoHitDelayRateDamager(attackerInfo, rate) {}

/**
 * 设置异常状态调整。
 * @param {IRDActiveObject} obj - 检查异常状态的活动对象
 * @param {integer} activeStatus - 异常状态
 * @param {float} rate - 调整比率
 * @returns {boolean}
 */
function sq_IsSetActiveStatus(obj, activeStatus, rate) {}

/**
 * 对目标进行触发概率判定，通过后请求施加异常状态。
 * @param {CNRDObject} target - 受影响的活动对象
 * @param {CNRDObject} source - 施加异常状态的碰撞对象
 * @param {integer} status - 异常状态类型
 * @param {float} probability - 触发概率
 * @param {integer} level - 异常状态等级
 * @param {boolean} skipControlCheck - true跳过目标控制权检查，false只允许本机控制的目标通过
 * @param {integer} duration - 异常状态持续时间
 * @returns {void}
 */
function sq_sendSetActiveStatusPacket(target, source, status, probability, level, skipControlCheck, duration) {}

/**
 * 设置攻击数据击打目标的强制僵直时间。
 * @param {AttackInfo} attackerInfo - 攻击者的Attackinfo对象
 * @param {integer} stunTime - 僵直时间
 * @returns {void}
 */
function sq_SetAttackInfoForceHitStunTime(attackerInfo, stunTime) {}

/**
 * 获取跟随目标对象。
 * @param {CNRDObject} obj - 需要查询跟随关系的对象
 * @returns {CNRDObject} 没有对应对象时返回 null。
 */
function sq_GetMoveParent(obj) {}

/**
 * 按被动对象编号和子状态查找被动对象。
 * @param {CNRDObject} obj - 负责查找的对象
 * @param {integer} passiveIndex - 要查找的被动对象编号
 * @param {integer} subState - 被动对象的子状态编号
 * @returns {CNRDPassiveObject} 没有对应对象时返回 null。
 */
function sq_GetPassiveObjectByState(obj, passiveIndex, subState) {}

/**
 * 查询判定框的 X 轴中心。
 * @param {BoundingBox} box - 要测量的判定框
 * @returns {integer} 横坐标加宽度的一半后转为整数，空对象返回零
 */
function sq_GetCenterXPos(box) {}

/**
 * 取得判定框的 Z 轴中心。
 * @param {BoundingBox} box - 要测量的判定框
 * @returns {integer} 高度坐标加垂直尺寸的一半后转为整数，空对象返回零
 */
function sq_GetCenterZPos(box) {}

/**
 * 计算两个对象之间的平面距离。
 * @param {CNRDObject} object - 起点对象
 * @param {CNRDObject} target - 终点对象
 * @param {boolean} adjustY - 纵向距离的换算选项
 * @returns {integer}
 */
function sq_GetDistanceObject(object, target, adjustY) {}

/**
 * 将子对象插入场景绘制列表。sq_GetObjectId 将组号左移 16 位，再与组内编号按位或。
 * @param {CNRDObject} managerObject - 提供对象管理器的场景对象
 * @param {CNRDObject} child - 待添加的子对象
 * @param {CNRDObject} reference - 绘制列表中的参照对象，子对象插到它之后
 * @param {integer} group - 对象组号，可由sq_GetGroup读取
 * @param {integer} uniqueId - 组内唯一编号，可由sq_GetUniqueId读取
 * @returns {void}
 */
function sq_AddObjectTarget(managerObject, child, reference, group, uniqueId) {}

/**
 * 解除一个异常状态。
 * @param {IRDCollisionObject} obj - 需要解除异常状态的碰撞对象
 * @param {integer} activeStatus - 异常状态编号
 * @returns {void}
 */
function sq_ReleaseActiveStatus(obj, activeStatus) {}

/**
 * 设置攻击框的大小
 * 非po编号的对象不能用这个函数，会导致攻击框出现随机错误，请使用setAttackBoundingBoxSizeRate
 * @param {CNRDAnimation} currentAni - 获取到的Ani图像文件
 * @param {float} xRate - X轴的大小(1.0为正常数值大小)
 * @param {float} yRate - Y轴的大小(1.0为正常数值大小)
 * @param {float} zRate - Z轴的大小(1.0为正常数值大小)
 * @returns {void}
 */
function sq_SetAttackBoundingBoxSizeRate(currentAni, xRate, yRate, zRate) {}

/**
 * 设置对象本体的叠色或发光效果。
 * @param {CNRDObject} target - 显示效果的对象
 * @param {CNRDObject} source - 产生效果的对象
 * @param {boolean} overlay - 为真时叠色，为假时发光
 * @param {integer} color - 叠色使用的RGB颜色
 * @param {integer} fadeIn - 渐入时长
 * @param {integer} duration - 持续时长
 * @param {integer} fadeOut - 渐出时长
 * @param {integer} alpha - 效果透明度
 * @returns {void}
 */
function sq_SetBodyEffect(target, source, overlay, color, fadeIn, duration, fadeOut, alpha) {}

/**
 * 直接写入对象的绘制层。已入场对象可用 sq_ChangeDrawLayer。
 * @param {CNRDObject} obj - 要设置的对象
 * @param {integer} drawLayer - 绘制层编号
 * @returns {CNRDObject} 传入的对象，空对象返回 null
 */
function sq_SetEnumDrawLayer(obj, drawLayer) {}

/**
 * 按整数角度查表取得余弦。
 * @param {integer} angle - 以度为单位的整数角度
 * @returns {float} 余弦值
 */
function sq_CosTable(angle) {}

/**
 * 按整数角度查表取得正弦。
 * @param {integer} angle - 以度为单位的整数角度，按360度折算
 * @returns {float} 正弦值
 */
function sq_SinTable(angle) {}

/**
 * 查找与给定被动对象拥有同一创建者且编号相符的另一被动对象，跳过自身。
 * @param {CNRDPassiveObject} obj - 提供创建者与场景的被动对象
 * @param {integer} index - 要查找的被动对象编号
 * @returns {CNRDPassiveObject} 首个匹配的被动对象。没有对应对象时返回 null。
 */
function sq_GetPassiveObject(obj, index) {}

/**
 * 获取射击目标。
 * @param {IRDActiveObject} obj - 发射角色本身对象
 * @param {integer} x - 发射位置的X轴坐标
 * @param {integer} y - 发射位置的Y轴坐标
 * @param {integer} z - 发射位置的Z轴坐标
 * @param {integer} horizontalAngle - 横向发射角度
 * @param {integer} verticalAngle - 纵向发射角度
 * @param {integer} horizontalCorrection - 横向校正角度
 * @param {integer} verticalCorrection - 纵向校正角度
 * @param {integer} maxDistance - 与敌人的最大距离
 * @param {integer} xMaxDistance - x轴最大的射程范围
 * @param {integer} xRange - X轴最大的射程范围
 * @param {integer} yRange - 攻击碰撞的Y轴大小
 * @param {integer} zRange - 攻击碰撞的Z轴大小
 * @returns {IRDActiveObject} 没有对应对象时返回 null。
 */
function sq_FindShootingTarget(obj, x, y, z, horizontalAngle, verticalAngle, horizontalCorrection, verticalCorrection, maxDistance, xMaxDistance, xRange, yRange, zRange) {}

/**
 * 计算射击水平方向的角度，并限制其范围。
 * @param {CNRDObject} target - 提供纵坐标的目标
 * @param {integer} y - 起点纵坐标
 * @param {integer} offset - 角度偏移量
 * @param {integer} limit - 允许偏离的最大角度
 * @param {integer} distance - 用于角度计算的水平距离
 * @returns {float}
 */
function sq_GetShootingHorizonAngle(target, y, offset, limit, distance) {}

/**
 * 根据目标高度的三分之二和 Z 坐标计算垂直射击角。
 * @param {CNRDObject} target - 目标对象
 * @param {integer} z - 射击起点高度
 * @param {integer} offset - 垂直角度偏移量
 * @param {integer} limit - 角度的正负限制
 * @param {integer} distance - 用于角度计算的水平距离
 * @param {integer} reserved - 保留整数，调用时仍须传入
 * @returns {float}
 */
function sq_GetShootingVerticalAngle(target, z, offset, limit, distance, reserved) {}

/**
 * 计算Y和X的反正切值。
 * @param {float} Y - Y坐标
 * @param {float} X - X坐标
 * @returns {float} 反正切值
 */
function sq_Atan2(Y, X) {}

/**
 * 求绝对值。
 * @param {integer} number - 要求的数
 * @returns {integer} 返回对应的绝对值
 */
function sq_Abs(number) {}

/**
 * 计算平面上两点的距离。
 * @param {integer} x1 - 起点横坐标
 * @param {integer} y1 - 起点纵坐标
 * @param {integer} x2 - 终点横坐标
 * @param {integer} y2 - 终点纵坐标
 * @param {boolean} adjustY - 纵向距离的换算选项
 * @returns {integer}
 */
function sq_GetDistance(x1, y1, x2, y2, adjustY) {}

/**
 * 从角度值获取余弦的弧度。
 * @param {float} angle - 角度(需要转换成小数)
 * @returns {float} 余弦值
 */
function sq_Cos(angle) {}

/**
 * 从角度值获取正弦的弧度(传入的数据要提前转化为弧度)。
 * @param {float} angle - 角度(需要转换成小数)
 * @returns {float} 正弦值
 */
function sq_Sin(angle) {}

/**
 * 将角度转换为弧度。
 * @param {float} angle - 要转换的角度值
 * @returns {float} 返回对应的弧度值
 */
function sq_ToRadian(angle) {}

/**
 * 将弧度转换为角度。
 * @param {float} radian - 弧度值
 * @returns {float} 对应的角度值
 */
function sq_ToDegree(radian) {}

/**
 * 在动画当前旋转量上叠加角度。
 * @param {CNRDAnimation} animation - 要修改的动画
 * @param {float} angle - 增加的旋转角
 * @returns {void}
 */
function sq_AddfRotateAngle(animation, angle) {}

/**
 * 设置旋转角度。
 * @param {CNRDAnimation} animation - 获取到的Ani
 * @param {float} radian - 弧度值(用sq_ToRadian(Angle)可以将角度转换成弧度)
 * @returns {void}
 */
function sq_SetfRotateAngle(animation, radian) {}

/**
 * 查询动画的旋转角度。
 * @param {CNRDAnimation} animation - 要查询的动画
 * @param {integer} index - 取值所用的索引
 * @returns {float}
 */
function sq_GetAnifRotateAngle(animation, index) {}

/**
 * 读取动画帧表中的帧数，缺少动画或帧表时为零。
 * @param {CNRDAnimation} animation - 要查询的动画
 * @param {integer} reserved - 保留整数，调用时仍须传入
 * @returns {integer}
 */
function sq_GetAniFrameNumber(animation, reserved) {}

/**
 * 通过对象ID获取到对象。
 * @param {CNRDObject} obj - 提供对象查找范围的场景对象
 * @param {integer} objectId - 获取到的对象Id
 * @returns {CNRDObject} 没有对应对象时返回 null。
 */
function sq_GetObjectByObjectId(obj, objectId) {}

/**
 * 获取对象该局的随机编号(ID)。
 * @param {CNRDObject} object - 要获取编号的目标对象
 * @returns {integer} 对象的随机编号
 */
function sq_GetObjectId(object) {}

/**
 * 通过被动对象按场景坐标请求创建另一被动对象。
 * @param {IRDCollisionObject} obj - 用作创建来源的被动对象
 * @param {integer} index - 要创建的被动对象编号
 * @param {integer} level - 被动对象等级
 * @param {integer} x - 场地横坐标
 * @param {integer} y - 场地纵坐标
 * @param {integer} z - 离地高度
 * @returns {integer} 创建接口的整数结果
 */
function sq_SendCreatePassiveObjectPacketFromPassivePos(obj, index, level, x, y, z) {}

/**
 * 按场景坐标请求创建被动对象，朝向取自创建者。
 * @param {IRDCollisionObject} obj - 创建者
 * @param {integer} index - 被动对象编号
 * @param {integer} level - 被动对象等级
 * @param {integer} x - 场地横坐标
 * @param {integer} y - 场地纵坐标
 * @param {integer} z - 离地高度
 * @returns {integer} 创建接口的结果，创建者为空时为 −1
 */
function sq_SendCreatePassiveObjectPacketPos(obj, index, level, x, y, z) {}

/**
 * 发送改变技能效果。
 * @param {IRDCollisionObject} obj - 请求改变技能效果的碰撞对象
 * @param {integer} skillIndex - 技能编号
 * @returns {void}
 */
function sq_SendChangeSkillEffectPacket(obj, skillIndex) {}

/**
 * 将基础对象转换为人物对象。
 * @param {CNRDObject} obj - 要转换的对象
 * @returns {IRDSQRCharacter} 没有对应对象时返回 null。
 */
function sq_ObjectToSQRCharacter(obj) {}

/**
 * 在指定横向区间、纵向范围和高度范围内寻找目标。
 * @param {IRDActiveObject} obj - 发起查找的活动对象
 * @param {integer} startX - 横向查找起点
 * @param {integer} endX - 横向查找终点
 * @param {integer} rangeY - 纵向搜索范围
 * @param {integer} rangeZ - 高度搜索范围
 * @returns {IRDActiveObject} 匹配的活动对象。没有对应对象时返回 null。
 */
function sq_FindTarget(obj, startX, endX, rangeY, rangeZ) {}

/**
 * 检查对象在地图范围。
 * @param {IRDActiveObject} obj - 需要判断所在区域的活动对象
 * @param {CNRDObject} object - 检查目标对象
 * @param {integer} startXPos - 开始计算的X范围
 * @param {integer} endXPos - 结束计算的X范围
 * @param {integer} upDownYPos - Y轴的范围
 * @returns {boolean} 是否在范围内
 */
function sq_IsinMapArea(obj, object, startXPos, endXPos, upDownYPos) {}

/**
 * 发送内部消息:AB两个信息会被拼凑到一块。
 * @param {integer} messagePartA - 含有缺省值的内部信息(字符串id)
 * @param {integer} messagePartB - exe内部设定好的提示消息(字符串id)
 * @returns {void}
 */
function sq_AddMessagePrintf(messagePartA, messagePartB) {}

/**
 * 按角色的技能槽位启动冷却。
 * @param {IRDCharacter} character - 技能所属角色
 * @param {integer} slot - 传给技能管理器的槽号
 * @param {IntVector} data - 启动冷却时传递的整数向量
 * @returns {void}
 */
function sq_SetStartCoolTime(character, slot, data) {}

/**
 * 判断是否在塔类地下城副本。
 * @returns {boolean} true(在)/false(不在)
 */
function sq_IsTowerDungeon() {}

/**
 * 判断是否按下热键解除鼠标锁定(缔造者角色下按下Alt可解除鼠标的攻击调用)。
 * @returns {boolean} true(启用)/false(取消)
 */
function sq_IsDownHotKeyCreatorCursor() {}

/**
 * 附加一个攻击框。
 * @param {CNRDAnimation} animation - 获取到的Ani
 * @param {integer} xPos - 攻击框的X坐标
 * @param {integer} yPos - 攻击框的Y坐标
 * @param {integer} zPos - 攻击框的Z坐标
 * @param {integer} xSize - 攻击框的X大小
 * @param {integer} ySize - 攻击框的Y大小
 * @param {integer} zSize - 攻击框的Z大小
 * @returns {void}
 */
function sq_AddAttackBox(animation, xPos, yPos, zPos, xSize, ySize, zSize) {}

/**
 * 清除攻击框。
 * @param {CNRDAnimation} animation - 获取到的Ani
 * @returns {void}
 */
function sq_ClearAttackBox(animation) {}

/**
 * 设置扩展技能栏是否显示。
 * @param {boolean} visible - 是否显示扩展技能栏
 * @returns {void}
 */
function sq_SetExSkillSlotVisible(visible) {}

/**
 * 设置基础技能槽的坐标。
 * @param {integer} num - 技能的第几个
 * @param {integer} skillIconX - 技能X坐标
 * @param {integer} skillIconY - 技能Y坐标
 * @returns {void}
 */
function sq_SetSkillSlotPos(num, skillIconX, skillIconY) {}

/**
 * 设置指定技能槽是否显示。
 * @param {integer} slot - 技能槽编号
 * @param {boolean} visible - 是否显示该槽位
 * @returns {void}
 */
function sq_SetSkillSlotVisible(slot, visible) {}

/**
 * 设置指定技能槽是否可用。
 * @param {integer} slot - 技能槽编号
 * @param {boolean} enabled - 是否启用该槽位
 * @returns {void}
 */
function sq_SetSkillSlotEnable(slot, enabled) {}

/**
 * 按帧号绘制动画，子动画也使用指定的帧号。
 * @param {CNRDAnimation} animation - 要绘制的动画
 * @param {integer} x - 绘制横坐标
 * @param {integer} y - 绘制纵坐标
 * @param {boolean} flip - 是否水平翻转裁剪范围，默认绘制路径不据此翻转帧图像
 * @param {integer} frameIndex - 要绘制的帧号
 * @param {boolean} reserved - 必传的绘制标志，此接口使用默认绘制路径，不读取该值
 * @param {float} scale - 主帧沿用自身的横纵倍率，附加效果层可用此值指定统一倍率，传-1沿用帧倍率
 * @returns {void}
 */
function sq_DrawSpecificFrame(animation, x, y, flip, frameIndex, reserved, scale) {}

/**
 * 使用简化效果绘制动画的指定帧。
 * @param {CNRDAnimation} animation - 要绘制的动画
 * @param {integer} x - 绘制横坐标
 * @param {integer} y - 绘制纵坐标
 * @param {integer} frameIndex - 要绘制的帧号
 * @param {integer} color - 效果颜色
 * @param {integer} alpha - 透明度
 * @param {boolean} tint - 是否启用染色效果
 * @returns {void}
 */
function sq_DrawSpecificFrameEffect_SIMPLE(animation, x, y, frameIndex, color, alpha, tint) {}

/**
 * 使用简化效果绘制动画当前帧，可切换染色效果。
 * @param {CNRDAnimation} animation - 要绘制的动画
 * @param {integer} x - 绘制横坐标
 * @param {integer} y - 绘制纵坐标
 * @param {integer} color - 效果颜色
 * @param {integer} alpha - 透明度
 * @param {boolean} tint - 是否启用染色效果
 * @returns {void}
 */
function sq_DrawCurrentFrameEffect_SIMPLE(animation, x, y, color, alpha, tint) {}

/**
 * 在屏幕上绘制技能图标。
 * @param {CNRDSkill} skill - 技能对象
 * @param {integer} XPos - X坐标
 * @param {integer} YPos - Y坐标
 * @param {integer} alpha - 透明度
 * @returns {void}
 */
function sq_DrawSkillIcon(skill, XPos, YPos, alpha) {}

/**
 * 开始对二进制写入参数。
 * @returns {void}
 */
function sq_BinaryParameterStartWrite() {}

/**
 * 向二进制参数缓冲区写入一个布尔值。
 * @param {boolean} value - 本次写入的布尔值
 * @returns {void}
 */
function sq_BinaryParameterWriteBool(value) {}

/**
 * 向二进制参数缓冲区写入一个单精度浮点数。
 * @param {float} value - 本次写入的单精度浮点数
 * @returns {void}
 */
function sq_BinaryParameterWriteFloat(value) {}

/**
 * 向二进制参数缓冲区写入一个 16 位整数。
 * @param {integer} value - 本次写入的16位整数
 * @returns {void}
 */
function sq_BinaryParameterWriteWord(value) {}

/**
 * 向二进制参数缓冲区写入一个单字节整数。
 * @param {integer} value - 本次写入的单字节整数
 * @returns {void}
 */
function sq_BinaryParameterWriteByte(value) {}

/**
 * 向二进制参数缓冲区写入一个 32 位整数。
 * @param {integer} value - 本次写入的32位整数
 * @returns {void}
 */
function sq_BinaryParameterWriteDword(value) {}

/**
 * 获取目标阶级,这里的阶级指的是对方是否为小怪/精英/将领/领主
 * 怪物对象的情况下需要转换 local Grade = sq_GetGrade(sq_GetCNRDObjectToActiveObject(damager))
 * @param {IRDActiveObject} damager - 目标对象
 * @returns {integer} 目标阶级
 */
function sq_GetGrade(damager) {}

/**
 * 判断是否为将领(绿名怪)。
 * @param {IRDActiveObject} activeObj - 目标对象
 * @returns {boolean} true(是)/false(否)
 */
function sq_IsNamed(activeObj) {}

/**
 * 判断是否为领主。
 * @param {IRDActiveObject} activeObj - 目标对象
 * @returns {boolean} 是否为领主
 */
function sq_IsBoss(activeObj) {}

/**
 * 判断是否为深渊领主。
 * @param {IRDActiveObject} activeObj - 目标对象
 * @returns {boolean} true(是)/false(否)
 */
function sq_IsHellMonster(activeObj) {}

/**
 * 判断是否为APC。
 * @param {CNRDObject} activeObj - 目标对象
 * @returns {boolean} true(是APC)/false(不是APC)
 */
function sq_IsAiCharacter(activeObj) {}

/**
 * 获取攻击矩形。
 * @param {CNRDAnimation} ani - 获取到的Ani文件
 * @returns {BoundingBox} 返回的攻击矩形
 */
function sq_GetAttackBoundRect(ani) {}

/**
 * 获取攻击X轴的大小。
 * @param {BoundingBox} boundBox - 从(sq_GetAttackBoundRect)获取到的Ani数据
 * @returns {float}
 */
function sq_GetBoundingBoxXSize(boundBox) {}

/**
 * 检查对象的暂停类型是否为世界暂停。
 * @param {CNRDObject} obj - 被检查的场景对象
 * @returns {integer} 暂停类型等于 3 时为 1，其余情况为 0
 */
function sq_IsPauseTypeWorld(obj) {}

/**
 * 获取二进制参数缓冲区已经读取的长度。
 * @returns {integer}
 */
function sq_BinaryParameterGetReadSize() {}

/**
 * 从二进制参数缓冲区的当前读取位置取得一个 16 位整数。
 * @returns {integer} 本次读取的16 位整数
 */
function sq_BinaryParameterGetWord() {}

/**
 * 从二进制参数缓冲区的当前读取位置取得一个 32 位整数。
 * @returns {integer} 本次读取的32 位整数
 */
function sq_BinaryParameterGetDWord() {}

/**
 * 从二进制参数缓冲区的当前读取位置取得一个单字节整数。
 * @returns {integer} 本次读取的单字节整数
 */
function sq_BinaryParameterGetByte() {}

/**
 * 从二进制参数缓冲区的当前读取位置取得一个单精度浮点数。
 * @returns {float} 本次读取的单精度浮点数
 */
function sq_BinaryParameterGetFloat() {}

/**
 * 判断是否显示鼠标光标。
 * @returns {boolean} 是否显示鼠标
 */
function sq_IsVisibleCursor() {}

/**
 * 设置鼠标指针是否可见。
 * @param {boolean} visible - 是否显示指针
 * @returns {void}
 */
function sq_SetVisibleCursor(visible) {}

/**
 * 在预警后创建使用粒子运动参数的被动对象。
 * @param {IRDCollisionObject} object - 创建者
 * @param {integer} index - 被动对象编号
 * @param {integer} level - 技能等级
 * @param {ParticleInfo} particleInfo - 粒子运动配置
 * @returns {void}
 */
function sq_CreatePassiveObjectAfterWarning(object, index, level, particleInfo) {}

/**
 * 获取地图(Po内使用)。
 * @param {CNRDObject} object - 父类对象
 * @returns {CNRDMap} 地图对象。没有对应对象时返回 null。
 */
function sq_GetMap(object) {}

/**
 * 控制鼠标能否移出游戏窗口。
 * @param {boolean} clip - 为真时将指针限制在窗口内
 * @returns {void}
 */
function sq_SetClipCursor(clip) {}

/**
 * 检查是否限制鼠标光标的移动范围。
 * @returns {integer} 光标限制状态值
 */
function sq_IsClipCursor() {}

/**
 * 检查鼠标指针是否位于游戏窗口内。
 * @returns {integer} 窗口内外的判断结果
 */
function sq_IsMousePtInWindowRect() {}

/**
 * 控制超链接标签的边框是否隐藏。
 * @param {IControl} control - 超链接标签控件
 * @param {boolean} hidden - 是否隐藏边框
 * @returns {void}
 */
function sq_SetHideFrameCNLabelHyperLink(control, hidden) {}

/**
 * 获取弹窗类主窗口控制。
 * @param {integer} num - 窗口定义数字
 * @returns {IControl} 控件对象。没有对应对象时返回 null。
 */
function sq_GetPopupWindowMainCotrol(num) {}

/**
 * 获取UI系统聊天的控制。
 * @param {integer} num - 窗口定义数字
 * @returns {IControl} 窗口对象。没有对应对象时返回 null。
 */
function sq_GetUISystemChatControl(num) {}

/**
 * 显示或隐藏全局聊天界面。
 * @param {boolean} visible - 是否可见
 * @returns {void}
 */
function sq_SetGlobalChattingVisible(visible) {}

/**
 * 获取聊天系统的控制。
 * @returns {IControl} 没有对应对象时返回 null。
 */
function sq_GetGlobalChatControl() {}

/**
 * 获取全局主系统的控制。
 * @returns {IControl} 没有对应对象时返回 null。
 */
function sq_GetGlobalMainControl() {}

/**
 * 取得散打技能界面控件。
 * @returns {IControl} 没有对应对象时返回 null。
 */
function sq_GetStrikerSkillUi() {}

/**
 * 设置控件的启用状态。
 * @param {boolean} enabled - 是否允许控件响应
 * @returns {void}
 */
function sq_SetEnableControl(enabled) {}

/**
 * 设置控件的可见状态。
 * @param {boolean} visible - 是否显示控件
 * @returns {void}
 */
function sq_SetVisibleControl(visible) {}

/**
 * 判断指定窗口是否可由 ESC 键关闭。
 * @param {integer} windowId - 要查找的窗口编号
 * @returns {boolean} 窗口存在且允许ESC关闭时为真
 */
function sq_IsESCClosableWindow(windowId) {}

/**
 * 判断是否可以拖动的窗口。
 * @param {integer} num - 窗口定义数字
 * @returns {boolean} true(可以拖动)/false(不可以拖动)
 */
function sq_IsDraggablePopupWindow(num) {}

/**
 * 判断是否可以忽略交点的窗口。
 * @param {integer} index - 窗口定义数字
 * @returns {boolean} true(可以忽略)/false(不可以忽略)
 */
function sq_IsIgnoreWindowFocusOnOpen(index) {}

/**
 * 是否打开弹窗缔造者控制窗口。
 * @returns {boolean} true(打开)/false(关闭)
 */
function sq_IsOpenCreatorControlPopupWindows() {}

/**
 * 判断是否为驾驶/骑乘对象。
 * @param {IRDCharacter} obj - 检测对象
 * @returns {boolean} 是否为驾驶对象
 */
function sq_IsRidingObject(obj) {}

/**
 * 获取在商城的状态。
 * @returns {integer} 0:不在商城 1:在商城
 */
function sq_GetStateCashShop() {}

/**
 * 是否忽略缔造者打开的弹窗。
 * @param {integer} popupType - 弹窗类型
 * @param {integer} windowTileType - 窗口类型
 * @returns {boolean} true(忽略)/false(不忽略)
 */
function sq_IsIgnoreOpenPopupCreator(popupType, windowTileType) {}

/**
 * 查询客户端当前是否已打开弹窗。
 * @returns {boolean}
 */
function sq_IsPopupWindowOpened() {}

/**
 * 获取当前打开窗口的数量。
 * @returns {integer} 当前打开窗口的数量
 */
function sq_GetPopupWindows() {}

/**
 * 获取通关奖励的状态。
 * @returns {integer} 各个阶段的指向
 */
function sq_GetRewardState() {}

/**
 * 获取通关评分状态。
 * @returns {integer} 各个阶段的指向
 */
function sq_GetResultState() {}

/**
 * 仅绘制技能自定义界面的剩余次数。
 * @param {IRDCharacter} character - 技能所属角色
 * @param {integer} skillId - 技能编号
 * @param {integer} x - 绘制横坐标
 * @param {integer} y - 绘制纵坐标
 * @returns {void}
 */
function sq_DrawSkillCustomUIOnlyRemainCount(character, skillId, x, y) {}

/**
 * 把碰撞对象的状态请求添加到发送队列。
 * @param {IRDCollisionObject} object - 要切换状态的碰撞对象
 * @param {integer} state - 新状态编号
 * @param {IntVector} data - 随状态传递的整数向量
 * @param {integer} priority - 队列优先级
 * @param {boolean} force - 是否强制处理
 * @returns {void}
 */
function sq_AddSetStatePacketCollisionObject(object, state, data, priority, force) {}

/**
 * 从指定矩形内查找符合条件的最近敌人，排除死亡和高度超限的对象。
 * @param {IRDActiveObject} object - 发起查找的活动对象
 * @param {integer} x - 搜索中心横坐标
 * @param {integer} y - 搜索中心纵坐标
 * @param {integer} halfWidth - 矩形半宽
 * @param {integer} halfHeight - 矩形半高
 * @param {integer} maxZ - 允许的最大离地高度
 * @returns {IRDActiveObject} 没有对应对象时返回 null。
 */
function sq_FindEnemyTarget(object, x, y, halfWidth, halfHeight, maxZ) {}

/**
 * 给 AI 角色指定目标对象。
 * @param {IRDAICharacter} aiCharacter - 需要改变目标的AI角色
 * @param {IRDCollisionObject} target - 新的碰撞对象目标
 * @param {boolean} force - 是否直接更新目标并清除原有的目标限制标记
 * @returns {void}
 */
function sq_SetTargetObjectAICharacter(aiCharacter, target, force) {}

/**
 * 获取当前客户端玩家。
 * @returns {IRDCharacter} 当前客户端玩家。没有对应对象时返回 null。
 */
function sq_GetMyMasterCharacter() {}

/**
 * 获取人物当前的施放速度。
 * @param {IRDActiveObject} obj - 要读取施放速度的活动对象
 * @returns {integer} 返回值-1000为实际施放速度
 */
function sq_GetCastSpeed(obj) {}

/**
 * 把子动画添加到主动画的指定附层。
 * @param {CNRDAnimation} parent - 接收附层的主动画
 * @param {integer} layer - 附层编号
 * @param {CNRDAnimation} animation - 要加入的动画
 * @param {boolean} layerFlag - 随层号和动画一起保存的附层标记
 * @param {boolean} reserved - 保留开关，需要传入，当前实现不使用
 * @returns {void}
 */
function sq_AddLayerAnimation(parent, layer, animation, layerFlag, reserved) {}

/**
 * 按类别启用或禁用输入。重复禁用时保留最高优先级。
 * @param {CNCommandChecker} checker - 技能指令检查器
 * @param {integer} inputType - 输入类别编号，取值0至3
 * @param {boolean} enabled - true请求启用，false请求禁用
 * @param {integer} priority - 禁用优先级，0不新增限制，启用时须达到当前禁用优先级才能解除限制
 * @returns {boolean} 操作后该类输入是否可用，类别越界时返回false
 */
function sq_SetEnableKeyInputType(checker, inputType, enabled, priority) {}

/**
 * 对指定角色应用技能输入指令。
 * @param {IRDCharacter} character - 接收技能指令的角色
 * @returns {void}
 */
function sq_ApplySkillCommand(character) {}

/**
 * 将基类对象转换到apc角色对象。
 * @param {CNRDObject} obj - 角色类对象
 * @returns {IRDAICharacter} apc对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToAICharacter(obj) {}

/**
 * 按索引创建 AI 角色。
 * @param {integer} index - AI角色索引
 * @returns {IRDAICharacter} 没有对应对象时返回 null。
 */
function sq_CreateAICharacter(index) {}

/**
 * 按职业和转职编号选择角色类并创建角色。
 * @param {integer} job - 职业编号
 * @param {integer} growType - 转职编号，职业4在该值为0或4时使用同一派生类，其他职业仅按职业编号选类
 * @returns {IRDAICharacter} 没有对应对象时返回 null。
 */
function sq_CreateCharacter(job, growType) {}

/**
 * 获取目标当前的Ani的宽度。
 * @param {CNRDObject} obj - 要测量宽度的对象
 * @returns {integer} 宽度
 */
function sq_GetWidthObject(obj) {}

/**
 * 获取人物当前的Ani的高度。
 * @param {CNRDObject} obj - 要测量高度的对象
 * @returns {integer} 当前的Ani的高度
 */
function sq_GetHeightObject(obj) {}

/**
 * 基础类对象转为怪物对象。
 * @param {CNRDObject} obj - 基础类对象
 * @returns {IRDMonster} 怪物对象。没有对应对象时返回 null。
 */
function sq_GetCNRDObjectToMonster(obj) {}

/**
 * 判断两个矩形是否有非空交集。
 * @param {integer} x1 - 第一个矩形的左边界
 * @param {integer} y1 - 第一个矩形的上边界
 * @param {integer} width1 - 第一个矩形的宽度
 * @param {integer} height1 - 第一个矩形的高度
 * @param {integer} x2 - 第二个矩形的左边界
 * @param {integer} y2 - 第二个矩形的上边界
 * @param {integer} width2 - 第二个矩形的宽度
 * @param {integer} height2 - 第二个矩形的高度
 * @returns {integer} 有交集时为非零值，否则为零
 */
function sq_IsIntersectRect(x1, y1, width1, height1, x2, y2, width2, height2) {}

/**
 * 绘制矩形。
 * @param {integer} x - 矩形起点横坐标
 * @param {integer} y - 矩形起点纵坐标
 * @param {integer} horizontal - 矩形横向范围
 * @param {integer} vertical - 矩形纵向范围
 * @param {integer} color - 绘制颜色
 * @returns {void}
 */
function sq_DrawBox(x, y, horizontal, vertical, color) {}

/**
 * 绘制直线。
 * @param {integer} x1 - 起点横坐标
 * @param {integer} y1 - 起点纵坐标
 * @param {integer} x2 - 终点横坐标
 * @param {integer} y2 - 终点纵坐标
 * @param {integer} color - 线条颜色
 * @returns {void}
 */
function sq_DrawLine(x1, y1, x2, y2, color) {}

/**
 * 在给定位置绘制一个像素。
 * @param {integer} x - 像素横坐标
 * @param {integer} y - 像素纵坐标
 * @param {integer} color - 像素颜色
 * @returns {void}
 */
function sq_PutPixel(x, y, color) {}

/**
 * 绘制圆形。
 * @param {integer} x - 圆心横坐标
 * @param {integer} y - 圆心纵坐标
 * @param {integer} radius - 半径
 * @param {integer} color - 绘制颜色
 * @returns {void}
 */
function sq_DrawCircle(x, y, radius, color) {}

/**
 * 判断是否为我的角色。
 * @param {CNRDObject} obj - 检查对象
 * @returns {boolean} true(是)/false(否)
 */
function sq_IsMyCharacter(obj) {}

/**
 * 设置对象在指定轴上的移动速度。
 * @param {CNRDObject} obj - 要移动的场景对象
 * @param {integer} axis - 轴编号，0为X、1为Y、2为Z
 * @param {float} speed - 该轴的新速度
 * @returns {void}
 */
function sq_SetVelocity(obj, axis, speed) {}

/**
 * 获取对象阶段管理器。
 * @param {CNRDObject} obj - 作用对象
 * @returns {CNRDStage} 没有对应对象时返回 null。
 */
function sq_GetObjectManagerStage(obj) {}

/**
 * 获取关卡的主控件。
 * @param {CNRDStage} stage - 要查询的关卡
 * @returns {IControl} 没有对应对象时返回 null。
 */
function sq_GetMainControl(stage) {}

/**
 * 判断活动对象是否允许移动。
 * @param {IRDActiveObject} object - 要检查的活动对象
 * @returns {boolean}
 */
function sq_IsEnableMove(object) {}

/**
 * 打开指定编号的弹窗并传递三个窗口参数。
 * @param {integer} windowId - 目标弹窗编号
 * @param {integer} data1 - 窗口参数向量的第一个值
 * @param {integer} data2 - 窗口参数向量的第二个值
 * @param {integer} data3 - 窗口参数向量的第三个值
 * @returns {void}
 */
function sq_OpenPopupWindow(windowId, data1, data2, data3) {}

/**
 * 按特效档位设置残影。首尾档位均包含在内，起始档位大于结束档位时不修改。
 * @param {CNOcularSpectrum} spectrum - 视觉残影效果
 * @param {integer} duration - 单个残影的存留时间（毫秒），透明度在此期间渐变
 * @param {integer} interval - 生成间隔（毫秒），0停止生成新残影
 * @param {boolean} includeLayers - true连同子动画一起绘制，false只绘制主动画帧
 * @param {integer} startColor - 起始颜色，含Alpha通道
 * @param {integer} endColor - 结束颜色，RGB在200毫秒内渐变，Alpha按存留时间渐变
 * @param {integer} drawOrder - 0从最早的残影画起，1从最新的残影画起，2按残影与对象的Y坐标分前后绘制
 * @param {integer} firstGroup - 起始特效档位，取值0至2
 * @param {integer} lastGroup - 结束特效档位，取值0至2
 * @returns {void}
 */
function sq_SetParameterOcularSpectrum(spectrum, duration, interval, includeLayers, startColor, endColor, drawOrder, firstGroup, lastGroup) {}

/**
 * 获取技能的自定义静态数据总数。
 * @param {CNRDSkill} skill - 技能对象
 * @param {IRDCharacter} obj - 角色对象
 * @returns {integer}
 */
function sq_GetCustomIntDataSize(skill, obj) {}

/**
 * 获取一个循环往复的值。
 * @param {integer} minValue - 最低值
 * @param {integer} maxValue - 最高值
 * @param {integer} currentTime - 当前时间
 * @param {integer} term - 从最低至最高所需时间
 * @returns {integer}
 */
function sq_GetShuttleValue(minValue, maxValue, currentTime, term) {}

/**
 * 获取对象存在的时间(不管在副本还是城镇都会计算)。
 * @param {CNRDObject} obj - 要读取自身计时的对象
 * @returns {integer}
 */
function sq_GetObjectTime(obj) {}

/**
 * 将按键标识转换为内部键值并查询输入状态。
 * @param {integer} key - 待转换的按键标识
 * @param {integer} state - 传给输入查询的状态条件
 * @returns {boolean}
 */
function sq_IsKey(key, state) {}

/**
 * 检查指定按键的按下事件。
 * @param {integer} index - 按键编号，例如OPTION_HOTKEY_MOVE_UP
 * @param {integer} subKeyType - 检查的子键类型，检查全部时传ENUM_SUBKEY_TYPE_ALL
 * @returns {boolean}
 */
function sq_IsKeyDown(index, subKeyType) {}

/**
 * 检查指定按键的松开事件。
 * @param {integer} index - 按键编号，例如OPTION_HOTKEY_MOVE_UP
 * @param {integer} subKeyType - 检查的子键类型，检查全部时传ENUM_SUBKEY_TYPE_ALL
 * @returns {boolean}
 */
function sq_IsKeyUp(index, subKeyType) {}

/**
 * 判断碰撞对象是否出现在屏幕内。
 * @param {CNRDObject} obj - 要检查的场景对象
 * @param {boolean} includeSize - 为真时用对象的半宽和高度扩展可见性检查范围
 * @returns {boolean}
 */
function sq_IsInScreenCollisionObject(obj, includeSize) {}

/**
 * 改变绘制图层类型。
 * @param {CNRDObject} obj - 目标对象
 * @param {integer} drawLayer - 绘制图层类型
 * @returns {void}
 */
function sq_ChangeDrawLayer(obj, drawLayer) {}

/**
 * 移除简易属性变化。
 * @param {CNRDObject} obj - 目标对象
 * @param {integer} apId - 给AP定义的自编号
 * @returns {void}
 */
function sq_RemoveChangeStatus(obj, apId) {}

/**
 * 检查场景类型。
 * @param {integer} type - 场景类型，常量
 * @returns {boolean} true(是)/false(不是)
 */
function checkModuleType(type) {}

/**
 * 使用粒子运动参数请求创建被动对象。
 * @param {CNRDObject} object - 被动对象来源
 * @param {integer} objectIndex - 被动对象编号
 * @param {ParticleInfo} particleInfo - 粒子运动参数
 * @param {integer} x - 横向位置参数
 * @param {integer} y - 纵向位置参数
 * @param {integer} z - 高度参数
 * @returns {void}
 */
function sq_SendCreatePassiveObjectPacketParticleInfo(object, objectIndex, particleInfo, x, y, z) {}

/**
 * 获取ptl信息。
 * @param {IRDCollisionObject} obj - 发起者
 * @param {string($file)} ptlPath - ptl文件相对路径
 * @returns {ParticleInfo} 没有对应对象时返回 null。
 */
function sq_GetParticleInfo(obj, ptlPath) {}

/**
 * 设置对象弹起 给一个对象设置一个力度让他弹起。
 * @param {CNRDObject} obj - 使用对象
 * @param {integer} power - 弹起的力度
 * @returns {void}
 */
function sq_SetObjectBounding(obj, power) {}

/**
 * 重播动画。
 * @param {CNRDAnimation} ani - ani对象
 * @returns {void}
 */
function sq_Rewind(ani) {}
