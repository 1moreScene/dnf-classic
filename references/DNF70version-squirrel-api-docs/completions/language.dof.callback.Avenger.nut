/**
 * 复仇者固定名称回调。
 * 与其他角色共用名称模板的状态和技能回调见 language.dof.callback.nut。
 *
 * @package function
 * @global
 * @version 2.2.1
 */

/**
 * 角色切换当前动画时接收新的动画对象。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {CNRDAnimation} animation - 本次设置为当前动画的对象
 * @returns {void}
 */
function setCurrentAnimation_Avenger(character, animation) {}

/**
 * 绘制角色自定义界面。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {void}
 */
function drawCustomUI_Avenger(character) {}

/**
 * 在角色主体之前或之后绘制附加内容。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {boolean} isFront - 绘制层次。false 在主体之前绘制后层，true 在主体之后绘制前层
 * @param {integer} x - 绘制基准点的屏幕 X 坐标
 * @param {integer} y - 绘制基准点的屏幕 Y 坐标
 * @returns {integer} 0 调用通用脚本角色的附加绘制，1 调用圣职者的附加绘制，其他值跳过这两步。
 */
function drawAppend_Avenger(character, isFront, x, y) {}

/**
 * 查询普通攻击可取消起始帧表的条目数。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 可查询的攻击段数。
 */
function getAttackCancelStartFrameSize_Avenger(character) {}

/**
 * 查询指定攻击段从哪一帧开始允许取消。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} attackIndex - 普通攻击的段索引
 * @returns {integer} 该段攻击允许取消的起始帧索引。
 */
function getAttackCancelStartFrame_Avenger(character, attackIndex) {}

/**
 * 取得指定攻击段使用的默认攻击信息。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} attackIndex - 普通攻击的段索引
 * @returns {AttackInfo} 对应攻击段的攻击信息。
 */
function getDefaultAttackInfo_Avenger(character, attackIndex) {}

/**
 * 应用异常状态前检查异常类型和等级。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} statusType - 要施加或解除的异常状态类型编号
 * @param {integer} level - 本次设置的异常状态等级，0 用于解除已有状态
 * @returns {integer} 0 跳过后续的原生异常状态处理，非 0 继续处理。
 */
function setActiveStatus_Avenger(character, statusType, level) {}

/**
 * 按技能编号和当前等级更新被动技能。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} skillId - 正在处理的被动技能编号
 * @param {integer} level - 角色当前的该技能等级
 * @returns {boolean} 被动技能的脚本处理结果，按布尔值读取。
 */
function ProcPassiveSkillAvenger(character, skillId, level) {}

/**
 * 决定是否允许取消当前动作并施放技能。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {boolean} enabled - 本次请求的技能取消开关，true 表示启用
 * @returns {boolean} 实际传给角色的技能取消开关。
 */
function setEnableCancelSkill_Avenger(character, enabled) {}

/**
 * 判断当前状态是否允许后跳。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {boolean} 当前状态是否允许后跳。
 */
function isEnableBackStepState_Avenger(character) {}

/**
 * 复仇者尝试使用技能时处理施放请求。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} skillId - 本次使用的技能编号
 * @param {boolean} consumeMp - 是否检查并扣除本次施放所需的 MP
 * @param {boolean} checkItems - 是否检查施放所需的物品并准备消耗清单
 * @returns {boolean} 返回布尔值。脚本执行后仍会进入圣职者的技能使用流程。
 */
function useSkill_Avenger(character, skillId, consumeMp, checkItems) {}

/**
 * 取得站立待机动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 站立待机动画。
 */
function getStayAni_Avenger(character) {}

/**
 * 取得移动动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 移动动画。
 */
function getMoveAni_Avenger(character) {}

/**
 * 取得蹲伏动作使用的动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 蹲伏动作使用的动画。
 */
function getSitAni_Avenger(character) {}

/**
 * 取得受击动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} damageIndex - 受击动作的动画索引
 * @returns {CNRDAnimation} 受击动画。
 */
function getDamageAni_Avenger(character, damageIndex) {}

/**
 * 取得倒地动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 倒地动画。
 */
function getDownAni_Avenger(character) {}

/**
 * 取得翻身动作使用的动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 翻身动作使用的动画。
 */
function getOverturnAni_Avenger(character) {}

/**
 * 取得跳跃动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 跳跃动画。
 */
function getJumpAni_Avenger(character) {}

/**
 * 取得跳跃攻击动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 跳跃攻击动画。
 */
function getJumpAttackAni_Avenger(character) {}

/**
 * 取得休息动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 休息动画。
 */
function getRestAni_Avenger(character) {}

/**
 * 按投掷动作索引取得蓄力阶段的动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} throwIndex - 对应的投掷动画索引
 * @returns {CNRDAnimation} 蓄力阶段的动画。
 */
function getThrowChargeAni_Avenger(character, throwIndex) {}

/**
 * 按投掷动作索引取得出手阶段的动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} throwIndex - 对应的投掷动画索引
 * @returns {CNRDAnimation} 出手阶段的动画。
 */
function getThrowShootAni_Avenger(character, throwIndex) {}

/**
 * 取得前冲动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 前冲动画。
 */
function getDashAni_Avenger(character) {}

/**
 * 取得前冲攻击动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 前冲攻击动画。
 */
function getDashAttackAni_Avenger(character) {}

/**
 * 按攻击段数取得普通攻击动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} attackIndex - 普通攻击的段索引
 * @returns {CNRDAnimation} 普通攻击动画。
 */
function getAttackAni_Avenger(character, attackIndex) {}

/**
 * 取得拾取物品动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 拾取物品动画。
 */
