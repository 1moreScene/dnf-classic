/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 技能装填记录，保存容量、余量、图标及再次使用的间隔。
 */
class CNSkillLoad {
	/**
	 * 扣除装填数并重新启动冷却，余量最低为零。
	 * @param {integer} count - 本次消耗的数量
	 * @returns {integer} 扣除后的余量
	 */
	function use(count) {}

	/**
	 * 增加剩余装填数。
	 * @param {integer} count - 增加的数量
	 * @param {boolean} allowOverflow - 为真时允许超过装填上限
	 * @returns {void}
	 */
	function increaseLoadCount(count, allowOverflow) {}

	/**
	 * 尝试扣减装填数。
	 * @param {integer} count - 要扣减的数量
	 * @param {boolean} force - 余量不足时是否仍扣至零
	 * @returns {boolean} 是否执行了扣减
	 */
	function decreaseLoadCount(count, force) {}

	/**
	 * 判断技能装填记录是否还在冷却。
	 * @returns {boolean}
	 */
	function isCooling() {}

	/**
	 * 启动装填记录的冷却计时器。
	 * @returns {void}
	 */
	function setStartCool() {}

	/**
	 * 读取用于启动冷却的间隔值。
	 * @returns {integer} 冷却间隔
	 */
	function getEndCoolTime() {}

	/**
	 * 读取装填记录的当前冷却计时。
	 * @returns {integer} 已计时间
	 */
	function getCurrentCoolTime() {}

	/**
	 * 读取装填记录的图标索引，保留客户端拼写。
	 * @returns {integer} 图标索引
	 */
	function getInconIndex() {}

	/**
	 * 读取当前剩余装填数。
	 * @returns {integer}
	 */
	function getRemainLoadNumber() {}
}

/**
 * 按键值管理技能装填记录。
 */
class CNSkillLoadManager {
	/**
	 * 按键值添加或初始化技能装填记录。
	 * @param {integer} key - 登记和查找记录的键
	 * @param {integer} iconIndex - 图标索引
	 * @param {integer} capacity - 初始数量及上限
	 * @param {integer} cooldown - 再次使用的间隔
	 * @returns {CNSkillLoad} 该键对应的装填记录。没有对应对象时返回 null。
	 */
	function addSkillLoad(key, iconIndex, capacity, cooldown) {}

	/**
	 * 查找技能装填记录。
	 * @param {integer} key - 添加记录时使用的键
	 * @returns {CNSkillLoad} 对应的记录，未找到时为 null
	 */
	function getSkillLoad(key) {}

	/**
	 * 重置管理器保存的装填记录。
	 * @returns {void}
	 */
	function reset() {}
}

/**
 * 技能类。
 */
class CNRDSkill {
	/**
	 * 判断此技能的某个状态是否可执行。
	 * @param {integer} state - 状态
	 * @returns {boolean}
	 */
	function isExcutableState(state) {}

	/**
	 * 判断技能是否在冷却中。
	 * @returns {boolean}
	 */
	function isInCoolTime() {}

	/**
	 * 设置技能主动功能的封印状态。
	 * @param {boolean} sealed - 是否封印主动功能
	 * @returns {void}
	 */
	function setSealActiveFunction(sealed) {}

	/**
	 * 判断技能是否激活。
	 * @returns {boolean}
	 */
	function isSealActiveFunction() {}

	/**
	 * 重置技能CD。
	 * @returns {void}
	 */
	function resetCurrentCoolTime() {}

	/**
	 * 计算给定角色使用技能所需的 MP。
	 * @param {IRDCharacter} character - 使用技能的角色
	 * @param {integer} skillLevel - 计算所用的技能等级
	 * @returns {integer}
	 */
	function getSpendMp(character, skillLevel) {}

	/**
	 * 判断技能on/off。
	 * @returns {boolean}
	 */
	function isSealFunction() {}

	/**
	 * 根据角色取得本技能对应的特性技能。
	 * @param {IRDCharacter} character - 持有该技能的角色
	 * @returns {CNRDSkill} 没有对应对象时返回 null。
	 */
	function getFeatureSkill(character) {}

	/**
	 * 写入技能等级记录。
	 * @param {integer} levelType - 选择要写入的等级记录，记录间隔为12字节
	 * @param {integer} level - 写入的等级值
	 * @returns {void}
	 */
	function setLevel(levelType, level) {}

	/**
	 * 从本机角色取得指定技能。
	 * @param {integer} skillId - 技能编号
	 * @returns {CNRDSkill} 没有对应对象时返回 null。
	 */
	function getMySkill(skillId) {}

	/**
	 * 查询角色使用此技能时的冷却时间。
	 * @param {IRDCharacter} character - 使用技能的角色
	 * @param {integer} level - 冷却表索引，−1表示读取技能自身保存的值
	 * @returns {integer} 冷却时间
	 */
	function getCoolTime(character, level) {}

	/**
	 * 设置是否允许通过指令使用技能。
	 * @param {boolean} enabled - 是否允许输入该技能的指令
	 * @returns {void}
	 */
	function setCommandEnable(enabled) {}
}
