//! 866A50 的两种抓取沿用攻击动作，17/18 和 19/20 各有自己的命中与松手条件。
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, IsEnd, SetAnimationCurrentTimeByFrame,
};
use crate::global::object::{GetDirection, GetState};
use super::*;
use crate::character::{
    grab::{HoldShake, Suspension},
    state::CharacterState,
};

pub(in crate::dungeon::battle) struct Parameters {
    count: i32,
    lift: i32,
    pub(in crate::dungeon::battle) slam_time: i32,
    pub(in crate::dungeon::battle) slam_distance: [u32; 2],
    pub(in crate::dungeon::battle) slam_chance: i32,
    pub(in crate::dungeon::battle) cube: Option<i32>,
    pub(in crate::dungeon::battle) jump: Option<(i32, f32)>,
    slam: Option<AttackInfo>,
    pub(in crate::dungeon::battle) counter: Option<i32>,
    emre: Option<Box<Emre>>,
}

struct Emre {
    chance: i32,
    balloons: [crate::passive_object::EffectClip; 2],
}

impl Parameters {
    /// 866820 读 [int data] 的第零、二项，866CF0 只在砸地时切换到附加攻击零。
    pub(super) fn load(
        pvf: &Archive,
        mob: &Doc,
        path: &str,
        level: i32,
        id: u16,
    ) -> Result<Option<Box<Self>>> {
        // 864C74 的驯兽师在自己的 +268 之后调用班图基类。
        if !matches!(
            id,
            1012 | 1014 | 50079 | 50085 | 50088 | 50089 | 50503 | 55009
        ) {
            return Ok(None);
        }
        // 43E640 缺项和空表均返回零。CNbash 的原 MOB 就是空表。
        let read = |slot: usize| match mob.last("[int data]") {
            Some(row) if slot < row.values.len() => row.integer(slot),
            _ => Ok(0),
        };
        let jump = match id {
            50079 => Some((read(9)?, read(10)? as f32 * 0.01)),
            50089 => Some((read(5)?, read(6)? as f32 * 0.01)),
            _ => None,
        };
        Ok(Some(Box::new(Self {
            count: read(0)?,
            slam_time: read(1)?,
            // 7BDBA4 → 866878 写基本距离。两种构造器在基类之后覆盖 +3064、+3068。
            slam_distance: match id {
                50079 => [66, 11], // 7BDD64 → 862DDC、862DE6
                1014 => [72, 12],  // 7BDE62 → 862F26、862F30
                _ => [60, 10],
            },
            lift: read(2)?,
            slam_chance: read(3)?,
            cube: (id == 50089).then(|| read(8)).transpose()?,
            jump,
            emre: if id == 50089 {
                use crate::passive_object::EffectClip;
                Some(Box::new(Emre {
                    chance: read(7)?,
                    balloons: [
                        EffectClip::load(pvf, "monster/bantu/beanimation/shaftballoon.ani")?,
                        EffectClip::load(pvf, "monster/bantu/beanimation/specialballoon.ani")?,
                    ],
                }))
            } else {
                None
            },
            // 861731 从第四槽复制反击概率，CNEmre 和 CNbash 的 +194 均尾调 8618E0。
            counter: if matches!(id, 50085 | 50088 | 50089 | 50503) {
                Some(read(4)?)
            } else {
                None
            },
            slam: mob
                .resource(path, "[etc attack info]", 0)?
                .map(|p| AttackInfo::from_monster_script(&pvf.read(&p)?, level))
                .transpose()?,
        })))
    }
}

impl Monster {
    /// 863790 和 8638D0 各自先调 500A60，随后控制席给鲁乌格提交攻击三，给艾穆利按槽七提交五。
    pub(in crate::dungeon::battle) fn bantu_get_up(
        &mut self,
        now: i32,
        draw: impl FnOnce() -> u32,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        if self.bones.is_some() {
            self.start_native_slot(3, now)?;
        } else if let Some(e) = self
            .data
            .attack_motion
            .bantu
            .as_ref()
            .and_then(|b| b.emre.as_ref())
            && ((draw() % 100) as i32) < e.chance
        {
            self.start_native_slot(5, now)?;
        }
        Ok(())
    }

