//! 5AC4A0 的范围牵引和 5AC180 逐像素移动。牵引本身不会强制受控状态。
use super::equipment_effects::{AuraActor, scan_due};
use crate::combat::target_kind::TargetKind;
use crate::world::{CNRDMap, CollisionFootprint};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct PullActor {
    pub point: AuraActor,
    pub kind: TargetKind,
    pub fixture: bool,
}

/// 5AC550 进入范围时给每个目标创建独立的位移计时器和两个轴余数。
struct PullClock {
    last: i32,
    fraction: [f32; 2],
}

/// 5AC9A0 在没有附着中心的情况下可直接记录世界坐标。5ABE00 仍按轴计算目标，零速轴不参与。
#[derive(Default)]
pub(crate) struct ContactPulls(BTreeMap<[u16;2],([i32;2],[i32;2],PullClock)>);
impl ContactPulls {
    /// 房间只在仍有接触受体时准备位移快照，末次交付后的移除由 advance 负责。
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 5ABDA0 刷新同一受体时重置余数，不能让两个相同的附加对象重复移动。
    pub(crate) fn attach(&mut self,id:[u16;2],target:[i32;2],speed:[i32;2],now:i32) {
        self.0.insert(id,(target,speed,PullClock{last:now,fraction:[0.;2]}));
    }
    /// 5AC9A0、6A76AC 刷新跟随来源的目标点。连续接触保留各自时钟与余数，离开当帧撤销。
    pub(crate) fn follow(&mut self, now:i32, actors:&[PullActor],
        mut project:impl FnMut(PullActor)->Option<([i32;2],[i32;2])>,
        output:&mut Vec<([u16;2],[i32;2])>) {
        let mut previous=std::mem::take(&mut self.0);
        for &actor in actors {
            if actor.fixture || actor.point.excluded { continue; }
            if let Some((point,speed))=project(actor) {
                let id=actor.point.identity;
                let clock=previous.remove(&id).map(|(_,_,clock)|clock)
                    .unwrap_or(PullClock{last:now,fraction:[0.;2]});
                self.0.insert(id,(point,speed,clock));
            }
        }
        self.advance(now,actors,output);
    }
    /// 5AC180 复用位移余数与地图阻挡交付，目标消失、固定物件或所有有效轴到位时撤销。
    pub(crate) fn advance(&mut self,now:i32,actors:&[PullActor],output:&mut Vec<([u16;2],[i32;2])>){
        self.0.retain(|id,(target,speed,clock)|{
            let Some(actor)=actors.iter().find(|a|a.point.identity==*id) else{return false};
            let pos=actor.point.position;
            if actor.fixture || actor.point.excluded || (0..2).all(|i|speed[i]==0||pos[i]==target[i]){return false;}
            let dt=now.wrapping_sub(clock.last);
            if dt>0{
                let shift=displacement(pos,*target,*speed,dt,&mut clock.fraction);
                clock.last=now;
                if shift!=[0;2] {output.push((*id,shift));}
            }
            true
        });
    }
}

#[derive(Default)]
pub(crate) struct PullField {
    pub radius: i32,
    pub speed: [i32; 2],
    pub maximum_z: i32,
    /// 5ACA46、5ACA5A 写入位移终点偏移，扫描中心仍为物件脚点。
    pub offset: [i32; 2],
    /// 5AC4A0 的 +95 与 +98。只取同队其他成员时可同时指定高度下界。
    allied_minimum_z: Option<i32>,
    last_scan: Option<i32>,
    members: BTreeMap<[u16; 2], PullClock>,
}

impl PullField {
    /// 5AC4A0 固定施放时的范围、速度和高度上界，源位置随角色移动。
    pub(crate) fn new(radius: i32, speed: [i32; 2], maximum_z: i32) -> Self {
        Self {
            radius,
            speed,
            maximum_z,
            ..Default::default()
        }
    }

    /// 692550 的 +94、+95、+96 依次为 0、1、0，以受体为中心且只牵引其余友方。
    pub(crate) fn allies(radius: i32, speed: [i32; 2], minimum_z:i32, maximum_z:i32) -> Self {
        Self { allied_minimum_z:Some(minimum_z), ..Self::new(radius,speed,maximum_z) }
    }

