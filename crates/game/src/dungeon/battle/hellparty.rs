//! CNSealedGateOfHellDungeon。29 预留的地图身份在控制端发出 16 或 2E 时才进入场景。
use super::*;
use crate::passive_object::PassiveObject;
use dnf_protocol::peer::{APC_NETWORK, MapApcPacket, SummonMonster, SummonPacket};

type Wave = (Vec<(MapMonster, Arc<Template>)>, Vec<Apc>);

#[derive(Default)]
pub struct HellWaves {
    pub(super) waiting: BTreeMap<u16, Wave>,
    pub(super) source: Option<[u16; 2]>,
    pub(super) engaged: bool,
    pub(super) started: bool,
    notify: bool,
}

impl HellWaves {
    /// 493E59 已预留的 111 编号不能分配给跨房携带的召唤物。
    pub(super) fn apc_ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.waiting
            .values()
            .flat_map(|(_, actors)| actors.iter().map(|a| a.identity()[1]))
    }

    /// 休眠的特殊物件不计作正在战斗的敌人。挑战开始后两波之间不能提前换房。
    pub(super) fn blocks_gate(&self) -> bool {
        self.engaged && !self.waiting.is_empty()
    }

    /// 门再次关闭和恢复时，客户端需要同步更换通道的附件。
    pub fn engaged(&self) -> bool {
        self.engaged
    }

    /// 6C5416…6C5436 仅控制端在第一波创建后提交一次无正文命令。
    pub fn take_start(&mut self) -> bool {
        std::mem::take(&mut self.notify)
    }
}

/// 6C45BB 对应 4FADA9 的 211 域。地图预留行不携带角色召唤的持续时间。
fn monster_packet(source: &PassiveObject, m: &MapMonster, position: [i16; 3]) -> SummonPacket {
    SummonPacket {
        channel: true,
        source: source.local_identity(),
        inherited: 0,
        team: 100,
        monsters: vec![SummonMonster {
            index: m.monster_index,
            level: m.monster_level,
            identity: [MONSTER as u16, m.monster_unique_id],
            direction: source.motion.right.into(),
            position,
            action: 0,
            data: vec![],
            parameters: None,
            factory_argument: 0,
            field_2d50: 0,
        }],
    }
}

/// 6C47AD 将队伍和对象号分别从 +92C 表取出，封印门的阵营为敌方。
fn apc_packet(source: &PassiveObject, a: &Apc, position: [i16; 3]) -> MapApcPacket {
    MapApcPacket {
        source: source.local_identity(),
        index: a.getAICharacterIndex(),
        team: a.team,
        level: a.info.monster_level,
        uid: a.identity()[1],
        position,
        right: source.motion.right,
        inherited: 0,
    }
}

impl Battle {
    /// CombatHandler 只检查带波次前缀的地图行。尚未生成的下一波也必须清空，普通召唤不影响深渊限制。
    pub fn hell_cleared(&self) -> bool {
        self.hell_waves.started
            && self.hell_waves.waiting.is_empty()
            && self.monsters.iter().all(|m| m.info.prefix == 0 || m.acknowledged)
            && self.apcs.iter().all(|a| a.info.prefix == 0 || a.acknowledged)
    }

    /// 6C4810 分别遍历 +91C 与 +92C。抽点只发生在控制端，本地与接收方共用安装入口。
    pub(super) fn release_hell_wave(
        &mut self,
        source: &mut PassiveObject,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some((&wave, (mobs, apcs))) = self.hell_waves.waiting.first_key_value() else {
            return Ok(false);
        };
        let first = !self.hell_waves.started;
        let source_id = source.local_identity();
        if !self.is_host()
            || self.monsters.iter().any(|m| {
                m.hostile
                    && !m.acknowledged
                    && m.info.prefix != wave
                    && !(first && m.source() == Some(source_id))
            })
            || self
                .apcs
                .iter()
                .any(|a| a.hostile() && !a.acknowledged && a.info.prefix != wave)
        {
            return Ok(false);
        }
        let broadcast = self.roster.members.iter().flatten().count() > 1;
        let mut monsters = Vec::with_capacity(mobs.len());
        let mut actors = Vec::with_capacity(apcs.len());
        for (m, _) in mobs {
            if let Some(pos) = source.seal_position(map, now)? {
                monsters.push(monster_packet(source, m, pos));
            }
        }
        for a in apcs {
            if let Some(pos) = source.seal_position(map, now)? {
                actors.push(apc_packet(source, a, pos));
            }
        }
        for p in monsters {
            ensure!(
                self.install_hell_monster(source, map, &p, now)?,
                "invalid reserved MOB"
            );
            if broadcast {
                self.summons.created.push(p.message()?);
            }
        }
        for p in actors {
            ensure!(
                self.install_hell_apc(source, map, p, now)?,
                "invalid reserved APC"
            );
            if broadcast {
                self.summons.created.push(p.message());
            }
        }
        // 6C4917 无条件推进波号，+BC 未找到落点时也不重复派发本波。
        self.hell_waves.waiting.remove(&wave);
        self.hell_waves.started = true;
        self.hell_waves.notify |= first;
        Ok(true)
    }

