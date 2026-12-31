//! 834B70 消费状态十九。CNAppendageTimerFireDamage 由受体持有，不占用抗性表中的灼伤槽。
use super::*;
use crate::{particle::Emitter, particle_scene::GraphicSource};
use dnf_protocol::peer::StatusObjectPacket;

/// 835A90、DC9FC0 延迟创建的脚下粒子与 42004 的瞬时攻击分开。
pub(super) fn graphic(pvf: &Archive, id: u16) -> Result<Option<Arc<GraphicSource>>> {
    matches!(id, 50011 | 56415)
        .then(|| {
            crate::global::particle::CreateParticleCreater(
                pvf,
                "passiveobject/common/particle/firemissileparticlefloor.ptl",
            )
        })
        .transpose()
}

pub(super) struct CNAppendageTimerFireDamage {
    owner: Option<[u16; 2]>,
    pub(super) stats: AttackerDamageProperties,
    since: i32,
    last: i32,
    ended: bool,
    graphic: Arc<GraphicSource>,
    emitter: Option<Emitter>,
    contact: Option<StatusObjectPacket>,
}
impl CNAppendageTimerFireDamage {
    /// 578EA0 先关掉到期实例，再在同一轮作严格大于比较。间隔从实际触发的帧开始重新数。
    fn tick(&mut self, now: i32) -> bool {
        let elapsed = now.wrapping_sub(self.since);
        self.ended = elapsed >= 10000;
        if elapsed <= self.last + 999 {
            return false;
        }
        self.last = elapsed;
        true
    }
}

impl Monster {
    /// 7B9CD0 安装 CNEvangelistOfTwilight 的覆盖表。
    pub(super) fn twilight(&self) -> bool {
        self.data.native.as_ref().is_some_and(|n| n.fire.is_some())
    }
    /// 835730 只在状态八的槽零抽取，8336A0 其余攻击沿用基类投掷。
    pub(super) fn twilight_attack(&self) -> bool {
        self.twilight() && matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
    }
    /// 835792 在 507FA0 前按目标各抽一次，不读取 STUCK。
    pub(super) fn roll_twilight(&mut self, target: [u16; 2], mut roll: impl FnMut() -> u32) {
        if self.twilight_attack() && roll() % 100 < 30 {
            self.native.fire_pending.push(target);
        }
    }
}
impl Battle {
    /// 834C72 只替换同一受体的旧实例，其他受体的时钟和粒子不重启。
    fn install_timed_fire(&mut self, i: usize, target: [u16; 2], now: i32) {
        let m = &self.monsters[i];
        let Some(graphic) = m.data.native.as_ref().and_then(|n| n.fire.clone()) else {
            return;
        };
        self.fire_timers.insert(
            target,
            CNAppendageTimerFireDamage {
                owner: Some(m.identity()),
                stats: m.attack_values(),
                since: now,
                last: 0,
                graphic,
                emitter: None,
                contact: None,
                ended: false,
            },
        );
    }
    /// 8357EC 的状态通知和本地附加共用同一对目标标识，不切换本体动作。
    pub(super) fn resolve_timed_fire(&mut self, i: usize, now: i32, send: bool) {
        for target in std::mem::take(&mut self.monsters[i].native.fire_pending) {
            self.install_timed_fire(i, target, now);
            if send {
                self.monsters[i].native.fire_notify.push(target);
            }
        }
    }
    /// 51CC50 按双标识解析。只允许当前控制席在槽零给活动敌人发送一次。
    pub(super) fn receive_timed_fire(&mut self, sender: u16, i: usize, args: &[i32]) -> bool {
        let [a, b] = args else { return false };
        let (Ok(a), Ok(b)) = (u16::try_from(*a), u16::try_from(*b)) else {
            return false;
        };
        let target = [a, b];
        let m = &self.monsters[i];
        if self.local_actor() == sender
            || m.master() != Some(sender)
            || !m.active()
            || m.acknowledged
            || !m.twilight_attack()
        {
            return false;
        }
        let team = self
            .apcs
            .iter()
            .find(|a| a.identity() == target && !a.acknowledged && !a.player.runtime.hp.dead)
            .map(|a| a.team)
            .or_else(|| {
                self.monsters
                    .iter()
                    .find(|v| v.identity() == target && v.hp > 0 && !v.acknowledged)
                    .map(Monster::team)
            })
            .or_else(|| {
                (target[0] == 0x111)
                    .then(|| self.roster.group(target[1]))
                    .flatten()
            });
        if team.is_none_or(|t| t == m.team()) {
            return false;
        }
        let now = m.last.unwrap_or(m.created);
        if !self.monsters[i].champion_contacts.insert(target) {
            return false;
        }
        self.install_timed_fire(i, target, now);
        true
    }

    /// 835A90 逐帧在受体脚下发射。833BF0 的 4A8E70 只在受体控制席建对象，脚下与半高接触点独立。
    pub(super) fn advance_timed_fire(
        &mut self,
        player: &mut PlayerCharacter,
        actors: &[([u16; 2], [i32; 3], i32, u16, u32)],
        now: i32,
    ) -> Result<()> {
        if self.fire_timers.is_empty() {
            return Ok(());
        }
        self.fire_timers
            .retain(|id, v| !v.ended && actors.iter().any(|a| a.0 == *id));
        for &(target, position, height, _, _) in actors {
            if !self.fire_timers.contains_key(&target) {
                continue;
            }
            let local = self.controls_aura_target(self.local_actor(), target);
            let timer = self.fire_timers.get_mut(&target).unwrap();
            let emitter = timer
                .emitter
                .get_or_insert_with(|| player.particles.emitter(now));
            player
                .particles
                .emit_following(&timer.graphic, emitter, position, now, None)?;
            let tick = timer.tick(now);
            // 578DA0 只清理已注销的来源，受体的计时仍在继续。
            if timer.owner.is_some() {
                if let Some(m) = self
                    .monsters
                    .iter()
                    .find(|m| Some(m.identity()) == timer.owner && !m.acknowledged)
                {
                    if tick {
                        timer.stats = m.attack_values();
                    }
                } else {
                    timer.owner = None;
                }
            }
            if tick && local {
                let [x, y, z] = position;
                timer.contact = Some(StatusObjectPacket {
                    owner: timer.owner,
                    identity: [0; 2],
                    target,
                    index: 42004,
                    parameter: 20,
                    position: [0; 3],
                    keep_damage_reaction: false,
                    contact: [x as i16, y as i16, (z + height / 2) as i16, 0, 0, 0],
                });
            }
        }
        Ok(())
    }

    /// 833D84 的 42004 参数、指定受体、来源和零尺寸接触框均要一致。
    pub fn timed_fire_contact(&self, p: &StatusObjectPacket) -> bool {
        p.index == 42004
            && p.parameter == 20
            && p.position == [0; 3]
            && !p.keep_damage_reaction
            && p.contact[3..] == [0; 3]
            && self
                .fire_timers
                .get(&p.target)
                .is_some_and(|t| t.owner == p.owner)
    }

    /// 6BE920 直接交给指定命中队列。到期帧也保留到本轮队列取完。
    pub(super) fn take_timed_fire(
        &mut self,
    ) -> Vec<(StatusObjectPacket, AttackerDamageProperties)> {
        self.fire_timers
            .values_mut()
            .filter_map(|t| Some((t.contact.take()?, t.stats.clone())))
            .collect()
    }
}
