/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 附加效果信息。通过 IRDAppendage.getAppendageInfo() 取得。
 */
class AppendageInfo {
	/**
	 * 读取附加效果中保存的有效时长。计算剩余时间还需考虑已过时间。
	 * @returns {integer} 有效时长
	 */
	function getValidTime() {}

	/**
	 * 更新附加效果保存的有效时长。
	 * @param {integer} duration - 有效时长，单位为毫秒
	 * @returns {void}
	 */
	function setValidTime(duration) {}

	/**
	 * 附加效果所在的活动对象。
	 * @type {IRDActiveObject}
	 */
	parent_ = null

	/**
	 * 记录附加效果已经过时间的计时器。
	 * @type {CNTimer}
	 */
	useTimer_ = null

	/**
	 * 产生附加效果的碰撞对象。
	 * @type {IRDCollisionObject}
	 */
	source_ = null

	/**
	 * 是否自动销毁附加效果。
	 * @type {boolean}
	 */
	isAutoDestroy_ = false

	/**
	 * 与附加效果关联的物品索引。
	 * @type {integer}
	 */
	itemIndex_ = 0
}

/**
 * Lua 附加效果对象。sq_GetParent、sq_SetValid 等全局函数使用这个类型。
 */
class CNLuaAppendage {}

/**
 * 附加效果的基类。通过 getAppendageInfo() 访问有效时长等信息。
 */
class IRDAppendage {
	/**
	 * 设置有效性。
	 * @param {boolean} enable - true/打开 false/关闭
	 * @returns {void}
	 */
	function setValid(enable) {}

	/**
	 * 判断有效性。
	 * @returns {boolean} 是否有效
	 */
	function isValid() {}

	/**
	 * 切换附加效果的暂停状态。
	 * @param {boolean} paused - 是否暂停
	 * @returns {void}
	 */
	function setPause(paused) {}

	/**
	 * 查询附加效果是否暂停。
	 * @returns {boolean}
	 */
	function isPause() {}

	/**
	 * 获取父级对象。
	 * @returns {IRDActiveObject} 没有对应对象时返回 null。
	 */
	function getParent() {}

	/**
	 * 获取ap的源对象。
	 * @returns {IRDCollisionObject} 没有对应对象时返回 null。
	 */
	function getSource() {}

	/**
	 * 取得附加效果信息。有效时长通过返回对象的 getValidTime 和 setValidTime 读写。
	 * @returns {AppendageInfo} 附加效果信息。没有对应对象时返回 null。
	 */
	function getAppendageInfo() {}

	/**
	 * 记录该附加效果来自哪个技能。
	 * @param {integer} cause - 附加原因编号
	 * @param {integer} job - 职业编号
	 * @param {integer} skillId - 技能编号
	 * @param {integer} level - 技能等级
	 * @returns {void}
	 */
	function setAppendCauseSkill(cause, job, skillId, level) {}

	/**
	 * 获取AP的计时器。
	 * @returns {CNTimer} 返回一个计时器类 计时器类 可以通过appendage.getTimer().Get() 可以获取当前AP已经持续了多长时间。没有对应对象时返回 null。
	 */
	function getTimer() {}
}

/**
 * 保存能力值调整项的附加效果。
 */
class CNChangeStatus extends IRDAppendage {
	/**
	 * 清空已添加的属性调整参数。
	 * @returns {void}
	 */
	function clearParameter() {}

	/**
	 * 添加一项属性调整参数。
	 * @param {integer} status - 变化的属性编号
	 * @param {boolean} mode - 调整方式开关
	 * @param {float} value - 调整数值
	 * @returns {void}
	 */
	function addParameter(status, mode, value) {}
}

/**
 * 调整 HP、MP 上限的附加效果。
 */
class CNHpMaxUp extends IRDAppendage {}

/**
 * 使用 CNChangeStatus 参数的属性调整效果。
 */
