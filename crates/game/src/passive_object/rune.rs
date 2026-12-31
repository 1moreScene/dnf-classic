//! 608120…6083xx 的符文柱与 D98B34 对应的 CNAppendagedRuneGhost。
use dnf_pvf::equipment::change_status as stat;
use crate::character::active_status::ActiveStatus;
use super::*;
use dnf_protocol::peer::SummonPacket;
use dnf_pvf::equipment::ChangeStatus;

#[derive(Default)]
pub(super) struct Instance {
    next: i32,
    kane: Option<Identity>,
    lost: bool,
    scream: bool,
    declared: Vec<SummonPacket>,
    installed: bool,
}

impl PassiveObject {
    /// 6CD630 分开初始化柱的 +954 和三种颜色的 +958，幽灵只读自身的两个参数。
    pub(super) fn start_rune(&mut self, now: i32) -> Result<()> {
        let need = match self.definition.index {
            51324 => 12,
            51325 | 51326 => 11,
            51327 => 2,
            _ => return Ok(()),
        };
        ensure!(
            self.definition.document.int_data.len() >= need,
            "incomplete rune parameters"
        );
        if self.definition.index != 51327 {
            self.team = Some(100);
        }
        self.rune = Some(Box::new(Instance {
            next: now,
            ..Default::default()
        }));
        Ok(())
    }

    /// 6CD780 的第四至第六项分别是红绿蓝，按两个附层的声明次序设置。
    pub(super) fn tint_rune(&mut self) {
        let colors = match self.definition.index {
            51324 => [[180, 50, 255], [150, 50, 255]],
            51325 => [[50, 70, 255], [50, 100, 255]],
            51326 => [[200, 80, 50], [170, 100, 50]],
            _ => return,
        };
        for (layer, c) in self.attached.iter_mut().zip(colors) {
            layer.clock.rgb_override = Some(c);
        }
    }

    /// 6CD830 在剩余时长严格介于 1 和 256 之间时覆盖透明度，过期后才请求销毁。
    pub(super) fn update_rune(&mut self, age: i32, alive: bool) -> Result<()> {
        let d = &self.definition.document.int_data;
        if self.definition.index == 51327 {
            if self.native_controls() && (!alive || d[1] > 0 && age >= d[1]) {
                self.destroy()?;
            }
            return Ok(());
        }
        let left = d[8] - age;
        if (2..256).contains(&left) {
            if let Some(clock) = &mut self.animation {
                clock.alpha_override = Some(left as u8);
            }
            for layer in &mut self.attached {
                layer.clock.alpha_override = Some(left as u8);
            }
        }
        if left < 0 && self.native_controls() {
            self.destroy()?;
        }
        Ok(())
    }

    /// 6CDD88 仅在当前位置可通行时尝试百像素搜索，6CDEF4 则在不可通行时搜索五十像素。
    fn summon_rune(
        &self,
        ghost: bool,
        map: &crate::world::CNRDMap,
        bodies: &[MovementBody],
    ) -> Result<Option<SummonPacket>> {
        let Some(source) = self.peer_id else {
            return Ok(None);
        };
        let [x, y, _] = self.position();
        let valid = |a, b| self.can_move_to([a, b, 0], Some(map), bodies, &mut None);
        let point = if valid(x, y) == ghost {
            crate::global::motion::SimpleMoveToNearMovablePos([x, y], if ghost { 100 } else { 50 }, valid)
        } else {
            Some([x, y])
        };
        let Some([x, y]) = point.or_else(|| ghost.then_some([x, y])) else {
            return Ok(None);
        };
        let d = &self.definition.document.int_data;
        Ok(Some(native_summon::packet(
            source,
            if ghost { 1089 } else { 1000 },
            100,
            d[if ghost { 7 } else { 10 }].try_into()?,
            [x, y, 0],
            self.motion.right,
            0,
            0,
        )?))
    }

    /// 黑柱同一帧可遇到尖叫和骷髅计时，分别按原 16h 怪物编号匹配。
    pub(super) fn rune_declaration(&self, index: u16) -> Option<SummonPacket> {
        self.rune
            .as_ref()?
            .declared
            .iter()
            .find(|p| p.monsters[0].index == index)
            .cloned()
    }

    /// 符文是周期发生源，每次成功交付只核销本次的声明。
    pub(super) fn finish_rune_summon(&mut self, index: u16) -> bool {
        let Some(s) = self.rune.as_mut() else {
            return false;
        };
        let Some(i) = s.declared.iter().position(|p| p.monsters[0].index == index) else {
            return false;
        };
        s.declared.remove(i);
        true
    }

