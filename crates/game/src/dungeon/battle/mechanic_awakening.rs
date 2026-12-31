//! 7BAC40 表 E2D06C 的 60019。此机器人从拥有者读取斗志之歌，不生成攻击物件。
use dnf_pvf::equipment::change_status as stat;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{
    character::equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
    jobs::gunner::mechanic::{
        awakening::{FightingSpirit, ROBOT},
        is_robot,
    },
    particle_scene::GraphicSource,
    passive_object::EffectClip,
};
use dnf_protocol::peer::{APC_NETWORK, SummonMonster, SummonPacket};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

/// 7CCAF0 与 7CCB60 在各自执行时查询房间，按调用顺序交给音频管理器。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FightingSpiritAudio {
    Start,
    Release { last: bool },
}

pub(super) struct Instance {
    module: CNRDAuraModule,
    changes: [ChangeStatus; 2],
    duration: i32,
    quake: EffectClip,
    debris: Arc<GraphicSource>,
}

impl PlayerCharacter {
    /// 尚未提交的召唤同样需要房间推进一次。
    pub(super) fn pending_fighting_spirit(&self) -> bool {
        self.fighting_spirit()
            .is_some_and(|song| song.pending().is_some())
    }
}

impl FightingSpirit {
    /// 混合了其他怪物的非法包也必须由本入口拒绝，不能回落到通用工厂。
    pub(super) fn handles_summon(packet: &SummonPacket) -> bool {
        packet.monsters.iter().any(|m| m.index == ROBOT)
    }

    /// 6FDDBA…6FDE1F 的 16h 使用动作一，附加参数只携带三轴初速和两个方向。
    fn packet(self, source: [u16; 2], team: u16, id: [u16; 2]) -> SummonPacket {
        SummonPacket {
            channel: false,
            source,
            inherited: 0,
            team,
            monsters: vec![SummonMonster {
                index: ROBOT,
                level: self.level,
                identity: id,
                direction: self.right.into(),
                position: self.position.map(|v| v as i16),
                action: 1,
                data: self.data.to_vec(),
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        }
    }

    /// 观察端不重复抽取弹射方向，先核对范围、所属角色与已登记的等级。
    pub(super) fn accepts(mut self, p: &SummonPacket, source: [u16; 2], team: u16) -> bool {
        let [m] = p.monsters.as_slice() else {
            return false;
        };
        if m.position[2] < 0 || !crate::jobs::gunner::mechanic::robots::valid_launch(&m.data) {
            return false;
        }
        // 6FDE1F 发射时的坐标由 16h 提供，9458D0 安装三轴。19h 只给本次召唤资格，不携带位置。
        self.position = m.position.map(i32::from);
        self.data.copy_from_slice(&m.data);
        self.packet(source, team, m.identity) == *p
    }
}

impl Battle {
    /// 4FAB70 由所属角色控制席分配编号。本机与接收端都经同一通用召唤工厂。
    pub(super) fn resolve_fighting_spirit(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if !IsMyControlObject(&player.runtime) || player.runtime.hp.dead {
            return Ok(());
        }
        let Some(cast) = player.fighting_spirit().and_then(|song| song.take()) else {
            return Ok(());
        };
        let source = [APC_NETWORK, self.local_actor()];
        let team = self
            .roster
            .group(source[1])
            .context("missing FightingSpirit team")?;
        let ids = self.summon(
            pvf,
            map,
            player,
            cast.packet(source, team, [u16::MAX; 2]),
            now,
        )?;
        self.install_fighting_spirit(pvf, ids[0], player)
    }

    /// 6FDE1F 观察席只在 19h 授权后接收一次。创建和附加安装都成功后才交付。
    pub(super) fn receive_fighting_spirit(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &PlayerCharacter,
        sender: u16,
        packet: SummonPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(song) = player.fighting_spirit() else {
            return Ok(false);
        };
        let Some(cast) = song.pending() else {
            return Ok(false);
        };
        let Some(team) = self.roster.group(sender) else {
            return Ok(false);
        };
        if !cast.accepts(&packet, [APC_NETWORK, sender], team) {
            return Ok(false);
        }
        let id = packet.monsters[0].identity;
        if !self.create_summons(pvf, map, sender, packet, now, None)? {
            return Ok(false);
        }
        self.install_fighting_spirit(pvf, id, player)?;
        song.take();
        Ok(true)
    }

    /// 7CDF97、7CE0F0 创建时只构造附加状态和距离模块，附层由 +60C 初始化。
    pub(super) fn install_fighting_spirit(
        &mut self,
        pvf: &Archive,
        id: [u16; 2],
        player: &PlayerCharacter,
    ) -> Result<()> {
        let m = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id)
            .context("missing FightingSpirit")?;
        let (duration, radius, attributes) = FightingSpirit::parameters(
            &player.runtime.skills,
            &player.skill_environment.modifier,
        )?;
        let changes = std::array::from_fn(|i| crate::global::status::CreateChangeStatus(
            [stat::STRENGTH, stat::INTELLIGENCE][i],
            false,
            attributes[i] as f32,
        ));
        m.fighting_spirit = Some(Box::new(Instance {
            module: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: changes[0].clone(),
                },
                None,
                None,
            ),
            changes,
            duration,
            quake: EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani")?,
            debris: crate::global::particle::CreateParticleCreater(pvf, "monster/gunner/robot/particle/rx78_boom.ptl")?,
        }));
        Ok(())
    }
}
impl Battle {
    /// 7CCB60 注销时当场保存是否还有另一台，保留同轮 17h 后再次 16h 的先后关系。
    pub(super) fn release_fighting_spirit(&mut self) {
        let last = !self
            .monsters
            .iter()
            .any(|m| !m.acknowledged && m.info.monster_index == ROBOT);
        self.summons
            .spirit_audio
            .push(FightingSpiritAudio::Release { last });
    }

