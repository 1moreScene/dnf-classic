/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/** 基本活动对象类 */
class IRDActiveObject extends IRDCollisionObject {
	/**
	 * 设置方向轴移动
	 * @param {integer} aXis - 轴
	 * @param {integer} direction - 方向
	 * @param {boolean} bool1 - 未知
	 * @param {boolean} bool2 - 未知
	 * @returns {integer} - 未知
	 */
	function setAxisMoveDirection(aXis, direction, bool1, bool2) {}
	/**
	 * 获取倒下上升中的帧
	 * @returns {integer} - 返回当前帧数
	 */
	function getDownUpFrame() {}
	/**
	 * 是否站立不动
	 * @returns {boolean} 是否站立不动
	 */
	function isStay() {}
	/**
	 * 获取当前攻击的索引
	 * @returns {integer} 当前攻击的索引
	 */
	function getAttackIndex() {}
	/**
	 * 判断坐标是否为可移动的位置
	 * @param {integer} XPos X轴坐标
	 * @param {integer} YPos Y轴坐标
	 * @returns {boolean} 是否可移动
	 */
	function isMovablePos(XPos, YPos) {}
	/**
	 * 获取跳跃开始下坠的帧
	 * @returns {integer} 跳跃开始下坠的帧
	 */
	function getJumpDownStartFrame() {}
	/**
	 * 获取倒下状态
	 * @returns {integer} 倒下状态
	 */
	function getDownState() {}
	/**
	 * 获取对象最大MP值
	 * @returns {integer} 最大MP值
	 */
	function getMpMax() {}
	/**
	 * 获取灰尘粒子的类型
	 * @param {integer} particleType 粒子类型的指向值
	 * @returns {integer} 灰尘粒子的类型
	 */
	function getDustParticleType(particleType) {}
	/**
	 * 获取当前状态的已持续时间(分子状态执行)
	 * @returns {integer} 当前状态的已持续时间
	 */
	function getStateTimer() {}
	/**
	 * 判断是否为精英怪
	 * @returns {boolean} 是否为精英怪
	 */
	function isChampion() {}
	/**
	 * 判断是否为普通精英
	 * @returns {boolean} 是否为普通精英
	 */
	function isCommonChampion() {}
	/**
	 * 获取ap附属物
	 * @param {string($file("sqr"))} path Sqr文件夹下的路径  如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {CNSquirrelAppendage} AP
	 */
	function GetSquirrelAppendage(path) {}
	/**
	 * 发送设置MP的包
	 * @param {integer} mp MP值
	 * @param {boolean} isRecovery 是否为恢复
	 * @param {IRDSQRCharacter} parentObj 父对象
	 */
	function sendSetMpPacket(mp, isRecovery = null, parentObj = null) {}
	/**
	 * 判断当前自定义ani的值是否是填入指向的值
	 * @param {integer} customAnimation 填入指向Chr文件中[etc motion]的Ani指向，从0号开始计算
	 * @returns {boolean} 是否匹配
	 */
	function isCurrentCutomAniIndex(customAnimation) {}
	/**
	 * 获取倒下躺地面的帧
	 * @returns {integer} 倒下躺地面的帧
	 */
	function getDownLieFrame() {}
	/**
	 * 获取跳起来时那一帧
	 * @returns {integer} 帧序号
	 */
	function getJumpUpStartFrame() {}
	/**
	 * 获取跳跃落到土地的帧
	 * @returns {integer} 返回跳跃落到土地的帧
	 */
	function getJumpLandStartFrame() {}
	/**
	 * 获取当前hp
	 * @returns {integer} 当前hp
	 */
	function getHp() {}
	/**
	 * 获取当前角色的最大生命值
	 * @returns {integer} 当前角色的最大生命值
	 */
	function getHpMax() {}
	/**
	 * 获取自定义Ani对象
	 * @param {integer} etcIndex `*.chr` 中[etc motion] 标签内的ani索引(从0开始)
	 * @returns {CNRDAnimation} 自定义Ani对象
	 */
	function getCustomAni(etcIndex) {}
	/**
	 * 获取倒下下落中的帧
	 * @returns {integer} 帧序号
	 */
	function getDownDownFrame() {}
	/**
	 * 获取倒下地面弹起的帧
	 * @returns {integer} 返回倒下地面弹起的帧
	 */
	function getDownBounceUpFrame() {}
	/**
	 * 获取对象当前使用的技能id
	 * @returns {integer} 技能id
	 */
	function getCurrentSkillIndex() {}
	/**
	 * 设置对象的HP
	 * @param {integer} hp 要设置的HP值
	 * @param {null} attacker 攻击者对象
	 * @param {boolean} bool1
	 */
	function setHp(hp, attacker, bool1) {}
	/**
	 * 获取当前MP值
	 * @returns {integer} 当前MP值
	 */
	function getMp() {}
	/**
	 * 检查对象是否为BOSS
	 * @returns {boolean} 是否为BOSS
	 */
	function isBoss() {}
	/**
	 * 检查对象是否为幽灵模式
	 * @returns {boolean} 是否为幽灵模式
	 */
	function isGhostMode() {}
	/**
	 * 检查对象是否死亡
	 * @returns {boolean} 是否为死亡状态
	 */
	function isDead() {}
	/**
	 * 是否已被附加`appendage`
	 * @param {string($file("sqr"))} ap_path ap文件在sqr文件夹中的路径
	 * @returns {boolean}
	 */
	function IsSquirrelAppendage(ap_path) {}
	/**
	 * 判断是否为超级精英
	 * @returns {boolean} 是否为超级精英
	 */
	function isSuperChampion() {}
}
