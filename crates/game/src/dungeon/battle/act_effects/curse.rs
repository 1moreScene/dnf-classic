//! 5EA150、5E8270。主光环拥有范围表，角色预警和怪物的属性附加分别计时。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::action::Appendage;

pub(super) struct Graphics {
    aura: Arc<GraphicSource>,
    warning: Arc<GraphicSource>,
}
impl Graphics {
    /// 5E9C17、5E9CFB 按各自 PTL 的目录绑定动画。
    pub(super) fn load(pvf: &Archive) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            aura: crate::global::particle::CreateParticleCreater(pvf, "common/etc/particle/aura/curseaura.ptl")?,
            warning: crate::global::particle::CreateParticleCreater(pvf, "monster/ghoul/particle/ghoulcurse.ptl")?,
        }))
    }
}

struct Member {
    phase: Phase,
    emitter: Option<Emitter>,
}

enum Phase {
    Ally,
    Waiting(i32),
    Warning(i32),
    Check,
    End,
}

pub(in crate::dungeon::battle) struct Aura {
    graphics: Arc<Graphics>,
    damage: i32,
    radius: i32,
    // 5E82D5 保存在 +84。5E9C60 没有用它代替 +8C 的首次等待时间。
    _parameter: i32,
    delay: i32,
    master: i32,
    scan: Option<i32>,
    members: BTreeMap<Identity, Member>,
}

impl Aura {
    /// AF0532 读取前三项，7E5350 最后写入 +B8，供新受体的计时器使用。
    pub(super) fn new(
        graphics: Arc<Graphics>,
        [damage, radius, parameter, delay]: [i32; 4],
        now: i32,
    ) -> Box<Self> {
        Box::new(Self {
            graphics,
            damage,
            radius,
            _parameter: parameter,
            delay,
            master: now,
            scan: None,
            members: BTreeMap::new(),
        })
    }

    /// 5E8AD6、5E8C94 对主光环和范围内对象均从高度加 32 的位置发射。
    fn emit(&self, player: &mut PlayerCharacter, mut pos: [i32; 3], now: i32) -> Result<()> {
        pos[2] += 32;
        let scene = &mut player.particles;
        let mut emitter = scene.emitter(now);
        scene.emit_following(&self.graphics.aura, &mut emitter, pos, now, None)?;
        Ok(())
    }

    /// 主体死亡或注销时撤销它仍在维持的同队附加。
    pub(in crate::dungeon::battle) fn release(&self, allies: &mut Vec<(Identity, bool)>) {
        for (&id, member) in &self.members {
            if matches!(member.phase, Phase::Ally) {
                allies.push((id, false));
            }
        }
    }

