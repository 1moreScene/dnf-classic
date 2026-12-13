/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */
/** SQR角色类 */
class IRDSQRCharacter extends IRDCharacter {
	/**
	 * 设置技能按住可以蓄力
	 * @param {integer} skillIndex 技能索引
	 */
	function sq_IsEnterSkillLastKeyUnits(skillIndex) {}
	/**
	 * 发送设置MP的包
	 * @param {integer} mp MP值
	 * @param {boolean} isRecovery 是否为恢复
	 * @param {CNRDObject} parentObj 父对象
	 */
	function sq_SendSetMpPacket(mp, isRecovery, parentObj) {}
	/**
	 * 获取被动攻击百分比率
	 * @param {integer} num
	 * @param {integer} state 技能状态
	 * @param {integer} ratio 数值的增幅倍率(float)
	 */
	function sq_GetPassiveAttackRate(num, state, ratio) {}
	/**
	 * @param {integer} offsetX
	 * @param {integer} posY
	 * @param {integer} vX
	 * @param {integer} vY
	 */
	function sq_AddAimPointMark(offsetX, posY, vX, vY) {}
	/**
	 * 获取自定义Ani对象
	 * @param {integer} etcIndex `*.obj`文件中[etc motion]的Ani指向，从0号开始计算
	 * @returns {CNRDAnimation} ani对象
	 */
	function sq_GetCustomAni(etcIndex) {}
	/**
	 * 获取对象状态
	 * @returns {integer} 状态id
	 */
	function sq_GetState() {}
	function sq_GetInputDirection() {}
	/**
	 * 往po文件的receiveData里面写入布尔类型数据
	 * @param {boolean} bool1 bool值
	 */
	function sq_WriteBool(bool1) {}
	/**
	 * 获取起跳时的帧序号
	 * @returns {integer} 起跳时的帧序号
	 */
	function sq_GetJumpLandStartFrame() {}
	/**
	 * 设置屏幕震动
	 * @param {CNRDObject} obj
	 * @param {integer} power 震动力度
	 * @param {integer} time 持续时间
	 */
	function sq_SetShake(obj, power, time) {}
	function sq_SetCurrentAllPos() {}
	/**
	 * 固定目标Z轴高度
	 */
	function sq_ZStop() {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function sq_CreateAppenage() {}
	/**
	 * 角色设置寻找到的新的可以移动的位置(防止卡墙)
	 * @param {integer} x 起始寻找的x坐标
	 * @param {integer} y 起始寻找的y坐标
	 * @param {integer} xRange 寻找的x坐标范围
	 * @param {integer} yRange 寻找的y坐标范围
	 * @param {integer} offset 寻找的偏移
	 */
	function sq_SetfindNearMovablePos(x, y, xRange, yRange, offset) {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function sq_CreateParticleObject() {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function sq_FindLastMovablePos() {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function sq_ShakeScreen() {}
	/**
	 * 添加一个子对象
	 */
	function sq_AddObject(...) {}
	/**
	 * 获取前冲动画
	 * @returns {CNRDAnimation} 动画对象
	 */
	function sq_GetDashAni() {}
	/**
	 * 设置当前动画
	 * @param {integer} animationIndex 动画文件索引
	 */
	function sq_SetCurrentAnimation(animationIndex) {}
	/**
	 * ani是否触发了flag
	 * @param {CNRDAnimation} animation ani
	 * @param {integer} index id
	 * @returns {boolean}
	 */
	function sq_IsKeyFrameFlag(animation, index) {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function sq_SetDrawLayerShadow() {}
	/**
	 * @param {integer} posX
	 * @param {integer} posY
	 * @param {boolean} bool
	 */
	function sq_GetAimPosY(posX, posY, bool) {}
	/**
	 * 设置MP不足持续按键时角色发出的声音
	 * @param {string} soundTag 声音代码
	 */
	function sq_SetSoundTagLackMp(soundTag) {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function sq_DrawShadowLayerAnimationInfo() {}
	/**
	 * @param {CNRDAnimation} animation
	 * @param {integer} int1
	 */
	function sq_SetCurrentTimeByFrame(animation, int1) {}
	/**
	 * 设置技能冷却中时按下按键角色发出的声音
	 * @param {string} soundTag 声音代码
	 */
	function sq_SetSoundTagCoolTime(soundTag) {}
	function sq_RemoveAimPointMark() {}
	/**
	 * 判断动画是否结束
	 * @param {CNRDAnimation} ani 动画对象
	 * @returns {boolean} 如果动画播放完毕 则返回true 如果没有返回false
	 */
	function sq_IsEnd(ani) {}
	/**
	 * 设置霸体持续时间
	 * @param {CNRDObject} obj
	 * @param {integer} time 毫秒
	 */
	function sq_SetSuperArmorUntilTime(obj,time) {}
	function sq_GetLayerAnimationInfo() {}
	/**
	 * 尝试使用技能
	 * @param {integer} index 技能编号
	 * @returns {boolean} 是否成功使用技能
	 */
	function sq_IsUseSkill(index) {}
	/**
	 * 获取`前冲攻击`的攻击信息
	 * @returns {AttackInfo}
	 */
	function sq_GetDashAttackInfo() {}
	function sq_SetAppendageValid() {}
	function sq_GetGrabActiveObject() {}
	function sq_SetParticleRestart() {}
	/**
	 * 设置当前位置
	 * @param {CNRDObject} obj obj
	 * @param {integer} x X轴
	 * @param {integer} y Y轴
	 * @param {integer} z Z轴
	 */
	function sq_SetCurrentPos(obj, x, y, z) {}
	/**
	 * 获取坐下动画
	 * @returns {CNRDAnimation} 动画对象
	 */
	function sq_GetSitAni() {}
	function sq_SetParticleAddObject() {}
	function sq_GetSkillScriptDataInt() {}
	/**
	 * 设置当前动画从哪一帧开始
	 * @returns {integer} startFrameIndex
	 */
	function sq_SetCurrentAnimationShoot(startFrameIndex) {}
	/**
	 * 设置动画播放速度比率
	 * @param {CNRDAnimation} ani 动画对象
	 * @param {float} speedRate 播放速度比率
	 */
	function sq_SetAnimationSpeedRate(ani, speedRate) {}
	/**
	 * 开始往po文件的receiveData里面写入数据
	 */
	function sq_StartWrite() {}
	/**
	 * 获取当前帧的耗时
	 * @returns {integer} 当前帧的耗时
	 */
	function sq_GetCurrentFrameTime() {}
	/**
	 * 设置动作速度比率
	 * @param {integer} speedType 速度加成种类
	 * @param {integer} basicValue 基准比值
	 * @param {integer} speedRate 整体速度比率
	 */
	function sq_SetStaticSpeedInfo(speedType, basicValue, speedRate, ...) {}
	function sq_SetfindNearLinearMovablePos(...) {}
	/**
	 * 获取技能等级
	 * @param {integer} skillIndex 技能编号
	 * @returns {integer} 角色技能等级
	 */
	function sq_GetSkillLevel(skillIndex) {}
	/**
	 * 设置攻击时X轴速度滑动加速度(不按方向键的)
	 * @param {integer} speedValue 速度值
	 */
	function setAttackXAccel(speedValue) {}
	/**
	 * 判断当前动画索引是否匹配
	 * @returns {boolean} 是否匹配
	 */
	function sq_IsCurrentAnimationIndex() {}
	/**
	 * 获取技能攻击百分比率
	 * @returns {float} 技能攻击百分比率
	 */
	function sq_GetSkillAttackBonusRate() {}
	function sq_ProcDash() {}
	function sq_DrawCurrentAnimationFrameShadow() {}
	/**
	 * 移除霸体
	 */
	function sq_RemoveSuperArmor() {}
	/**
	 * 获取当前帧的开始时间
	 * @param {integer} animation
	 * @param {integer} frameIndex
	 * @returns {integer}
	 */
	function sq_GetFrameStartTime(animation, frameIndex) {}
	function sq_CoverCreateFlash() {}
	/**
	 * 设置倒下躺地上帧
	 * @param {integer} frameIndex 帧索引
	 */
	function sq_SetDownDownFrame(frameIndex) {}
	/**
	 * 是否被控制的
	 * @returns {boolean} 是否被控制
	 */
	function sq_IsHoldable() {}
	/**
	 * 设置倒下浮空帧
	 * @param {integer} frameIndex 帧索引
	 */
	function sq_SetDownUpFrame(frameIndex) {}

	/**
	 * 设置当前攻击信息的浮空力
	 * @param {AttackInfo} attackInfo
	 * @param {integer} upForce
	 * @example 示例
	 * ```
	 * local attackInfo = sq_GetCurrentAttackInfo(obj);
	 * obj.sq_SetCurrentAttackUpForce(attackInfo,500);
	 * ```
	 */
	function sq_SetCurrentAttackUpForce(attackInfo, upForce) {}
	function sq_ChangeThrowState() {}
	function sq_SetCurrentMyPos() {}
	function getAttackAni() {}
	/**
	 * 获取跳跃下落开始帧
	 * @returns {integer} 跳跃下落开始帧
	 */
	function sq_GetJumpDownStartFrame() {}
	/**
	 * 设置当前独立攻击力
	 * @param {AttackInfo} attackInfo 获取到的攻击信息
	 * @param {integer} power 独立攻击力
	 */
	function sq_SetCurrentAttackPower(attackInfo, power) {}
	/**
	 * 设置普攻取消帧
	 * @param {integer} frameIndex 帧索引
	 */
	function sq_AddAttackCancelStartFrame(frameIndex) {}
	function sq_GetAutoLayerWorkAnimation() {}
	/**
	 * 设置速度倍率
	 * @param {float} speedRate 速度倍率
	 */
	function sq_SetSpeedRate(speedRate) {}
	function sq_GetPos() {}
	function isEnableBasicAttack() {}
	function sq_GetLayerCurrentAnimation() {}
	/**
	 * 推送一个整数到存储数据组，可以简单理解成一个 数组  但是这个数组只能 在onSetState_下调用 用于在不同生命周期函数中 来回访问
	 * @param {integer} value 要推送的整数
	 */
	function sq_IntVectPush(value) {}
	function callBackAllObject(...) {}
	/**
	 * 获取发送的状态
	 * @returns {integer} 发送状态
	 */
	function sq_GetSendState() {}
	/**
	 * 判断是否允许按下按键
	 * @param {integer} skillId 技能id
	 * @returns {boolean} 是否允许按下按键
	 */
	function sq_IsCommandEnable(skillId) {}
	function sq_SetCurrentAnimationThrow() {}
	/**
	 * 获取一个加速变动的数值，数字会从起始值逐渐向目标值靠拢
	 * @param {integer} startInt 起始值
	 * @param {integer} finalInt 最终值
	 * @param {integer} currentValue 依照变量，通常为当前时间，这个数值会随着依照的变量加速变化
	 * @param {integer} useTime 完成所需时间
	 * @param {boolean} bool true=先快后慢/false=先慢后快
	 * @returns {integer} 返回一个带有加速度增减的数字
	 */
	function sq_GetAccel(startInt, finalInt, currentValue, useTime, bool) {}
	/**
	 * 获取攻击取消开始帧数量
	 * @returns {integer} 攻击取消开始帧数量
	 */
	function sq_GetAttackCancelStartFrameSize() {}
	/**
	 * 往po文件的receiveData里面写入浮点类型数据
	 * @param {float} float 要写入的浮点数
	 */
	function sq_WriteFloat(float) {}
	function sq_SetEnableCancelSkill() {}
	/**
	 * 判断当前对象是否是控制对象
	 * @returns {boolean} 是否是控制对象
	 */
	function sq_IsMyControlObject(...) {}
	function sq_GetDashAttackSlideStopFrame() {}
	// /**
	//  * @returns {CSQCommonVarlist}
	//  */
	// function getStaticVar(){}
	/**
	 * 压入被动对象(特效) 的脚本文件
	 * @param {string($file("sqr"))} path - 脚本路径(相对于sqr目录的相对路径)
	 * @param {integer} index - `passiveobject.lst` 中注册的索引编号
	 */
	function pushPassiveObj(path, index) {}
	/**
	 * 推送脚本文件
	 * @param {string($file("sqr"))} path 脚本文件路径
	 */
	function pushScriptFiles(path) {}
	function setEnableBasicAttack() {}
	function sq_SetAttractAimPointMarkPosition() {}
	/**
	 * 加载技能特效动画
	 * @param {integer} skillIndex 技能索引
	 * @param {string} path 动画文件路径
	 */
	function sq_LoadSkillEffectAni(skillIndex, path) {}
	function sq_PlayMoveSound() {}
	/**
	 * 设置自定义的被击动画效果
	 * @param {string($file)} AniPath Ani对象的全路径
	 */
	function sq_setCustomHitEffectFileName(AniPath) {}
	/**
	 * 设置视角移动开始
	 * @param {integer} XPos X轴坐标
	 * @param {integer} time 移动时间
	 */
	function sq_SetXScrollStart(XPos, time) {}
	/**
	 * 获取技能负载
	 * @param {integer} skillIndex 技能索引
	 * @returns {integer} 技能负载
	 */
	function sq_GetSkillLoad(skillIndex) {}
	/**
	 * 删除技能负载
	 * @param {integer} skillIndex 技能索引
	 */
	function sq_RemoveSkillLoad(skillIndex) {}
	/**
	 * 设置视角移动停止
	 * @param {integer} XPos X轴坐标
	 * @param {integer} time 移动时间
	 */
	function sq_SetXScrollStop(XPos, time) {}
	function sq_GetMyObject() {}
	function sq_SetZAccel() {}
	/**
	 * 设置技能开始冷却
	 * @param {integer} skillIndex 技能索引
	 * @param {integer} skillLevel 技能等级
	 * @param {CNRDObject} unknown
	 */
	function startSkillCoolTime(skillIndex, skillLevel, unknown) {}
	/**
	 * 设置视角移动
	 */
	function sq_SetXScroll(...) {}
	/**
	 * 增加状态层动画
	 * @param {integer} layerIndex 状态层索引
	 * @param {CNRDAnimation} animation 动画对象
	 * @param {integer} unknown1 一般为0
	 * @param {integer} unknown2 一般为0
	 */
	function sq_AddStateLayerAnimation(layerIndex, animation, unknown1, unknown2) {}
	/**
	 * @param {integer} int
	 */
	function sq_JumpLandStartFrame(int) {}
	/**
	 * @param {integer} int
	 */
	function sq_JumpDownStartFrame(int) {}
	/**
	 * 设置倒下躺地帧
	 * @param {integer} frameIndex Ani中的帧数
	 */
	function sq_SetDownLieFrame(frameIndex) {}
	/**
	 * 设置倒下反弹倒下帧
	 * @param {integer} frameIndex Ani中的帧数
	 */
	function sq_SetDownBounceDownFrame(frameIndex) {}
	/**
	 * 设置倒下反弹向上帧
	 * @param {integer} frameIndex Ani中的帧数
	 */
	function sq_SetDownBounceUpFrame(frameIndex) {}
	/**
	 * 设置镜头移动
	 * @param {integer} XPos X位置
	 * @param {integer} YPos Y位置
	 * @param {integer} Uk 填0/-1，作用未知
	 */
	function sq_SetCameraScrollPosition(XPos, YPos, Uk) {}
	/**
	 * 获取百分比类的伤害数据(其他职业用)
	 * @param {integer} Skill 技能编号
	 * @param {integer} skillState 技能状态
	 * @param {integer} customValue 对应SKL文件动态数据位号
	 * @param {float} ratio 数值的增幅倍率
	 * @returns {integer} 取对应技能文件内位号的数值在乘以增幅倍率得到的值。
	 */
	function sq_GetBonusRateWithPassive(Skill, skillState, customValue, ratio) {}
	/**
	 * 获取固伤类的伤害数据
	 * @param {integer} skillIndex 技能编号(int)
	 * @param {integer} skillState 技能状态(int)
	 * @param {integer} skillLevelDataIndex 对应SKL文件动态数据位号(int)
	 * @param {integer} dilution 稀释倍率，读取skl的相应数据，实际伤害=面板攻击力/稀释倍率，数字越大伤害越小，1000=10%，填入-1则不适用
	 * @param {float} ratio 数值的增幅倍率(float)
	 * @returns {float} 技能独立攻击力
	 */
	function sq_GetPowerWithPassive(skillIndex, skillState, skillLevelDataIndex, dilution, ratio) {}
	/**
	 * 在这里修改函数 sq_SetAttackPowerWithPassive 的说明
	 * @param {integer} skillIndex 技能编号
	 * @param {integer} state 技能状态
	 * @param {integer} staticOrDynamic 是读[static data] 还是[level data]
	 * @param {integer} startIndex skl 文件对应的起始位
	 * @param {float} ratio 数值的增幅倍率(float)
	 */
	function sq_SetAttackPowerWithPassive(skillIndex, state, staticOrDynamic, startIndex, ratio) {}
	function sq_SetSoundTagDie() {}
	/**
	 * 获取跳跃起跳时的开始帧
	 * @returns {integer}
	 */
	function sq_GetJumpUpStartFrame() {}
	/**
	 * 移除百分比伤害加成
	 * @param {integer} skillIndex 技能编号
	 */
	function sq_RemovePassiveSkillAttackBonusRate(skillIndex) {}
	/**
	 * 添加百分比伤害加成
	 * @param {integer} skillIndex 技能编号
	 * @param {integer} skillLevelDataIndex 技能动态数据号位
	 */
	function sq_AddPassiveSkillAttackBonusRate(skillIndex, skillLevelDataIndex) {}
	/**
	 * 获取受击动画
	 * @returns {CNRDAnimation} 受击动画对象
	 */
	function sq_GetDamageAni() {}
	/**
	 * 判断是否允许后跳
	 * @returns {boolean} 是否允许后跳
	 */
	function sq_IsEnableBackStepState() {}
	function sq_GetSkillPowerWithAttackBonusRate() {}
	/**
	 * 获取技能经过面板加成后的固伤值
	 * @param {integer} skillIndex 技能索引
	 * @param {integer} sklDataIndex Skl技能数据号位
	 * @returns {integer} 技能经过面板加成后的固伤值
	 */
	function sq_GetSkillPower(skillIndex, sklDataIndex) {}
	/**
	 * 获取默认攻击信息
	 * @returns {AttackInfo} 默认攻击信息
	 */
	function sq_GetDefaultAttackInfo() {}
	/**
	 * 设置攻击时X轴速度滑动速度率(按方向键的)
	 * @param {integer} speed 速度值
	 */
	function setAttackXAccelFast(speed) {}
	function sq_SafeDelete() {}
	/**
	 * 判断是否可被抓取
	 * @returns {boolean} 是否可抓取
	 */
	function sq_IsGrabable() {}
	/**
	 * 设置攻击时X轴速度滑动速度(按方向键的)
	 * @param {integer} speed 速度值
	 */
	function setAttackXVelocityFast(speed) {}
	function pushAppendage() {}
	/**
	 * 停止移动
	 */
	function sq_StopMove() {}
	/**
	 * 获取被动对象
	 * @param {integer} index - 被动对象索引
	 * @returns {CNSquirrelPassiveObject} 被动对象
	 */
	function sq_GetPassiveObject(index) {}
	/**
	 * 获取技能static data数据
	 * @param {integer} skill 技能编号
	 * @param {integer} staticIndex static data数据所在位置，从0开始
	 * @returns {integer} 返回对应位置static data数据
	 */
	function sq_GetIntData(skill, staticIndex) {}
	/**
	 * 获取攻击取消开始帧
	 * @returns {integer}
	 */
	function sq_GetAttackCancelStartFrame() {}
	/**
	 * 获取`跳跃攻击`的攻击信息
	 * @returns {AttackInfo}
	 */
	function sq_GetJumpAttackInfo() {}
	/**
	 * 获取`跳跃攻击`的动画
	 * @returns {CNRDAnimation}
	 */
	function sq_GetJumpAttackAni() {}
	/**
	 * 获取`跳跃`的动画
	 * @returns {CNRDAnimation}
	 */
	function sq_GetJumpAni() {}
	/**
	 * @returns {CNRDAnimation}
	 */
	function sq_GetOverturnAni() {}
	/**
	 * 获取当前动画帧索引
	 * @param {CNRDAnimation} pAni - ani对象,可为空
	 * @returns {integer} 当前动画帧索引
	 */
	function sq_GetCurrentFrameIndex(pAni = null) {}
	/**
	 * 获取倒地动画
	 * @returns {CNRDAnimation} 下蹲动画对象
	 */
	function sq_GetDownAni() {}
	/**
	 * 判断是否为我的角色
	 * @returns {boolean} 是否为我的角色
	 */
	function sq_IsMyCharacter() {}
	/**
	 * 获取移动动画
	 * @returns {CNRDAnimation} 移动动画对象
	 */
	function sq_GetMoveAni() {}
	/**
	 * 获取待机动画
	 * @returns {CNRDAnimation} 待机动画对象
	 */
	function sq_GetStayAni() {}
	function sq_ResetStateTimer() {}
	/**
	 * 清除`*.ani` 文件中的[SET FLAG] 标记
	 * @param {CNRDAnimation} pAni - ani对象
	 */
	function sq_ClearKeyFrameFlag(pAni) {}
	/**
	 * 获取对象方向
	 * @returns {integer} 对象方向
	 */
	function sq_GetObjectDirection() {}
	/**
	 * 获取前冲攻击动画
	 * @returns {CNRDAnimation} 前冲攻击动画对象
	 */
	function sq_GetDashAttackAni() {}
	/**
	 * 获取休息动画
	 * @returns {CNRDAnimation} 休息动画对象
	 */
	function sq_GetRestAni() {}
	/**
	 * 获取投掷掷出动画
	 * @returns {CNRDAnimation} 投掷掷出动画对象
	 */
	function sq_GetThrowShootAni() {}
	/**
	 * 写入两个字节数(范围0~2^16-1)
	 * @param {integer} word - 写入的数
	 */
	function sq_WriteWord(word) {}
	function sq_RemoveAttractAimPointMark() {}
	/**
	 * 设置角色投掷物品时发出的声音
	 * @param {string} soundTag - 声音代码
	 */
	function sq_SetSoundTagThrowItem(soundTag) {}
	/**
	 * 判断技能施放后，是否又按下了技能
	 * @param {integer} index - 技能编号
	 * @returns {integer} 0只按了一次，1技能施放后又按了一次
	 */
	function sq_IsEnterSkill(index) {}
	function sq_SetPowerByLevelData() {}
	function sq_GetActiveObject() {}
	/**
	* @param {integer} suck_vel
	* @param {integer} suck_vel
	* @param {integer} range
	* @param {integer} p
	*/
	function sq_SetAttractAimInfo(suck_vel, suck_vel, range, p){}
	/**
	* @param {integer} iX
	* @param {integer} iY
	* @param {boolean} bool
	* @returns {integer}
	*/
	function sq_GetAttractAimPosX(iX,iY, bool) {}
	/**
	* @param {integer} iX
	* @param {integer} iY
	* @param {boolean} bool
	* @returns {integer}
	*/
	function sq_GetAttractAimPosY(iX,iY, bool) {}
	/**
	 * 获取施放Buff动画
	 * @returns {CNRDAnimation} Buff动画对象
	 */
	function sq_GetBuffAni() {}
	/**
	 * @param {integer} posX
	 * @param {integer} posY
	 * @param {boolean} bool
	 */
	function sq_GetAimPosX(posX, posY, bool) {}
	/**
	* @param {integer} disX
	* @param {integer} posY
	*/
	function sq_SetAimPointMarkPosition(disX, posY){}
	function sq_IsAppendageValid() {}
	/**
	 * 设置技能状态
	 * @param {IRDCharacter} obj
	 * @param {integer} subState
	 */
	function sq_SetSkillSubState(obj, subState) {}
	/**
	 * 设置方向
	 * @param {integer} direction 枚举值
	 */
	function sq_SetDirection(direction) {}
	/**
	 * 获取技能的子状态
	 * @returns {integer} 技能的子状态
	 */
	function sq_GetSkillSubState() {}
	/**
	 * 获取对象的阵营
	 * @returns {integer} 对象的阵营，冒险家：0，怪物：100，中立：200
	 */
	function sq_GetTeam() {}
	/**
	 * 设置单纯按方向移动(需要配合sq_SetStaticMoveInfo函数一起使用)
	 * @param {integer} moveDirection - 移动方向
	 * @param {integer} chrDirection - 角色朝向
	 */
	function sq_SetStaticMoveInfo(moveDirection, chrDirection,...) {}
	// function sq_SetCurrentDirection() {}
	/**
	 * 获取投掷准备动画
	 * @returns {CNRDAnimation} 投掷准备动画对象
	 */
	function sq_GetThrowChargeAni() {}
	/**
	 * 获取技能的level data数据
	 * @param {integer} skillId - 技能编号
	 * @param {integer} levelDataIndex - level data位置(从0开始)
	 * @param {integer} skillLevel - 技能等级
	 * @returns {integer}
	 */
	function sq_GetLevelData(skillId, levelDataIndex, skillLevel) {}
	/**
	 * 获取技能的level data数据
	 * @variation sq_GetLevelData
	 * @param {integer} skillId - 技能编号
	 * @param {integer} levelDataIndex - level data位置(从0开始)
	 * @returns {integer}
	 */
	function sq_GetLevelData1(skillId, levelDataIndex) {}
	/**
	 * 创建一个passiveObject(特效)对象
	 * @param {integer} passiveObjectIndex - 特效编号
	 * @param {integer} level - 特效等级编号
	 * @param {integer} x - passiveObject的创建X坐标
	 * @param {integer} y - passiveObject的创建Y坐标
	 * @param {integer} z - passiveObject的创建Z坐标
	 * @param {integer} direction - passiveObject的方向
	 */
	function sq_SendCreatePassiveObjectPacket(passiveObjectIndex, level, x, y, z, direction=null) {}
	/**
	 * 获取储存数据组,可以简单理解成一个 数组  但是这个数组只能 在onSetState_下调用 用于在不同生命周期函数中 来回访问
	 * @param {any} datas
	 * @param {integer} index
	 * @returns {integer} 返回指定索引的成员
	 */
	function sq_GetVectorData(datas, index) {}
	/**
	 * 获取当前动画
	 * @returns {CNRDAnimation} 当前动画对象
	 */
	function sq_GetCurrentAni() {}
	function sq_SetApplyConversionSkill() {}
	/**
	 * 设置宠物指令时角色发出的声音
	 * @param {string} soundTag - 声音代码
	 */
	function sq_SetSoundTagCreatureCommand(soundTag) {}
	/**
	 * 获取动画的delay总和
	 * @param {CNRDAnimation} currentAni - 目标ani
	 * @param {boolean} bool - 是否结合攻速计算 true=计算攻速/false=不计算攻速
	 * @returns {integer} 返回动画delay
	 */
	function sq_GetDelaySum(currentAni, bool) {}
	function sq_SetAttackBonusRateByLevelData() {}
	/**
	 * 设置霸体
	 * @param {integer} superArmor - POD_VAR_SUPERARMOR
	 */
	function sq_SetSuperArmor(superArmor) {}
	/**
	 * 获取两点之间的距离
	 * @param {integer} startPos - 起始点
	 * @param {integer} direction - 方向
	 * @param {integer} targetPos - 目标点
	 * @returns {integer} 返回两点距离
	 */
	function sq_GetDistancePos(startPos, direction, targetPos) {}
	/**
	 * 添加状态包
	 * @param {integer} stateId - 状态ID
	 * @param {integer} priority - 优先级
	 * @param {boolean} hasSubState - 是否传值(子状态)，false不传值
	 */
	function sq_AddSetStatePacket(stateId, priority, hasSubState) {}
	/**
	 * 设置角色后跳时发出的声音
	 * @param {string} soundTag - 声音代码
	 */
	function sq_SetSoundTagBackStepStart(soundTag) {}
	/**
	 * 设置当前百分比攻击力
	 * @param {float|integer} attackRate - 攻击加成率
	 */
	function sq_SetCurrentAttackBonusRate(attackRate) {}
	/**
	 * @param {CNRDAnimation} ani
	 * @param {boolean} bool
	 * @returns {CNRDPooledObject} 返回动画delay
	 */
	function sq_CreateCNRDPooledObject(ani,bool){}
	/**
	 * 推送一个状态到角色，改变或新增其行为
	 * @param {integer} job - 职业编号常量
	 * @param {string($file("sqr"))} filePath - 文件路径
	 * @param {string} sklName - skl文件的技能名称,例如 `EnableFinishAttack.skl` 中的EnableFinishAttack
	 * @param {integer} state 状态编号(如果是新增的技能可以随便写，只要不冲突)
	 * @param {integer} skillIndex - 技能编号(可以填-1，代表不指定特定的某个技能)
	 */
	function pushState(job, filePath, sklName, state, skillIndex) {}
	/**
	 * 设置移动方向
	 * @param {integer} direction - ：移动类型(0：X轴/1：Y轴)
	 * @param {integer} startSpeed - 起始速度
	 * @param {integer} endSpeed - 结束速度
	 * @param {boolean} bool1 - 是否需要按住方向键再进行移动(松开时移动即停止，非常丝滑)
	 * @param {integer} friction - 摩擦力
	 * @param {boolean} bool2 - 如果是false，人物会根据摩擦力进行反弹
	 */
	function sq_SetMoveDirection(direction, startSpeed, endSpeed, bool1, friction, bool2) {}
	/**
	 * 往po文件的receiveData里面写入四个字节数，范围0~2^32-1
	 * @param {integer} Dword - 写入的数
	 */
	function sq_WriteDword(Dword) {}
	/**
	 * 创建动画
	 * @param {string} path - 动画路径
	 * @returns {CNRDAnimation} ani对象
	 */
	function sq_CreateCNRDAnimation(path) {}
	/**
	 * 设置跳跃起跳帧
	 * @param {integer} frameIndex - Ani中的帧数
	 */
	function sq_JumpUpStartFrame(frameIndex) {}
	/**
	* @param {integer} iX
	* @param {integer} iY
	* @param {integer} vX
	* @param {integer} vY
	*/
	function sq_AddAttractAimPointMark(iX, iY, vX, vY){}
	function sq_GetRGB() {}
	function sq_SetCurrentAttackBackForce() {}
	function sq_BottomCreateFlash() {}
	/**
	 * 发送HP设置包
	 * @param {integer} hp - 要设置的HP值
	 * @param {boolean} bool - 是否回复
	 * @param {any} obj - 目标对象
	 */
	function sq_SendSetHpPacket(hp, bool, obj) {}
	function sq_LoadEffectAnis() {}
	/**
	 * 获取普攻动画
	 * @param {integer} index - 普攻序号
	 * @returns {CNRDAnimation} Ani对象
	 */
	function sq_GetAttackAni(index) {}
	function sq_SetParticleSetPos() {}
	function sq_CreateFlash() {}
	function sq_CreateAddObjectParticle() {}
	/**
	 * 往po文件的receiveData里面写入一个字节数，范围0~255
	 * @param {integer} byte - 要写入的字节数
	 */
	function sq_WriteByte(byte) {}
	function sq_GetLayerAnimation() {}
	function sq_GetColObjGroup() {}
	/**
	 * 设置当前攻击数据
	 * @param {integer} attackInfoIndex - .chr中的[etc attack info]攻击信息
	 */
	function sq_SetCurrentAttackInfo(attackInfoIndex) {}
	function sq_GetColObjId() {}
	/**
	 * 判断MP是否足够施放指定技能
	 * @param {integer} skillIndex - 技能ID
	 * @returns {boolean} 是否足够
	 */
	function sq_IsinEnoughMp(skillIndex) {}
	/**
	 * 添加一个技能装载图标
	 * @param {integer} skillIndex - 技能编号
	 * @param {string} imgPath - 图标路径
	 * @param {integer} value - 显示的数字
	 * @param {integer} chargeTime - 进度填充一圈的时间
	 */
	function sq_AddSkillLoad(skillIndex, imgPath, value, chargeTime) {}
	/**
	 * 设置攻击时X轴速度滑动速度(不按方向键的)
	 * @param {integer} speed - 速度值
	 */
	function setAttackXVelocity(speed) {}
	/**
	 * 重播动画
	 * @param {CNRDAnimation} ani - 要重播的动画对象
	 */
	function sq_Rewind(ani) {}
	function sq_GetDelaySumAnimation() {}
	// function sq_GetDirection() {}
	/**
	 * 获取拾取物品动画
	 * @returns {CNRDAnimation} Ani对象
	 */
	function sq_GetGetItemAni() {}
	/**
	 * 获取Ani距离最近一次操作的当前时间， 角色一直不动 这个时间会一直累加 返回的数值就会越大
	 * @param {CNRDAnimation} Ani - 需要放入一个动画对象
	 * @returns {integer} 当前时间
	 */
	function sq_GetCurrentTime(Ani) {}
	/**
	 * 清除该对象的数组，清除完后 可以重新压入 数据 sq_IntVectPush(5) 提取数据只能从 onSetState_ 回调函数中的 datas中提取 sq_GetVectorData(datas, 0)  可以获得之前压入的5
	 */
	function sq_IntVectClear() {}
	/**
	 * 获取当前状态的已持续时间(分子状态执行)
	 * @returns {integer} 当前状态的已持续时间
	 */
	function sq_GetStateTimer() {}
}
