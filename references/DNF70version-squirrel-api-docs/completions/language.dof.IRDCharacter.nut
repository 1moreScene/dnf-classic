/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */


/** 基本角色类 */
class IRDCharacter extends IRDActiveObject {
	/**
	 * 获取该角色施法动作时的状态编号
	 * @returns {integer}
	 */
	function getThrowElement() {}
	/**
	 * 处理获取物品
	 */
	function procGetItem() {}
	function flushCommandEnable() {}
	function flushSkillParameter() {}
	/**
	 * 设置这是一个可以自定义选择效果的技能
	 * @param {boolean} bool
	 */
	function setIsCustomSelectSkill(bool) {}
	/**
	 * 设置队伍(只对玩家角色有效)
	 * @param {integer} team 队伍编号(int) 0/100/200
	 */
	function setTeam(team) {}
	/**
	 * 获取对象的武器类型
	 * @returns {integer} 类型id
	 */
	function getWeaponSubType() {}
	/**
	 * 每次记录按下键时 就增加一次连续输入
	 */
	function addRapidInput() {}
	/**
	 * 判断是否处于技能不可使用的map房间中
	 * @returns {boolean} 是否处于技能不可使用的map房间中
	 */
	function isInActiveSkillBlockedMap() {}
	/**
	 * 设置按键检查器
	 * @param {CNRDCommandChecker} cmdChecker - 按键检查器对象
	 */
	function setCommandChecker(cmdChecker) {}
	/** 获取按键检查器
	 * @returns {CNRDCommandChecker} 按键检查器对象
	 */
	function getCommandChecker() {}
	/**
	 * 获取鼠标点击的道具
	 * @returns {CNRDItemObject} item_obj
	 */
	function getOverItemObject() {}
	/**
	 * 获取连续的按键信息
	 * @returns {integer} 连续按键次数
	 */
	function getRapidInputFrequency() {}
	/**
	 * 获取技能管理器
	 * @returns {CNRDSkillManager} 技能管理器对象
	 */
	function getSkillManager() {}
	/**
	 * 结束技能的冷却
	 * @param {integer} skillIndex 技能id
	 */
	function endSkillCoolTime(skillIndex) {}
	/**
	 * 设置投掷物体的动画索引
	 * @param {integer} index 动画索引
	 */
	function setThrowObjectAnimationIndex(index) {}
	/**
	 * 判断技能是否是某系别
	 * @param {integer} skillIndex - 技能id
	 * @param {integer} growType - 技能类型
	 * @returns {boolean} 是否是某系别
	 */
	function isSkillClassType(skillIndex, growType) {}
	/**
	 * 获取施放带读条技能时的状态
	 * @returns {integer} 投掷物体的状态
	 */
	function getThrowState() {}
	function setItemManager() {}
	function getSkill() {}
	/**
	 * 设置技能的子状态
	 * @param {integer} substate 子状态值
	 */
	function setSkillSubState(substate) {}
	function addSkillLevelAppendage() {}
	/**
	 * 判断某技能是否在多少级以上
	 * @param {integer} skillIndex - 技能id
	 * @param {integer} level - 级数
	 * @returns {boolean} 是否在指定级数以上
	 */
	function isOverSkillLevel(skillIndex, level) {}
	/**
	 * 应用基础精通 攻击提升
	 * @param {AttackInfo} attackInfo 需要设置的攻击信息
	 * @param {integer} state 应用的基础精通状态类型
	 */
	function applyBasicAttackUp(attackInfo, state) {}
	/**
	 * 判断是否佩带武器(复仇者用)
	 * @returns {boolean} 是否佩带武器
	 */
	function isCarryWeapon() {}
	/**
	 * 获取技能子状态
	 * @returns {integer} 技能子状态
	 */
	function getSkillSubState() {}
	/**
	 * 发送冷却未完毕的公告消息
	 */
	function startCantUseSkillWarning() {}
	/**
	 * 设置佩带武器(复仇者用)
	 * @param {boolean} isWear `true` 穿上,`false` 取下 
	 */
	function setCarryWeapon(isWear) {}
	/**
	 * 设置抛出对象帧数索引
	 * @param {integer} index - 对象自身动画的索引
	 */
	function setThrowObjectFrameIndex(index) {}
	/**
	 * 设置抛出对象Z方向索引(Z方向应该是跳起的时候抛出)
	 * @param {integer} index - 对象自身动画的索引
	 */
	function setThrowObjectZDistance(index) {}
	/**
	 * 设置抛出对象X方向索引(X方向是左右两边抛出)
	 * @param {integer} index 对象自身动画的索引
	 */
	function setThrowObjectXDistance(index) {}
	/**
	 * @param {integer} int1
	 */
	function setThrowElement(int1) {}
	/**
	 * 获取技能MP消耗比率
	 * @param {integer} skillIndex - 技能编号
	 * @returns {float} 技能MP消耗比率
	 */
	function getSkillMpRate(skillIndex) {}
	/**
	 * 设置技能MP消耗
	 * @param {integer} skillIndex - 技能id
	 * @param {float} newMpRate - mp消耗比率
	 */
	function setSkillMpRate(skillIndex, newMpRate) {}
	/**
	 * 判断此技能的某个状态是否可执行
	 * @param {integer} state 状态
	 */
	function isExcutableState(state) {}
	/**
	 * 判断是否在战斗中
	 * @returns {boolean} 是否在战斗中
	 */
	function isInBattle() {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function flushPassiveSkills() {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function addSkill() {}
	/**
	 * 官方未使用，可能是无效函数
	 */
	function getItemManager() {}
	/** 获取施放带读条技能时的动画索引
	 * @returns {integer} 投掷物体的动画索引
	 */
	function getThrowIndex() {}
	/**
	 * 设置显示装备的效果层?
	 * @param {integer} layerEnum
	 * @param {boolean} bool
	 */
	function setShowEquipmentLayer(layerEnum, bool) {}
	/**
	 * 判断是否可发送窗口提示消息，搭配exe内已经设置好的消息使用。
	 * @returns {boolean} 是否可发送
	 */
	function isMessage() {}
	/**
	 * 初始化按键检查器
	 * @param {CNRDCommandChecker} cmdChecker - 按键检查器对象
	 * @param {boolean} bool - true(初始化) / false(重置)
	 */
	function initCommandChecker(cmdChecker, bool) {}
	/**
	 * 获取当前技能键是否被按住(不松手)
	 * @returns {boolean} 是否按下技能键
	 */
	function isDownSkillLastKey() {}
	/**
	 * 获取当前buff技能id，与obj.getCurrentSkillIndex() 用法相同
	 * @returns {integer} 当前buff技能id
	 */
	function getBuffSkillIndex() {}
	/**
	 * 设置技能可用，仅仅是亮技能
	 * @param {integer} skillIndex - 技能id
	 * @param {boolean} isEnabled - 是否可用
	 */
	function setSkillCommandEnable(skillIndex, isEnabled) {}
	/** 获取技能管理器
	 * @returns {CNRDSkillTree} 技能管理器对象
	 */
	function getCurrentSkillTree() {}
	/**
	 * 获取投掷动作的发射耗时
	 * @returns {integer} 发射总耗时(ms)
	 */
	function getThrowShootTime() {}
	/**
	 * 获取投掷动作的蓄力耗时
	 * @returns {integer} 蓄力总耗时(ms)
	 */
	function getThrowChargeTime() {}
	/**
	 * 开始快速输入
	 */
	function startRapidInput() {}
}
