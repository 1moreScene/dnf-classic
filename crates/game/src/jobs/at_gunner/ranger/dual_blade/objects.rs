//! 708D8F 的射击消息、4FA3A0 的子弹与 7281F8 的旋转刀刃。观察端只消费已发布的物件。
use crate::global::animation::{SetEnumDrawLayer, SetfRotateAngle};
use crate::global::effects::flashScreen;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::GetIntData;
use super::*;

impl TwinGunblade {
    /// 708E21…708E87 按状态计时，实际攻速只修正后延迟。
    pub(super) fn arm(&mut self, res: &CharacterResources, elapsed: i32) -> Result<()> {
        let fire = elapsed + self.sd.int("tb attack gun shoot delay")?;
        let speed = res.attributes.attack_speed;
        ensure!(speed > 0, "invalid attack speed");
        self.next = fire + self.sd.int("tb attack gun after delay")? * 1000 / speed;
        self.pending = Some(fire);
        self.shots += 1;
        Ok(())
    }

    /// 首发随状态 49 创建，追加射击的 1A 消息交给角色公共队列。
    pub(super) fn schedule(&mut self, r: &mut Runtime, elapsed: i32) -> Result<()> {
        self.arm(&r.resources, elapsed)?;
        self.publish(r);
        Ok(())
    }

    /// 5C37C0 只有一个零字节，物件伤害和坐标另随 15 发送。
    pub(super) fn publish(&mut self, r: &mut Runtime) {
        if IsMyControlObject(r)
            && let Some(identity) = r.network_identity
        {
            r.common_skills.stock_notifications.push(SkillEffectPacket {
                identity,
                skill: ID as u8,
                data: [0],
            });
        }
    }

    /// 708E21 在接收时直接改写发射时刻。727879 的按键间隔仅约束控制席，15 另行验证物件。
    pub(in crate::jobs) fn receive_effect(
        &mut self,
        r: &Runtime,
        p: SkillEffectPacket<1>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || Some(p.identity) != r.network_identity
            || p.data != [0]
            || GetState(&r.action).job::<G>() != Some(TwinGun)
            || self.phase != OPENING
        {
            return Ok(false);
        }
        let elapsed = ChargeTime::elapsed(&r.resources);
        self.arm(&r.resources, elapsed)?;
        Ok(true)
    }

    /// 714DD0、7203E3、72060D、7209F5 根据本次攻击的原方向和坐标创建定点物件。
    pub(super) fn shot(
        &self,
        r: &Runtime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        index: u16,
        column: i32,
        offset: [i32; 3],
        back: bool,
    ) -> Result<()> {
        let right = GetDirection(&r.resources) == D::Right;
        let mut pos = r.position();
        pos[0] += if right { offset[0] } else { -offset[0] };
        pos[1] += offset[1];
        pos[2] += offset[2];
        let mut muzzle = self
            .gunshot
            .CreateDrawOnlyObject(r.resources.now_ms, pos, right != back)?;
        match GetState(&r.action).job::<G>() {
            Some(TwinJumpGun) => {
                SetfRotateAngle(&mut muzzle.animation, -std::f32::consts::FRAC_PI_4);
                muzzle.animation.set_action_size(Some(0.9));
            }
            Some(TwinDashGun) => muzzle.animation.set_action_size(Some(0.75)),
            _ => muzzle.animation.set_action_size(Some(0.9)),
        }
        w.effects.push(muzzle);
        if !IsMyControlObject(r) {
            return Ok(());
        }
        if column == 13 {
            let d = if self.hand { 1 } else { -2 };
            pos[1] += d;
            pos[2] += d;
        }
        self.create(
            r,
            w,
            StationaryObjectPacket {
                identity: [u16::MAX; 2],
                owner: r.network_identity,
                index,
                parameter: damage(r, m, column)?,
                position: pos.map(|v| v as i16),
                direction: (right != back).into(),
                data: [],
            },
            Vec::new(),
            r.resources.now_ms,
        )
    }

