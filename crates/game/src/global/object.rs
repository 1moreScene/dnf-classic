//! 角色、被动对象及场景的只读视图，不保存全局角色指针。
use crate::{
    character::{
        action_entry::CommonActionState,
        attributes::CharacterAttributes,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::{CharacterResources, RuntimeAttributes},
        state::CharacterState,
    },
    dungeon::{DungeonEntry, Room},
    passive_object::{ObjectWorld, PassiveObject},
    physics::round_coordinate,
    world::CNRDMap,
};

/// 提供对象的世界坐标和对象间的距离查询。
pub trait ObjectPosition {
    /// 返回指定轴上的整数坐标。轴号 0、1、2 分别对应 X、Y、Z。
    fn axis_position(&self, axis: usize) -> i32;

    /// A84 返回自身与目标在世界 XY 平面上的距离。`planar` 为假时修正纵深距离。
    fn getDistance(&self, target: &impl ObjectPosition, planar: bool) -> i32 {
        super::motion::GetDistance(
            [self.axis_position(0), self.axis_position(1)],
            [target.axis_position(0), target.axis_position(1)],
            planar,
        )
    }

    /// A89 返回自身与目标在 X 轴上的距离，不计纵深和高度差。
    fn getXDistance(&self, target: &impl ObjectPosition) -> i32 {
        self.axis_position(0).wrapping_sub(target.axis_position(0)).wrapping_abs()
    }

    /// A90 返回自身与目标在 Y 轴上的纵深距离，不计横向和高度差。
    fn getYDistance(&self, target: &impl ObjectPosition) -> i32 {
        self.axis_position(1).wrapping_sub(target.axis_position(1)).wrapping_abs()
    }
}
impl ObjectPosition for [i32; 3] {
    /// 返回坐标快照中指定轴的值。
    fn axis_position(&self, axis: usize) -> i32 {
        self[axis]
    }
}
impl ObjectPosition for CharacterRuntime {
    /// 返回角色在指定轴上的当前坐标。
    fn axis_position(&self, axis: usize) -> i32 {
        round_coordinate(self.physics.axes[axis].position)
    }
}
impl ObjectPosition for crate::action::Candidate {
    /// 返回筛选目标时记录的候选对象坐标。
    fn axis_position(&self, axis: usize) -> i32 {
        self.position[axis]
    }
}
impl ObjectPosition for PassiveObject {
    /// 返回被动对象自身在指定轴上的当前坐标。
    fn axis_position(&self, axis: usize) -> i32 {
        round_coordinate(self.motion.position[axis])
    }
}
/// A1018 返回对象在世界中的横坐标 X。
pub fn GetXPos(object: &impl ObjectPosition) -> i32 {
    object.axis_position(0)
}
/// A1019 返回对象在世界中的纵深坐标 Y，不含高度投影。
pub fn GetYPos(object: &impl ObjectPosition) -> i32 {
    object.axis_position(1)
}
/// A1020 返回对象当前的离地高度 Z。
pub fn GetZPos(object: &impl ObjectPosition) -> i32 {
    object.axis_position(2)
}
/// A1010 返回角色已经进入的状态，不包含尚未生效的切换请求。
pub fn GetState(action: &CommonActionState) -> CharacterState {
    action.getState()
}
/// A1016 返回角色当前的面朝方向。角色后退时朝向和移动方向可能相反。
pub fn GetDirection(resources: &CharacterResources) -> MovementDirection {
    resources.facing
}
/// A1026 判断本端是否拥有该角色的控制权。由本端控制的 APC 也返回真。
pub fn IsMyControlObject(actor: &CharacterRuntime) -> bool {
    actor.isMyControlObject()
}
/// A1150 返回角色在当前职业中的转职分支编号。
pub fn getGrowType(attributes: &CharacterAttributes) -> u8 {
    attributes.grow_type
}
/// A1151 返回角色所属的职业编号，男女职业分别编号。
pub fn getJob(owner: &PlayerSkillEnvironment) -> i32 {
    owner.job
}
/// A1270 判断技能的持有者是否为 APC。即使 AI 修正表为空，只要已配置该表也返回真。
pub fn IsAiCharacter(owner: &PlayerSkillEnvironment) -> bool {
    owner.modifier.ai.is_some()
}
/// A1187 返回对象当前的有效重量，已包含重量倍率的影响。
pub fn GetObjectWeight(attributes: &RuntimeAttributes) -> i32 {
    attributes.weight
}
/// A1311 返回角色当前的施放速度，供计算施法时长使用。
pub fn GetCastSpeed(attributes: &RuntimeAttributes) -> i32 {
    attributes.cast_speed
}
/// A1335 返回自角色创建以来经过的毫秒数。角色暂停期间仍计时，切换状态不会重新计时。
pub fn GetObjectTime(actor: &CharacterRuntime) -> i32 {
    actor.elapsed_ms()
}
/// A1267 根据怪物模板编号判断该怪物是否为绿名怪物。
pub fn IsNamed(index: impl Into<u32>) -> bool {
    crate::combat::named_monster(index)
}
/// A1268 判断指定的怪物或 APC 类型是否属于领主。
pub const fn IsBoss(kind: u8) -> bool {
    crate::combat::is_boss(kind)
}
/// A1082 判断对象是否具有指定的类别标签。
pub fn IsInCategory(categories: &[usize], category: usize) -> bool {
    categories.contains(&category)
}
/// A1282 返回当前房间用于通行和碰撞判定的地图。
pub fn GetMap(room: &Room) -> &CNRDMap {
    &room.collision
}
/// A1189 返回当前房间使用的地图编号。
pub fn GetMapIndex(room: &Room) -> u16 {
    room.map_index
}
/// A1188 返回当前地下城的编号。没有对应地下城时返回 `None`。
pub fn GetDuegonIndex(entry: &DungeonEntry) -> Option<u16> {
    entry.dungeon_index()
}
/// A1248 判断当前房间是否属于塔类地下城。
pub fn IsTowerDungeon(room: &Room) -> bool {
    room.tower_dungeon()
}
/// A1223 按场景顺序遍历模板编号和直接所有者均匹配的存活被动对象。传入 `None` 只匹配没有所有者的对象。
pub(crate) fn GetPassiveObject(
    world: &ObjectWorld,
    index: u32,
    owner: Option<[u16; 2]>,
) -> impl Iterator<Item = &PassiveObject> {
    world.owned_skill_objects(index, owner)
}

