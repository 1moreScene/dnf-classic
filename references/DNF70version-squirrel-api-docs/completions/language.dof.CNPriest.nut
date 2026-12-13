/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */


/** 圣职者类 */
class CNPriest extends IRDCharacter {
	function getGrabActiveObject() {}
	function getSmasherDashTime() {}
	function getJumpAttackAni() {}
	function setGrabActiveObject() {}
	function getSmasherEventTimer() {}
	function getSmasherState() {}
}

/** 复仇者类 */
class CNAvenger extends CNPriest {
	function sq_binaryData_writeByte() {}
	function sq_ani_GetFrameStartTime() {}
	/**
	 * @returns {CSQCommonVarlist}
	 */
	function getStaticVar() {}
	/**
	 * 判断当前动画索引是否匹配
	 * @returns {boolean} 是否匹配
	 */
	function sq_isCurrentAnimationIndex() {}
	/**
	 * 获取百分比类的伤害数据(其他职业用)
	 * @param {integer} Skill 技能编号
	 * @param {integer} skillState 技能状态
	 * @param {integer} customValue 对应SKL文件动态数据位号
	 * @param {float} ratio 数值的增幅倍率
	 * @returns {float} 取对应技能文件内位号的数值在乘以增幅倍率得到的值。
	 */
	function sq_getBonusRateWithPassive(Skill, skillState, customValue, ratio) {}
	/**
	 * 获取自定义Ani对象
	 * @param {integer} etcIndex obj文件中[etc motion]的Ani指向，从0号开始计算
	 * @returns {CNRDAnimation} ani对象
	 */
	function sq_getCustomAni(etcIndex) {}
	function sq_getColObjGroup() {}
	function sq_setAttackBonusRateByLevelData() {}
	function sq_setCurrentMyPos() {}
	/**
	 * 固定目标Z轴高度
	 */
	function sq_ZStop() {}
	/**
	 * 获取两点之间的距离
	 * @param {integer} startPos - 起始点
	 * @param {integer} direction - 方向
	 * @param {integer} targetPos - 目标点
	 * @returns {integer} 返回两点距离
	 */
	function sq_getDistancePos(startPos, direction, targetPos) {}
	/**
	 * 设置霸体持续时间
	 * @param {CNRDObject} obj
	 * @param {integer} time 毫秒
	 */
	function sq_setSuperArmorUntilTime(obj,time) {}
	function sq_ani_GetCurrentTime() {}
	/**
	* @param {integer} iX
	* @param {integer} iY
	* @param {integer} vX
	* @param {integer} vY
	*/
	function sq_addAttractAimPointMark(iX, iY, vX, vY){}
	/**
	 * 设置动画播放速度比率
	 * @param {CNRDAnimation} ani 动画对象
	 * @param {float} speedRate 播放速度比率
	 */
	function sq_setAnimationSpeedRate(ani, speedRate) {}
	/**
	 * 设置屏幕震动
	 * @param {CNRDObject} obj
	 * @param {integer} power 震动力度
	 * @param {integer} time 持续时间
	 */
	function sq_SetShake(obj, power, time) {}
	/**
	 * 获取受击动画
	 * @returns {CNRDAnimation} 受击动画对象
	 */
	function sq_getDamageAni() {}
	function sq_binaryData_writeWord(...) {}
	/**
	 * 添加一个子对象
	 */
	function sq_AddObject(...) {}
	/**
	 * @param {CNRDAnimation} ani
	 * @param {boolean} bool
	 * @returns {CNRDPooledObject} 返回动画delay
	 */
	function sq_createCNRDPooledObject(ani,bool){}
	/**
	 * @param {integer} posX
	 * @param {integer} posY
	 * @param {boolean} bool
	 */
	function sq_getAimPosX(posX, posY, bool) {}
	function sq_m_getDirection() {}
	/**
	 * 添加百分比伤害加成
	 * @param {integer} skillIndex 技能编号
	 * @param {integer} skillLevelDataIndex 技能动态数据号位
	 */
	function sq_addPassiveSkillAttackBonusRate(skillIndex, skillLevelDataIndex) {}
	/**
	 * 获取对象方向
	 * @returns {integer} 对象方向
	 */
	function sq_getObjectDirection() {}
	function sq_setParticleSetPos() {}
	function sq_getLayerAnimationInfo() {}
	/**
	 * 尝试使用技能
	 * @param {integer} index 技能编号
	 * @returns {boolean} 是否成功使用技能
	 */
	function sq_IsUseSkill(index) {}
	/**
	 * 获取跳跃下落开始帧
	 * @returns {integer} 跳跃下落开始帧
	 */
	function sq_getJumpDownStartFrame() {}
	function sq_setCurrentAllPos() {}
	/**
	* @param {integer} p1
	* @param {integer} p2
	* @param {integer} p3
	* @param {integer} p4
	* @param {integer} p5
	*/
	function sq_bottomcreateFlash(p1,p2,p3,p4,p5){}
	/**
	 * 判断是否允许后跳
	 * @returns {boolean} 是否允许后跳
	 */
	function sq_isEnableBackStepState() {}
	/**
	 * 设置当前位置
	 * @param {CNRDObject} obj obj
	 * @param {integer} x X轴
	 * @param {integer} y Y轴
	 * @param {integer} z Z轴
	 */
	function sq_setCurrentPos(obj, x, y, z) {}
	/**
	 * 判断动画是否结束
	 * @param {CNRDAnimation} ani 动画对象
	 * @returns {boolean} 如果动画播放完毕 则返回true 如果没有返回false
	 */
	function sq_ani_IsEnd(ani) {}
	/**
	 * 设置屏幕震动
	 * @param {CNRDObject} obj
	 * @param {integer} power 震动力度
	 * @param {integer} time 持续时间
	 */
	function sq_setShake(obj,power,time){}
	function sq_getRGB() {}
	/**
	 * 推送脚本文件
	 * @param {string($file("sqr"))} path 脚本文件路径
	 */
	function pushScriptFiles(path) {}
	function sq_getSkillScriptDataInt() {}
	function sq_createAppenage() {}
	function sq_setCurrentAttackBackForce() {}
	/**
	* @param {integer} poIndex po索引
	* @param {integer} x
	* @param {integer} y
	* @param {integer} z
	* @param {integer} direction 方向枚举
	*/
	function sq_p00_sendCreatePassiveObjectPacket(poIndex,x,y,z,direction){}
	function sq_createParticleObject() {}
	/**
	 * 设置当前动画从哪一帧开始
	 * @returns {integer} startFrameIndex
	 */
	function sq_setCurrentAnimationShoot(startFrameIndex) {}
	/**
	 * 设置当前攻击数据
	 * @param {integer} attackInfoIndex - .chr中的[etc attack info]攻击信息
	 */
	function sq_setCurrentAttackInfo(attackInfoIndex) {}
	/**
	 * 获取技能的level data数据
	 * @param {integer} skillId - 技能编号
	 * @param {integer} levelDataIndex - level data位置(从0开始)
	 * @param {integer} skillLevel - 技能等级
	 * @returns {integer}
	 */
	function sq_getLevelData(skillId, levelDataIndex, skillLevel) {}
	/**
	 * 获取技能的level data数据,自动判断当前技能id和等级
	 * @variation sq_getLevelData
	 * @param {integer} levelDataIndex - level data位置(从0开始)
	 * @returns {integer}
	 */
	function sq_getLevelData1(levelDataIndex) {}
	function sq_setZAccel() {}
	/**
	 * 获取对象状态
	 * @returns {integer} 状态id
	 */
	function sq_GetSTATE() {}
	function sq_getLayerAnimation() {}
	/**
	 * 设置攻击时X轴速度滑动加速度(不按方向键的)
	 * @param {integer} speedValue 速度值
	 */
	function setAttackXAccel(speedValue) {}
	/**
	 * 获取被动攻击百分比率
	 * @param {integer} num
	 * @param {integer} state 技能状态
	 * @param {integer} ratio 数值的增幅倍率(float)
	 */
	function sq_getPassiveAttackRate(num, state, ratio) {}
	/**
	 * 设置镜头移动
	 * @param {integer} XPos X位置
	 * @param {integer} YPos Y位置
	 * @param {integer} Uk 填0/-1，作用未知
	 */
	function sq_SetCameraScrollPosition(XPos, YPos, Uk) {}
	function sq_binaryData_startWrite() {}
	function sq_getColObjId() {}
	function sq_setAppendageValid() {}
	function sq_isAppendageValid() {}
	/**
	 * 获取技能的子状态
	 * @returns {integer} 技能的子状态
	 */
	function sq_getSkillSubState() {}
	/**
	 * 获取休息动画
	 * @returns {CNRDAnimation} 休息动画对象
	 */
	function sq_getRestAni() {}
	/**
	 * 获取攻击取消开始帧数量
	 * @returns {integer} 攻击取消开始帧数量
	 */
	function sq_GetAttackCancelStartFrameSize() {}
	/**
	 * 设置技能状态
	 * @param {IRDCharacter} obj
	 * @param {integer} subState
	 */
	function sq_setSkillSubState(obj, subState) {}
	function sq_setPowerByLevelData(...) {}
	function sq_findLastMovablePos(...) {}
	/**
	 * @param {float} rate
	 */
	function sq_setCurrentAttackBonusRate(rate) {}
	function sq_removePassiveSkillAttackBonusRate() {}
	function sq_isMyControlObject() {}
	function getAttackAni() {}
	/**
	 * 获取跳跃落地时的开始帧
	 * @returns {integer}
	 */
	function sq_getJumpLandStartFrame() {}
	/**
	 * 是否可被控制
	 * @returns {boolean}
	 */
	function sq_isHoldable() {}
	/**
	* @param {integer} disX
	* @param {integer} posY
	*/
	function sq_setAimPointMarkPosition(disX, posY){}
	function sq_ani_rewind() {}
	/**
	 * 推送一个整数到存储数据组，可以简单理解成一个 数组  但是这个数组只能 在onSetState_下调用 用于在不同生命周期函数中 来回访问
	 * @param {integer} value 要推送的整数
	 */
	function sq_IntVectPush(value) {}
	/**
	 * 获取当前播放的帧索引
	 * @param {CNRDAnimation} ani 动画对象
	 * @returns {integer}
	 */
	function sq_ani_GetCurrentFrameIndex(ani) {}
	/**
	 * 判断是否允许按下按键
	 * @param {integer} skillId 技能id
	 * @returns {boolean} 是否允许按下按键
	 */
	function sq_IsCommandEnable(skillId) {}
	function sq_createAddObjectParticle() {}
	/**
	 * 写入一个浮点数，范围-3.40282347E+38~3.40282347E+38
	 * @param {integer} float - 要写入的浮点数
	 */
	function sq_binaryData_writeFloat(float) {}
	/**
	* @param {integer} int1
	* @returns {integer} 方向枚举
	*/
	function sq_getInputDirection(int1){}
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
	 * 设置动作速度比率
	 * @param {integer} speedType 速度加成种类
	 * @param {integer} basicValue 基准比值
	 * @param {integer} speedRate 整体速度比率
	 */
	function sq_setStaticSpeedInfo(speedType, basicValue, speedRate, ...) {}
	function sq_covercreateFlash() {}
	function sq_SetEnableCancelSkill() {}
	/**
	 * 获取当前方向的相反方向的枚举值
	 * @returns {integer}
	 */
	function sq_getOppositeDirection() {}
	function sq_ani_getCurrentFrameTime() {}
	function sq_setAttractAimPointMarkPosition() {}
	/**
	 * 获取技能等级
	 * @param {integer} skillIndex 技能编号
	 * @returns {integer} 角色技能等级
	 */
	function sq_getSkillLevel(skillIndex) {}
	function sq_getDashAttackSlideStopFrame() {}
	/**
	 * 创建动画
	 * @param {string} path - 动画路径
	 * @returns {CNRDAnimation} ani对象
	 */
	function sq_createCNRDAnimation(path) {}
	/**
	 * 获取`跳跃`的动画
	 * @returns {CNRDAnimation}
	 */
	function sq_getJumpAni() {}
	function pushAppendage() {}
	/**
	 * 压入被动对象(特效) 的脚本文件
	 * @param {string($file("sqr"))} path - 脚本路径(相对于sqr目录的相对路径)
	 * @param {integer} index - `passiveobject.lst` 中注册的索引编号
	 */
	function pushPassiveObj(path, index) {}
	/**
	 * 获取固伤类的伤害数据
	 * @param {integer} skillIndex 技能编号(int)
	 * @param {integer} skillState 技能状态(int)
	 * @param {integer} skillLevelDataIndex 对应SKL文件动态数据位号(int)
	 * @param {integer} dilution 稀释倍率，读取skl的相应数据，实际伤害=面板攻击力/稀释倍率，数字越大伤害越小，1000=10%，填入-1则不适用
	 * @param {float} ratio 数值的增幅倍率(float)
	 * @returns {float} 技能独立攻击力
	 */
	function sq_getPowerWithPassive(skillIndex, skillState, skillLevelDataIndex, dilution, ratio) {}
	/**
	 * @param {integer} skillIndex 技能编号
	 * @param {integer} state 技能状态
	 * @param {integer} staticOrDynamic 是读[static data] 还是[level data]
	 * @param {integer} startIndex skl 文件对应的起始位
	 * @param {float} ratio 数值的增幅倍率(float)
	 */
	function sq_setAttackPowerWithPassive(skillIndex, state, staticOrDynamic, startIndex, ratio) {}
	/**
	 * 判断是否为我的角色
	 * @returns {boolean} 是否为我的角色
	 */
	function sq_isMyCharacter() {}
	/**
	 * 获取技能经过面板加成后的固伤值
	 * @param {integer} skillIndex 技能索引
	 * @param {integer} sklDataIndex Skl技能数据号位
	 * @returns {integer} 技能经过面板加成后的固伤值
	 */
	function sq_getSkillPower(skillIndex, sklDataIndex) {}
	/**
	 * 获取默认攻击信息
	 * @returns {AttackInfo} 默认攻击信息
	 */
	function sq_getDefaultAttackInfo() {}
	/**
	 * 设置攻击时X轴速度滑动速度率(按方向键的)
	 * @param {integer} speed 速度值
	 */
	function setAttackXAccelFast(speed) {}
	/**
	 * 设置攻击时X轴速度滑动速度(按方向键的)
	 * @param {integer} speed 速度值
	 */
	function setAttackXVelocityFast(speed) {}
	/**
	 * 设置单纯按方向移动(需要配合sq_SetStaticMoveInfo函数一起使用)
	 * @param {integer} moveDirection - 移动方向
	 * @param {integer} chrDirection - 角色朝向
	 */
	function sq_setStaticMoveInfo(moveDirection, chrDirection,...) {}
	/**
	 * 设置攻击时X轴速度滑动速度(不按方向键的)
	 * @param {integer} speed - 速度值
	 */
	function setAttackXVelocity(speed) {}
	function sq_ani_getDelaySum() {}
	function sq_getPos() {}
	/**
	 * 获取技能攻击百分比率
	 * @returns {float} 技能攻击百分比率
	 */
	function sq_getSkillAttackBonusRate() {}
	/**
	* @param {integer} iX
	* @param {integer} iY
	* @param {boolean} bool
	* @returns {integer}
	*/
	function sq_getAttractAimPosX(iX,iY, bool) {}
	/**
	* @param {integer} iX
	* @param {integer} iY
	* @param {boolean} bool
	* @returns {integer}
	*/
	function sq_getAttractAimPosY(iX,iY, bool) {}
	function sq_ani_isKeyFrameFlag() {}
	function sq_drawShadowLayerAnimationInfo() {}
	/**
	 * @returns {CNRDAnimation}
	 */
	function sq_getOverturnAni() {}
	/**
	 * 获取坐下动画
	 * @returns {CNRDAnimation} 动画对象
	 */
	function sq_getSitAni() {}
	/**
	 * 获取移动动画
	 * @returns {CNRDAnimation} 移动动画对象
	 */
	function sq_getMoveAni() {}
	function sq_shakeScreen() {}
	/**
	 * 获取待机动画
	 * @returns {CNRDAnimation} 待机动画对象
	 */
	function sq_getStayAni() {}
	/**
	 * 获取前冲攻击动画
	 * @returns {CNRDAnimation} 前冲攻击动画对象
	 */
	function sq_getDashAttackAni() {}
	/**
	 * 获取普攻动画
	 * @param {integer} index - 普攻序号
	 * @returns {CNRDAnimation} Ani对象
	 */
	function sq_getAttackAni(index) {}
	/**
	 * 获取施放Buff动画
	 * @returns {CNRDAnimation} Buff动画对象
	 */
	function sq_getBuffAni() {}
	/**
	 * 获取拾取物品动画
	 * @returns {CNRDAnimation} Ani对象
	 */
	function sq_getGetItemAni() {}
	/**
	 * 添加状态包
	 * @param {integer} stateId - 状态ID
	 * @param {integer} priority - 优先级
	 * @param {boolean} hasSubState - 是否传值(子状态)，false不传值
	 */
	function sq_addSetStatePacket(stateId, priority, hasSubState) {}
	/**
	 * 获取前冲动画
	 * @returns {CNRDAnimation} 动画对象
	 */
	function sq_getDashAni() {}
	/**
	 * 获取投掷掷出动画
	 * @returns {CNRDAnimation} 投掷掷出动画对象
	 */
	function sq_getThrowShootAni() {}
	/**
	 * 获取投掷准备动画
	 * @returns {CNRDAnimation} 投掷准备动画对象
	 */
	function sq_getThrowChargeAni() {}
	/**
	 * 设置视角移动
	 */
	function sq_setXScroll(...) {}
	/**
	 * 判断技能施放后，是否又按下了技能
	 * @param {integer} index - 技能编号
	 * @returns {integer} 0只按了一次，1技能施放后又按了一次
	 */
	function sq_IsEnterSkill(index) {}
	/**
	 * 设置视角移动开始
	 * @param {integer} XPos X轴坐标
	 * @param {integer} time 移动时间
	 */
	function sq_setXScrollStart(XPos, time) {}
	/**
	 * 移除霸体
	 * @param {integer} id
	 */
	function sq_removeSuperArmor(id=null) {}
	/**
	 * 判断是否可被抓取
	 * @returns {boolean} 是否可抓取
	 */
	function sq_isGrabable() {}
	/**
	 * 设置霸体
	 * @param {integer} superArmor - POD_VAR_SUPERARMOR
	 */
	function sq_setSuperArmor(superArmor) {}
	/**
	 * 获取被动对象
	 * @param {integer} index - 被动对象索引
	 * @returns {CNSquirrelPassiveObject} 被动对象
	 */
	function sq_GetPassiveObject(index) {}
	function sq_getGrabActiveObject() {}
	function sq_getActiveObject() {}
	/**
	* @param {integer} suck_vel
	* @param {integer} suck_vel
	* @param {integer} range
	* @param {integer} p
	*/
	function sq_setAttractAimInfo(suck_vel, suck_vel, range, p){}
	function sq_setParticleAddObject() {}
	function sq_removeAttractAimPointMark() {}
	/**
	 * 获取`跳跃攻击`的动画
	 * @returns {CNRDAnimation}
	 */
	function sq_getJumpAttackAni() {}
	/**
	 * 在这里修改函数 sq_GetAimPosY 的说明
	 * @param {integer} posX
	 * @param {integer} posY
	 * @param {boolean} bool
	 */
	function sq_getAimPosY(posX, posY, bool) {}
	/**
	 * @param {integer} offsetX
	 * @param {integer} posY
	 * @param {integer} vX
	 * @param {integer} vY
	 */
	function sq_addAimPointMark(offsetX, posY, vX, vY) {}
	function sq_setCurrentAnimationThrow() {}
	function sq_setDrawLayerShadow() {}
	function sq_binaryData_writeDword(...) {}
	/**
	 * 获取当前状态的已持续时间(分子状态执行)
	 * @returns {integer} 当前状态的已持续时间
	 */
	function sq_getStateTimer() {}
	function sq_drawCurrentAnimationFrameShadow() {}
	/**
	 * 获取动画的delay总和
	 * @param {CNRDAnimation} currentAni - 目标ani
	 * @param {boolean} bool - 是否结合攻速计算 true=计算攻速/false=不计算攻速
	 * @returns {integer} 返回动画delay
	 */
	function sq_getDelaySum(currentAni, bool) {}
	/**
	 * 获取跳跃起跳时的开始帧
	 * @returns {integer}
	 */
	function sq_getJumpUpStartFrame() {}
	/**
	 * 设置当前动画
	 * @param {integer} animationIndex 动画文件索引
	 */
	function sq_setCurrentAnimation(animationIndex) {}
	/**
	 * 获取`跳跃攻击`的攻击信息
	 * @returns {AttackInfo}
	 */
	function sq_getJumpAttackInfo() {}
	/**
	 * 设置当前独立攻击力
	 * @param {AttackInfo} attackInfo 获取到的攻击信息
	 * @param {integer} power 独立攻击力
	 */
	function sq_setCurrentAttackPower(attackInfo, power) {}
	/**
	 * 获取技能当前lv的[static data]数据
	 * @param {integer} skill 技能编号
	 * @param {integer} staticIndex static data数据所在位置，从0开始
	 * @returns {integer} 返回对应位置static data数据
	 */
	function sq_getIntData(skill, staticIndex) {}
	/**
	 * 获取当前技能及当前lv的[static data]数据
	 * @variation sq_getIntData
	 * @param {integer} staticIndex static data数据所在位置，从0开始
	 * @returns {integer} 返回对应位置static data数据
	 */
	function sq_getIntData1(staticIndex) {}
	/**
	 * 设置视角移动停止
	 * @param {integer} time 移动时间
	 */
	function sq_setXScrollStop( time) {}
	/**
	 * 设置方向
	 * @param {integer} direction 枚举值
	 */
	function sq_setDirection(direction) {}
	/**
	 * 推送一个状态到角色，改变或新增其行为
	 * @param {string($file("sqr"))} filePath - 文件路径
	 * @param {string} sklName - skl文件的技能名称,例如 `EnableFinishAttack.skl` 中的EnableFinishAttack
	 * @param {integer} state 状态编号(如果是新增的技能可以随便写，只要不冲突)
	 * @param {integer} skillIndex - 技能编号(可以填-1，代表不指定特定的某个技能)
	 */
	function pushState(filePath, sklName, state, skillIndex) {}
	function sq_resetStateTimer() {}
		/**
	 * 停止移动
	 */
	function sq_stopMove() {}
	function sq_getMyObject() {}
	function sq_setParticleRestart() {}
	function sq_createFlash() {}
	function sq_ani_SetCurrentTimeByFrame() {}
	/**
	 * 获取倒地动画
	 * @returns {CNRDAnimation} 下蹲动画对象
	 */
	function sq_getDownAni() {}
	function sq_binaryData_writeBool() {}
	/**
	 * 获取发送的状态
	 * @returns {integer} 发送状态
	 */
	function sq_getSendState() {}
	/**
	 * 清除该对象的数组，清除完后 可以重新压入 数据 sq_IntVectPush(5) 提取数据只能从 onSetState_ 回调函数中的 datas中提取 sq_GetVectorData(datas, 0)  可以获得之前压入的5
	 */
	function sq_IntVectClear() {}
		/**
	 * 获取储存数据组,可以简单理解成一个 数组  但是这个数组只能 在onSetState_下调用 用于在不同生命周期函数中 来回访问
	 * @param {any} datas
	 * @param {integer} index
	 * @returns {integer} 返回指定索引的成员
	 */
	function sq_getVectorData(datas,index) {}
	function sq_SAFE_DELETE() {}
	/**
	 * 判断MP是否足够施放指定技能
	 * @param {integer} skillIndex - 技能ID
	 * @returns {boolean} 是否足够
	 */
	function sq_IsinEnoughMp(skillIndex) {}
	/**
	 * 设置当前攻击信息的浮空力
	 * @param {AttackInfo} attackInfo
	 * @param {integer} upForce
	 * @example 示例
	 * ```
	 * local attackInfo = sq_GetCurrentAttackInfo(obj);
	 * obj.sq_setCurrentAttackUpForce(attackInfo,500);
	 * ```
	 */
	function sq_setCurrentAttackUpForce(attackInfo, upForce) {}
	/**
	 * 角色设置寻找到的新的可以移动的位置(防止卡墙)
	 * @param {integer} x 起始寻找的x坐标
	 * @param {integer} y 起始寻找的y坐标
	 * @param {integer} xRange 寻找的x坐标范围
	 * @param {integer} yRange 寻找的y坐标范围
	 * @param {integer} offset 寻找的偏移
	 */
	function sq_setfindNearMovablePos(x, y, xRange, yRange, offset) {}
	function sq_getLayerCurrentAnimation() {}
	function sq_setMoveDirection(...) {}
	/**
	* @param {float} rate
	*/
	function sq_ani_setSpeedRate(rate) {}
	/**
	 * 获取当前动画
	 * @returns {CNRDAnimation} 当前动画对象
	 */
	function sq_getCurrentAni() {}
	/**
	* @param {integer} direction
	*/
	function sq_setCurrentDirection(direction) {}
	function sq_ani_clearKeyFrameFlag() {}
	function sq_getAutoLayerWorkAnimation() {}
	function sq_removeAimPointMark() {}

	/** @type {CNTimer} */
	sq_timer_ = 0;
}