    /// 728114…728263 只在出手帧采样纵向键，两个对象共享原始运动时长和有符号角度。
    pub(super) fn hawk(
        &self,
        r: &Runtime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let s = &r.skills.skills[&ID];
        let right = GetDirection(&r.resources) == D::Right;
        let angle = GetIntData(s, 9, Some(m))
            * match r.resources.input_directions[1] {
                D::Up => -1,
                D::Down => 1,
                _ => 0,
            };
        let mut data = GetIntData(s, 8, Some(m)).to_le_bytes().to_vec();
        data.extend((angle as i16).to_le_bytes());
        let [x, y, z] = r.position();
        let mut p = StationaryObjectPacket {
            identity: [u16::MAX; 2],
            owner: r.network_identity,
            index: TWIN_BLADE as u16,
            parameter: damage(r, m, 6)?,
            position: [x + if right { 60 } else { -60 }, y, z + 90].map(|v| v as i16),
            direction: right.into(),
            data: [],
        };
        self.create(r, w, p.clone(), data.clone(), r.resources.now_ms)?;
        data.push((GetIntData(s, 10, Some(m)) as u8).wrapping_sub(1));
        p.index = TWIN_TRACE as u16;
        self.create(r, w, p, data, r.resources.now_ms)
    }

    /// 610710 创建实例并按虚表分派参数。跨房只清物件及已见的网络身份。
    fn create(
        &self,
        r: &Runtime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: Vec<u8>,
        now: i32,
    ) -> Result<()> {
        let def = self.definitions[usize::from(p.index - TWIN_BLADE as u16)].clone();
        crate::global::projectile::SendCreatePassiveObjectPacketPos(w, def, p, data, now, IsMyControlObject(r))?;
        Ok(())
    }

