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

/// A1087 返回角色当前攻击实际使用的攻击资料，包含本次攻击已生效的修正。
pub fn GetCurrentAttackInfo(player: &CharacterMotionPlayer) -> &AttackInfo {
    &player.attack
}
/// A1088 按额外攻击槽号读取被动对象的攻击资料副本。空槽返回 `None`，槽号越界时报错。
pub fn GetCustomAttackInfo(
    def: &ObjectDefinition,
    archive: &Archive,
    index: usize,
) -> Result<Option<AttackInfo>> {
    def.additional_attack(archive, index)
}
/// A1116 返回被动对象模板的默认攻击资料。未配置时返回 `None`。
pub fn GetDefaultAttackInfo(def: &ObjectDefinition) -> Option<&AttackInfo> {
    def.getDefaultAttackInfo()
}
/// A1090 替换角色当前的攻击资料，应用角色和装备修正，并清空上一次攻击的命中记录。
pub fn SetCurrentAttackInfo(resources: &mut CharacterResources, info: Option<&AttackInfo>) {
    resources.install_attack(info);
}
/// A1091 将被动对象切换到指定的额外攻击，应用该实例的固定伤害倍率并重置命中记录。
pub fn SetCurrentAttackInfoFromCustomIndex(
    object: &mut PassiveObject,
    archive: &Archive,
    index: usize,
) -> Result<()> {
    object.select_attack(archive, Some(index))
}
/// A1083 设置本次攻击相对于基础 100% 的攻击力加成。传入 0 表示维持基础倍率。
pub fn SetCurrentAttackBonusRate(info: &mut AttackInfo, value: i32) {
    info.damage_bonus = value;
}
/// A1084 设置本次攻击的固定攻击力。
pub fn SetCurrentAttackPower(info: &mut AttackInfo, value: f32) {
    info.damage = value;
}
/// A1085 设置本次攻击是否计入武器伤害。
pub fn SetAddWeaponDamage(info: &mut AttackInfo, enabled: bool) {
    info.weapon_damage_apply = enabled;
}
/// A1086 返回本次攻击的攻击力加成，不含基础的 100%。
pub fn GetCurrentAttackBonusRate(info: &AttackInfo) -> i32 {
    info.damage_bonus
}
/// A1093 返回本次攻击的类型，如物理攻击或魔法攻击。
pub fn GetAttackType(info: &AttackInfo) -> i32 {
    info.attack_type
}
/// A1174 设置本次攻击的类型，保留原有的元素属性。
pub fn setAttackInfoType(info: &mut AttackInfo, value: i32) {
    info.setAttackType(value);
}
/// A1097 设置本次攻击命中时对目标施加的击退力。
pub fn SetCurrentAttacknBackForce(info: &mut AttackInfo, value: i32) {
    info.push_aside = value;
}
/// A1098 设置本次攻击的浮空力。目标实际的浮空速度还受其重量影响。
pub fn SetCurrentAttacknUpForce(info: &mut AttackInfo, value: i32) {
    info.lift_up = value;
}
/// A1099 设置本次攻击的作用方向，不改变攻击者或目标的朝向。
pub fn SetCurrentAttackDirection(info: &mut AttackInfo, value: i32) {
    info.attack_direction = value;
}
/// A1100 设置本次攻击要求目标做出的受击动作。目标处于霸体等状态时实际反应可能不同。
pub fn SetCurrentAttackeDamageAct(info: &mut AttackInfo, value: i32) {
    info.damage_reaction = value;
}
/// A1204 返回本次攻击指定的受击动作类型。
pub fn GetCurrentAttackeDamageAct(info: &AttackInfo) -> i32 {
    info.damage_reaction
}
/// A1022 临时覆盖角色的受击类型。传入 `None` 取消覆盖，装备提供的霸体仍可生效。
pub fn SetCustomDamageType(
    player: &mut CharacterMotionPlayer,
    kind: Option<i16>,
    now: i32,
) -> Result<()> {
    player.set_damage_type_override(kind, now)
}
/// A1172 用完整的异常状态配置替换本次攻击的指定槽位，包含该异常的专用参数。槽号须有效。
pub fn SetChangeStatusIntoAttackInfoWithEtc(
    info: &mut AttackInfo,
    index: usize,
    status: AttackActiveStatus,
) {
    info.active_status[index] = status;
}
/// A1173 为本次攻击的指定槽位设置异常类型、概率、等级和时长，清除旧的专用参数。槽号须有效。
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
/// A1107 记录本次攻击已命中的目标。仅当目标首次加入这份命中记录时返回真。
pub fn AddHitObject(history: &mut HitHistory, target: u32) -> bool {
    history.objects.insert(target)
}
/// A1078 判断指定攻击者当前能否对目标发动普通抓取。
pub fn IsGrabable(target: &mut dyn HitCharacter, attacker: u32) -> Result<bool> {
    Grab::can_grab(target, attacker)
}
/// A1079 判断指定攻击者当前能否拘束目标，无需目标具备被抛起的条件。
pub fn IsHoldable(target: &mut dyn HitCharacter, attacker: u32) -> Result<bool> {
    GrabCheck::Hittable.contact(target, attacker)
}
/// A1212 返回碰撞框中心的横向坐标 X，向零取整。
pub fn GetCenterXPos(bounds: &CollisionBox) -> i32 {
    bounds.axis_center(0)
}
/// A1213 返回碰撞框中心的高度坐标 Z，向零取整。
pub fn GetCenterZPos(bounds: &CollisionBox) -> i32 {
    bounds.axis_center(2)
}

