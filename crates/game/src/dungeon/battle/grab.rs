//! 4BC280 的可抓取门和 785410 的释放。持续期间仅停止目标自身动作，已投出的物件保持独立。
use crate::passive_object::exorcist_field::HYUNMOO;
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, ProcAnimation, SetAnimationCurrentTimeByFrame,
    SetfRotateAngle,
};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::GetDirection;
use super::*;
use crate::character::grab::{GrabCheck, GrabFrame};
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) owner: [u16; 2],
    origin: [i32; 3],
    height: i32,
    release: [i32; 3],
    mode:i32,
    pose: Option<crate::character::grab::GrabPose>,
    frame: Option<GrabFrame>,
    impact: Option<i32>,
    pub(super) deferred_death: Option<crate::character::hp::DeferredDeath>,
}

impl Battle {
    /// 6AAE4A、6AB96F 先应用 +308、+310 和固定物类别，另按实际受体分派 21h 的挣脱输入。
    pub fn install_hyunmoo_targets(&mut self,players:&mut [&mut PlayerCharacter],map:&CNRDMap) {
        if !players.iter().any(|p|p.objects.instances.iter().any(|o|o.definition.index == u32::from(HYUNMOO)))
            && !self.apcs.iter().any(|a|a.player.objects.instances.iter().any(|o|o.definition.index == u32::from(HYUNMOO))){return;}
        let mut party=players.iter_mut().map(|p|&mut **p).chain(self.apcs.iter_mut()
            .filter(|a|!a.acknowledged && !a.unsummoning()).map(|a|&mut a.player)).collect::<Vec<_>>();
        let mut targets=crate::passive_object::exorcist_field::HyunMooTargets::default();
        for p in &party {
            if let Some(id)=p.runtime.network_identity && p.runtime.can_receive_checked_hit()
                && matches!(p.runtime.hit_damage_type(),0|1){targets.allowed.insert(id);}
            for o in &p.objects.instances {
                if let Some(id)=o.hyunmoo_target(){targets.held.entry(id).or_default().push(o.local_identity());}
            }
        }
        for m in self
            .monsters
            .iter()
            .filter(|m| m.active() && !m.acknowledged)
        {
            let fixed = crate::global::object::IsFixture(&m.display().categories);
            let damage = m
                .animation
                .current_frame()
                .and_then(|f| f.damage_type)
                .unwrap_or(0);
            // 仅实际受体需要投影碰撞足迹。未抓住目标时不为整张地图分配坐标表。
            if targets.held.contains_key(&m.identity()) && m.data.down.is_some() && m.data.damage[0].is_some() {
                targets.monsters.insert(m.identity(),m.footprint());
            }
            if fixed {targets.fixed.insert(m.identity());}
            if !fixed && matches!(damage,0|1) && m.eligible_for_grab_with(GrabCheck::Hittable){
                targets.allowed.insert(m.identity());
            }
        }
        let snapshot=std::sync::Arc::new(targets);
        for i in 0..party.len(){
            let (first,rest)=party.split_at_mut(i);
            let (p,last)=rest.split_first_mut().unwrap();
            for o in &mut p.objects.instances {
                if o.definition.index != u32::from(HYUNMOO) {continue;}
                let receiver=o.hyunmoo_target().and_then(|id|first.iter().chain(last.iter())
                    .map(|v|&v.runtime).find(|r|r.network_identity==Some(id)));
                o.update_hyunmoo_targets(&snapshot,receiver,map);
            }
        }
    }
}

impl Held {
    /// 在附着时记录原点和归属。枪击可能在受体提交首个状态九前扣除 HP。
    fn bind(monster: &Monster, player: &PlayerCharacter, owner: [u16; 2]) -> Self {
        Self {
            owner,
            origin: monster.position(),
            height: monster.hit_height(),
            release: player.grab_release(),
            mode: player.grab_release_mode(),
            pose: None,
            frame: None,
            impact: None,
            deferred_death: player.holds_until_release().then(Default::default),
        }
    }
}
/// CNHellbenterFinishHit 的附加时间与 +70 标志。刷新颜色不一定改变抓取状态。
#[derive(Clone, Copy)]
pub(super) struct ColumnHit {
    start: i32,
    hold: bool,
}

