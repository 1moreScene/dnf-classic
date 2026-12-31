//! 原 CNRDMap 通行消费者；脚本声明、图块网格与对象足迹共用，职业不参与地图规则。
use crate::global::motion::IsMovablePosCollisionObject;
use anyhow::{Result, ensure};
use dnf_pvf::{
    Archive,
    town::{Map, Tile, resolve},
};
use serde::{Deserialize, Serialize};

mod passive;
mod reachable;
pub use reachable::WalkableArea;
pub use passive::{ObjectPassList, PassType, PassiveObjectCollision};

/// 原 4918C0 的画幅与 51BE50 的地面纵向偏移。屏幕特效和客户端投影共用同一基准。
pub const VIEW_WIDTH: i32 = 640;
pub const WORLD_Y_OFFSET: i32 = 120;

/// 原碰撞对象虚函数所提供的整数坐标、地面足迹和通行属性。
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct CollisionFootprint {
    pub position: [i32; 3],
    pub width: i32,
    pub depth: i32,
    pub team: i32,
    pub bounded_by_map: bool,
}
impl CollisionFootprint {
    /// 原 43E5A0/43E5D0/43E5F0/43E620：半宽、半深使用有符号除法。
    pub fn bounds(&self) -> [i32; 4] {
        let left = self.position[0].wrapping_sub(self.width / 2);
        let top = self.position[1].wrapping_sub(self.depth / 2);
        [
            left,
            top,
            left.wrapping_add(self.width),
            top.wrapping_add(self.depth),
        ]
    }
    /// 原 4F8700 的含边界地面矩形相交；这不是 ANI 攻击框判定。
    pub fn overlaps(&self, other: &Self) -> bool {
        let [left, top, right, bottom] = self.bounds();
        let [other_left, other_top, other_right, other_bottom] = other.bounds();
        other_left <= right && left <= other_right && other_top <= bottom && top <= other_bottom
    }
}

/// 名称见原 CNRDMap::getPVPStartPos 日志；坐标及格子读取见 4903C0、4905E0。
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CNRDMap {
    pub tiles: Vec<Vec<[i32; 14]>>,
    pub extended_tiles: Vec<Vec<[i32; 14]>>,
    pub virtual_movable_area: Vec<[i32; 4]>,
    /// 从 MAP 的被动对象列表构造，独立于 TIL 和渲染用的 ANI。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passive_objects: Vec<PassiveObjectCollision>,
}
/// 原 92AD50 的半开矩形测试，门和角色移动区以同一种格式表示。
pub fn contains_point([left, top, width, height]: [i32; 4], [x, y]: [i32; 2]) -> bool {
    x >= left && x < left.wrapping_add(width) && y >= top && y < top.wrapping_add(height)
}

impl CNRDMap {
    /// 4296EF 入场和 953EBF 右键移动以相同参数调用 4A61A0，按虚拟移动区域修正落点。
    pub fn town_movable_position(&self, point: [i32; 2]) -> Option<[i32; 2]> {
        Self::find_position(point, 100, |x, y| self.in_virtual_movable_area(x, y))
    }

    /// 入场保留服务器原坐标作为搜索失败时的落点，右键移动则放弃本次请求。
    pub fn town_entry_position(&self, point: [i32; 2]) -> [i32; 2] {
        self.town_movable_position(point).unwrap_or(point)
    }

    /// 48F7EE 和 94535D 共用 +BC 的 200、-1、3，按角色足迹在地面检查图块和物件。
    pub fn character_spawn_position(
        &self,
        actor: CollisionFootprint,
        height: i32,
    ) -> Option<[i32; 2]> {
        let [x, y, _] = actor.position;
        crate::global::motion::SimpleMoveToNearMovablePos([x, y], 200, |x, y| {
            IsMovablePosCollisionObject(
                self,
                &CollisionFootprint {
                    position: [x, y, 0],
                    ..actor
                },
                height,
                &[],
            )
        })
    }

    /// 4A61A0 在方向为 -1 且步长为三时共用轮廓顺序，通行条件取决于实际对象。
    pub fn find_position(
        point: [i32; 2],
        limit: i32,
        valid: impl Fn(i32, i32) -> bool,
    ) -> Option<[i32; 2]> {
        Self::find_position_step(point, limit, 3, valid)
    }