function getGetItemAni_Avenger(character) {}

/**
 * 取得增益技能动画。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {CNRDAnimation} 增益技能动画。
 */
function getBuffAni_Avenger(character) {}

/**
 * 取得跳跃攻击信息。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {AttackInfo} 跳跃攻击的攻击信息。
 */
function getJumpAttackInfo_Avenger(character) {}

/**
 * 取得前冲攻击信息。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {AttackInfo} 前冲攻击的攻击信息。
 */
function getDashAttackInfo_Avenger(character) {}

/**
 * 取得跳跃上升起始帧。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 跳跃上升阶段的起始帧索引。
 */
function getJumpUpStartFrame_Avenger(character) {}

/**
 * 取得跳跃下降起始帧。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 下落阶段的起始帧索引。
 */
function getJumpDownStartFrame_Avenger(character) {}

/**
 * 取得落地起始帧。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 落地阶段的起始帧索引。
 */
function getJumpLandStartFrame_Avenger(character) {}

/**
 * 取得前冲攻击停止滑动帧。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 前冲攻击停止滑动的帧索引。
 */
function getDashAttackSlideStopFrame_Avenger(character) {}

/**
 * 查询角色是否正骑乘其他对象。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 返回 -1 时直接判为骑乘，其他值继续检查角色当前状态。
 */
function isRidingToObject_Avenger(character) {}

/**
 * 将切换状态的请求加入队列前，检查目标状态和随附数据。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} stateId - 本次要进入的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @returns {integer} 返回 -1 时跳过原生入队步骤，其他值继续入队。
 */
function addSetStatePacket_Avenger(character, stateId, data) {}

/**
 * 检查角色是否收回觉醒技能。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {boolean} 脚本需返回布尔值。该回调执行后，调用方直接返回 true。
 */
function takingAwakenSkillBack_Avenger(character) {}

/**
 * 播放前冲攻击音效。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 0 继续播放角色默认前冲攻击音效，非 0 跳过该音效。
 */
function playDashAttackSound_Avenger(character) {}

/**
 * 在副本开始时按当前游戏模式和重置条件初始化角色。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} moduleType - 当前游戏模式编号，与 sq_GetCurrentModuleType 的返回值一致
 * @param {integer} resetType - 副本开始时传入的重置类型，决定角色和已穿戴装备采用的重置分支
 * @param {boolean} keepState - 是否保留角色的部分运行状态。true 跳过常规清理，并保留技能使用次数
 * @param {boolean} resetSkillUseCount - 是否清空按技能编号累计的使用次数，仅在 keepState 为 false 时生效
 * @returns {integer} 返回整数。随后逐项通知已登记的状态，状态回调无需返回值。
 */
function resetDungeonStart_Avenger(character, moduleType, resetType, keepState, resetSkillUseCount) {}

/**
 * 角色使用技能时，通知被动技能处理本次施放。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} skillId - 本次使用的技能编号
 * @param {integer} level - 该技能本次使用的等级
 * @returns {void}
 */
function onUseSkillAvengerPassiveSkill(character, skillId, level) {}

/**
 * 刷新角色当前可以使用的技能指令。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 指令可用状态的刷新结果。
 */
function flushCommandEnable_Avenger(character) {}

/**
 * 角色切换状态时接收目标状态及附带数据。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {integer} stateId - 本次要进入的状态编号
 * @param {IntVector} data - 随状态切换传入的整数向量，可用 sq_GetVectorData 按索引读取
 * @param {boolean} resetTimer - 是否重置状态计时器。true 从头计时，false 保留原计时
 * @returns {integer} 0 按目标状态是否已登记选择通用脚本角色或圣职者的状态切换，1 直接走圣职者逻辑，其他值跳过这两条路径。
 */
function setState_Avenger(character, stateId, data, resetTimer) {}

/**
 * 在绘制角色之前更新绘制所需的数据。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 0 先执行通用脚本角色的绘制准备，1 先执行圣职者的绘制准备。随后按当前状态名查找 prepareDraw_ 回调。
 */
function prepareDraw_Avenger(character) {}

/**
 * 攻击方在处理本次攻击前收到通知。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 返回整数。随后继续检查攻击前的被动技能回调。
 */
function onBeforeAttack_Avenger(character, target, hitBox, isStuck) {}

/**
 * 攻击前由被动技能处理本次攻击的对象和判定框。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {boolean} 返回布尔值。后续状态回调的查找不受该值影响。
 */
function OnBeforeAttackAvengerPassiveSkill(character, target, hitBox, isStuck) {}

/**
 * 攻击方处理本次攻击时收到通知。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 返回整数。后续状态回调的查找不受该值影响。
 */
function onAttack_Avenger(character, target, hitBox, isStuck) {}

/**
 * 攻击方处理完本次攻击后收到通知。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @param {IRDCollisionObject} target - 本次攻击的受击对象
 * @param {BoundingBox} hitBox - 本次攻击与受击判定相交位置的包围盒
 * @param {boolean} isStuck - 本次攻击是否未命中（Stuck）。true 表示未命中，false 表示命中
 * @returns {integer} 返回整数。后续状态回调的查找不受该值影响。
 */
function onAfterAttack_Avenger(character, target, hitBox, isStuck) {}

/**
 * 在角色的常规更新中执行附加处理。
 *
 * @param {CNAvenger} character - 触发回调的复仇者角色
 * @returns {integer} 0 根据当前状态是否已登记选择通用脚本角色或圣职者的更新逻辑，1 直接走圣职者逻辑，其他值跳过这两条路径。
 */
function procAppend_Avenger(character) {}