    /// 578320 排除自身，5E78D0 只接纳角色和同队怪物。先记录操作，避免遍历中修改场景。
    pub(in crate::dungeon::battle) fn advance(
        &mut self,
        actors: &[(Identity, [i32; 3], i32, u16, u32)],
        owner: Identity,
        origin: [i32; 3],
        team: u16,
        controller: bool,
        controls: impl Fn(Identity) -> bool,
        player: &mut PlayerCharacter,
        now: i32,
        allies: &mut Vec<(Identity, bool)>,
        hits: &mut Vec<StatusObjectPacket>,
    ) -> Result<()> {
        if crate::character::equipment_effects::scan_due(&mut self.scan, now, 100) {
            let inside = |(id, pos, _, group, flags): &(_, _, _, _, _)| {
                *id != owner
                    && (*flags == 0x111 || (*flags == MONSTER && *group == team))
                    && object_in_range(origin, *pos, self.radius)
            };
            self.members.retain(|id, member| {
                let keep = actors.iter().any(|a| a.0 == *id && inside(a));
                if !keep && controller && matches!(member.phase, Phase::Ally) {
                    allies.push((*id, false));
                }
                keep
            });
            for &(id, _, _, _, flags) in actors.iter().filter(|a| inside(a)) {
                self.members.entry(id).or_insert_with(|| Member {
                    emitter: None,
                    phase: if flags == MONSTER {
                        if controller {
                            allies.push((id, true));
                        }
                        Phase::Ally
                    } else {
                        Phase::Waiting(now)
                    },
                });
            }
        }
        if now.wrapping_sub(self.master) >= 125 {
            self.master = now;
            self.emit(player, origin, now)?;
        }
        for &(id, pos, height, _, _) in actors {
            let Some(Member { phase, emitter }) = self.members.get_mut(&id) else {
                continue;
            };
            // 5E9DC0 到期只切换到状态 3。下一次更新才读取高度和当前受击框。
            match phase {
                Phase::Waiting(start) if now.wrapping_sub(*start) >= self.delay => {
                    player
                        .particles
                        .emit_graphics(self.graphics.warning.clone(), pos, now);
                    *phase = Phase::Warning(now);
                }
                Phase::Warning(start) if now.wrapping_sub(*start) >= 1500 => *phase = Phase::Check,
                Phase::Check if controls(id) => {
                    *phase = Phase::End;
                    if pos[2] < 50 {
                        hits.push(StatusObjectPacket {
                            owner: Some(owner),
                            identity: [0; 2],
                            target: id,
                            index: 42005,
                            parameter: self.damage,
                            keep_damage_reaction: true,
                            position: [0; 3],
                            contact: [
                                pos[0] as i16,
                                pos[1] as i16,
                                (pos[2] + height / 2) as i16,
                                0,
                                0,
                                0,
                            ],
                        });
                    }
                }
                Phase::End => *phase = Phase::Waiting(now),
                _ => (),
            }
            if matches!(phase, Phase::Ally) || pos[2] < 50 {
                // PTL 每秒八粒。逐帧更新同一发射器，避免按帧率反复领取首粒。
                let scene = &mut player.particles;
                let clock = emitter.get_or_insert_with(|| scene.emitter(now));
                scene.emit_following(
                    &self.graphics.aura,
                    clock,
                    [pos[0], pos[1], pos[2] + 32],
                    now,
                    None,
                )?;
            } else {
                *emitter = None;
            }
        }
        Ok(())
    }

    /// 同一施术者的即时暗属性攻击必须指向仍在光环内的角色。
    pub(in crate::dungeon::battle) fn accepts(&self, p: &StatusObjectPacket) -> bool {
        p.index == 42005
            && p.keep_damage_reaction
            && p.parameter == self.damage
            && self
                .members
                .get(&p.target)
                .is_some_and(|m| matches!(m.phase, Phase::Check | Phase::End))
    }
}

impl Battle {
    /// 5E91FD 由光环控制端执行入场恢复与攻速附加。5E8256 退场解除，时间到期也会自动清理。
    pub(in crate::dungeon::battle) fn apply_curse_allies(
        &mut self,
        allies: Vec<(Identity, bool)>,
        now: i32,
    ) -> Result<()> {
        for (id, enter) in allies {
            let Some(m) = self
                .monsters
                .iter_mut()
                .find(|m| m.identity() == id && m.hp > 0 && !m.acknowledged)
            else {
                continue;
            };
            let changes = vec![crate::global::status::CreateChangeStatus(stat::ATTACK_SPEED, true, 300.)];
            let effect = if enter {
                m.assign_act_hp(super::super::act::restored(m.hp, m.max_hp(), 1, true), now)?;
                Appendage::Change {
                    duration: 5000,
                    changes,
                }
            } else {
                Appendage::Delete {
                    duration: 0,
                    changes,
                }
            };
            let recipient = m.instance_candidate();
            m.act_attributes
                .get_or_insert_with(Default::default)
                .Append(recipient, effect, now);
        }
        Ok(())
    }

    /// 5E9E0B 和 +308 在受体控制端检查普通受击保护，再经 6BE920、4FA3A0 请求 42005。
    pub(in crate::dungeon::battle) fn apply_curse_contact(
        &mut self,
        player: &PlayerCharacter,
        p: StatusObjectPacket,
    ) {
        if !self.controls_aura_target(self.local_actor(), p.target) {
            return;
        }
        if !std::iter::once(player)
            .chain(self.apcs.iter().map(|a| &a.player))
            .any(|a| {
                a.runtime.network_identity == Some(p.target) && a.runtime.can_receive_checked_hit()
            })
        {
            return;
        }
        if let Some(owner) = self
            .monsters
            .iter_mut()
            .find(|m| Some(m.identity()) == p.owner)
        {
            owner.act_effects.contacts.push(p);
        }
    }
}
