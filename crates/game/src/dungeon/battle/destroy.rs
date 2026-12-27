//! AECE83 → 50B870。地图怪物报告原 42 并等待 38，席位召唤走原 17；不按怪物编号区分。
use super::*;
use crate::action::{Candidate, Command, Key, Kind, Program, Subject};
use dnf_protocol::peer::BehaviorPacket;

/// 频道检查本房实际来源的原生销毁入口或 ACT 声明，不伪造控制端的逐帧触发结果。
pub fn declared_destruction(
    pvf: &Archive,
    sources: &[MapMonster],
    target: &MapMonster,
) -> Result<bool> {
    // 848E6C、835146、807352、821720/8217C0 的原生自毁不依赖 ACT。
    // 无归属角色时仅承认当前房间仍存活的同一地图对象，不能代替其他目标。
    let index = target.monster_index;
    if !target.is_apc()
        && (native_rtti::krazy_ivan(index)
            || zealot::can_sacrifice(index)
            // 82F44E 直接置教徒 HP 为零，需要房内有吞噬者和该受体。
            || starfish::edible(index) && sources.iter().any(|s|!s.is_apc() && native_rtti::devourer(s.monster_index))
            || golem::spirit(index)
            || rebirth_zealot::explosion_column(index).is_some())
        && sources.contains(target)
    {
        return Ok(true);
    }
    destruction_sources(pvf, sources, target, false)
}

/// 已经结算的来源只能通过注销时仍可运行的独立处理动作指定另一只怪物。
pub fn declared_removal_destruction(
    pvf: &Archive,
    retired: &[MapMonster],
    target: &MapMonster,
) -> Result<bool> {
    if !target.is_apc() && retired.iter().any(|m| !m.is_apc()
        && golem::soul_for(m.monster_index,target.monster_index).is_some()) {
        return Ok(true);
    }
    destruction_sources(pvf, retired, target, true)
}

