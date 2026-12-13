/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 基本ap类 */
class IRDAppendage {
	/**
	* 获取剩余有效时间?
	* @returns {integer}
	*/
	function getValidTime(){}
	/**
	 * 设置附属物的有效时间
	 * @param {integer} time 有效时间(毫秒)
	 */
	function setValidTime(time) {}
	/**
	 * 判断有效性
	 * @returns {boolean} 是否有效
	 */
	function isValid() {}
	/**
	 * 设置有效性
	 * @param {boolean} enable true/打开  false/关闭
	 */
	function setValid(enable) {}
	/**
	 * 获取AP的信息 用于设置持续时间 和查询持续时间
	 * @returns {IRDAppendage} 返回AP信息
	 */
	function getAppendageInfo() {}
	function isPause() {}
	/**
	 * 获取AP的计时器
	 * @returns {CNTimer}  返回一个计时器类 计时器类 可以通过appendage.getTimer().Get()  可以获取当前AP已经持续了多长时间
	 */
	function getTimer() {}
	/**
	 * 获取父级对象
	 * @returns {CNRDObject} obj : 获取APD的对象
	 */
	function getParent() {}
	/**
	 * @param {integer} buffCause 常量
	 * @param {integer} job 职业编号
	 * @param {integer} skillIndex
	 * @param {integer} skillLevel
	 */
	function setAppendCauseSkill(buffCause, job, skillIndex, skillLevel) {}
	function setPause() {}
	/**
	 * 获取ap的源对象
	 * @returns {IRDSQRCharacter} 源对象
	 */
	function getSource() {}

	/**
	 * @type {CSQCommonVarlist}
	 */
	sq_var = 0;
}

class CNRDAuraMaster extends IRDAppendage {}

class CNSquirrelAuraMaster extends CNRDAuraMaster {}

class CNAttractionForceAura extends CNRDAuraMaster {}

class CNAuraMasterAttract extends CNRDAuraMaster {
	function setAttractionInfo() {}
}

class CNChangeHp extends IRDAppendage {}

class CNHpMaxUp extends IRDAppendage {}

class CNOcularSpectrum extends IRDAppendage {
	function endCreateSpectrum() {}
}

class CNSimpleChangeStatus extends IRDAppendage {
	function sq_AddChangeStatus(...) {}
	/**
	 * @param {CNSquirrelAppendage} ap
	 * @param {CNRDObject} obj1
	 * @param {CNRDObject} obj2
	 * @param {boolean} isBuff
	 */
	function sq_Append(ap, obj1, obj2, isBuff) {}
	/**
	 * @variation sq_Append
	 * @param {CNSquirrelAppendage} ap
	 * @param {CNRDObject} obj1
	 * @param {CNRDObject} obj2
	 */
	function sq_Append1(ap, obj1, obj2) {}
	function clearParameter() {}
	/**
	 * @param {integer} changeStatusCause CHANGE_STATUS_TYPE
	 * @param {boolean} bool
	 * @param {float} value
	 */
	function addParameter(changeStatusCause, bool, value) {}
}


/**
 * ap类
 * @global
 * @exports
 */
class CNSquirrelAppendage extends IRDAppendage {
	/**
	 * 添加一个更改Hp的apd
	 * @param {string} name 自定义的名称
	 * @param {CNRDObject} sourceObj Apd对象
	 * @param {CNRDObject} targetObj 作用对象
	 * @param {integer} type 是否显示恢复数值 0/不显示 1/显示
	 * @param {float} hp 恢复的数值
	 * @param {integer} hpTime 恢复到恢复完成的总量时间
	 */
	function sq_AddCNChangeHp(name, sourceObj, targetObj, type, hp, hpTime) {}
	/**
	 * 得到一个设置当前最大Hp的apd
	 * @param {string} name 自定义的名称
	 * @returns {CNSquirrelAppendage} 返回一个apd对象
	 */
	function sq_getHpMaxUp(name) {}
	/**
	 * 移除对象路径内的apd附属物
	 * @param {CNRDObject} obj 获取APD的对象
	 * @param {string($file("sqr"))} path Sqr文件夹下的路径  如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 */
	function sq_RemoveAppendage(obj = null, path = null) {}
	function sq_AddChangeStatus(...) {}
	/**
	 * 获取技能ID
	 * @returns {integer} 技能ID
	 */
	function sq_GetSkillIndex() {}
	/**
	 * 添加动画效果——图层在人物前
	 * @param {string($file)} Anipath 动画文件路径
	 */
	function sq_AddEffectFront(Anipath) {}
	/**
	 * 设置技能ID
	 * @param {integer} index 技能ID
	 */
	function sq_SetSkillIndex(index) {}
	/**
	 * 获取apd的后图层光环动画ani
	 * @param {integer} index 按照sq_AddEffectFront的上下顺序，从0开始计算的数字
	 * @returns {CNRDAnimation}
	 */
	function sq_GetBackAnimation(index) {}
	/**
	 * 设置附属物的有效时间
	 * @param {integer} time 有效时间(毫秒)
	 */
	function sq_SetValidTime(time) {}

