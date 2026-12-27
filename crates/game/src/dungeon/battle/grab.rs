//! 4BC280 的可抓取门和 785410 的释放。持续期间仅停止目标自身动作，已投出的物件保持独立。
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) owner: [u16; 2],
    origin: [i32; 3],
    height: i32,
    speed: [i32; 2],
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
    /// 7A6FB0 → 4F91C0 在没有传入攻击信息时检查当前受击框与受击类别。
    fn has_damage_box(&self) -> bool {
        !self.damage_protected() && self.animation.current_frame().is_some_and(|f| {
            !f.damage_boxes.is_empty() && f.damage_type != Some(2)
        })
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

    /// 5B93B0、5C72F0 在控制端请求同一个状态九，两种效果都失效后才解除。
    pub(super) fn sync_hold(&mut self, now: i32, controller: bool) -> Result<()> {
        let hold = self.starfish.captor.is_some() || self.white_resting(now) || self.wave_held.is_some() || self.suction.is_some() || self.column_hit.is_some_and(|hit| hit.age(now).is_some() && hit.hold);
        if controller && self.hp > 0 && !self.acknowledged && self.state != State::Down {
            if hold && self.state != State::Held {
                self.switch(State::Held, now)?;
            } else if !hold && self.state == State::Held {
                self.switch(State::Waiting, now)?;
            }
        }
        self.column_hit = self.column_hit.filter(|hit| hit.age(now).is_some());
        Ok(())
    }

    /// 783362、5C6703 共用原始 MOB 类别和出生时确定的怪物类型。
    pub(super) fn target_kind(&self)->crate::combat::target_kind::TargetKind {
        crate::combat::target_kind::TargetKind::monster(self.info.monster_index.into(), self.info.monster_type,
            self.data.hell_monster, &self.display().categories)
    }
    /// 与普通角色相同，必须有受击和倒地动作。冻结、死亡和已被抓取的目标不可重复绑定。
    pub(super) fn eligible_for_grab(&self) -> bool {
        !self.grab_disabled && self.knight_grabbable() && self.held.is_none()
            && self.hp > 0
            && !self.acknowledged
            && self.data.down.is_some()
            && self.data.damage[0].is_some()
            && self
                .animation
                .current_frame()
                .is_some_and(|f| matches!(f.damage_type, None | Some(0 | 1)))
            && !self.statuses.as_ref().is_some_and(|s| s.frozen())
    }
    /// 4EA230 使用战斗对象的抓取门，不参与移动碰撞。
    pub fn hold_target(&self)->Option<crate::passive_object::HoldTarget>{
        let c = self.object_candidate()?;
        Some(crate::passive_object::HoldTarget {
            key: c.key,
            height: self.hit_height(),
            hittable: self.has_damage_box(),
            grabbable: self.eligible_for_grab(),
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
        if self.hp <= 0 || self.acknowledged {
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
        let target = (u32::from(domain) << 16) | u32::from(uid);
        for p in actors {
            let Some(id) = p.runtime.network_identity else {
                continue;
            };
            if held.is_some_and(|g| g.owner != id) {
                continue;
            }
            if held.is_none() && (p.grab_target() != Some(target) || !self.eligible_for_grab()) {
                continue;
            }
            let g = held.unwrap_or_else(|| Held {
                owner: id,
                origin: self.position(),
                height: self.hit_height(),
                speed: p.grab_release_speed(),
            });
            if held.is_some() {
                facing = p.runtime.resources.facing.opposite();
            }
            if let Some(pos) = p.grab_position(self.identity(), g.origin, g.height) {
                self.held = Some(g);
                self.position = pos.map(|v| v as f32);
                self.right = p.runtime.resources.facing == MovementDirection::Left;
                return Ok(true);
            }
        }
        if let Some(g) = self.held.take() {
            self.position = map
                .release_position(self.footprint(), 0, g.origin, 200)
                .map(|v| v as f32);
            if controller {
                self.enter_reaction(State::Damage, vec![facing as i32, 0, 1, g.speed[0], g.speed[1]], now)?;
            }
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
        let fixture=self.display().categories.contains(&24);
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