class CNSimpleChangeStatus extends CNChangeStatus {
	/**
	 * 重载 1  `sq_Append(CNRDObject parent, CNRDObject source)`
	 * 将属性调整效果附加到活动对象。
	 * - parent  承受效果的活动对象
	 * - source  产生效果的碰撞对象
	 *
	 * 重载 2  `sq_Append(CNRDObject parent, CNRDObject source, integer apid)`
	 * 将指定 APID 的属性调整效果附加到活动对象。
	 * - parent  承受效果的活动对象
	 * - source  产生效果的碰撞对象
	 * - apid  附加效果编号
	 *
	 * 重载 3  `sq_Append(CNRDObject parent, CNRDObject source, integer apid, integer itemIndex, IRDAppendage appendage)`
	 * 附加属性调整效果并关联另一附加实例。
	 * - parent  承受效果的活动对象
	 * - source  产生效果的碰撞对象
	 * - apid  附加效果编号
	 * - itemIndex  关联物品的索引
	 * - appendage  与本效果关联的附加实例
	 *
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @returns {void}
	 */
	function sq_Append(parent, source, ...) {}

	/**
	 * 添加一项属性变化。
	 * @param {integer} status - 变化的属性编号
	 * @param {boolean} mode - 调整方式开关
	 * @param {float} value - 调整数值
	 * @returns {CNChangeStatus} 没有对应对象时返回 null。
	 */
	function sq_AddChangeStatus(status, mode, value) {}
}

/**
 * 带吸引力的光环效果，脚本直接继承 IRDAppendage。
 */
class CNAttractionForceAura extends IRDAppendage {}

/**
 * 光环的管理对象。
 */
class CNRDAuraMaster extends IRDAppendage {}

/**
 * 改变 HP 的附加效果。
 */
class CNChangeHp extends IRDAppendage {}

/**
 * 管理吸引效果的光环对象。
 */
class CNAuraMasterAttract extends CNRDAuraMaster {
	/**
	 * 设置光环的吸引速度和范围。
	 * @param {integer} speedX - 沿X轴吸引的速度
	 * @param {integer} speedY - 沿Y轴吸引的速度
	 * @param {integer} range - 以光环来源为中心的作用范围
	 * @param {integer} reserved - 保存到光环上的整数，范围判定和吸引位移计算均不使用此值
	 * @returns {void}
	 */
	function setAttractionInfo(speedX, speedY, range, reserved) {}
}

/**
 * 脚本使用的光环管理对象。
 */
class CNSquirrelAuraMaster extends CNRDAuraMaster {}

/**
 * 由 Squirrel 脚本控制的附加效果。
 * @global
 * @exports
 */
class CNSquirrelAppendage extends IRDAppendage {
	/**
	 * 在全局回调 `sq_AddFunctionName(appendage)` 中，把当前附加效果的事件绑定到脚本函数。
	 * 例如 `appendage.sq_AddFunctionName("proc", "updateEffect")` 会在更新时调用 `updateEffect(appendage)`。
	 * - 生命周期包括 onStart、proc、onEnd、isEnd、onVaildTimeEnd、onStartMap、onDestroyObject
	 * - 动画与绘制包括 prepareDraw、isDrawAppend、drawAppend、onParentKeyFrameFlag、onSourceKeyFrameFlag
	 * - 战斗与状态包括 onAttackParent、onDamageParent、onApplyHpDamage、getImmuneTypeDamageRate、onSetHp、onChangeState
	 * @param {string} name - 事件键，区分大小写，有效时间届满事件使用 onVaildTimeEnd
	 * @param {string} funcName - 处理该事件的脚本函数名，参数由事件键决定
	 * @returns {void}
	 */
	function sq_AddFunctionName(name, funcName) {}

	/**
	 * 添加动画效果——图层在人物前。
	 * @param {string($file)} Anipath - 动画文件路径
	 * @returns {void}
	 */
	function sq_AddEffectFront(Anipath) {}

	/**
	 * 添加动画效果——图层在人物后。
	 * @param {string($file)} Anipath - 动画路径
	 * @returns {void}
	 */
	function sq_AddEffectBack(Anipath) {}