/// A1148 判断目标是否属于固定物。暂时停止移动的目标不一定是固定物。
pub fn IsFixture(categories: &[usize]) -> bool {
    IsInCategory(categories, 24)
}
/// A1051 返回角色的身高。查询离地高度请用 `GetZPos`。
pub fn GetObjectHeight(actor: &CharacterRuntime) -> i32 {
    actor.height
}

/// A1266 返回技能判定使用的怪物类别。目标同时符合多种类别时，依次优先选取地狱怪物、绿名、领主和精英。
pub(crate) fn GetGrade(
    index: u32,
    kind: u8,
    hell: bool,
    categories: &[usize],
) -> crate::combat::target_kind::TargetKind {
    crate::combat::target_kind::TargetKind::monster(index, kind, hell, categories)
}

/// A1308 为 AI 选择攻击目标。返回所选目标在候选列表中的下标，并指明是否应更新目标、目标是否发生变化。
pub fn FindEnemyTarget(
    mode: i32,
    allowed: bool,
    current: Option<usize>,
    candidates: &[crate::combat::targeting::TargetingCandidate],
) -> crate::combat::targeting::TargetSelection {
    crate::combat::targeting::select_candidate(mode, allowed, current, candidates)
}

/// A1316 根据地图或召唤提供的位置、队伍和模式创建 APC，返回已加载装备和技能的角色实例。
pub fn CreateAICharacter(
    archive: &dnf_pvf::Archive,
    catalog: &dnf_pvf::equipment::Catalog,
    rules: &crate::character::equipment::EquipmentRules,
    scripts: std::sync::Arc<crate::ai_character::Scripts>,
    info: dnf_protocol::dungeon::MapMonster,
    position: [i32; 3],
    team: u16,
    now: i32,
    mode: i32,
) -> anyhow::Result<crate::dungeon::battle::Apc> {
    crate::dungeon::battle::Apc::from_scripts_in_mode(
        archive, catalog, rules, scripts, info, position, team, now, mode,
    )
}

