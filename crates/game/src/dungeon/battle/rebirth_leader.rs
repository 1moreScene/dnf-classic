//! 7BF6F0、823F30、823D70、823B40。CNRebirthLeader 的范围附加和念气罩各有自己的时钟。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::{
    character::equipment_effects::{AuraActor, object_in_range, scan_due},
    particle::Emitter,
    particle_scene::GraphicSource,
};
use dnf_pvf::equipment::ChangeStatus;

pub(super) struct Parameters {
    change_time: i32,
    change: ChangeStatus,
    check_interval: i32,
    chance: i32,
    dust_interval: i32,
    pub(super) guard_interval: i32,
    dust: Arc<GraphicSource>,
}

impl Parameters {
    /// 823F5C 使用召唤表长度，跳过怪物/数量对与父类的三个参数。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        if id != 1043 {
            return Ok(None);
        }
        let row = mob.field("[int data]")?;
        let start = 4 + 2 * usize::try_from(row.integer(0)?)?;
        Ok(Some(Box::new(Self {
            change_time: row.integer(start)?,
            // 5E93F8、5E9412、5E941E 分别是体力（[physical defense]）、百分比和 +84 的值。
            change: crate::global::status::CreateChangeStatus(
                stat::VITALITY,
                true,
                row.integer(start + 1)? as f32,
            ),
            check_interval: row.integer(start + 2)?,
            chance: row.integer(start + 3)?,
            dust_interval: row.integer(start + 4)?,
            guard_interval: row.integer(start + 5)?,
            dust: crate::global::particle::CreateParticleCreater(pvf, "monster/zealotrebirth/particle/dust.ptl")?,
        })))
    }
}

pub(super) struct Instance {
    last_check: i32,
    last_guard: i32,
    last_dust: i32,
    cancelled: bool,
    found: bool,
    dust: Emitter,
    aura: Option<CNAuraChangeStatusRebirthGBLLeader>,
}

impl Instance {
    /// 8239B0、823F8C、824014 和 8240B9 在构造时启动，切换动作不重置。
    pub(super) fn new(now: i32) -> Self {
        Self {
            last_check: now,
            last_guard: now,
            last_dust: now,
            cancelled: false,
            found: false,
            dust: Emitter::new(now),
            aura: None,
        }
    }
}

#[derive(Default)]
struct CNAuraChangeStatusRebirthGBLLeader {
    scan: Option<i32>,
    members: BTreeMap<[u16; 2], (i32, Emitter)>,
}

impl Monster {
    /// 马塞尔的范围附加由原槽一开启，与角色自身是否携带光环无关。
    pub(super) fn has_leader_aura(&self) -> bool {
        self.leader.as_ref().is_some_and(|l| l.aura.is_some())
    }