    /// 4A646A 的方向零先沿 X 搜尽一行，再依次扩大正负 Y 偏移。同一偏移先检查正轴。
    pub fn find_position_horizontal(
        [x,y]:[i32;2],limit:i32,step:i32,valid:impl Fn(i32,i32)->bool,
    )->Option<[i32;2]> {
        if step<=0 {return None}
        for dy in (0..=limit).step_by(step as usize) {
            for dx in (0..=limit).step_by(step as usize) {
                if valid(x+dx,y+dy){return Some([x+dx,y+dy])}
                if dy!=0 && valid(x+dx,y-dy){return Some([x+dx,y-dy])}
                if dx!=0 && valid(x-dx,y+dy){return Some([x-dx,y+dy])}
                if dx!=0 && dy!=0 && valid(x-dx,y-dy){return Some([x-dx,y-dy])}
            }
        }
        None
    }

    /// 4A61A0 的方向 -1 分支，初始选点与落地后解困传入不同步长。
    pub fn find_position_step(
        [x, y]: [i32; 2],
        limit: i32,
        step: i32,
        valid: impl Fn(i32, i32) -> bool,
    ) -> Option<[i32; 2]> {
        if !valid(x, y) {
            for radius in (step..=limit).step_by(step as usize) {
                for offset in (0..=radius).step_by(step as usize) {
                    let candidates = [
                        [x + radius, y + offset],
                        [x + radius, y - offset],
                        [x - radius, y + offset],
                        [x - radius, y - offset],
                        [x + offset, y + radius],
                        [x - offset, y + radius],
                        [x + offset, y - radius],
                        [x - offset, y - radius],
                    ];
                    if let Some(point) = candidates.into_iter().find(|&[a, b]| valid(a, b)) {
                        return Some(point);
                    }
                }
            }
            return None;
        }
        Some([x, y])
    }

    /// 4A1D80 写入 1×1 足迹和地图边界标志，4AC159 初始队伍为 200。
    /// 511230 的选点失败保留原坐标，4A2164 落地后由物品时钟再次检查。
    pub fn drop_position(&self, point: [i32; 2], landed: bool) -> Option<[i32; 2]> {
        let (limit, step) = if landed { (300, 5) } else { (320, 3) };
        Self::find_position_step(point, limit, step, |x, y| {
            IsMovablePosCollisionObject(
                self,
                &CollisionFootprint {
                    position: [x, y, 0],
                    width: 1,
                    depth: 1,
                    team: 200,
                    bounded_by_map: true,
                },
                0,
                &[],
            )
        })
    }

    /// 4A6770 调用 4A646A 的方向零分支。优先在同一行寻找落点，再逐行向两侧扩展。
    pub fn release_position(
        &self,
        mut actor: CollisionFootprint,
        height: i32,
        origin: [i32; 3],
        limit: i32,
    ) -> [i32; 3] {
        let [x, y, z] = actor.position;
        if z < 0 {
            return origin;
        }
        for dy in (0..=limit).step_by(3) {
            for dx in (0..=limit).step_by(3) {
                for u in [dx, -dx].into_iter().take(if dx == 0 { 1 } else { 2 }) {
                    for v in [dy, -dy].into_iter().take(if dy == 0 { 1 } else { 2 }) {
                        actor.position = [x + u, y + v, z];
                        if IsMovablePosCollisionObject(self, &actor, height, &[]) {
                            return actor.position;
                        }
                    }
                }
            }
        }
        [origin[0], origin[1], z]
    }

