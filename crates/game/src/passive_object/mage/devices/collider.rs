//! 690850 选择目标，692730 接收双标识，6914C0 把被选对象的位置转换成局部攻击框。

// 此处的 SkillTargetPacket.skill 是目标列表的增删命令。
pub(crate) const ADD_TARGETS: u8 = 0;
pub(crate) const REMOVE_TARGETS: u8 = 1;

use crate::global::object::GetZPos;
use super::*;
use crate::interval_timer::IntervalTimer;
use dnf_protocol::{nudp::PeerMessage, peer::SkillTargetPacket};

pub(in crate::passive_object) struct Collider {
    scan: IntervalTimer,
    hit: IntervalTimer,
    pull: [i32; 4],
    pub(super) fields: BTreeMap<Identity, crate::character::pull::PullField>,
    pub(super) start: BTreeMap<Identity, i32>,
    pub(in crate::passive_object) boxes: Vec<[i32; 6]>,
    holds: BTreeMap<Identity, i32>,
    attack_at: Option<i32>,
    pub(super) smoke_at: [Option<i32>; 5],
}

impl Collider {
    /// 69047D 设置的选敌间隔首检立即触发。690F76 的命中周期首检只建立时钟。
    pub(super) fn new(interval: i32, pull: [i32; 4]) -> Box<Self> {
        Box::new(Self {
            scan: IntervalTimer::new(100, -1, false, true),
            hit: IntervalTimer::new(interval, -1, false, false),
            pull,
            fields: BTreeMap::new(),
            start: BTreeMap::new(),
            boxes: Vec::new(),
            holds: BTreeMap::new(),
            attack_at: None,
            smoke_at: [None; 5],
        })
    }
}

impl ObjectWorld {
    /// 690850…690DF2 只在控制席选敌。先剔除无效成员，补空位时保留已经连上的目标。
    pub(crate) fn collider_targets(
        &mut self,
        owner: Identity,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| !o.dead && o.definition.index == FLUORE_COLLIDER && o.isMyControlObject())
        else {
            return Ok(());
        };
        let o = &mut self.instances[i];
        let here = o.position();
        let peer_id = o.peer_id;
        let Some(d) = o.mage_device.as_mut() else {
            return Ok(());
        };
        if d.phase != DEVICE_OPERATING || d.signalled || !d.collider.as_mut().is_some_and(|s| s.scan.isOnEvent(now)) {
            return Ok(());
        }
        let (radius, height, count) = (d.radius, d.height, d.max_targets);
        let old = d.targets.clone();
        let mut keep = Vec::new();
        let mut remove = Vec::new();
        for id in old {
            if let Some(c) = self.scene.iter().find(|c| {
                c.network == Some(id)
                    && c.alive
                    && c.position[2] <= height
                    && crate::global::motion::GetDistanceObject(here, c.position, false) <= radius
            }) {
                keep.push((id, c.hp.unwrap_or_default()));
            } else {
                remove.push(id);
            }
        }
        while keep.len() > count {
            let (n, _) = keep.iter().enumerate().min_by_key(|(_, x)| x.1).unwrap();
            remove.push(keep.remove(n).0);
        }
        let mut add = Vec::new();
        if keep.len() < count {
            let mut choices = self.wave_targets(owner, here, radius, height, false);
            choices.sort_by_key(|(c, _)| std::cmp::Reverse(c.hp.unwrap_or_default()));
            for (c, _) in choices {
                let Some(id) = c.network else { continue };
                if keep.iter().any(|v| v.0 == id) || add.contains(&id) {
                    continue;
                }
                add.push(id);
                if add.len() + keep.len() >= count {
                    break;
                }
            }
        }
        let o = &mut self.instances[i];
        for (skill, targets) in [(ADD_TARGETS, add), (REMOVE_TARGETS, remove)] {
            if targets.is_empty() {
                continue;
            }
            o.collider_change(skill, &targets);
            if let Some(identity) = peer_id {
                out.push(
                    SkillTargetPacket {
                        identity,
                        skill,
                        targets,
                    }
                    .byte_count_message()?,
                );
            }
        }
        Ok(())
    }

    /// 692730 只能操作同一创建席的 23054，观察端不依据本地 HP 再作排序。
    pub(crate) fn receive_collider_targets(&mut self, packet: SkillTargetPacket) -> bool {
        let Some(o) = self.instances.iter_mut().find(|o| {
            o.remote && !o.dead && o.definition.index == FLUORE_COLLIDER && o.peer_id == Some(packet.identity)
        }) else {
            return false;
        };
        let Some(d) = o.mage_device.as_ref() else {
            return false;
        };
        let t = &packet.targets;
        if packet.skill > REMOVE_TARGETS || t.is_empty() || d.signalled || t.len() > u8::MAX as usize {
            return false;
        }
        if packet.skill == ADD_TARGETS && t.len() > d.max_targets {
            return false;
        }
        for (i, id) in t.iter().enumerate() {
            if t[..i].contains(id) || d.targets.contains(id) != (packet.skill == REMOVE_TARGETS) {
                return false;
            }
            if packet.skill == ADD_TARGETS
                && !self.scene.iter().any(|c| {
                    c.network == Some(*id)
                        && c.alive
                        && !matches!(c.kind, crate::action::Kind::Passive(_))
                })
            {
                return false;
            }
        }
        o.collider_change(packet.skill, t);
        true
    }
}