impl ColumnHit {
    /// 5C6610 指定存活 600 毫秒。
    pub(super) fn age(self, now: i32) -> Option<i32> {
        let age = now.wrapping_sub(self.start);
        (0..600).contains(&age).then_some(age)
    }
}

impl Monster {
    /// 9447B5 在受体尾回调记录当前拘束的最后接触时间，不按攻击者或 STUCK 过滤。
    pub(super) fn held_contact(&mut self, now: i32) {
        if let Some(g) = self.held.as_mut() {
            g.impact = Some(now);
        }
    }

    /// 5CD80B 只有状态九实际生效后才应用附加对象指定的动作与旋转。
    pub(super) fn grab_pose(&self) -> Option<crate::character::grab::GrabPose> {
        if self.state == State::Held { self.held?.pose } else { None }
    }

    /// 同步端以收到状态九为准，不能把拘束帧套在先前的攻击上。
    pub(super) fn grab_frame(&self) -> Option<GrabFrame> {
        if self.state == State::Held { self.held?.frame } else { None }
    }

    /// 7A6FB0 → 4F91C0 在没有传入攻击信息时检查当前受击框与受击类别。
    pub(super) fn has_damage_box(&self) -> bool {
        !self.damage_protected() && self.animation.current_frame().is_some_and(|f| {
            !f.damage_boxes.is_empty() && f.damage_type != Some(2)
        })
    }

    /// 与普通受击共用怪物的动作保护和主体框。死亡、无帧及已注销的实例没有无敌轮廓。
    pub fn invincible_brightness(&self) -> Option<u8> {
        if self.hp <= 0 || self.acknowledged || self.animation.current_frame().is_none() || self.has_damage_box() {
            return None;
        }
        let elapsed = self.last.unwrap_or(self.created).wrapping_sub(self.created);
        Some(crate::character::action_effects::invincible_brightness(elapsed))
    }

    /// 642C10 由已通过攻击、防御和受击框检查的命中回调调用。STUCK 只能刷新已有附加对象。
    pub(super) fn touch_column(&mut self, now: i32, stuck: bool, inside: bool, push: bool, finish: bool) {
        let current = self.column_hit.filter(|hit| hit.age(now).is_some());
        if stuck && current.is_none() { return; }
        let mut hold = current.is_some_and(|hit| hit.hold);
        if !stuck && inside && !push && self.hp > 0 && !self.acknowledged
            && self.has_damage_box()
        {
            hold = !finish;
        }
        self.column_hit = Some(ColumnHit { start: now, hold });
    }

    /// 5D06E2 用受体本身的 MAP 通行表检查候选点，牵引被阻挡时不再继续试移。
    pub(super) fn advance_brawler_target(&mut self, now:i32, map:&CNRDMap) {
        if !self.reaction.runtime.brawler.active(){return;}
        let bound=self.statuses.as_ref().is_some_and(|s|s.has(crate::character::active_status::ActiveStatus::Hold));
        let position=self.position();
        let mut point=self.footprint();
        if let Some([x,y])=self.reaction.runtime.brawler.advance_checked(now,position,self.hp>0 && !self.acknowledged,self.state==State::Damage,self.state==State::Held,bound,|[x,y]|{
            point.position=[x,y,0];
            map.can_place_instance(&point,self.data.floating_height,&[],&self.passage)
        }){
            self.position[0]=x as f32;
            self.position[1]=y as f32;
        }
    }