    /// 864CFA…864E82 两个 51F090 实例沿 521B70 分别跟随，播放移动攻击音并请求台词四。
    pub(in crate::dungeon::battle) fn enter_emre(&mut self, now: i32) -> Result<()> {
        if let Some(e) = self
            .data
            .attack_motion
            .bantu
            .as_ref()
            .and_then(|b| b.emre.as_ref())
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==5)
        {
            let origin = self.position();
            for clip in &e.balloons {
                self.objects
                    .effects
                    .push(clip.AddDrawOnlyAniFromParent(now, origin, [0; 3], self.right)?);
            }
            self.native.sounds.push("R_EMRE_MOVINGATK");
            self.request_speech(24, Some(4), false);
        }
        Ok(())
    }

    /// 86194B…861BDB 按当前帧重写横向速度。第十八帧由控制者另发扼喉的 05。
    pub(super) fn advance_elite(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        target: [i32; 3],
    ) -> Result<bool> {
        self.fly(map, dt)?;
        match GetAnimationFrameIndex(&self.animation) {
            Some(1) => {
                self.start_horizontal_slide(self.right, 700, 1000)?;
                // 8619B4 在 +5D8 的目标槽非空时检查朝向一侧。越过目标也立即进第二帧。
                if self.control.target.is_some()
                    && (target[0] - self.position()[0]) * if self.right { 1 } else { -1 } <= 100
                {
                    self.seek_attack_frame(2, now, entered)?;
                }
            }
            Some(2 | 11) => self.start_horizontal_slide(self.right, 1800, 1000)?,
            Some(3..=10 | 12..=19) => self.attack_motion.axes = None,
            _ => {}
        }
        if controller
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 18)
            && let Some(i) = self.data.attack_slot(1)
        {
            self.switch(State::Attack(i), now)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// 866A96、866BBB 使用原始攻击下标，与 MOB 的紧凑技能下标分开。
    pub(in crate::dungeon::battle) fn bantu_grab_slot(&self) -> Option<usize> {
        let State::Attack(i) = self.state else {
            return None;
        };
        (self.data.attack_motion.bantu.is_some()
            && self.attack_motion.bite.is_none()
            && !self.attack_motion.releasing
            && matches!(self.data.skills[i].index, 1 | 2))
        .then_some(i)
    }

    /// 抛摔使用状态十九，首次接触保留 MOB 原槽二。巴斯图鲁此处为 Basturk_Hook.atk。
    pub(super) fn bantu_throw(&self) -> bool {
        self.data.attack_motion.bantu.is_some()
            && matches!(self.state, State::Attack(i) if self.data.skills[i].index == 2)
    }

    /// 只在本轮已登记受体时允许接收指定命中。
    pub(in crate::dungeon::battle) fn bantu_bound(&self) -> bool {
        self.data.attack_motion.bantu.is_some() && self.attack_motion.bite.is_some()
    }

    /// 866CF0 给指定目标的砸地命中与攻击二的首次抓取使用不同的攻击资料。
    pub(in crate::dungeon::battle) fn contact_attack(&self, i: usize) -> Option<&AttackInfo> {
        if self.bantu_bound()
            && self.bantu_throw()
            && let Some(attack) = self.data.attack_motion.bantu.as_ref()?.slam.as_ref()
        {
            return Some(attack);
        }
        self.data.skills[i].active_attack(
            self.attack_body(),
            self.act_movement.as_deref(),
            GetAnimationFrameIndex(&self.animation).unwrap_or_default(),
        )
    }

    /// 866A50 仅控制席在普通 13 后请求新状态。抛摔只抓状态四，扼喉排除状态九。
    pub(in crate::dungeon::battle) fn bantu_contact(
        &mut self,
        actor: &PlayerCharacter,
        eligible: bool,
        now: i32,
    ) -> Result<bool> {
        let Some(id) = actor.runtime.network_identity else {
            return Ok(false);
        };
        let throw = self.bantu_throw();
        if throw {
            self.native.sounds.push("NANK_CRASH");
        }
        if !eligible || (throw && GetState(&actor.runtime.action) != CharacterState::Damage) {
            self.switch(State::Waiting, now)?;
            return Ok(true);
        }
        if !throw {
            self.native.sounds.push("R_BANTU_BODYATK");
        }
        self.enter_bantu(id);
        self.bind_bantu(actor);
        Ok(true)
    }

    /// 8664A0、8665C0 在原动画内保存受体，17/19 均不重新播放起手。
    fn enter_bantu(&mut self, id: [u16; 2]) {
        let throw = self.bantu_throw();
        self.attack_motion.bite = Some((id, 0));
        self.attack_motion.tree_limit = if throw {
            1
        } else {
            // 866365 先指定命中，866396 才自增并比较计数。空表的零次上限仍有首次命中。
            self.data.attack_motion.bantu.as_ref().unwrap().count.max(1)
        };
        self.state_changed = true;
        self.consumed = true;
        self.request_speech(24, Some(usize::from(!throw)), false);
    }

    /// 866160 逐帧从 E7CF38 读取平面和高度偏移，抛摔则保留受体原点至末帧。
    fn bind_bantu(&mut self, actor: &PlayerCharacter) {
        const OFFSETS: [[i32; 2]; 5] = [[58, 0], [39, 0], [23, 0], [23, 10], [23, 0]];
        let r = &actor.runtime;
        let throw = self.bantu_throw();
        let [x, y, z] = self.position();
        let impulse = if throw {
            [0, self.data.attack_motion.bantu.as_ref().unwrap().lift]
        } else {
            [200, 200]
        };
        let binding = self.attack_motion.attachment.get_or_insert_with(|| {
            Box::new(attached::Binding {
                hold: Suspension {
                    origin: r.position(),
                    position: r.position(),
                    facing: GetDirection(&r.resources),
                    impulse: Some(impulse),
                    shakeable: !throw,
                    protect_target: false,
                    attached_at: throw.then_some([x, y, z]),
                },
                shake: HoldShake::new(r),
                limit: self.attack_motion.tree_limit,
            })
        });
        if !throw {
            let [dx, dz] = OFFSETS[GetAnimationFrameIndex(&self.animation)
                .unwrap_or_default()
                .min(OFFSETS.len() - 1)];
            binding.hold.position = [x + if self.right { dx } else { -dx }, y - 1, z + dz];
        }
    }

    /// 867540 退出 17/19 时先清角色约束，再由 865A10/865B90 回待机。
    fn leave_bantu(&mut self) {
        self.attack_motion.attachment = None;
        self.attack_motion.bite = None;
        self.attack_motion.releasing = true;
        self.state_changed = true;
    }

    /// 同一受体的 05 重发不能复位次数，也不能将扼喉切换为抛摔。
    pub(super) fn receive_bantu(&mut self, state: u8, args: &[i32]) -> Result<bool> {
        let (start, end) = if self.bantu_throw() { (BANTU_THROW, BANTU_RELEASE) } else { (BITE_START, BITE_RELEASE) };
        match args {
            &[0x111, b] if state == start && self.bantu_grab_slot().is_some() => {
                let Ok(b) = u16::try_from(b) else {
                    return Ok(false);
                };
                if b == u16::MAX {
                    return Ok(false);
                }
                self.enter_bantu([0x111, b]);
            }
            [] if state == end && self.bantu_bound() => self.leave_bantu(),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 8662BE 按动画结束循环扼喉，867481 则在抛摔末帧开始时指定砸地命中。
    pub(in crate::dungeon::battle) fn advance_bantu(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<()> {
        let Some((target, count)) = self.attack_motion.bite else {
            if party.controller {
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        };
        let actor = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .find(|a| a.runtime.network_identity == Some(target) && !a.runtime.hp.dead);
        let Some(actor) = actor else {
            if party.controller {
                self.leave_bantu();
            }
            return Ok(());
        };
        let throw = self.bantu_throw();
        if throw && count > 0 {
            if IsEnd(&self.animation) && party.controller {
                self.leave_bantu();
            }
            return Ok(());
        }
        self.bind_bantu(actor);
        // 865AD0 每份新挣脱通知至多减一次，保留最后一轮。
        if !throw && let Some(binding) = &mut self.attack_motion.attachment {
            binding.shake.advance_group(
                &actor.runtime,
                map,
                &mut binding.hold,
                &mut binding.limit,
                1,
            );
            self.attack_motion.tree_limit = binding.limit;
        }
        if GetState(&actor.runtime.action) != CharacterState::Down {
            return Ok(());
        }
        let point = if throw {
            if GetAnimationFrameIndex(&self.animation)
                != GetAniFrameNumber(&self.animation).checked_sub(1)
            {
                return Ok(());
            }
            actor.runtime.position()
        } else {
            if !IsEnd(&self.animation) {
                return Ok(());
            }
            let [x, _, _] = self
                .attack_motion
                .attachment
                .as_ref()
                .unwrap()
                .hold
                .position;
            let [_, y, z] = self.position();
            [x, y, z + 60]
        };
        if party.controller {
            self.bound_target_hit(
                player,
                party,
                rules,
                effects,
                now,
                target,
                count,
                point.map(|v| v as f32),
            )?;
        }
        if throw {
            self.slam_time(now);
            self.objects.outputs.push((
                0,
                self.position(),
                self.right,
                crate::action::Command::Shake([8, 500]),
            ));
            self.attack_motion.attachment = None;
        } else if count + 1 >= self.attack_motion.tree_limit {
            if party.controller {
                self.leave_bantu();
            }
            return Ok(());
        } else {
            SetAnimationCurrentTimeByFrame(&mut self.animation, 3, now)?;
        }
        self.attack_motion.bite = Some((target, count + 1));
        Ok(())
    }
}
