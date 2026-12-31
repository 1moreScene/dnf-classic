//! 72C400 → 4FAB70 → 7D3970 → 7D3CA0 → 7D3A50。南瓜工厂的召唤物为 60042。
use crate::global::animation::{GetFrameStartTime, IsEnd};
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use super::*;
use crate::{
    jobs::mage::MageState,
    particle_scene::ParticleScene,
    passive_object::{EffectClip, ObjectDefinition, native_summon_packet},
};
use dnf_protocol::peer::{StationaryObjectPacket, SummonPacket};

pub(super) struct Parameters {
    explosion: Arc<ObjectDefinition>,
    quake: EffectClip,
}

pub(super) struct Instance {
    art: Arc<Parameters>,
    life: i32,
    damage: i32,
    size: [u8; 2],
    child: Option<[u16; 2]>,
    moving: bool,
}

/// 72C43D 取 L5；无 options、无继承值。位置和朝向来自工厂而不是当前角色。
fn packet(
    player: &PlayerCharacter,
    team: u16,
    pos: [i32; 3],
    right: bool,
) -> Result<Option<SummonPacket>> {
    let Some(source) = player.runtime.network_identity else {
        return Ok(None);
    };
    let Some(skill) = GetSkill(&player.runtime.skills, crate::jobs::constants::mage::FUSION_CRAFT).filter(|s| s.level > 0) else {
        return Ok(None);
    };
    if !player.has_lantern_factory(pos, right) {
        return Ok(None);
    }
    let level = GetLevelData(
        skill,
        5,
        skill.level,
        Some(&mut player.skill_environment.modifier.clone()),
    );
    Ok(Some(native_summon_packet(
        source,
        60042,
        team,
        level.try_into()?,
        pos,
        right,
        0,
        0,
    )?))
}

impl Battle {
    /// 7D39D4、7D3A2C、7D3A3C 在怪物初始化时各取一次 S5、L4、S6，换装不重算。
    fn lantern_parameters(&mut self, pvf: &Archive, player: &PlayerCharacter) -> Result<Instance> {
        let art = if let Some(a) = &self.summons.lantern {
            a.clone()
        } else {
            self.summons
                .lantern
                .insert(Arc::new(Parameters {
                    explosion: Arc::new(ObjectDefinition::load(pvf, 23064)?),
                    quake: EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani")?,
                }))
                .clone()
        };
        let skill = &player.runtime.skills.skills[&crate::jobs::constants::mage::FUSION_CRAFT];
        let m = &mut player.skill_environment.modifier.clone();
        Ok(Instance {
            art,
            life: GetIntData(skill, 5, Some(m)),
            damage: GetPower(skill, 4, Some(m)),
            size: (GetIntData(skill, 6, Some(m)) as u16).to_le_bytes(),
            child: None,
            moving: false,
        })
    }

    /// 会话的 16h 公共工厂完成编号和模板装入后才写入这只召唤物的参数。
    pub(super) fn install_lantern_runner(
        &mut self,
        id: [u16; 2],
        instance: Instance,
    ) -> Result<()> {
        let runner = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id && m.info.monster_index == 60042)
            .context("missing LanternRunner")?;
        runner.lantern_runner = Some(Box::new(instance));
        runner.enter_lantern_runner(State::Waiting)
    }

    /// 在本帧职业物件更新完毕后取出每次请求，越出房间的坐标不进入 16h。
    pub(super) fn resolve_lantern_runners(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        for (pos, right, notice) in player.take_lantern_runners() {
            if player.runtime.hp.dead
                || !IsMyControlObject(&player.runtime)
                || !(0..map.columns() as i32 * 16).contains(&pos[0])
                || !(0..map.rows() as i32 * 12).contains(&pos[1])
            {
                continue;
            }
            let team = self
                .roster
                .group(self.local_actor())
                .context("missing LanternRunner team")?;
            let Some(p) = packet(player, team, pos, right)? else {
                continue;
            };
            let params = self.lantern_parameters(pvf, player)?;
            let ids = self.summon(pvf, map, player, p, now)?;
            self.install_lantern_runner(ids[0], params)?;
            if self.roster.members.iter().flatten().count() > 1
                && let Some(msg) = notice
            {
                self.summons.created.push(msg);
            }
        }
        Ok(())
    }

    /// 16h 只允许一个与 23063 对应的 60042，重复网络号由房间工厂拦截。
    pub(super) fn check_lantern_runner(
        &mut self,
        pvf: &Archive,
        player: &PlayerCharacter,
        p: &SummonPacket,
    ) -> Result<Option<([u16; 2], Instance)>> {
        let [row] = p.monsters.as_slice() else {
            return Ok(None);
        };
        let Some(mut expected) = packet(
            player,
            p.team,
            row.position.map(i32::from),
            row.direction == 1,
        )?
        else {
            return Ok(None);
        };
        expected.monsters[0].identity = row.identity;
        if &expected != p {
            return Ok(None);
        }
        Ok(Some((row.identity, self.lantern_parameters(pvf, player)?)))
    }

    /// 7D3B5B 的 15h 按 MON 的实际控制席和 WORD 大小验收；同一只怪物只能创建一次。
    pub fn receive_lantern_explosion(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<2>,
        scene: &mut ParticleScene,
        now: i32,
    ) -> Result<bool> {
        if p.index != 23064 || !self.accepts_stationary(sender, p) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let Some(r) = m.lantern_runner.as_ref() else {
            return Ok(false);
        };
        if r.child.is_some()
            || p.data != r.size
            || p.parameter != r.damage
            || p.direction != m.right.into()
        {
            return Ok(false);
        }
        let pos = p.position.map(i32::from);
        let attacking = matches!(m.state, State::Attack(_));
        let [x, y, z] = m.robot_explosion_position(attacking);
        let travel = if attacking {
            (225 * GetFrameStartTime(&m.animation, 3) + 999) / 1000
        } else {
            0
        };
        if pos[1] != y
            || (pos[0] - x).abs() > travel
            || (pos[2] != z && !(attacking && pos[2] == 20))
        {
            return Ok(false);
        }
        let def = r.art.explosion.clone();
        m.install_stationary(p, def, now)?;
        m.objects
            .instances
            .last_mut()
            .context("missing LanternRunner explosion")?
            .apply_creation_data(&p.data)?;
        m.lantern_effect(scene, p.identity, pos, now)?;
        Ok(true)
    }
}

