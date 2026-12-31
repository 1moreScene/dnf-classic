//! 当次攻击副本、命中记录和接触几何。数值来自调用者选定的技能列或 ATK。
use crate::{
    attack::{AttackActiveStatus, AttackInfo},
    character::{
        grab::{Grab, GrabCheck},
        motion_player::CharacterMotionPlayer,
        runtime_resources::CharacterResources,
    },
    collision::CollisionBox,
    combat::{character_hit::HitCharacter, hit_history::HitHistory},
    passive_object::{ObjectDefinition, PassiveObject},
};
use anyhow::Result;
use dnf_pvf::Archive;

/// A1087 43E3B0 返回正在使用的攻击副本，不能从模板重新取值。
pub fn GetCurrentAttackInfo(player: &CharacterMotionPlayer) -> &AttackInfo {
    &player.attack
}
/// A1088 被动对象按本身的额外表取副本，不与角色的 ATK 句柄混用。
pub fn GetCustomAttackInfo(
    def: &ObjectDefinition,
    archive: &Archive,
    index: usize,
) -> Result<Option<AttackInfo>> {
    def.additional_attack(archive, index)
}
/// A1116 4AC2F0 使用被动对象定义的默认攻击，允许空位。
pub fn GetDefaultAttackInfo(def: &ObjectDefinition) -> Option<&AttackInfo> {
    def.getDefaultAttackInfo()
}
/// A1090 角色走完整的安装链，包括双历史清除、CHR 缺省和装备修正。
pub fn SetCurrentAttackInfo(resources: &mut CharacterResources, info: Option<&AttackInfo>) {
    resources.install_attack(info);
}
/// A1091 被动对象换攻击时应用实例固伤倍率并清空命中历史。
pub fn SetCurrentAttackInfoFromCustomIndex(
    object: &mut PassiveObject,
    archive: &Archive,
    index: usize,
) -> Result<()> {
    object.select_attack(archive, Some(index))
}
/// A1083 写入 ATK 相对于基础百分比的加成。
pub fn SetCurrentAttackBonusRate(info: &mut AttackInfo, value: i32) {
    info.damage_bonus = value;
}
/// A1084 404540 固伤字段为单精度。保留调用方已经执行的整数除法或浮点修正。
pub fn SetCurrentAttackPower(info: &mut AttackInfo, value: f32) {
    info.damage = value;
}
/// A1085 只改变武器伤害参与位。
pub fn SetAddWeaponDamage(info: &mut AttackInfo, enabled: bool) {
    info.weapon_damage_apply = enabled;
}
/// A1086 402180 返回当前加成，基础百分比由结算方加回。
pub fn GetCurrentAttackBonusRate(info: &AttackInfo) -> i32 {
    info.damage_bonus
}
/// A1093 读取物理或魔法等攻击类型，不从技能类型推导。
pub fn GetAttackType(info: &AttackInfo) -> i32 {
    info.attack_type
}
/// A1174 仅修改本次攻击类型，元素属性集独立。
pub fn setAttackInfoType(info: &mut AttackInfo, value: i32) {
    info.setAttackType(value);
}
/// A1097 写击退力，对应 ATK 的 push aside。
pub fn SetCurrentAttacknBackForce(info: &mut AttackInfo, value: i32) {
    info.push_aside = value;
}
/// A1098 写浮空力，实际起跳速度由受体按重量计算。
pub fn SetCurrentAttacknUpForce(info: &mut AttackInfo, value: i32) {
    info.lift_up = value;
}
/// A1099 写攻击方向，不修改受体朝向和攻击者的运动方向。
pub fn SetCurrentAttackDirection(info: &mut AttackInfo, value: i32) {
    info.attack_direction = value;
}
/// A1100 写入当次受击反应，受体继续独立判断霸体。
pub fn SetCurrentAttackeDamageAct(info: &mut AttackInfo, value: i32) {
    info.damage_reaction = value;
}
/// A1204 4BE49D 读取当前受击动作类别。
pub fn GetCurrentAttackeDamageAct(info: &AttackInfo) -> i32 {
    info.damage_reaction
}
/// A1022 4F8D60 空值撤掉覆盖并恢复帧类别。
pub fn SetCustomDamageType(
    player: &mut CharacterMotionPlayer,
    kind: Option<i16>,
    now: i32,
) -> Result<()> {
    player.set_damage_type_override(kind, now)
}
/// A1172 逐槽安装完整异常，不裁剪附加参数。协议追加另走首空槽规则。
pub fn SetChangeStatusIntoAttackInfoWithEtc(
    info: &mut AttackInfo,
    index: usize,
    status: AttackActiveStatus,
) {
    info.active_status[index] = status;
}
/// A1173 没有专有参数时明确清除旧槽参数。
pub fn SetChangeStatusIntoAttackInfo(
    info: &mut AttackInfo,
    index: usize,
    status: i32,
    probability: f32,
    level: i32,
    duration: i32,
) {
    SetChangeStatusIntoAttackInfoWithEtc(
        info,
        index,
        AttackActiveStatus {
            status,
            probability,
            level,
            duration,
            parameters: Vec::new(),
        },
    );
}
/// A1107 4FEC00 在已解析归属的普通历史中登记，返回是否首次命中。重复时钟独立。
pub fn AddHitObject(history: &mut HitHistory, target: u32) -> bool {
    history.objects.insert(target)
}
/// A1078 4BC280 用本次攻击者重新取目标防御和抓取资格。
pub fn IsGrabable(target: &mut dyn HitCharacter, attacker: u32) -> Result<bool> {
    Grab::can_grab(target, attacker)
}
/// A1079 43E4F0 拘束使用受击资格，不额外要求可抛起。
pub fn IsHoldable(target: &mut dyn HitCharacter, attacker: u32) -> Result<bool> {
    GrabCheck::Hittable.contact(target, attacker)
}
/// A1212 4FF050 先保存单精度半宽再截断。
pub fn GetCenterXPos(bounds: &CollisionBox) -> i32 {
    bounds.axis_center(0)
}
/// A1213 4FF0B0 按高度计算 Z 中心。
pub fn GetCenterZPos(bounds: &CollisionBox) -> i32 {
    bounds.axis_center(2)
}