    /// 5D71E0 的逐成员绘制读取已扫描的集合，不单独再作一次范围判定。
    pub(crate) fn identities(&self)->impl Iterator<Item=[u16;2]> + '_ {
        self.members.keys().copied()
    }

    /// 692F60、5AC3D0、5AC0F0 只为高度和距离均符合的存活对象安装牵引，排除固定物件。
    pub(crate) fn advance(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: &[PullActor],
        output: &mut Vec<([u16; 2], [i32; 2])>,
    ) {
        let allied=self.allied_minimum_z.is_some();
        let accepts=|p:AuraActor| p.identity!=owner.identity && (p.team==owner.team)==allied;
        if scan_due(&mut self.last_scan, now, 250) {
            let mut previous = std::mem::take(&mut self.members);
            for actor in actors {
                let target = actor.point;
                if !actor.fixture
                    && !target.excluded
                    && accepts(target)
                    && self.allied_minimum_z.is_none_or(|z|z == -1 || target.position[2]>=z)
                    && (self.maximum_z == -1 || target.position[2] <= self.maximum_z)
                    && crate::global::motion::GetDistanceObject(owner.position, target.position, false) <= self.radius
                {
                    self.members.insert(
                        target.identity,
                        previous.remove(&target.identity).unwrap_or(PullClock {
                            last: now,
                            fraction: [0.; 2],
                        }),
                    );
                }
            }
        }
        for actor in actors {
            let p = actor.point;
            let Some(clock) = self.members.get_mut(&p.identity) else {
                continue;
            };
            if p.excluded || actor.fixture || !accepts(p) {
                self.members.remove(&p.identity);
                continue;
            }
            let dt = now.wrapping_sub(clock.last);
            let interval = self.speed.into_iter().max().unwrap_or_default();
            if interval <= 0 || dt < 1000 / interval || dt <= 0 {
                continue;
            }
            clock.last = now;
            let [x, y, _] = owner.position;
            let target = [x.wrapping_add(self.offset[0]), y.wrapping_add(self.offset[1])];
            let shift = displacement(p.position, target, self.speed, dt, &mut clock.fraction);
            if shift != [0; 2] {
                output.push((p.identity, shift));
            }
        }
    }
}

/// 5AC21E..5AC2EC 在逐轴移动之前判断是否为斜向。两轴都要移动时才乘 D156D4。
pub(crate) fn displacement(
    position: [i32; 3],
    target: [i32; 2],
    speed: [i32; 2],
    dt: i32,
    fraction: &mut [f32; 2],
) -> [i32; 2] {
    let delta = [target[0] - position[0], target[1] - position[1]];
    let diagonal = (0..2).all(|i| delta[i] != 0 && speed[i] != 0);
    std::array::from_fn(|i| {
        if delta[i] == 0 || dt <= 0 {
            return 0;
        }
        let n = f64::from(fraction[i])
            + f64::from(speed[i])
                * f64::from(dt)
                * f64::from(0.001f32)
                * if diagonal { f64::from(0.8f32) } else { 1. };
        fraction[i] = n.fract() as f32;
        let pixels = n as i32;
        if pixels > delta[i].abs() {
            // 5AC31E 每个像素都重查方向，等于中心时走正向，超出的偶数步相互抵消。
            delta[i] + (pixels - delta[i].abs()) % 2
        } else {
            pixels * delta[i].signum()
        }
    })
}

/// 5AC2F4..5AC3C8 以当前足迹逐像素检查通行。一轴受阻时仍然处理另一轴。
pub(crate) fn translate(
    map: &CNRDMap,
    mut foot: CollisionFootprint,
    height: i32,
    shift: [i32; 2],
    objects: &[crate::world::PassiveObjectCollision],
    passage: &crate::world::ObjectPassList,
) -> [i32; 3] {
    for (axis, n) in shift.into_iter().enumerate() {
        for _ in 0..n.unsigned_abs() {
            let mut next = foot;
            next.position[axis] += n.signum();
            if !map.can_place_instance(&next, height, objects, passage) {
                break;
            }
            foot = next;
        }
    }
    foot.position
}