    /// 取走本轮实际发生的播放和注销。观察端只接到 16h 时没有播放事件。
    pub fn take_fighting_spirit_audio(&mut self) -> Vec<FightingSpiritAudio> {
        std::mem::take(&mut self.summons.spirit_audio)
    }
}

impl Monster {
    /// 501935 调度 +60C，7CCAF0 先调用父类 50B180，模式仍为零才挂 ETC 0 并改成 24。
    pub(super) fn fighting_spirit_mode(
        &mut self,
        now: i32,
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        self.advance_native_ai_mode_base(self.control.target.is_some(), now)?;
        if self.native_ai_mode.mode == 0 {
            self.native_layer(0, 1, [0; 2], now)?;
            // 7CC8E0 跳过调用者，另一台死亡但尚未注销时仍有登记。
            if !party
                .before
                .iter()
                .chain(party.after)
                .any(|m| !m.acknowledged && m.info.monster_index == ROBOT)
            {
                party.summons.spirit_audio.push(FightingSpiritAudio::Start);
            }
            self.change_native_ai_mode(24, now)?;
        }
        Ok(())
    }

    /// 7CCDBB…7CCE04 到期进入状态五，不走普通定时召唤的状态十三。
    pub(super) fn check_fighting_spirit_lifetime(&mut self, now: i32) -> Result<()> {
        if self.hp > 0
            && self
                .fighting_spirit
                .as_ref()
                .is_some_and(|v| now.wrapping_sub(self.created) >= v.duration)
        {
            self.hp = 0;
            self.switch(State::Down, now)?;
        }
        Ok(())
    }
    /// 7CD930…7CDB72 待机循环声随动作撤销。死亡只有地震动画和 Rx78_Boom 发射器。
    pub(super) fn enter_fighting_spirit(&mut self, previous: State, now: i32) -> Result<()> {
        if matches!(previous, State::Moving | State::Waiting) {
            self.native.sound_groups.push((16, None));
        }
        if matches!(self.state, State::Waiting | State::Moving) {
            self.native.sound_groups.push((16, Some("ROBOT_MOVE_LOOP")));
        }
        if self.state == State::Down && previous != State::Down {
            let pos = self.position();
            let data = self.fighting_spirit.as_ref().unwrap();
            let scene = self.object_particles.get_or_insert_with(Box::default);
            data.quake
                .emit(scene, [pos[0], pos[1] + 1, pos[2]], self.right, None, now)?;
            scene.emit_at_position(&data.debris, pos, self.right, now);
        }
        Ok(())
    }
}

/// 7CBFB0 先按角色类别或 DD4D28 过滤。7CCA90 比较首项，7CCE60 和 7CC980 成对安装与撤销。
pub(super) fn collect(
    monsters: &mut [Monster],
    actors: &[AuraActor],
    changes: &mut AuraChanges,
    now: i32,
) {
    const INTERVAL: i32 = 250;
    let mut active = false;
    let scan = monsters.iter().any(|m| {
        let Some(v) = m
            .fighting_spirit
            .as_ref()
            .filter(|_| m.hp > 0 && !m.acknowledged)
        else {
            return false;
        };
        active = true;
        v.module.will_scan(now, INTERVAL)
    });
    if !active {
        return;
    }
    let mut targets = Vec::new();
    if scan {
        let robots = monsters
            .iter()
            .filter(|m| m.hp > 0 && !m.acknowledged && is_robot(m.info.monster_index.into()))
            .map(Monster::identity)
            .collect::<std::collections::HashSet<_>>();
        targets.extend(
            actors
                .iter()
                .copied()
                .filter(|t| changes.has_character(t.identity) || robots.contains(&t.identity)),
        );
    }
    for m in monsters
        .iter_mut()
        .filter(|m| m.hp > 0 && !m.acknowledged && m.fighting_spirit.is_some())
    {
        let point = AuraActor {
            identity: m.identity(),
            team: m.team(),
            position: m.position(),
            excluded: false,
        };
        let source = AuraSource {
            actor: point.identity,
            object: None,
        };
        let v = m.fighting_spirit.as_mut().unwrap();
        let scanned = v.module.scan_field_iter(
            now,
            INTERVAL,
            point,
            targets.iter().copied(),
            false,
            0x2c,
            source,
            changes,
        );
        if !scanned {
            continue;
        }
        for &target in &v.module.members {
            changes.maintain_pair(
                source,
                target,
                0x2c,
                scanned,
                |old| v.changes[0].value <= old,
                |_| v.changes.clone(),
            );
        }
    }
}