/// A1250 操作已经选定的实例帧，保留 ANI 的原始六整数与追加次序。
pub fn AddAttackBox(frame: &mut crate::animation::AnimationFrame, bounds: [i32; 6]) {
    frame.attack_boxes.push(bounds);
}

/// A1251 只清除这一帧的攻击框，受击框和攻击历史由各自持有者管理。
pub fn ClearAttackBox(frame: &mut crate::animation::AnimationFrame) {
    frame.attack_boxes.clear();
}

/// A1272 取碰撞框的实际单精度横向跨度，未转成贴图像素。
pub fn GetBoundingBoxXSize(bounds: &CollisionBox) -> f32 {
    bounds.size[0]
}

/// A1027 1092E30 整数起点转为浮点，三个尺寸为零。
pub fn GetBoundRect(x: i32, y: i32, z: i32) -> crate::collision::CollisionBox {
    crate::collision::CollisionBox::from_bounds([x, y, z, 0, 0, 0])
}
/// A1028 5B05D0 将世界位置与有符号偏移逐轴相加，调用者已经处理朝向。
pub fn GetActObjectOffsetBoundRect(
    position: [i32; 3],
    offset: [i32; 3],
) -> crate::collision::CollisionBox {
    let [x, y, z] = std::array::from_fn(|i| position[i].wrapping_add(offset[i]));
    GetBoundRect(x, y, z)
}
/// A1092 5A45E0…5A4607 只交换物理与魔法，忽略防御及其他类型保持不变。
pub fn ChangeAttackTypeToOpposite(info: &mut AttackInfo) {
    match GetAttackType(info) {
        0 => setAttackInfoType(info, 1),
        1 => setAttackInfoType(info, 0),
        _ => {}
    }
}

/// A1271 5CC6B0…5CC7C9 读取当前帧首个六分量攻击框。调用者先取得实例帧，空帧没有可改写的框。
pub fn GetAttackBoundRect(frame: &mut crate::animation::AnimationFrame) -> Option<&mut [i32; 6]> {
    frame.attack_boxes.first_mut()
}

/// A1101 12D1356 与 60 版 8A2A14 读入 [hit info] 整数。4F935B 以它决定命中停顿。
pub fn SetCurrentAttackeHitStunTime(info: &mut AttackInfo, value: i32) {
    info.hit_integer = value;
}
/// A1205 5AE1EA 读取 [hit info] 浮点列。60 版 8A2A3E 写入 +188，4C1F16 读取并合成受击参数。
pub fn GetAttackInfoHitDelayRateDamager(info: &AttackInfo) -> f32 {
    info.hit_scale
}
/// A1206 5AE21F 写入同一浮点列，保留负一作为武器默认值的选择条件。
pub fn SetAttackInfoHitDelayRateDamager(info: &mut AttackInfo, value: f32) {
    info.hit_scale = value;
}