    /// 一次只消费当前波中已经核对的记录。同模板的多个 UID 不能合并。
    fn installed_hell_member(&mut self) {
        if let Some(entry) = self.hell_waves.waiting.first_entry()
            && entry.get().0.is_empty()
            && entry.get().1.is_empty()
        {
            entry.remove();
        }
        self.hell_waves.started = true;
        self.hell_waves.engaged = true;
        self.score.spawn(1);
    }

    /// 9457A8 保留地图身份，复用 29 的怪物能力和本帧的动作时钟。
    pub(super) fn install_hell_monster(
        &mut self,
        source: &PassiveObject,
        map: &CNRDMap,
        packet: &SummonPacket,
        now: i32,
    ) -> Result<bool> {
        let [m] = packet.monsters.as_slice() else {
            return Ok(false);
        };
        if !source.valid_seal_position(map, m.position) || self.has_object(m.identity) {
            return Ok(false);
        }
        let Some((&wave, (mobs, _))) = self.hell_waves.waiting.first_key_value() else {
            return Ok(false);
        };
        let Some(i) = mobs
            .iter()
            .position(|(row, _)| row.monster_unique_id == m.identity[1])
        else {
            return Ok(false);
        };
        let (row, template) = &mobs[i];
        if monster_packet(source, row, m.position) != *packet {
            return Ok(false);
        }
        let mut actor = Monster::spawn(
            template.clone(),
            row.clone(),
            m.position.map(i32::from),
            true,
            now,
        )?;
        actor.right = m.direction == 1;
        actor.set_master(Some(self.roster.host), now);
        self.check_spawn_after_boss(&mut actor)?;
        self.hell_waves.waiting.get_mut(&wave).context("missing hell wave")?.0.remove(i);
        self.target_registry.register(crate::action::Key::Monster(actor.identity()));
        self.register_darksteel_monster(&mut actor);
        lower_spirit::notify(&mut self.monsters,actor.info.monster_index,true);
        self.monsters.push(actor);
        self.installed_hell_member();
        Ok(true)
    }

    /// 2E 的来源必须属于当前房主控制的封印门，不使用装备 APC 的创建许可。
    pub fn receive_map_apc(
        &mut self,
        sender: u16,
        world: &ObjectWorld,
        map: &CNRDMap,
        packet: MapApcPacket,
        now: i32,
    ) -> Result<bool> {
        if sender != self.host_actor() || self.is_host() {
            return Ok(false);
        }
        let Some(source) = world
            .instances
            .iter()
            .find(|o| o.peer_id == Some(packet.source))
        else {
            return Ok(false);
        };
        self.install_hell_apc(source, map, packet, now)
    }

    /// 94524C…94535D 重置等待动作、AI 及移动时钟，避免把入房后的等待时间算作战斗时间。
    fn install_hell_apc(
        &mut self,
        source: &PassiveObject,
        map: &CNRDMap,
        p: MapApcPacket,
        now: i32,
    ) -> Result<bool> {
        if !source.valid_seal_position(map, p.position)
            || self.has_object([APC_NETWORK, p.uid])
            || self.roster.members.contains(&Some(p.uid))
        {
            return Ok(false);
        }
        let Some(mut entry) = self.hell_waves.waiting.first_entry() else {
            return Ok(false);
        };
        let actors = &mut entry.get_mut().1;
        let Some(i) = actors.iter().position(|a| a.identity()[1] == p.uid) else {
            return Ok(false);
        };
        let actor = &mut actors[i];
        if apc_packet(source, actor, p.position) != p {
            return Ok(false);
        }
        actor.enter_room(p.uid, now)?;
        actor.ai = crate::ai_character::Controller::new(actor.ai.scripts.clone(), now);
        let runtime = &mut actor.player.runtime;
        runtime.resources.facing = if p.right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let mut foot = runtime.collision_footprint();
        foot.team = i32::from(p.team);
        foot.position = p.position.map(i32::from);
        let [x, y] = map
            .character_spawn_position(foot, runtime.floating_height)
            .unwrap_or_else(|| {
                let [x, y, _] = source.position();
                [x, y]
            });
        runtime.physics.axes[0].position = x as f32;
        runtime.physics.axes[1].position = y as f32;
        actor.setMaster(self.roster.host, self.roster.local);
        self.target_registry.register(crate::action::Key::Character(actor.identity()));
        self.apcs.push(actors.remove(i));
        self.installed_hell_member();
        Ok(true)
    }
}
