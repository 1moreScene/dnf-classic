/**
 * DNF Squirrel Language
 *
 * @global
 * @version 2.2.1
 */

/**
 * 基本活动对象类。
 */
class IRDActiveObject extends IRDCollisionObject {
	/**
	 * 读取对象当前状态编号。
	 * @returns {integer}
	 */
	function getState() {}

	/**
	 * 重载 1  `isMovablePos(integer x, integer y)`
	 * 判断指定平面位置能否移动到达。
	 * - x  目的横坐标
	 * - y  目的纵坐标
	 *
	 * 重载 2  `isMovablePos(integer z)`
	 * 检查目标高度是否可用，角色移动时用这个重载判断 Z 坐标。
	 * - z  要检查的离地高度
	 * 返回角色实现中高度非负时为真。
	 *
	 * @returns {boolean}
	 */
	function isMovablePos(...) {}

	/**
	 * 获取灰尘粒子的类型。
	 * @param {integer} particleType - 粒子类型的指向值
	 * @returns {integer} 灰尘粒子的类型
	 */
	function getDustParticleType(particleType) {}

	/**
	 * 获取自定义Ani对象。
	 * @param {integer} etcIndex - `*.chr` 中[etc motion] 标签内的ani索引(从0开始)
	 * @returns {CNRDAnimation} 自定义Ani对象。没有对应对象时返回 null。
	 */
	function getCustomAni(etcIndex) {}

	/**
	 * 判断当前自定义ani的值是否是填入指向的值。
	 * @param {integer} customAnimation - 填入指向Chr文件中[etc motion]的Ani指向，从0号开始计算
	 * @returns {boolean} 是否匹配
	 */
	function isCurrentCutomAniIndex(customAnimation) {}

	/**
	 * 获取ap附属物。
	 * @param {string($file("sqr"))} path - Sqr文件夹下的路径 如："Character/ATMage/MagicShield/ap_MagicShield.nut"
	 * @returns {CNSquirrelAppendage} AP。没有对应对象时返回 null。
	 */
	function GetSquirrelAppendage(path) {}

	/**
	 * 是否已被附加`appendage`。
	 * @param {string($file("sqr"))} ap_path - ap文件在sqr文件夹中的路径
	 * @returns {boolean}
	 */
	function IsSquirrelAppendage(ap_path) {}

	/**
	 * 获取当前攻击的索引。
	 * @returns {integer} 当前攻击的索引
	 */
	function getAttackIndex() {}

	/**
	 * 更新指定轴的方向及对应的速度、加速度。
	 * @param {integer} axis - 移动轴，0为X、1为Y
	 * @param {integer} direction - 方向编号，0或2取负向，1或3取正向
	 * @param {boolean} useSecondSpeed - 为真选用第二组速度，否则使用第一组
	 * @param {boolean} direct - 是否直接写入运动数据并重置该轴的停止计时
	 * @returns {void}
	 */
	function setAxisMoveDirection(axis, direction, useSecondSpeed, direct) {}

	/**
	 * 获取倒下上升中的帧。
	 * @returns {integer} 返回当前帧数
	 */
	function getDownUpFrame() {}

	/**
	 * 获取倒下下落中的帧。
	 * @returns {integer} 帧序号
	 */
	function getDownDownFrame() {}

	/**
	 * 获取倒下地面弹起的帧。
	 * @returns {integer} 返回倒下地面弹起的帧
	 */
	function getDownBounceUpFrame() {}

	/**
	 * 获取倒下躺地面的帧。
	 * @returns {integer} 倒下躺地面的帧
	 */
	function getDownLieFrame() {}

	/**
	 * 获取跳起来时那一帧。
	 * @returns {integer} 帧序号
	 */
	function getJumpUpStartFrame() {}

	/**
	 * 获取跳跃开始下坠的帧。
	 * @returns {integer} 跳跃开始下坠的帧
	 */
	function getJumpDownStartFrame() {}

	/**
	 * 获取跳跃落到土地的帧。
	 * @returns {integer} 返回跳跃落到土地的帧
	 */
	function getJumpLandStartFrame() {}

	/**
	 * 获取倒下状态。
	 * @returns {integer} 倒下状态
	 */
	function getDownState() {}

	/**
	 * 获取当前hp。
	 * @returns {integer} 当前hp
	 */
	function getHp() {}

	/**
	 * 检查对象是否死亡。
	 * @returns {boolean} 是否为死亡状态
	 */
	function isDead() {}

	/**
	 * 设置活动对象的 HP。控制端可合并待同步的 HP 变化，计时超过 1000 毫秒后再同步。
	 * @param {integer} hp - 新的HP值
	 * @param {IRDCollisionObject} attacker - 引起本次变化的碰撞对象
	 * @param {boolean} clearPendingSync - true清除待同步的HP计时，false保留已有计时
	 * @returns {void}
	 */
	function setHp(hp, attacker, clearPendingSync) {}

	/**
	 * 获取当前角色的最大生命值。
	 * @returns {integer} 当前角色的最大生命值
	 */
	function getHpMax() {}

	/**
	 * 设置对象的主人。
	 * @param {IRDCollisionObject} master - 作为主人的碰撞对象
	 * @returns {void}
	 */
	function setMaster(master) {}

	/**
	 * 获取对象当前使用的技能id。
	 * @returns {integer} 技能id
	 */
	function getCurrentSkillIndex() {}

	/**
	 * 发送 MP 设置请求。
	 * @param {integer} mp - 要设置的MP值
	 * @param {boolean} isRecovery - 是否按恢复处理
	 * @returns {void}
	 */
	function sendSetMpPacket(mp, isRecovery) {}

	/**
	 * 获取当前MP值。
	 * @returns {integer} 当前MP值
	 */
	function getMp() {}

	/**
	 * 是否站立不动。
	 * @returns {boolean} 是否站立不动
	 */
	function isStay() {}

	/**
	 * 获取对象最大MP值。
	 * @returns {integer} 最大MP值
	 */
	function getMpMax() {}

	/**
	 * 检查对象是否为BOSS。
	 * @returns {boolean} 是否为BOSS
	 */
	function isBoss() {}

	/**
	 * 判断是否为超级精英。
	 * @returns {boolean} 是否为超级精英
	 */
	function isSuperChampion() {}

	/**
	 * 判断是否为普通精英。
	 * @returns {boolean} 是否为普通精英
	 */
	function isCommonChampion() {}

	/**
	 * 判断是否为精英怪。
	 * @returns {boolean} 是否为精英怪
	 */
	function isChampion() {}

	/**
	 * 检查对象是否为幽灵模式。
	 * @returns {boolean} 是否为幽灵模式
	 */
	function isGhostMode() {}

	/**
	 * 获取当前状态的计时器。
	 * @returns {CNTimer} 状态计时器。没有对应对象时返回 null。
	 */
	function getStateTimer() {}
}