	/**
	 * 获取附属物更改的状态
	 * @param {string} name 自定义的名称  如："FallingSoulMagic"
	 * @returns {CNSimpleChangeStatus} 返回一个CNSimpleChangeStatus对象
	 */
	function sq_getChangeStatus(name) {}
	/**
	 * 添加视觉残影效果
	 * @param {string} name 自定义的名称  如："ocularSpectrum"
	 * @param {CNRDObject} sourceObj Apd对象
	 * @param {CNRDObject} targetObj 作用对象
	 * @param {integer} value
	 */
	function sq_AddOcularSpectrum(name, sourceObj, targetObj, value) {}
	/**
	 * 获取视觉残影效果
	 * @param {string} name 自定义的名称  如："ocularSpectrum"
	 * @returns {CNSquirrelAppendage} 返回一个apd对象
	 */
	function sq_GetOcularSpectrum(name) {}
	/**
	 * 判断对象是否有该路径的apd附属物
	 * @param {CNRDObject} obj 获取APD的对象
	 * @param {string($file("sqr"))} path Sqr文件夹下的路径  如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {boolean} 有返回true 没有返回false
	 */
	function sq_IsAppendAppendage(obj, path) {}
	/**
	 * 设置打开buff图标
	 * @param {boolean} enable true/打开  false/关闭
	 */
	function setEnableIsBuff(enable) {}
	/**
	 * 获取光环的主人
	 * @param {string} name 自定义名称
	 * @returns {CNSquirrelAppendage} 返回一个apd对象
	 */
	function sq_getAuraMaster(name) {}
	/**
	 * @param {CNSquirrelAppendage} ap
	 * @param {CNRDObject} obj1
	 * @param {CNRDObject} obj2
	 * @param {boolean} isBuff
	 */
	function sq_Append(ap, obj1, obj2, isBuff) {}
	/**
	 * @variation sq_Append
	 * @param {CNSquirrelAppendage} ap
	 * @param {CNRDObject} obj1
	 * @param {CNRDObject} obj2
	 */
	function sq_Append1(ap, obj1, obj2) {}
	/**
	 * @param {string} tag
	 * @returns {CNSquirrelAppendage}
	 */
	function sq_getSquirrelAuraMaster(tag) {}
	/**
	 * 获取矢量
	 * @param {string} name 唯一字符串标识名称
	 * @returns {CSQCommonVarlist}
	 */
	function getVar(name = "") {}
	/**
	 * 设置apd状态
	 * @param {integer} index 状态ID
	 * @param {integer} vector 矢量
	 */
	function setState(index, vector) {}
	/**
	 * 删除Apd附属物
	 */
	function sq_DeleteAppendages() {}
	/**
	 * 删除动画效果——图层在人物前
	 */
	function sq_DeleteEffectBack() {}
	/**
	 * 设置buff图标图片
	 * @param {integer} imgIndex 显示的图片指向
	 */
	function setBuffIconImage(imgIndex) {}
	/**
	 * 添加函数声明(ap中使用)
	 * @param {string} name 函数类型的名称，例如proc,drawAppend,onEnd....
	 * @param {string} funcName 自定义的函数名
	 */
	function sq_AddFunctionName(name, funcName) {}
	/**
	 * 获取一个更改Hp的apd
	 * @param {string} Name 自定义的名称
	 * @returns {CNSquirrelAppendage} 返回一个apd对象
	 */
	function sq_GetCNChangeHp(Name) {}
	/**
	 * 判断是否结束
	 * @returns {boolean} 是否结束
	 */
	function isEnd() {}
	/**
	 * 获取apd的来源角色目标
	 * @returns {IRDSQRCharacter} 返回一个角色对象
	 */
	function sq_GetSourceChrTarget() {}
	/**
	 * 添加光环主人
	 * @param {string} name 自定义名称
	 * @param {CNRDObject} sourceObj 获取APD的对象
	 * @param {CNRDObject} targetObj 作用对象
	 * @param {integer} duration 持续时间
	 * @param {integer} param1 未知参数1
	 * @param {integer} param2 未知参数2
	 * @param {integer} param3 未知参数3
	 */
	function sq_AddAuraMaster(name, sourceObj, targetObj, duration, param1, param2, param3) {}
	/**
	 * 添加动画效果——图层在人物后
	 * @param {string($file)} Anipath 动画路径
	 */
	function sq_AddEffectBack(Anipath) {}
	/**
	 * 添加Apd编号(使其与其他apd不冲突)
	 * @param {CNSquirrelAppendage} appendage : Apd对象
	 * @param {CNRDObject} obj : 附加APD的对象
	 * @param {CNRDObject} source : APD的源对象
	 * @param {integer} APID : 自定义数字，建议150以上随机不冲突就好
	 * @param {boolean} bool : 未知参数
	 */
	function sq_AppendAppendageID(appendage, obj, source, APID, bool) {}
	/**
	 * 获取apd的前图层光环动画ani
	 * @param {integer} index 按照sq_AddEffectFront的上下顺序，从0开始计算的数字
	 * @returns {CNRDAnimation} 返回一个ani对象
	 */
	function sq_GetFrontAnimation(index) {}
	/**
	 * 添加最大生命值提升的apd
	 * @param {string} Name 自定义名称
	 * @param {CNRDObject} sourceObj 获取APD的对象
	 * @param {CNRDObject} targetObj 作用对象
	 * @param {integer} param 未知
	 * @param {integer} param1 未知参数1
	 * @param {integer} param2 未知参数2
	 */
	function sq_AddHpMaxUp(Name, sourceObj, targetObj, param, param1, param2) {}
	/**
	 * 删除Apd附属物
	 * @param {string} tag
	 * @param {CNRDObject} obj1
	 * @param {CNRDObject} obj2
	 * @param {integer} range
	 * @param {integer} int1
	 * @param {integer} int2
	 * @param {integer} int3
	 */
	function sq_AddSquirrelAuraMaster(tag, obj1, obj2, range, int1, int2, int3) {}
	/**
	 * 获取apd附属物
	 * @param {CNRDObject} obj 获取APD的对象
	 * @param {string($file("sqr"))} path Sqr文件夹下的路径  如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {CNSquirrelAppendage} 返回一个apd对象
	 */
	function sq_GetAppendage(obj, path) {}
	/**
	 * 添加apd附属物
	 * @param {CNRDObject} parent Apd的父对象
	 * @param {CNRDObject} source Apd的源对象
	 * @param {integer} skillIndex 技能编号(也可以是-1)
	 * @param {boolean} bool1 该Apd是否可以叠加(true/可叠加、false/不可叠加)
	 * @param {string($file("sqr"))} path Sqr文件夹下的路径  如："Character/ATMage/PushOut/ap_PushOut.nut"
	 * @param {boolean} Bool2 该Apd的有效性(true/有效、false/不生效)
	 * @returns {CNSquirrelAppendage}
	 */
	function sq_AppendAppendage(parent, source, skillIndex, bool1, path, Bool2) {}
	/**
	 * 添加更改状态的附属ID(常用于buff增益效果)
	 * @param {CNRDObject} sourceObj 需要先获取：sq_getChangeStatus
	 * @param {CNRDObject} targetObj 作用对象
	 * @param {integer} time 持续时间/毫秒
	 * @param {integer} changeStatus 增益的项目(常量)，例如：CHANGE_STATUS_TYPE_PHYSICAL_ATTACK < -  0 //力量
	 * @param {boolean} bool 是否百分比乘算
	 * @param {integer} value 增益的数值
	 * @param {integer} apId 自定义数字，建议150以上随机不冲突就好
	 */
	function sq_AddChangeStatusAppendageID(sourceObj, targetObj, time, changeStatus, bool, value, apId) {}
	/**
	 * 删除动画效果——图层在人物前
	 */
	function sq_DeleteEffectFront() {}
}