/// A1250 为指定动画帧追加一个攻击框。六个值依次为 X、Y、Z 起点和宽度、纵深、高度。
pub fn AddAttackBox(frame: &mut crate::animation::AnimationFrame, bounds: [i32; 6]) {
    frame.attack_boxes.push(bounds);
}

/// A1251 清空指定动画帧的全部攻击框，保留受击框和已记录的命中目标。
pub fn ClearAttackBox(frame: &mut crate::animation::AnimationFrame) {
    frame.attack_boxes.clear();
}

/// A1272 返回碰撞框沿世界 X 轴的宽度。
pub fn GetBoundingBoxXSize(bounds: &CollisionBox) -> f32 {
    bounds.size[0]
}

/// A1027 在指定世界坐标创建一个表示单个点的碰撞框，三个方向的尺寸均为零。
pub fn GetBoundRect(x: i32, y: i32, z: i32) -> crate::collision::CollisionBox {
    crate::collision::CollisionBox::from_bounds([x, y, z, 0, 0, 0])
}
/// A1028 在对象的世界位置加上三轴偏移，返回该处的点状碰撞框。偏移须已按朝向调整。
pub fn GetActObjectOffsetBoundRect(
    position: [i32; 3],
    offset: [i32; 3],
) -> crate::collision::CollisionBox {
    let [x, y, z] = std::array::from_fn(|i| position[i].wrapping_add(offset[i]));
    GetBoundRect(x, y, z)
}
/// A1092 将本次攻击的物理类型与魔法类型互换，其他攻击类型保持不变。
pub fn ChangeAttackTypeToOpposite(info: &mut AttackInfo) {
    match GetAttackType(info) {
        0 => setAttackInfoType(info, 1),
        1 => setAttackInfoType(info, 0),
        _ => {}
    }
}

/// A1271 返回可修改的当前帧第一个攻击框。该帧没有攻击框时返回 `None`。
pub fn GetAttackBoundRect(frame: &mut crate::animation::AnimationFrame) -> Option<&mut [i32; 6]> {
    frame.attack_boxes.first_mut()
}

/// A1101 设置本次攻击命中时的停顿时长（毫秒）。安装角色攻击资料时，-1 表示使用默认时长。
pub fn SetCurrentAttackeHitStunTime(info: &mut AttackInfo, value: i32) {
    info.hit_integer = value;
}
/// A1205 返回本次攻击对目标受击硬直时长的倍率。
pub fn GetAttackInfoHitDelayRateDamager(info: &AttackInfo) -> f32 {
    info.hit_scale
}
/// A1206 设置本次攻击对目标受击硬直时长的倍率。安装角色攻击资料时，-1 表示使用默认倍率。
pub fn SetAttackInfoHitDelayRateDamager(info: &mut AttackInfo, value: f32) {
    info.hit_scale = value;
}