    /// 94500B 核对角色、阶段、附加区和当帧固定攻击力。观察端不检查本地键盘方向。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &Runtime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.direction.horizontal()
            || self.seen.contains_key(&p.identity)
        {
            return Ok(false);
        }
        let (column, count) = match (GetState(&r.action).job::<G>(), self.phase, u32::from(p.index), N) {
            // 71475D 已安排首发。7278C4 的上限约束其余普通射击，不以本端 1A/15 到达间距计算。
            (Some(TwinGun), OPENING, TWIN_GUN, 0) => (
                13,
                GetIntData(&r.skills.skills[&ID], 11, Some(m)).max(1) as usize,
            ),
            (Some(TwinGun), FOLLOW_UP, TWIN_GUN, 0) => (14, 2),
            (Some(TwinDashGun), _, TWIN_DASH_GUN, 0) => (15, 4),
            (Some(TwinJumpGun), _, TWIN_JUMP_GUN, 0) => (16, 2),
            (Some(TwinHawk), _, TWIN_BLADE, 6) | (Some(TwinHawk), _, TWIN_TRACE, 7) => {
                let s = &r.skills.skills[&ID];
                let angle = i32::from(i16::from_le_bytes([p.data[4], p.data[5]]));
                let limit = GetIntData(s, 9, Some(m));
                if p.data[..4] != GetIntData(s, 8, Some(m)).to_le_bytes()
                    || ![0, limit, -limit].contains(&angle)
                    || N == 7 && p.data[6] != (GetIntData(s, 10, Some(m)) as u8).wrapping_sub(1)
                    || usize::from(p.index - TWIN_BLADE as u16) != self.received
                {
                    return Ok(false);
                }
                (6, 2)
            }
            _ => return Ok(false),
        };
        if self.received >= count || damage(r, m, column)? != p.parameter {
            return Ok(false);
        }
        self.create(
            r,
            w,
            StationaryObjectPacket {
                identity: p.identity,
                owner: p.owner,
                index: p.index,
                parameter: p.parameter,
                position: p.position,
                direction: p.direction,
                data: [],
            },
            p.data.to_vec(),
            now,
        )?;
        self.received += 1;
        self.seen.insert(p.identity, p.index);
        Ok(true)
    }

    /// 6FE576…6FE687 只使用双枪极舞刃自身的起点，步态和手部沿用走射坐标修正。
    pub(super) fn muzzle(&self, r: &Runtime) -> [i32; 3] {
        let frame = ranger_rapid::walk_frame(r, 74);
        let [dx, _, dz] = ranger_rapid::walk_adjustment(true, frame, self.hand);
        [61 + dx, 0, 90 + dz]
    }

    /// 70AD2A 第二段按受体身份登记，吸附与固定抓取分开。离开动作后清除。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &Runtime,
        id: [u16; 2],
        p: [i32; 3],
        can_pull: bool,
    ) {
        if !can_pull {
            return;
        }
        if let Some([gap, _, _]) = self.force {
            let dx = p[0] - GetXPos(r);
            if (if GetDirection(&r.resources) == D::Right {
                dx
            } else {
                -dx
            }) > gap
            {
                self.pull.insert(id);
            }
        }
    }

    /// 5AC9A0 复用现有两轴吸附消费者，不转移怪物的结算控制权。
    pub(in crate::jobs) fn suction(&self, r: &Runtime, id: [u16; 2]) -> Option<SuctionTarget> {
        let [gap, vx, vy] = self.force?;
        if r.hp.dead || !self.pull.contains(&id) {
            return None;
        }
        let right = GetDirection(&r.resources) == D::Right;
        let [x, y, _] = r.position();
        Some(SuctionTarget {
            owner: r.network_identity?,
            face_right: !right,
            movement: Some(([x + if right { gap } else { -gap }, y - 1], [vx, vy])),
        })
    }

    /// 92B830(0) 的显示随机按本帧时钟推进，独立于 13h 的受击种子。
    fn sample(&mut self, now: i32) -> i32 {
        (crate::random::next_time_random(None, &mut self.visual, &mut || now as u32) % 100) as i32
    }

    /// 70A120。只在地图当前视角属于施放者时送往覆盖层，刀光不产生第二次攻击。
    fn knife(
        &mut self,
        w: &mut ObjectWorld,
        now: i32,
        point: [i32; 3],
        chance: i32,
        last: bool,
    ) -> Result<()> {
        if self.sample(now) >= chance {
            return Ok(());
        }
        let mut fx = self.knife_hit[usize::from(last)].CreateDrawOnlyObject(now, point, true)?;
        let angle = GetUniformVelocity(-45., 45., self.sample(now), 99);
        SetfRotateAngle(&mut fx.animation, crate::global::math::ToRadian(angle as f64) as f32);
        SetEnumDrawLayer(&mut fx, dnf_pvf::town::Layer::Cover);
        w.effects.push(fx);
        Ok(())
    }

    /// 6858BD、685DB8 按物件本身的类型判定，命中时角色可能已经转入其他动作。
    pub(in crate::jobs) fn object_impact(
        &mut self,
        r: &Runtime,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        index: u32,
        bounds: crate::collision::CollisionBox,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        match index {
            TWIN_BLADE | TWIN_TRACE => self.knife(
                w,
                now,
                bounds.center(),
                if index == TWIN_BLADE { 100 } else { 50 },
                false,
            )?,
            TWIN_GUN..=TWIN_JUMP_GUN if self.sample(now) < 50 => {
                // 70B940 → 600F60 使用低字节红，第二参数为零，不再按命中点裁剪全屏闪光。
                flashScreen(
                    e,
                    false,
                    FlashScreen {
                        origin: r.position(),
                        start: now,
                        spans: [40, 0, 40],
                        rgba: [255, 0, 0, 20],
                        effect: 0,
                        layer: dnf_pvf::town::Layer::Bottom,
                    },
                );
            }
            _ => {}
        }
        Ok(())
    }

    /// 70AC4E…70B094。局部刀光取三轴中心，FinishHit 则取受体 Y，主客双方都能看到后者。
    pub(in crate::jobs) fn impact(
        &mut self,
        r: &Runtime,
        w: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        y: i32,
        viewer: bool,
        movable: bool,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let point = bounds.center();
        let g = GetState(&r.action).job::<G>();
        let last = g == Some(TwinFinish) && self.phase == FINISH_FINAL;
        let chance = match g {
            Some(TwinKnife) => 50,
            Some(TwinJumpKnife | TwinDashKnife | TwinSomersault) => 100,
            Some(TwinThrow) if movable => 100,
            Some(TwinFinish) => {
                if last {
                    100
                } else {
                    20
                }
            }
            _ => return Ok(()),
        };
        if viewer {
            self.knife(w, now, point, chance, last)?;
        }
        if g == Some(TwinFinish) {
            let mut fx = self.finish_hit.CreateDrawOnlyObject(
                now,
                [point[0], y, point[2]],
                GetDirection(&r.resources) == D::Right,
            )?;
            SetfRotateAngle(
                &mut fx.animation,
                crate::random::interpolate_range(-0.8, 0.8, self.sample(now), 99) as f32,
            );
            w.effects.push(fx);
        }
        Ok(())
    }
}