    /// 823E56 仅待机且严格超时才抽取。失败也重新计时，成功后在本实例只申请一次。
    pub(super) fn try_rebirth_leader_cast(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<bool> {
        let (Some(params), Some(leader)) = (&self.data.leader, &mut self.leader) else {
            return Ok(false);
        };
        // 04 的速度区分移动和静止，二者在 05 / +1E20 都是状态 0。
        if !matches!(self.state, State::Waiting | State::Moving)
            || leader.aura.is_some()
            || now.wrapping_sub(leader.last_check) <= params.check_interval
        {
            return Ok(false);
        }
        leader.last_check = now;
        if (player.runtime.damage.random_value() % 100) as i32 >= params.chance {
            return Ok(false);
        }
        self.switch(
            State::Attack(
                self.data
                    .attack_slot(1)
                    .context("missing leader aura motion")?,
            ),
            now,
        )?;
        Ok(true)
    }

    /// 823B82 先执行父类换招；823C45、823C94 指定第 24 组的固定行，不经随机发言门。
    pub(super) fn enter_leader(&mut self, now: i32) {
        let (Some(params), Some(leader)) = (&self.data.leader, &mut self.leader) else {
            return;
        };
        leader.cancelled = false;
        let State::Attack(i) = self.state else {
            if self.state == State::Down {
                self.native.sounds.push("B_RELIGION_DIE");
            }
            return;
        };
        match self.data.skills[i].index {
            1 if leader.aura.is_none() => leader.aura = Some(Default::default()),
            2 => {
                self.request_speech(24, Some(0), false);
                self.native
                    .sounds
                    .extend(["R_B_RELIGION_ATK", "B_RELIGION_SWING"]);
            }
            3 => {
                self.request_speech(24, Some(1), false);
                self.native
                    .sounds
                    .extend(["R_B_RELIGION_ATK", "B_RELIGION_THROW"]);
            }
            5 => {
                // 823D20 未到间隔时也重新启动计时，控制端在下一次投掷检查前请求待机。
                leader.cancelled = now.wrapping_sub(leader.last_guard) < params.guard_interval;
                leader.last_guard = now;
            }
            _ => {}
        }
    }

    /// 823DDC 的尘埃以主人为原点。5E7980 仅接受 111h 角色，5E8D9C 的受体粒子抬高 32。
    pub(super) fn advance_leader_effects(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        apcs: &[Apc],
        controller: bool,
        now: i32,
    ) -> Result<()> {
        if self.acknowledged || self.hp <= 0 {
            return Ok(());
        }
        if controller && self.leader.as_ref().is_some_and(|v| v.cancelled) {
            self.switch(State::Waiting, now)?;
        }
        let point = self.position();
        let (Some(params), Some(leader)) = (&self.data.leader, &mut self.leader) else {
            return Ok(());
        };
        if !leader.found && self.control.target.is_some() {
            // 50B54C 首次取得目标后播放并清空 +2698。
            leader.found = true;
            self.native.sounds.push("B_RELIGION_01");
        }
        if now.wrapping_sub(leader.last_dust) >= params.dust_interval {
            player
                .particles
                .emit_following(&params.dust, &mut leader.dust, point, now, None)?;
            leader.last_dust = now;
        }
        let Some(aura) = &mut leader.aura else {
            return Ok(());
        };
        let actors = std::iter::once(&player.runtime)
            .chain(others.iter().map(|p| &p.runtime))
            .chain(
                apcs.iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| &a.player.runtime),
            )
            .filter(|r| !r.hp.dead)
            .filter_map(|r| Some((r.network_identity?, r.position())));
        // 5EA20E、577F70 的检查间隔为 100；同一角色只保留一个自身来源的附加。
        let scan = scan_due(&mut aura.scan, now, 100);
        if scan {
            for (id, _) in actors
                .clone()
                .filter(|(_, p)| object_in_range(point, *p, 300))
            {
                aura.members
                    .entry(id)
                    .or_insert_with(|| (now, player.particles.emitter(now)));
            }
        }
        // 房内只保存实际受体的发射器。离场和死亡立即撤去，不为每一帧重新分配成员表。
        aura.members.retain(|id, _| {
            actors
                .clone()
                .any(|(key, p)| *id == key && (!scan || object_in_range(point, p, 300)))
        });
        for (id, [x, y, z]) in actors {
            if let Some((_, emitter)) = aura.members.get_mut(&id) {
                player.particles.emit_following(
                    &params.dust,
                    emitter,
                    [x, y, z + 32],
                    now,
                    None,
                )?;
            }
        }
        Ok(())
    }

    /// 5E9300 → 477160 在范围内登记 CNChangeStatus，5E8320 退出解除；同步属性时仍走公共百分比运算。
    pub(super) fn collect_leader_aura(
        &self,
        now: i32,
        actors: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        let Some(params) = &self.data.leader else {
            return;
        };
        let Some(aura) = self.leader.as_ref().and_then(|l| l.aura.as_ref()) else {
            return;
        };
        if self.acknowledged || self.hp <= 0 {
            return;
        }
        for (&id, (start, _)) in &aura.members {
            if (params.change_time <= 0 || now.wrapping_sub(*start) < params.change_time)
                && actors.iter().any(|a| a.identity == id && !a.excluded)
            {
                out.push((id, params.change.clone()));
            }
        }
    }
}
