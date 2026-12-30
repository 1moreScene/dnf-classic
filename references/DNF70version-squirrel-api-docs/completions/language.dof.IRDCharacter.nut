/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 基本角色类。
 */
class IRDCharacter extends IRDActiveObject {
	/**
	 * 设置技能的子状态。
	 * @param {integer} substate - 子状态值
	 * @returns {void}
	 */
	function setSkillSubState(substate) {}

	/**
	 * 设置技能可用，仅仅是亮技能。
	 * @param {integer} skillIndex - 技能id
	 * @param {boolean} isEnabled - 是否可用
	 * @returns {void}
	 */
	function setSkillCommandEnable(skillIndex, isEnabled) {}

	/**
	 * 设置指定装备图层的显示状态。
	 * @param {integer} layer - 装备图层编号
	 * @param {boolean} visible - 是否显示图层
	 * @returns {void}
	 */
	function setShowEquipmentLayer(layer, visible) {}

	/**
	 * 获取施放带读条技能时的动画索引。
	 * @returns {integer} 投掷物体的动画索引
	 */
	function getThrowIndex() {}

	/**
	 * 获取施放带读条技能时的状态。
	 * @returns {integer} 投掷物体的状态
	 */
	function getThrowState() {}

	/**
	 * 获取投掷动作的蓄力耗时。
	 * @returns {integer} 蓄力总耗时(ms)
	 */
	function getThrowChargeTime() {}

	/**
	 * 获取投掷动作的发射耗时。
	 * @returns {integer} 发射总耗时(ms)
	 */
	function getThrowShootTime() {}

	/**
	 * 发送冷却未完毕的公告消息。
	 * @returns {void}
	 */
	function startCantUseSkillWarning() {}

	/**
	 * 判断是否可发送窗口提示消息，搭配exe内已经设置好的消息使用。
	 * @returns {boolean} 是否可发送
	 */
	function isMessage() {}

	/**
	 * 判断是否在战斗中。
	 * @returns {boolean} 是否在战斗中
	 */
	function isInBattle() {}

	/**
	 * 获取对象的武器类型。
	 * @returns {integer} 类型id
	 */
	function getWeaponSubType() {}

	/**
	 * 获取当前技能键是否被按住(不松手)。
	 * @returns {boolean} 是否按下技能键
	 */
	function isDownSkillLastKey() {}

	/**
	 * 开始快速输入。
	 * @returns {void}
	 */
	function startRapidInput() {}

	/**
	 * 每次记录按下键时 就增加一次连续输入。
	 * @returns {void}
	 */
	function addRapidInput() {}

	/**
	 * 读取角色连续输入按键的频率。
	 * @returns {float} 连续输入频率
	 */
	function getRapidInputFrequency() {}

	/**
	 * 获取鼠标点击的道具。
	 * @returns {CNRDItemObject} item_obj。没有对应对象时返回 null。
	 */
	function getOverItemObject() {}

	/**
	 * 处理获取物品。
	 * @returns {void}
	 */
	function procGetItem() {}

	/**
	 * 设置队伍(只对玩家角色有效)。
	 * @param {integer} team - 队伍编号(int) 0/100/200
	 * @returns {void}
	 */
	function setTeam(team) {}

	/**
	 * 获取角色用来检查输入指令的对象。
	 * @returns {CNCommandChecker} 指令检查器。没有对应对象时返回 null。
	 */
	function getCommandChecker() {}

	/**
	 * 初始化角色的指令检查器。
	 * @param {CNCommandChecker} checker - 要初始化的按键指令检查器
	 * @param {boolean} initialize - 为真时初始化检查配置，为假时重置
	 * @returns {void}
	 */
	function initCommandChecker(checker, initialize) {}

	/**
	 * 设置按键检查器。
	 * @param {CNCommandChecker} cmdChecker - 按键检查器对象
	 * @returns {void}
	 */
	function setCommandChecker(cmdChecker) {}

	/**
	 * 获取技能管理器。
	 * @returns {CNRDSkillManager} 技能管理器对象。没有对应对象时返回 null。
	 */
	function getSkillManager() {}

	/**
	 * 读取当前技能树的整数标识。
	 * @returns {integer} 角色记录中的技能树值
	 */
	function getCurrentSkillTree() {}

	/**
	 * 刷新角色技能指令的可用状态。
	 * @returns {void}
	 */
	function flushCommandEnable() {}

	/**
	 * 绑定角色的物品管理器。
	 * @param {CNRDItemManager} manager - 物品管理器
	 * @returns {void}
	 */
	function setItemManager(manager) {}

	/**
	 * 获取角色的物品管理器。
	 * @returns {CNRDItemManager} 没有对应对象时返回 null。
	 */
	function getItemManager() {}

	/**
	 * 通过技能编号查角色持有的技能实例。按槽位访问请使用 CNRDSkillManager.getSkill。
	 * @param {integer} skillId - 技能编号
	 * @returns {CNRDSkill} 对应的技能实例。没有对应对象时返回 null。
	 */
	function getSkill(skillId) {}