	/**
	 * 按名称添加属性调整效果。
	 * @param {string} name - 查询效果时使用的名称
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @param {integer} duration - 效果持续时间，单位为毫秒
	 * @param {integer} status - 要调整的能力值类型
	 * @param {boolean} percentage - 是否按百分比调整
	 * @param {integer} value - 要增加或减少的数值
	 * @returns {CNChangeStatus} 没有对应对象时返回 null。
	 */
	function sq_AddChangeStatus(name, parent, source, duration, status, percentage, value) {}

	/**
	 * 按名字取得属性变化附加效果。
	 * @param {string} name - 创建效果时使用的名字
	 * @returns {CNChangeStatus} 没有对应对象时返回 null。
	 */
	function sq_getChangeStatus(name) {}

	/**
	 * 设置附属物的有效时间。
	 * @param {integer} time - 有效时间(毫秒)
	 * @returns {void}
	 */
	function sq_SetValidTime(time) {}

	/**
	 * 设置附加效果的状态和附带数据。状态编号改变时，onChangeState 依次接收附加效果、原状态、新状态和数据向量。
	 * @param {integer} state - 状态编号
	 * @param {IntVector} data - 传给状态的整数向量
	 * @returns {void}
	 */
	function setState(state, data) {}

	/**
	 * 判断是否结束。
	 * @returns {boolean} 是否结束
	 */
	function isEnd() {}

	/**
	 * 获取apd附属物。
	 * @param {CNRDObject} obj - 获取APD的对象
	 * @param {string($file("sqr"))} path - Sqr文件夹下的路径 如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {CNSquirrelAppendage} 返回一个apd对象。没有对应对象时返回 null。
	 */
	function sq_GetAppendage(obj, path) {}

	/**
	 * 判断对象是否有该路径的apd附属物。
	 * @param {CNRDObject} obj - 获取APD的对象
	 * @param {string($file("sqr"))} path - Sqr文件夹下的路径 如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {boolean} 有返回true 没有返回false
	 */
	function sq_IsAppendAppendage(obj, path) {}

	/**
	 * 根据脚本路径创建附加效果并附加到目标。
	 * @param {CNRDObject} parent - 承受效果的对象
	 * @param {CNRDObject} source - 产生效果的对象
	 * @param {integer} skillIndex - 关联的技能编号，无指定技能时可传-1
	 * @param {boolean} stackable - 是否允许同一效果叠加
	 * @param {string($file("sqr"))} path - 附加效果脚本在sqr目录下的相对路径
	 * @param {boolean} valid - 创建后是否立即生效
	 * @returns {CNSquirrelAppendage} 创建的脚本附加效果。没有对应对象时返回 null。
	 */
	function sq_AppendAppendage(parent, source, skillIndex, stackable, path, valid) {}

	/**
	 * 移除对象路径内的apd附属物。
	 * @param {CNRDObject} obj - 获取APD的对象
	 * @param {string($file("sqr"))} path - Sqr文件夹下的路径 如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {void}
	 */
	function sq_RemoveAppendage(obj, path) {}

	/**
	 * 重载 1  `sq_Append(IRDAppendage appendage, CNRDObject parent, CNRDObject source)`
	 * 将已有的附加效果应用到活动对象。
	 * - appendage  要应用的附加实例
	 * - parent  承受效果的活动对象
	 * - source  产生效果的碰撞对象
	 *
	 * 重载 2  `sq_Append(IRDAppendage appendage, CNRDObject parent, CNRDObject source, boolean isBuff)`
	 * 应用附加效果并指定增益标志。
	 * - appendage  要应用的附加实例
	 * - parent  承受效果的活动对象
	 * - source  产生效果的碰撞对象
	 * - isBuff  是否标记为增益效果
	 *
	 * @param {IRDAppendage} appendage - 要应用的附加实例
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @returns {void}
	 */
	function sq_Append(appendage, parent, source, ...) {}