    /// 5B93B0、5C72F0 共用状态九。5D0500 的定时恢复独立于其他拘束来源。
    pub(super) fn sync_hold(&mut self, now: i32, controller: bool) -> Result<()> {
        // 5C5110 的抓取没有额外姿态或帧覆盖，仍由受体控制端提交状态九。
        let hold = self.held.is_some() || self.starfish.captor.is_some() || self.white_resting(now) || self.wave_held.is_some() || self.suction.is_some() || self.column_hit.is_some_and(|hit| hit.age(now).is_some() && hit.hold);
        let hold = hold || self.reaction.runtime.brawler.held();
        let release = self.reaction.runtime.brawler.take_release_request();
        if controller && self.hp > 0 && !self.acknowledged && self.state != State::Down {
            // 在受击轴积分前处理状态九。冰冻和石化要立刻中止原有击退，眩晕等受击结束。
            let reacting = matches!(self.state, State::Knockback(_) | State::Damage);
            // 7F0441 的脱离结算仍需消费状态 18，不能让新登记的眩晕提前换成状态九。
            let fixed = !self.releasing_attachment()
                && self.statuses.as_ref().is_some_and(|s| s.requires_fixed_pose(reacting));
            if (hold || fixed) && self.state != State::Held {
                self.switch(State::Held, now)?;
            } else if !fixed && (!hold || release) && self.state == State::Held {
                self.switch(State::Waiting, now)?;
            }
            // 4CBB86 清初速后保留重力。抓取由施放者定位，仅受异常固定的目标自由下落。
            if self.state == State::Held {
                if hold {
                    self.act_vertical = None;
                } else if fixed && self.position[2] > 0. {
                    self.act_vertical.get_or_insert(0.);
                }
            }
        }
        let pose = self.grab_pose();
        let frame = self.grab_frame();
        if (frame.is_some() || pose.is_some_and(|p| p.down))
            && !Arc::ptr_eq(&self.animation.clip, &self.attack_body().clip)
        {
            self.animation = CNRDAnimation::from_action(self.attack_body().clip.clone(), now)?;
            self.retain_action_layers();
        }
        if let Some(frame) = frame {
            let at = frame.index(
                GetAniFrameNumber(&self.animation),
                self.reaction.runtime.frames.getDownBounceUpFrame(),
            );
            if GetAnimationFrameIndex(&self.animation) != Some(at as usize) {
                SetAnimationCurrentTimeByFrame(&mut self.animation, at, now)?;
                ProcAnimation(&mut self.animation, now)?;
            }
        }
        if let Some(pose) = pose {
            // 夹持期间不会推进通常的主体动画，翻转换到倒地动作后也要安装首帧供绘制与受击读取。
            self.animation.GetCurrentFrame(now)?;
            SetfRotateAngle(&mut self.animation, pose.rotation);
        }
        self.column_hit = self.column_hit.filter(|hit| hit.age(now).is_some());
        Ok(())
    }

    /// 783362、5C6703 共用原始 MOB 类别和出生时确定的怪物类型。
    pub(super) fn target_kind(&self)->crate::combat::target_kind::TargetKind {
        crate::global::object::GetGrade(self.info.monster_index.into(), self.info.monster_type,
            crate::global::object::IsHellMonster(self), &self.display().categories)
    }
    /// 与普通角色相同，必须有受击和倒地动作。冻结、死亡和已被抓取的目标不可重复绑定。
    pub(super) fn eligible_for_grab(&self) -> bool {
        self.eligible_for_grab_with(GrabCheck::Standard)
    }
    /// 4BC295 的第二参数只决定是否检查 +1F58。+310 单独走受击框。
    pub(super) fn eligible_for_grab_with(&self, check: GrabCheck) -> bool {
        if self.hp <= 0 || self.acknowledged || self.held.is_some() {
            return false;
        }
        if check == GrabCheck::Hittable {
            return self.has_damage_box();
        }
        (check == GrabCheck::IgnoreGrabFlag || (!self.grab_disabled && self.knight_grabbable()))
            && self.data.down.is_some()
            && self.data.damage[0].is_some()
            && self
                .animation
                .current_frame()
                .is_some_and(|f| matches!(f.damage_type, None | Some(0 | 1)))
            && !self.statuses.as_ref().is_some_and(|s| s.frozen())
    }