	/**
	 * 给角色添加技能。
	 * @param {integer} skillId - 要添加的技能编号
	 * @param {integer} level - 技能等级
	 * @returns {void}
	 */
	function addSkill(skillId, level) {}

	/**
	 * 重新计算角色的技能参数。
	 * @returns {void}
	 */
	function flushSkillParameter() {}

	/**
	 * 刷新角色被动技能的作用。
	 * @returns {void}
	 */
	function flushPassiveSkills() {}

	/**
	 * 判断此技能的某个状态是否可执行。
	 * @param {integer} state - 状态
	 * @returns {boolean}
	 */
	function isExcutableState(state) {}

	/**
	 * 判断是否处于技能不可使用的map房间中。
	 * @returns {boolean} 是否处于技能不可使用的map房间中
	 */
	function isInActiveSkillBlockedMap() {}

	/**
	 * 设置技能MP消耗。
	 * @param {integer} skillIndex - 技能id
	 * @param {float} newMpRate - mp消耗比率
	 * @returns {void}
	 */
	function setSkillMpRate(skillIndex, newMpRate) {}

	/**
	 * 获取技能MP消耗比率。
	 * @param {integer} skillIndex - 技能编号
	 * @returns {float} 技能MP消耗比率
	 */
	function getSkillMpRate(skillIndex) {}

	/**
	 * 获取该角色施法动作时的状态编号。
	 * @returns {integer}
	 */
	function getThrowElement() {}

	/**
	 * 设置技能是否允许自定义选择。
	 * @param {boolean} enabled - 是否允许自定义选择
	 * @returns {void}
	 */
	function setIsCustomSelectSkill(enabled) {}

	/**
	 * 设置投掷动作使用的元素属性。
	 * @param {integer} element - 元素属性编号
	 * @returns {void}
	 */
	function setThrowElement(element) {}

	/**
	 * 获取当前buff技能id，与obj.getCurrentSkillIndex() 用法相同。
	 * @returns {integer} 当前buff技能id
	 */
	function getBuffSkillIndex() {}

	/**
	 * 设置投掷物沿 X 轴的距离。
	 * @param {integer} distance - 水平方向的投掷距离
	 * @returns {void}
	 */
	function setThrowObjectXDistance(distance) {}

	/**
	 * 设置投掷物沿 Z 轴的距离。
	 * @param {integer} distance - 高度方向的投掷距离
	 * @returns {void}
	 */
	function setThrowObjectZDistance(distance) {}

	/**
	 * 设置投掷物出手的动画帧。
	 * @param {integer} frameIndex - 触发投掷的帧下标
	 * @returns {void}
	 */
	function setThrowObjectFrameIndex(frameIndex) {}

	/**
	 * 设置投掷动作使用的动画。
	 * @param {integer} animationIndex - 投掷动画的索引
	 * @returns {void}
	 */
	function setThrowObjectAnimationIndex(animationIndex) {}

	/**
	 * 获取技能子状态。
	 * @returns {integer} 技能子状态
	 */
	function getSkillSubState() {}

	/**
	 * 设置佩带武器(复仇者用)。
	 * @param {boolean} isWear - `true` 穿上,`false` 取下
	 * @returns {void}
	 */
	function setCarryWeapon(isWear) {}

	/**
	 * 判断是否佩带武器(复仇者用)。
	 * @returns {boolean} 是否佩带武器
	 */
	function isCarryWeapon() {}

	/**
	 * 应用基础精通 攻击提升。
	 * @param {AttackInfo} attackInfo - 需要设置的攻击信息
	 * @param {integer} state - 应用的基础精通状态类型
	 * @returns {void}
	 */
	function applyBasicAttackUp(attackInfo, state) {}

	/**
	 * 判断某技能是否在多少级以上。
	 * @param {integer} skillIndex - 技能id
	 * @param {integer} level - 级数
	 * @returns {boolean} 是否在指定级数以上
	 */
	function isOverSkillLevel(skillIndex, level) {}

	/**
	 * 结束技能的冷却。
	 * @param {integer} skillIndex - 技能id
	 * @returns {void}
	 */
	function endSkillCoolTime(skillIndex) {}

	/**
	 * 给角色添加调整技能等级的附加效果。
	 * @param {integer} skillId - 受影响的技能编号
	 * @param {integer} level - 技能等级调整值
	 * @param {integer} duration - 附加效果的有效时长，单位为毫秒
	 * @returns {void}
	 */
	function addSkillLevelAppendage(skillId, level, duration) {}

	/**
	 * 判断技能是否是某系别。
	 * @param {integer} skillIndex - 技能id
	 * @param {integer} growType - 技能类型
	 * @returns {boolean} 是否是某系别
	 */
	function isSkillClassType(skillIndex, growType) {}
}
