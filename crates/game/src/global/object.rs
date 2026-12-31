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

/// 4A5D60 按受体实际持有的物理记录取单轴坐标。
pub trait ObjectPosition {
    /// 以原物理坐标舍入一次，保留世界坐标系。
    fn axis_position(&self, axis: usize) -> i32;

    /// A84 408580 读取双方当前平面坐标。4A6CE0 的纵深开关与取整由全局坐标算法统一处理。
    fn getDistance(&self, target: &impl ObjectPosition, planar: bool) -> i32 {
        super::motion::GetDistance(
            [self.axis_position(0), self.axis_position(1)],
            [target.axis_position(0), target.axis_position(1)],
            planar,
        )
    }

    /// A89 408520 对两个虚槽 +98 的有符号整数作差，再按原 32 位运算取绝对值。
    fn getXDistance(&self, target: &impl ObjectPosition) -> i32 {
        self.axis_position(0).wrapping_sub(target.axis_position(0)).wrapping_abs()
    }

    /// A90 408550 只读 +9C 的纵轴，不叠加地图投影或离地高度。
    fn getYDistance(&self, target: &impl ObjectPosition) -> i32 {
        self.axis_position(1).wrapping_sub(target.axis_position(1)).wrapping_abs()
    }
}
impl ObjectPosition for [i32; 3] {
    /// 已经取整的对象快照只读给定轴，不再经历物理浮点转换。
    fn axis_position(&self, axis: usize) -> i32 {
        self[axis]
    }
}
impl ObjectPosition for CharacterRuntime {
    /// 角色的位置由物理控制器持有。
    fn axis_position(&self, axis: usize) -> i32 {
        round_coordinate(self.physics.axes[axis].position)
    }
}
impl ObjectPosition for crate::action::Candidate {
    /// 场景候选已记录当前对象的整数坐标，供目标筛选读取同一次快照。
    fn axis_position(&self, axis: usize) -> i32 {
        self.position[axis]
    }
}
impl ObjectPosition for PassiveObject {
    /// 被动对象的运动记录独立于创建者。
    fn axis_position(&self, axis: usize) -> i32 {
        round_coordinate(self.motion.position[axis])
    }
}
/// A1018 408480 横向世界坐标。
pub fn GetXPos(object: &impl ObjectPosition) -> i32 {
    object.axis_position(0)
}
/// A1019 408490 纵深世界坐标。
pub fn GetYPos(object: &impl ObjectPosition) -> i32 {
    object.axis_position(1)
}
/// A1020 4084A0 离地高度。
pub fn GetZPos(object: &impl ObjectPosition) -> i32 {
    object.axis_position(2)
}
/// A1010 读取已进入的角色状态，不读取待提交的请求。
pub fn GetState(action: &CommonActionState) -> CharacterState {
    action.getState()
}
/// A1016 当前角色朝向独立于输入方向及物理速度。
pub fn GetDirection(resources: &CharacterResources) -> MovementDirection {
    resources.facing
}
/// A1026 这里只查询已解析完归属的角色控制权，APC 也可能由本端控制。
pub fn IsMyControlObject(actor: &CharacterRuntime) -> bool {
    actor.isMyControlObject()
}
/// A1150 已解码的转职分支，保留职业自己的成长编号。
pub fn getGrowType(attributes: &CharacterAttributes) -> u8 {
    attributes.grow_type
}
/// A1151 读取角色技能环境的职业，未按性别合并编号。
pub fn getJob(owner: &PlayerSkillEnvironment) -> i32 {
    owner.job
}
/// A1270 玩家技能环境以 AI 修正表存在区分 APC，允许空表。
pub fn IsAiCharacter(owner: &PlayerSkillEnvironment) -> bool {
    owner.modifier.ai.is_some()
}
/// A1187 当前属性已经应用重量倍率。
pub fn GetObjectWeight(attributes: &RuntimeAttributes) -> i32 {
    attributes.weight
}
/// A1311 施放速度与攻击速度分开读取。
pub fn GetCastSpeed(attributes: &RuntimeAttributes) -> i32 {
    attributes.cast_speed
}
/// A1335 仅复用对象经过时间，状态起点和世界时钟另有来源。
pub fn GetObjectTime(actor: &CharacterRuntime) -> i32 {
    actor.elapsed_ms()
}
/// A1267 501350 按模板编号识别绿名。
pub fn IsNamed(index: impl Into<u32>) -> bool {
    crate::combat::named_monster(index)
}
/// A1268 422DC0 怪物和 APC 共用同一类别判断。
pub const fn IsBoss(kind: u8) -> bool {
    crate::combat::is_boss(kind)
}
/// A1082 470BD0 只检查当前受体的类别集合。
pub fn IsInCategory(categories: &[usize], category: usize) -> bool {
    categories.contains(&category)
}
/// A1282 地图借用限于当前房间，不跨房间保存。
pub fn GetMap(room: &Room) -> &CNRDMap {
    &room.collision
}
/// A1189 当前房间的地图编号，非迷宫坐标。
pub fn GetMapIndex(room: &Room) -> u16 {
    room.map_index
}
/// A1188 保留原登记拼写。无地下城的场景返回空值。
pub fn GetDuegonIndex(entry: &DungeonEntry) -> Option<u16> {
    entry.dungeon_index()
}
/// A1248 使用本房间实际安装的塔类标记。
pub fn IsTowerDungeon(room: &Room) -> bool {
    room.tower_dungeon()
}
/// A1223 保留所属者过滤与实例遍历顺序，由调用方决定取第几项。
pub(crate) fn GetPassiveObject(
    world: &ObjectWorld,
    index: u32,
    owner: Option<[u16; 2]>,
) -> impl Iterator<Item = &PassiveObject> {
    world.owned_skill_objects(index, owner)
}