    /// 4BC2DD 和 4F926E 都向受体传攻击者并复查 +32C，即使试探本身没有伤害。
    pub(super) fn grab_contact(
        &mut self,
        player: &mut PlayerCharacter,
        attack: &AttackInfo,
        contact: crate::collision::CollisionBox,
        controller: bool,
    ) -> Result<()> {
        let check = player.grab_check();
        let armor = check == GrabCheck::Unarmored && (self.super_armor()
            || self.animation.current_frame().is_some_and(|f| f.damage_type.unwrap_or(0) != 0));
        if !check.accepts(self.monster_defense(attack, false), armor) {
            return Ok(());
        }
        let fixture = crate::global::object::IsFixture(&self.display().categories);
        // 6DFBB4 把固定物交给风暴的对应类别，6E1740、737222 排除固定物。
        // 5D7F30 的枪尖在绑定后才停止移动，仍需登记这一次受体。
        let fixed = check == GrabCheck::Hittable && fixture && !player.holds_until_release();
        if self.eligible_for_grab_with(check) && !fixed {
            player.grab_contact_with_state(self.identity(), contact, self.state == State::Damage,
                self.statuses.as_ref().map_or(0, |s| s.abnormal_count()), self.position(),
                facing(self.right), self.data.body.mount_offset())?;
            player.observe_grab_status(self.identity(),
                self.statuses.as_ref().is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Bleeding)));
            // 7370A8 → 578F40 在 +268 内即挂入受体的附加对象表，同一次 +274 已可调用 5D7EA0。
            if controller && player.holds_until_release() && let Some(owner) = player.runtime.network_identity {
                self.held = Some(Held::bind(self, player, owner));
            }
        } else if self.eligible_for_grab_with(GrabCheck::Hittable) {
            player.grab_resisted(self.identity(), self.position(), facing(self.right), fixture, contact)?;
        }
        Ok(())
    }
    /// 4EA230 使用战斗对象的抓取门，不参与移动碰撞。
    pub fn hold_target(&self)->Option<crate::passive_object::HoldTarget>{
        let c = self.object_candidate()?;
        let grabbable_without_flag = self.eligible_for_grab_with(GrabCheck::IgnoreGrabFlag);
        Some(crate::passive_object::HoldTarget {
            key: c.key,
            height: self.hit_height(),
            hittable: self.has_damage_box(),
            grabbable: grabbable_without_flag && !self.grab_disabled && self.knight_grabbable(),
            grabbable_without_flag,
        })
    }
    /// 5C5650 维持位置和方向，5C5850 → 5B96A0 仅控制端回退并从状态九释放。
    pub(super) fn sync_wave_hold(
        &mut self,
        wave: Option<Option<crate::character::grab::Suspension>>,
        map: &CNRDMap,
        now: i32,
        controller: bool,
    ) -> Result<()> {
        let active = self.hp > 0 && !self.acknowledged && self.held.is_none();
        let next = wave.filter(|hold| {
            active && self.data.damage[0].is_some()
                && (hold.is_none() || self.data.down.is_some())
        });
        let previous = std::mem::replace(&mut self.wave_held, next);
        if let Some(binding) = next.flatten() {
            if controller || self.state == State::Held {
                self.position = binding.position.map(|v| v as f32);
                self.right = binding.facing == MovementDirection::Right;
            }
        } else if let Some(binding) = previous.flatten()
            && active && controller
        {
            let (position, args) =
                binding.release(map, self.footprint(), self.data.floating_height);
            self.position = position.map(|v| v as f32);
            if next.is_none() && self.state == State::Held {
                if let Some(args) = args {
                    self.enter_reaction(State::Damage, args.to_vec(), now)?;
                } else {
                    self.switch(State::Waiting, now)?;
                }
            }
        }
        Ok(())
    }
    /// 5C5170 按施放者动作时钟定位，控制者在尾段发送带 500、200 的状态四。
    pub(super) fn sync_grab<'a>(
        &mut self,
        actors: impl Iterator<Item = &'a PlayerCharacter>,
        map: &CNRDMap,
        now: i32,
        controller: bool,
    ) -> Result<bool> {
        // 5C519B、5CD80B、5CE36B、5D4EF6 均先查受体状态九，再写入位置和朝向。
        // 跨席的 05 可先于施放者收招到达。已收到解抓时保留受体自身的移动和受击动作。
        if self.hp <= 0 || self.acknowledged || (!controller && self.state != State::Held) {
            self.held = None;
            return Ok(false);
        }
        let held = self.held;
        let mut facing = if self.right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let [domain, uid] = self.identity();
        let target = crate::global::network::GetObjectId([domain, uid]);
        for p in actors {
            let Some(id) = p.runtime.network_identity else {
                continue;
            };
            if held.is_some_and(|g| g.owner != id) {
                continue;
            }
            if held.is_none() && (!p.holds_target(target) || !self.eligible_for_grab_with(p.grab_check())) {
                continue;
            }
            if held.is_none() {
                p.check_grab_wall(target, map, self.footprint(), self.data.floating_height);
            }
            let mut g = held.unwrap_or_else(|| Held::bind(self, p, id));
            if let Some(at) = g.impact.take() {
                p.grab_impact(target, at);
            }
            if held.is_some() {
                if g.pose.is_none() {
                    facing = GetOppositeDirection(GetDirection(&p.runtime.resources));
                }
                if let Some(release) = p.fighter_release() {
                    g.release = release;
                    g.mode = p.grab_release_mode();
                    self.held = Some(g);
                }
            }
            if held.is_some() && let Some(end)=p.grab_landing(target) {
                self.position=end.map(|v|v as f32);
            }
            if let Some(pos) = p.grab_position(self.identity(), g.origin, g.height) {
                g.pose = p.grab_pose(pos[1], g.height);
                if held.is_none() && let Some(kind)=g.pose.and_then(|pose|pose.clear_status)
                    && let Some(statuses)=self.statuses.as_mut() && statuses.has(kind) {
                    statuses.set_monster(kind,&Default::default(),Default::default(),now)?;
                }
                let frame = p.grab_frame();
                if p.tread_step_sounds()
                    && g.pose.is_none()
                    && frame.is_some_and(GrabFrame::down)
                    && !g.frame.is_some_and(GrabFrame::down)
                {
                    for tag in GrabFrame::step_sounds(self.data.weight) {
                        self.objects.outputs.push((0, pos, self.right, crate::action::Command::Sound(tag.into())));
                    }
                }
                g.frame = frame;
                self.held = Some(g);
                // 5D7F30 对 [fixture] 停止枪尖位移，仍保留 5D7EA0 的致死延迟。
                if g.deferred_death.is_none()
                    || !crate::global::object::IsFixture(&self.display().categories)
                {
                    self.position = pos.map(|v| v as f32);
                    self.right = p.held_facing() == MovementDirection::Right;
                }
                return Ok(true);
            }
        }
        if let Some(g) = self.held.take() {
            if !controller {
                return Ok(false);
            }
            if let Some(delay)=g.deferred_death {
                if delay.pending {
                    self.assign_act_hp(0,now)?;
                    return Ok(false);
                }
                // 5D822B 解绑时以空攻击者和第二参数一重新查询 +30C，失败走待机。
                if !self.eligible_for_grab() {
                    self.switch(State::Waiting, now)?;
                    return Ok(false);
                }
                facing=MovementDirection::Stopped;
            }
            let mut foot = self.footprint();
            if let Some(pose) = g.pose {
                SetfRotateAngle(&mut self.animation, 0.);
                foot.position = pose.landing;
                facing = pose.release_facing.unwrap_or(facing);
            }
            self.position = crate::global::motion::MoveToNearMovablePos(map, foot, 0, g.origin, 200)
                .map(|v| v as f32);
            let [phase, push, lift] = g.release;
            self.enter_reaction(State::Damage, vec![facing as i32, phase, g.mode, push, lift], now)?;
        }
        Ok(false)
    }
}