/// A1171 判断两个引用是否指向同一个对象实例。使用同一模板创建的不同对象返回假。
pub fn isSameObject<T>(first: &T, second: &T) -> bool {
    std::ptr::eq(first, second)
}
/// A1326 判断目标是否就是本机玩家角色。本端控制的 APC 返回假。
pub fn IsMyCharacter(
    actor: &crate::jobs::player::PlayerCharacter,
    local: &crate::jobs::player::PlayerCharacter,
) -> bool {
    isSameObject(actor, local)
}
/// A1269 判断怪物自身是否具有地狱怪物标记。
pub fn IsHellMonster(monster: &crate::dungeon::battle::Monster) -> bool {
    monster.hell_monster()
}

/// A1123 按场景实例编号判断被动对象是否仍存在。已标记死亡、尚待清理的对象返回假。
pub fn IsExistObject(world: &ObjectWorld, id: u32) -> bool {
    world.instances.iter().any(|o| o.id == id && !o.dead)
}
/// A1210 按实例编号查找粒子发射器跟随的父物件，并更新缓存的槽位。父物件不存在或已死亡时返回 `None`。
pub fn GetMoveParent<'a>(
    world: &'a ObjectWorld,
    id: Option<u32>,
    slot: &mut usize,
) -> Option<&'a crate::passive_object::PassiveObject> {
    let owner = id?;
    let objects = &world.instances;
    if objects.get(*slot).is_none_or(|o| o.id != owner) {
        *slot = objects.iter().position(|o| o.id == owner)?;
    }
    let object = &objects[*slot];
    (!object.dead).then_some(object)
}

/// A1211 返回候选中第一个仍存活且处于指定状态的被动对象。没有匹配项时返回 `None`。
pub(crate) fn GetPassiveObjectByState<'a>(
    candidates: impl IntoIterator<Item = &'a PassiveObject>,
    state: u8,
) -> Option<&'a PassiveObject> {
    candidates
        .into_iter()
        .find(|o| !o.dead && o.getState() == Some(state))
}
/// A1238 按完整网络对象编号查找场景中的对象。没有网络身份的本地对象不参与匹配。
pub fn GetObjectByObjectId(
    scene: &[crate::action::Candidate],
    key: u32,
) -> Option<&crate::action::Candidate> {
    scene.iter().find(|c| {
        c.network
            .is_some_and(|id| super::network::GetObjectId(id) == key)
    })
}

/// A1309 设置 APC 当前的攻击目标，并更新其被动对象使用的目标信息。传入 `None` 清除目标。
pub fn SetTargetObjectAICharacter(
    actor: &mut crate::dungeon::battle::Apc,
    target: Option<crate::action::Key>,
) {
    actor.install_ai_target(target);
}

/// A1244 从候选中选出前方矩形范围内、高度不超过上限的最近目标。没有合适目标时返回 `None`。
/// 调用方先筛除无效目标。矩形包含左边和上边，排除右边和下边。距离相同时选择先出现的目标。
pub(crate) fn FindTarget<T>(
    origin: [i32; 3],
    right: bool,
    [near, far, half_width, max_z]: [i32; 4],
    candidates: impl IntoIterator<Item = (T, [i32; 3])>,
) -> Option<T> {
    let left = if right {
        origin[0].wrapping_add(near)
    } else {
        origin[0].wrapping_sub(far)
    };
    let top = origin[1].wrapping_sub(half_width);
    let xs = left..left.wrapping_add(far.wrapping_sub(near));
    let ys = top..top.wrapping_add(half_width.wrapping_mul(2));
    candidates
        .into_iter()
        .filter(|(_, [x, y, z])| xs.contains(x) && ys.contains(y) && *z <= max_z)
        .min_by_key(|(_, point)| super::motion::GetDistanceObject(origin, *point, false))
        .map(|(target, _)| target)
}