    /// 6CDAD0 由目标控制席提交 4FAF50。6CDF90 则由柱控制席请求束缚，均排除离地目标。
    fn pulse_rune(&mut self) {
        let d = &self.definition.document.int_data;
        let blue = self.definition.index == 51325;
        let radius = if blue { d[9] } else { 90 };
        let [x, y, _] = self.position();
        for target in self.native_targets.iter() {
            let c = target.candidate;
            if !c.alive || c.team.is_none_or(|t| t == 100) || c.position[2] > 0 {
                continue;
            }
            let dx = i64::from(x - c.position[0]);
            let dy = i64::from(y - c.position[1]);
            if dx * dx + dy * dy > i64::from(radius) * i64::from(radius) {
                continue;
            }
            if blue {
                self.native_hits.push(NativeHit {
                    target: c.key,
                    contact: crate::collision::CollisionBox {
                        origin: c.position.map(|n| n as f32),
                        size: [0.; 3],
                    },
                    flags: [1, 1],
                });
            } else {
                self.native_target_commands.push(NativeTargetCommand {
                    target: c.key,
                    action: NativeTargetAction::ActiveStatus {
                        slot: crate::attack::AttackActiveStatus {
                            status: ActiveStatus::Hold as i32,
                            level: d[10] / 10,
                            ..Default::default()
                        },
                        source: crate::character::active_status::ActiveStatusSource {
                            identity: Some(self.local_identity()),
                            ..Default::default()
                        },
                        request: true,
                    },
                });
            }
        }
    }
}

impl ObjectWorld {
    /// 6CDCF0 每次尖叫重查空的 +950；首次未找到凯恩不建立虚构来源。
    pub(crate) fn rune_scream(&mut self, kane: Option<Identity>) {
        for o in &mut self.instances {
            if o.dead || o.definition.index == 51327 {
                continue;
            }
            if let Some(s) = o.rune.as_mut() {
                if s.kane.is_none() {
                    s.kane = kane;
                    s.lost = kane.is_none();
                }
                s.scream = !s.lost && s.kane.is_some();
            }
        }
    }

    /// 三种 +194 最后共用 61FBC0。独立 16h 在怪物工厂分配 UID 后再核销。
    pub(crate) fn advance_rune_sticks(
        &mut self,
        now: i32,
        map: &crate::world::CNRDMap,
        lost: Option<Identity>,
        skeletons: &mut usize,
    ) -> Result<()> {
        for o in &mut self.instances {
            if o.dead || !matches!(o.definition.index, 51324..=51326) {
                continue;
            }
            let controls = o.native_controls();
            let Some(s) = o.rune.as_mut() else { continue };
            if s.kane == lost && lost.is_some() {
                s.kane = None;
                s.scream = false;
            }
            let ghost = std::mem::take(&mut s.scream);
            let d = &o.definition.document.int_data;
            let black = o.definition.index == 51324;
            let due = now.wrapping_sub(s.next) > 0;
            if due {
                s.next = now.wrapping_add(d[if o.definition.index == 51325 { 10 } else { 9 }]);
            }
            let summon_black = due && black && (*skeletons as i32) < d[11];
            for (ghost, requested) in [(true, ghost), (false, summon_black)] {
                if requested && let Some(packet) = o.summon_rune(ghost, map, &self.bodies)? {
                    o.rune.as_mut().unwrap().declared.push(packet.clone());
                    if controls {
                        if !ghost {
                            *skeletons += 1;
                        }
                        self.native_summons.ready.push(packet);
                    }
                }
            }
            if due && !black && (controls || o.definition.index == 51325) {
                o.pulse_rune();
            }
        }
        Ok(())
    }

    /// 75D268…75D295 按受体物件表和控制权筛选，不能清空普通状态、其他玩家或之后生成的幽灵。
    pub(crate) fn purify_runes(&mut self, at: i32) -> Result<()> {
        for o in &mut self.instances {
            if !o.dead
                && o.definition.index == 51327
                && o.native_controls()
                && at.wrapping_sub(o.motion.spawn.at) >= 0
            {
                o.destroy()?;
            }
        }
        Ok(())
    }

    /// 6CE2AC 先用单精度最大生命乘双精度百分比，再按浮点比较限血。+884 只初始化一次。
    pub(crate) fn rune_changes(
        &mut self,
        id: Identity,
        hp: &mut i32,
        maximum: impl Fn() -> Option<i32>,
        out: &mut Vec<(Identity, ChangeStatus)>,
    ) {
        for o in &mut self.instances {
            if o.dead || o.definition.index != 51327 {
                continue;
            }
            let Some(s) = o.rune.as_mut() else { continue };
            let percent = o.definition.document.int_data[0];
            if !s.installed {
                let Some(maximum) = maximum() else { continue };
                let cap = (f64::from(maximum as f32) * (1. - f64::from(percent) * 0.01)) as f32;
                if *hp as f32 > cap {
                    *hp = crate::numeric::truncate_i32(f64::from(cap));
                }
                s.installed = true;
            }
            out.push((
                id,
                crate::global::status::CreateChangeStatus(stat::HP_MAX, true, -(percent as f32)),
            ));
        }
    }
}