impl PassiveObject {
    /// 692480 每个标识只保留一份。6925C0 逐项移除，不能把一名受体退出当成全部解散。
    fn collider_change(&mut self, kind: u8, targets: &[Identity]) {
        let z = GetZPos(self);
        if let Some(d) = self.mage_device.as_mut()
            && let Some(c) = &mut d.collider
        {
            if kind == ADD_TARGETS {
                let [radius, height, x, y] = c.pull;
                d.targets.extend_from_slice(targets);
                for &id in targets {
                    c.start.insert(id, self.last);
                    c.fields.insert(
                        id,
                        crate::character::pull::PullField::allies(
                            radius,
                            [x, y],
                            z - height / 2,
                            z + height / 2,
                        ),
                    );
                }
            } else {
                d.targets.retain(|id| !targets.contains(id));
                for id in targets {
                    c.fields.remove(id);
                    c.start.remove(id);
                }
            }
        }
    }

    /// 692480 每个目标各自维护 5AC4A0 的成员和余数，两条电弧的牵引中心不能合并。
    pub(crate) fn collider_pulls(
        &mut self,
        now: i32,
        actors: &[crate::character::pull::PullActor],
        out: &mut Vec<(Identity, [i32; 2])>,
    ) {
        if let Some(d) = self.mage_device.as_mut()
            && !d.signalled
            && let Some(c) = &mut d.collider
        {
            if c.fields.is_empty() {
                return;
            }
            // 5D7400 的 +8E0 查找先排除所有已连接目标，剩余对象才进入 5AC3D0。
            let others = actors
                .iter()
                .copied()
                .filter(|a| !d.targets.contains(&a.point.identity))
                .collect::<Vec<_>>();
            for (id, field) in &mut c.fields {
                if let Some(point) = actors
                    .iter()
                    .find(|a| a.point.identity == *id && !a.point.excluded)
                {
                    field.advance(now, point.point, &others, out);
                }
            }
        }
    }

    /// 691513 复制 etc[22] 首帧，横向局部坐标按施术者朝向换算，Z 为目标高度的三分之二。
    pub(super) fn collider_hit_frame(&mut self, s: &mut Device, d: &DeviceDefinition, now: i32) {
        let Some(c) = &mut s.collider else { return };
        if c.attack_at.is_some_and(|at| now.wrapping_sub(at) >= 100) {
            self.attack_enabled = false;
            c.attack_at = None;
        }
        if !c.hit.isOnEvent(now) {
            return;
        }
        let here = self.position();
        c.boxes.clear();
        for id in &s.targets {
            let Some(t) = self.scene.iter().find(|t| t.network == Some(*id)) else {
                continue;
            };
            let Some(b) = self.hold_targets.iter().find(|b| b.key == t.key) else {
                continue;
            };
            for mut a in d.etc[22].clip.frames[0].attack_boxes.iter().copied() {
                a[0] += (t.position[0] - here[0]) * if self.motion.right { 1 } else { -1 };
                a[1] += t.position[1] - here[1];
                a[2] += t.position[2] - here[2] + 2 * b.height / 3;
                c.boxes.push(a);
            }
        }
        c.attack_at = Some(now);
        self.attack_enabled = true;
        self.history.reset_for_attack();
    }

    /// 690E30 通过 +310 的接触在目标上安装 648810。拘束只占状态九，不固定浮空位置。
    pub(crate) fn collider_hold(&mut self, id: Identity, now: i32, eligible: impl FnOnce() -> bool) {
        if self.definition.index == FLUORE_COLLIDER && eligible()
            && let Some(d) = self.mage_device.as_mut()
            && let Some(c) = &mut d.collider
        {
            c.holds.insert(id, now.wrapping_add(d.interval[1]));
        }
    }

    /// 5B93B0 以 S7 为界释放，不会因当前轮的攻击开关关闭而提前放开目标。
    pub(crate) fn holds_collider_target(&self, id: Identity, now: i32) -> bool {
        !self.dead
            && self
                .mage_device
                .as_ref()
                .and_then(|d| d.collider.as_ref())
                .and_then(|c| c.holds.get(&id))
                .is_some_and(|&end| now.wrapping_sub(end) < 0)
    }
}