/// A1148 固定物仅检查受体的 24 类标签，不按移动速度推断。
pub fn IsFixture(categories: &[usize]) -> bool {
    IsInCategory(categories, 24)
}
/// A1051 4086E0 读取实际角色高度缓存，不取当前 Z 或攻击框高度。
pub fn GetObjectHeight(actor: &CharacterRuntime) -> i32 {
    actor.height
}

/// A1266 保留 60 对目标类别的实际优先级，调用方继续区分普通精英和超级精英。
pub(crate) fn GetGrade(
    index: u32,
    kind: u8,
    hell: bool,
    categories: &[usize],
) -> crate::combat::target_kind::TargetKind {
    crate::combat::target_kind::TargetKind::monster(index, kind, hell, categories)
}

/// A1308 50EAE0 在已经完成阵营、视野、状态筛选和评分的候选中按原次序决定是否更换目标。
pub fn FindEnemyTarget(
    mode: i32,
    allowed: bool,
    current: Option<usize>,
    candidates: &[crate::combat::targeting::TargetingCandidate],
) -> crate::combat::targeting::TargetSelection {
    crate::combat::targeting::select_candidate(mode, allowed, current, candidates)
}

/// A1316 7A2940 地图和 2Eh 召唤都在装载 AIC、装备和技能前选择模式，登记位置与队伍由各来源提供。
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

/// A1171 5A4E40 比较两个已解析对象的实例地址，区分共享模板的不同实例。
pub fn isSameObject<T>(first: &T, second: &T) -> bool {
    std::ptr::eq(first, second)
}
/// A1326 5A30B0 和 5B6005 比较本机玩家实例，控制本地 APC 不会通过此判断。
pub fn IsMyCharacter(
    actor: &crate::jobs::player::PlayerCharacter,
    local: &crate::jobs::player::PlayerCharacter,
) -> bool {
    isSameObject(actor, local)
}
/// A1269 66A0C8、5C6703 只读怪物自己的地狱属性，精英与领主资格由原调用方分别判断。
pub fn IsHellMonster(monster: &crate::dungeon::battle::Monster) -> bool {
    monster.hell_monster()
}

/// A1123 51C4D0 按本场景实例身份查找。沿用技能调用方对已标死待清理实例的过滤。
pub fn IsExistObject(world: &ObjectWorld, id: u32) -> bool {
    world.instances.iter().any(|o| o.id == id && !o.dead)
}
/// A1210 456960 绑定实际宿主。表压缩后按编号恢复缓存的位置，不跨帧持有实例引用。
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

/// A1211 5AE2D6…5AE307 从调用者已按直接所有者、物件类型及实例筛过的集合取首个指定状态。
pub(crate) fn GetPassiveObjectByState<'a>(
    candidates: impl IntoIterator<Item = &'a PassiveObject>,
    state: u8,
) -> Option<&'a PassiveObject> {
    candidates
        .into_iter()
        .find(|o| !o.dead && o.getState() == Some(state))
}
/// A1238 51CCE0 按组合网络身份查找本次场景快照，排除尚未分配网络身份的本地对象。
pub fn GetObjectByObjectId(
    scene: &[crate::action::Candidate],
    key: u32,
) -> Option<&crate::action::Candidate> {
    scene.iter().find(|c| {
        c.network
            .is_some_and(|id| super::network::GetObjectId(id) == key)
    })
}

/// A1309 8D91F4、8D924F 写入 AI 已选定的当前目标。60 的保持、重新评分及清空资格由 APC 先判定。
pub fn SetTargetObjectAICharacter(
    actor: &mut crate::dungeon::battle::Apc,
    target: Option<crate::action::Key>,
) {
    actor.install_ai_target(target);
}

/// A1244 5DE0B0、68CEC0。按活动表顺序接收通过敌我关系、受击与存活检查的候选。
/// 124FB40 与 92AD50 以中心点检查半开矩形，高度上限可取等号，同距离保留首个。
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