/// 42 可能先结算来源再结算受体。静态筛选仍须包含受体和原始模板编号。
fn destruction_sources(
    pvf: &Archive,
    sources: &[MapMonster],
    target: &MapMonster,
    removed: bool,
) -> Result<bool> {
    if sources.is_empty() {
        return Ok(false);
    }
    let paths = Doc::paths(pvf)?;
    let candidate = |m: &MapMonster| Candidate {
        key: Key::Monster([MONSTER as u16, m.monster_unique_id]),
        network: Some([MONSTER as u16, m.monster_unique_id]),
        kind: Kind::Monster(m.monster_index.into()),
        team: Some(100),
        position: [0; 3],
        right: true,
        level: m.monster_level.into(),
        hp: None,
        max: None,
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let scene = sources
        .iter()
        .chain(removed.then_some(target))
        .filter(|m| !m.is_apc())
        .map(candidate)
        .collect::<Vec<_>>();
    let target = candidate(target).key;
    let mut cache = BTreeMap::new();
    for source in sources.iter().filter(|m| !m.is_apc()) {
        if !cache.contains_key(&source.monster_index) {
            let (owner, doc) = Doc::load(pvf, &paths, source.monster_index)?;
            let proc_path = doc.resource(&owner, "[proc action]", 0)?;
            if removed {
                let Some(path) = proc_path else { continue };
                let program = Program::compile_for_proc(&crate::action::playback_document(
                    &pvf.read(&path)?,
                )?)?;
                if program.permits_removal_destruction(candidate(source), &scene, target) {
                    return Ok(true);
                }
                continue;
            }
            let mut pending = doc
                .0
                .iter()
                .flat_map(|d| &d.values)
                .filter(|v| v.to_ascii_lowercase().ends_with(".act"))
                .map(|v| relative(&owner, v))
                .collect::<Result<Vec<_>>>()?;
            let mut seen = std::collections::BTreeSet::new();
            let mut programs = vec![];
            while let Some(path) = pending.pop() {
                if !seen.insert(path.clone()) || pvf.find(&path).is_err() {
                    continue;
                }
                let doc = crate::action::playback_document(&pvf.read(&path)?)?;
                if let Some(base) = doc.base_animation().filter(|s| !s.is_empty())
                    && crate::passive_object::ResourceCheck::default()
                        .animation(pvf, &relative(&path, base)?)?
                        .is_none()
                {
                    continue;
                }
                for d in doc.behaviors.iter().flatten() {
                    for name in &d.values {
                        if name.to_ascii_lowercase().ends_with(".act") {
                            pending.push(relative(&path, name)?);
                        }
                    }
                }
                programs.push(if proc_path.is_some() {
                    Program::compile_for_proc(&doc)?
                } else {
                    Program::compile_for_playback(&doc)?
                });
            }
            cache.insert(source.monster_index, programs);
        }
        if cache[&source.monster_index]
            .iter()
            .any(|p| p.permits_destruction(candidate(source), &scene, target))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Monster {
    /// 50B9CF 的 42 读取 +22D8。保留 50166F 记录的角色，尚无归属时才使用 4C1650 的 FFFF。
    /// 召唤物不占频道地图行，仍由自身的退场流程发送 17h。
    pub(super) fn die_from_script(&mut self) -> Result<()> {
        self.die()?;
        if self.is_map_monster() {
            self.killer = Some(self.control.attacker.unwrap_or(u16::MAX));
        }
        Ok(())
    }

    /// AED173 → 507180 → 4C3A30 直接赋值，不产生 ON DAMAGE；零生命沿普通死亡时钟退场。
    pub(super) fn assign_act_hp(&mut self, value: i32, now: i32) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        let value = self.requested_hp(value.clamp(0, self.max_hp().max(0)), now)?;
        if value == 0 {
            self.last = Some(now);
            self.die_from_script()?;
        } else {
            self.hp = value;
        }
        Ok(())
    }
    /// 50B9C2 只由目标控制者提交 42。沿用最近有效击杀归属；无攻击者保持 FFFF。
    pub(super) fn request_act_destroy(&mut self, now: i32) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        self.act_destroyed = true;
        self.last = Some(now);
        self.die_from_script()
    }
}

impl Battle {
    /// 33 保存原攻击槽，05 可以先抵达。按原槽行为验证，不能在倒地动作中查找旧攻击行为。
    pub(super) fn receive_act_destruction(
        &mut self,
        sender: u16,
        p: &BehaviorPacket,
        room: &[Candidate],
    ) -> Result<bool> {
        if sender == self.local_actor()
            || !self.roster.members.contains(&Some(sender))
            || p.action[0] != 9
        {
            return Ok(false);
        }
        let Some(source) = self
            .monsters
            .iter()
            .find(|m| m.identity() == p.source && m.master() == Some(sender))
        else {
            return Ok(false);
        };
        let Some(slot) = source.data.attack_slot(p.action[1].into()) else {
            return Ok(false);
        };
        // 换动作文件之后 33h 的攻击原槽不变，实际行为取当前实例绑定的 ACT。
        let motion = if source.state == State::Attack(slot) {
            source.attack_body()
        } else {
            &source.data.skills[slot].motion
        };
        let Some(program) = motion.movement.as_deref() else {
            return Ok(false);
        };
        let creates = program.monster_target_creations(p.trigger.into(), p.behavior.into());
        let destroys = program.destroys(p.behavior.into());
        if !destroys && creates.is_empty() {
            return Ok(false);
        }
        let mut scene = self.monsters.iter().map(Monster::instance_candidate).collect::<Vec<_>>();
        // 仅为创建引入有网络身份的在场角色、APC 和脚本查询到的 OBJ。销毁仍只在怪物域内核对。
        if !destroys {
            let actors = if room.is_empty() { source.objects.action_scene() } else { room };
            scene.extend(actors.iter().filter(|c| {
                c.alive && c.network.is_some() && (matches!(c.kind, Kind::Character(_) | Kind::Apc)
                    || motion.queries_passive && matches!(c.kind, Kind::Passive(_)))
            }).copied());
            if motion.queries_passive {
                scene = revival_actors::with_passive_objects(
                    std::borrow::Cow::Owned(scene), &self.monsters,
                ).into_owned();
            }
        }
        let Some(keys) = p
            .targets
            .iter()
            .map(|id| scene.iter().find(|c| c.network == Some(*id)).map(|c| c.key))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(false);
        };
        let me = source.instance_candidate();
        let subject = Subject {
            me,
            objects: &scene,
            master: me.master,
            frame: -1,
            hit: keys.first().copied().filter(|key| {
                matches!(key, Key::Monster(id) if source.state == State::Attack(slot)
                    && source.act_movement.as_ref().is_some_and(|m| m.confirmed_hits.contains(id)))
            }),
            attacker: None,
            removed: None,
        };
        if !crate::action::State::new(program, 0).accepts_targets(
                program,
                p.trigger.into(),
                p.behavior.into(),
                &subject,
                &keys,
            )
        {
            return Ok(false);
        }
        let targets = scene
            .iter()
            .filter(|c| p.targets.contains(&c.network.unwrap()))
            .copied()
            .collect::<Vec<_>>();
        let source_index = self
            .monsters
            .iter()
            .position(|m| m.identity() == p.source)
            .unwrap();
        let mut accepted = false;
        // 每条创建指令对每个筛选出的实例各执行一次，不能把第一份 15h 当成整组已经交付。
        if !creates.is_empty()
            && source.state == State::Attack(slot)
            && source.changed_motion.is_none()
        {
            let offset = source.data.skills[slot].throws.len();
            let count = program.creation_dispatches(p.trigger.into(), p.behavior.into());
            let effects = program.behavior_appendages(p.behavior.into()).cloned().collect::<Vec<_>>();
            let m = &mut self.monsters[source_index];
            if let Some(exec) = &mut m.act_movement
                && (0..count).any(|n| exec.behaviors_received.insert((p.trigger, p.behavior, n)))
            {
                for &target in targets.iter().filter(|t| t.key != me.key) {
                    m.objects.directed.extend(effects.iter().cloned().map(|effect| {
                        (me, target, Command::Appendage(effect))
                    }));
                }
                for index in creates {
                    m.thrown[offset + index] = true;
                    exec.received_creations
                        .extend(targets.iter().map(|&target| (index, me, target)));
                }
                accepted = true;
            }
        }
        if !destroys {
            return Ok(accepted);
        }
        for target in targets {
            let m = self
                .monsters
                .iter_mut()
                .find(|m| Some(m.identity()) == target.network)
                .unwrap();
            if !m.act_destroyed {
                m.act_destroyed = true;
                accepted = true;
                self.monsters[source_index]
                    .objects
                    .directed
                    .push((me, target, Command::Destroy));
            }
        }
        Ok(accepted)
    }
}