impl Monster {
    /// 7D37E0 状态零启停声音组 17，状态八与 RX78 共用起跳计算。
    pub(super) fn enter_lantern_runner(&mut self, previous: State) -> Result<()> {
        let moving = matches!(self.state, State::Waiting | State::Moving);
        let r = self.lantern_runner.as_mut().unwrap();
        if moving && !r.moving && r.child.is_none() {
            self.native.sound_groups.push((17, Some("ROBOT_MOVE_LOOP")));
            r.moving = true;
        } else if !moving && matches!(previous, State::Waiting | State::Moving) {
            self.stop_lantern_sound();
        }
        if matches!(self.state, State::Attack(_)) {
            self.start_robot_jump()?;
        }
        Ok(())
    }

    /// 7D3790 退场停止正在播放的移动组。
    pub(super) fn stop_lantern_sound(&mut self) {
        if let Some(r) = &mut self.lantern_runner
            && std::mem::take(&mut r.moving)
        {
            self.native.sound_groups.push((17, None));
        }
    }

    /// +301D 保护创建路径；+301C 保护同一只怪物的震动和爆炸声。
    pub(super) fn lantern_detonated(&self) -> bool {
        self.lantern_runner
            .as_ref()
            .is_some_and(|v| v.child.is_some())
    }

    /// 7D3BB8 只生成一次独立 EarthQuake，不带 RX78 的碎片。
    fn lantern_effect(
        &mut self,
        scene: &mut ParticleScene,
        id: [u16; 2],
        [x, y, z]: [i32; 3],
        now: i32,
    ) -> Result<()> {
        self.stop_lantern_sound();
        let r = self.lantern_runner.as_mut().unwrap();
        r.child = Some(id);
        self.native.sounds.push("ROBOT_EX_01");
        r.art
            .quake
            .emit(scene, [x, y + 1, z], self.right, None, now)?;
        self.set_attack_position([-10000, -10000, 0]);
        Ok(())
    }

    /// 7D3CA0 攻击中的自爆等 ANI 完成；其余状态在寿命终点或来源离开 45 后触发。
    pub(super) fn advance_lantern_runner(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<()> {
        if !party.controller || self.lantern_detonated() {
            return Ok(());
        }
        let attacking = matches!(self.state, State::Attack(_));
        if attacking {
            self.advance_robot_jump(map, now, dt)?;
            if !IsEnd(&self.animation) {
                return Ok(());
            }
        } else {
            let life = self.lantern_runner.as_ref().unwrap().life;
            let casting = std::iter::once(&*player)
                .chain(party.others.iter().copied())
                .any(|p| {
                    p.runtime.network_identity == self.source()
                        && GetState(&p.runtime.action).job::<MageState>()
                            == Some(MageState::FusionCraft)
                });
            if casting && (life == 0 || now.wrapping_sub(self.created) < life) {
                return Ok(());
            }
        }
        let r = self.lantern_runner.as_ref().unwrap();
        let pos = self.robot_explosion_position(attacking);
        let id = self.publish_robot_explosion(
            player,
            party,
            now,
            r.art.explosion.clone(),
            pos,
            r.damage,
            r.size,
        )?;
        self.lantern_effect(&mut player.particles, id, pos, now)
    }

    /// 复用房间的子物件回收时序，保持 MON 的攻击归属直至 23064 注销。
    pub(super) fn finish_lantern_runner(
        &mut self,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        self.finish_robot_explosion(party, now, self.lantern_runner.as_ref().unwrap().child)
    }
}