    /// 原 92AD50 的半开矩形集合查询；集合为空返回 false，供城镇对象的 4B3B20 直接消费。
    pub fn in_virtual_movable_area(&self, x: i32, y: i32) -> bool {
        self.virtual_movable_area
            .iter()
            .any(|&rect| contains_point(rect, [x, y]))
    }
    /// 直接读取 PVF 中的 TIL；普通图块与扩展图块保持脚本声明顺序。
    pub fn load(pvf: &Archive, path: &str, declaration: &Map) -> Result<Self> {
        let read_tiles = |paths: &[String]| -> Result<Vec<Vec<[i32; 14]>>> {
            paths
                .iter()
                .map(|name| Ok(Tile::parse(&pvf.read(&resolve(path, name)?)?)?.pass_type))
                .collect()
        };
        let map = Self {
            tiles: read_tiles(&declaration.tiles)?,
            extended_tiles: read_tiles(&declaration.extended_tiles)?,
            virtual_movable_area: declaration.virtual_movable_area.clone(),
            passive_objects: PassiveObjectCollision::load_area(pvf, &declaration.passive_objects)?,
        };
        ensure!(!map.tiles.is_empty(), "map has no ordinary tiles");
        Ok(map)
    }
    /// 原 438A80 丢弃不足一整排的扩展图块，普通图块为空时返回零。
    pub fn extension_rows(&self) -> usize {
        self.extended_tiles
            .len()
            .checked_div(self.tiles.len())
            .unwrap_or(0)
    }
    /// 原 439EF0：以第一块普通图块的通行记录数量作为普通高度。
    pub fn base_rows(&self) -> usize {
        self.tiles.first().map_or(0, Vec::len)
    }
    /// 原 4919C0：每排扩展图块增加十个纵向格子。
    pub fn rows(&self) -> usize {
        self.base_rows() + self.extension_rows() * 10
    }
    /// 原 491890：每个普通图块十四列，每列宽十六像素。
    pub fn columns(&self) -> usize {
        self.tiles.len() * 14
    }
    /// 490634..490686 以对象中心和普通 TIL 的总宽度比较，右端点不属于地图。
    pub(crate) fn contains_x(&self, x: i32) -> bool {
        x >= 0 && i64::from(x) < self.tiles.len() as i64 * 224
    }
    /// 4905E0 的地图中心点边界。死亡时可能处于浮空或击退中，不检查站立足迹和地面通行类型。
    pub fn contains_position(&self, [x, y]: [i32; 2]) -> bool {
        self.contains_x(x) && y >= 0 && i64::from(y) < self.rows() as i64 * 12
    }
    /// 原 4903C0：缺失图块视为通行类型 2；拒绝读取脚本之外的行列内存。
    pub fn pass_type(&self, x: usize, y: usize) -> i32 {
        let column = x / 14;
        let (tile, row) = if y < self.base_rows() {
            (self.tiles.get(column), y)
        } else {
            let extended_y = y - self.base_rows();
            if extended_y / 10 >= self.extension_rows() {
                return 2;
            }
            (
                self.extended_tiles
                    .get(extended_y / 10 * self.tiles.len() + column),
                extended_y % 10,
            )
        };
        tile.and_then(|tile| tile.get(row))
            .map_or(2, |row| row[x % 14])
    }
    /// 独立图块查询沿用传入的第三分量作为 +214 结果，角色从自身的浮空高度取得该值。
    pub fn can_place(&self, object: &CollisionFootprint) -> bool {
        self.can_place_on_tiles(object, object.position[2])
    }

    /// 原 4905E0：先查受限对象中心边界；虚拟区域覆盖格子判定，否则含末端格子扫描足迹。
    fn can_place_on_tiles(&self, object: &CollisionFootprint, floating_height: i32) -> bool {
        let [x, y, _] = object.position;
        if object.bounded_by_map && !crate::global::motion::IsinMapArea(self, [x, y]) {
            return false;
        }
        if object.width == 0 && object.depth == 0 {
            return true;
        }
        if !self.virtual_movable_area.is_empty() {
            // 原 92AD50 的四个值是 x、y、宽、高，右边和下边不包含在内。
            return self.in_virtual_movable_area(x, y);
        }
        let [left, top, right, bottom] = object.bounds();
        let first_column = (left / 16).max(0);
        let last_column = (right / 16).min(self.columns() as i32 - 1);
        let first_row = (top / 12).max(0);
        let last_row = (bottom / 12).min(self.rows() as i32 - 1);
        for column in first_column..=last_column {
            for row in first_row..=last_row {
                let passable = match self.pass_type(column as usize, row as usize) {
                    1 => floating_height >= 1,
                    2 => false,
                    3 => object.team == 0,
                    4 => object.team == 1,
                    _ => true,
                };
                if !passable {
                    return false;
                }
            }
        }
        true
    }
}

/// 普通格、悬空格、队伍限制格、扩展行及搜索失败都通过实际地图判定。
#[test]
fn breakable_drop_position() {
    let mut map = CNRDMap {
        tiles: vec![vec![[0; 14]; 10]],
        extended_tiles: vec![vec![[0; 14]; 10]],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    assert_eq!(map.drop_position([32, 60], false), Some([32, 60]));
    for kind in 1..=4 {
        map.tiles[0][5][2] = kind;
        assert_eq!(map.drop_position([32, 60], false), Some([29, 60]));
        assert_eq!(map.drop_position([32, 60], true), Some([27, 60]));
    }
    map.extended_tiles[0][0][2] = 2;
    assert_eq!(map.drop_position([32, 120], true), Some([27, 120]));
    assert_eq!(map.drop_position([-321, 60], false), None);
    assert_eq!(map.drop_position([-301, 60], true), None);
    assert_eq!(map.drop_position([-300, 60], true), Some([0, 60]));
}