	/**
	 * 按 APID 添加属性调整效果。
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @param {integer} duration - 效果持续时间，单位为毫秒
	 * @param {integer} status - 要调整的能力值类型
	 * @param {boolean} percentage - 是否按百分比调整
	 * @param {integer} value - 要增加或减少的数值
	 * @param {integer} apid - 附加效果编号
	 * @returns {CNChangeStatus} 没有对应对象时返回 null。
	 */
	function sq_AddChangeStatusAppendageID(parent, source, duration, status, percentage, value, apid) {}

	/**
	 * 删除动画效果——图层在人物前。
	 * @returns {void}
	 */
	function sq_DeleteEffectFront() {}

	/**
	 * 删除动画效果——图层在人物前。
	 * @returns {void}
	 */
	function sq_DeleteEffectBack() {}

	/**
	 * 删除Apd附属物。
	 * @returns {void}
	 */
	function sq_DeleteAppendages() {}

	/**
	 * 获取apd的前图层光环动画ani。
	 * @param {integer} index - 按照sq_AddEffectFront的上下顺序，从0开始计算的数字
	 * @returns {CNRDAnimation} 返回一个ani对象。没有对应对象时返回 null。
	 */
	function sq_GetFrontAnimation(index) {}

	/**
	 * 获取apd的后图层光环动画ani。
	 * @param {integer} index - 按照sq_AddEffectFront的上下顺序，从0开始计算的数字
	 * @returns {CNRDAnimation} 没有对应对象时返回 null。
	 */
	function sq_GetBackAnimation(index) {}

	/**
	 * 设置技能ID。
	 * @param {integer} index - 技能ID
	 * @returns {void}
	 */
	function sq_SetSkillIndex(index) {}

	/**
	 * 获取技能ID。
	 * @returns {integer} 技能ID
	 */
	function sq_GetSkillIndex() {}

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
	 * 应用已有附加效果并指定 APID 和增益标志。
	 * @param {IRDAppendage} appendage - 要应用的附加实例
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @param {integer} apid - 附加效果编号
	 * @param {boolean} isBuff - 是否标记为增益效果
	 * @returns {void}
	 */
	function sq_AppendAppendageID(appendage, parent, source, apid, isBuff) {}

	/**
	 * 创建吸引光环，按名称保存。
	 * @param {string} name - 光环查询名，同时用作 isInAuraRange_、enableAuraEffect_ 和 disableAuraEffect_ 的回调后缀
	 * @param {CNRDObject} parent - 承载光环的活动对象
	 * @param {CNRDObject} source - 产生光环的碰撞对象
	 * @param {integer} range - 光环作用范围
	 * @param {integer} targetFlags - 目标筛选位标志，可按位或组合，0x10定时扫描活动对象，0x02扫描时排除承载者，0x20启动时尝试加入承载者
	 * @param {integer} interval - 扫描间隔（毫秒）
	 * @param {integer} duration - 光环有效时长（毫秒），非零时启用计时
	 * @returns {CNAuraMasterAttract} 新建的吸引光环管理对象。没有对应对象时返回 null。
	 */
	function sq_AddAuraMaster(name, parent, source, range, targetFlags, interval, duration) {}

	/**
	 * 按名称取得已添加的吸引光环管理对象。
	 * @param {string} name - 调用sq_AddAuraMaster时使用的名称
	 * @returns {CNAuraMasterAttract} 没有对应对象时返回 null。
	 */
	function sq_getAuraMaster(name) {}

	/**
	 * 获取apd的来源角色目标。
	 * @returns {IRDCharacter} 没有对应对象时返回 null。
	 */
	function sq_GetSourceChrTarget() {}

	/**
	 * 添加随时间改变 HP 的附加效果。
	 * @param {string} name - 查询效果时使用的名称
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @param {integer} reserved - 保留整数，需要传入，当前实现未用它控制数字显示
	 * @param {float} hp - 生命值变化量
	 * @param {integer} duration - 完成生命值变化的时间
	 * @returns {CNChangeHp} 新建的HP变化效果。没有对应对象时返回 null。
	 */
	function sq_AddCNChangeHp(name, parent, source, reserved, hp, duration) {}