/// 5AC180 每轴保留独立余数，目标或施放者离开后丢弃。
pub(super) struct Suction {
    owner:[u16;2],
    fraction:[f32;2],
}

impl Monster {
    /// 5ABE00 计算面向偏移，5AC180 与范围牵引共用斜向速度和逐像素地图通行。
    pub(super) fn sync_suction(&mut self,pull:Option<crate::jobs::player::SuctionTarget>,map:&CNRDMap,dt:i32){
        // 5AC180 的 470BD0(0x18) 保留命中权重，但 [fixture] 不接受牵引位移。
        let Some(pull)=pull.filter(|_| self.hp>0 && !self.acknowledged && self.held.is_none()) else{self.suction=None;return};
        let f=self.footprint();
        let owner=pull.owner;
        let fixture=crate::global::object::IsFixture(&self.display().categories);
        let remaining=self.suction.get_or_insert(Suction{owner,fraction:[0.;2]});
        if remaining.owner!=owner { *remaining=Suction{owner,fraction:[0.;2]}; }
        if fixture {return;}
        self.right=pull.face_right;
        let Some((target,speed))=pull.movement else{return};
        let shift=crate::character::pull::displacement(f.position,target,speed,dt,&mut remaining.fraction);
        let result=crate::character::pull::translate(map,f,self.data.floating_height,shift,&[],&self.passage);
        for i in 0..2 {
            if result[i]!=f.position[i] { self.position[i]=result[i] as f32; }
        }
    }
}