	/**
	 * 按名称取得改变 HP 的附加效果。
	 * @param {string} name - 添加效果时使用的名称
	 * @returns {CNChangeHp} 没有对应对象时返回 null。
	 */
	function sq_GetCNChangeHp(name) {}

	/**
	 * 设置buff图标图片。
	 * @param {integer} imgIndex - 显示的图片指向
	 * @returns {void}
	 */
	function setBuffIconImage(imgIndex) {}

	/**
	 * 设置打开buff图标。
	 * @param {boolean} enable - true/打开 false/关闭
	 * @returns {void}
	 */
	function setEnableIsBuff(enable) {}

	/**
	 * 创建脚本光环，按名称保存。
	 * @param {string} name - 查询光环时使用的名称
	 * @param {CNRDObject} parent - 承载光环的活动对象
	 * @param {CNRDObject} source - 产生光环的碰撞对象
	 * @param {integer} range - 光环作用范围
	 * @param {integer} targetFlags - 目标筛选位标志，可按位或组合，0x10定时扫描活动对象，0x02扫描时排除承载者，0x20启动时尝试加入承载者
	 * @param {integer} interval - 扫描间隔（毫秒）
	 * @param {integer} duration - 光环有效时长（毫秒），非零时启用计时
	 * @returns {CNSquirrelAuraMaster} 新建的脚本光环管理对象。没有对应对象时返回 null。
	 */
	function sq_AddSquirrelAuraMaster(name, parent, source, range, targetFlags, interval, duration) {}

	/**
	 * 按名称查找脚本光环管理对象。
	 * @param {string} name - 创建光环时使用的名字
	 * @returns {CNSquirrelAuraMaster} 没有对应对象时返回 null。
	 */
	function sq_getSquirrelAuraMaster(name) {}

	/**
	 * 创建调整 HP、MP 上限的附加效果，重算上限时按变化前的比例换算当前值。
	 * @param {string} name - 查询效果时使用的名称
	 * @param {CNRDObject} parent - 承受效果的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @param {integer} duration - 附加效果有效时长
	 * @param {integer} hpBonus - HP上限的基础增加量，结算时还会应用角色系数
	 * @param {integer} mpBonus - MP上限的基础增加量
	 * @returns {CNHpMaxUp} 新建的上限调整效果。没有对应对象时返回 null。
	 */
	function sq_AddHpMaxUp(name, parent, source, duration, hpBonus, mpBonus) {}

	/**
	 * 按名称取得调整 HP、MP 上限的附加效果。
	 * @param {string} name - 调用sq_AddHpMaxUp时使用的名称
	 * @returns {CNHpMaxUp} 没有对应对象时返回 null。
	 */
	function sq_getHpMaxUp(name) {}

	/**
	 * 按名称取得视觉残影附加效果。
	 * @param {string} name - 调用sq_AddOcularSpectrum时使用的名称
	 * @returns {CNOcularSpectrum} 没有对应对象时返回 null。
	 */
	function sq_GetOcularSpectrum(name) {}

	/**
	 * 创建视觉残影效果并初始化三组残影参数。
	 * @param {string} name - 用于查找效果的名称
	 * @param {CNRDObject} parent - 显示残影的活动对象
	 * @param {CNRDObject} source - 产生效果的碰撞对象
	 * @param {integer} duration - 残影的持续时间，与sq_SetParameterOcularSpectrum的时间参数对应
	 * @returns {CNOcularSpectrum} 没有对应对象时返回 null。
	 */
	function sq_AddOcularSpectrum(name, parent, source, duration) {}

	/**
	 * 脚本对象保存的通用变量表。
	 * @type {CSQCommonVarlist}
	 */
	sq_var = null
}

/**
 * 视觉残影附加效果。
 */
class CNOcularSpectrum extends IRDAppendage {
	/**
	 * 停止生成新的残影。
	 * @returns {void}
	 */
	function endCreateSpectrum() {}
}
