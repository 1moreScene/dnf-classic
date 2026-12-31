//! 578320、6A3370 的范围成员、创建预警、物件状态和附层。

const TALISMAN_ACTIVE: u8 = crate::passive_object::state::FIRST_CUSTOM;
const TALISMAN_END: u8 = 3;

use crate::global::animation::{
    AnimationProc, GetAnimationFrameIndex, IsEnd, SetAnimationCurrentTimeByFrame,
};
use super::*;
use dnf_protocol::peer::WarningData;

impl Resources {
    /// 空的 ETC 项仅跳过本项，后面各层仍按原始下标寻址。
    pub(super) fn clip(&self, index: usize) -> Result<&AttachedClip> {
        self.clips
            .get(index)
            .and_then(Option::as_ref)
            .context("missing Priest object motion")
    }

    /// +FC 切换主体，+104 在同一个物件上追加图层。角色与物件不共享绘制时钟。
    pub(super) fn motion(&self, o: &mut PassiveObject, index: usize, now: i32) -> Result<()> {
        let c = self.clip(index)?;
        let ground = if [u32::from(HYUNMOO), u32::from(BAEKHO)].contains(&self.def.index) {
            std::mem::take(&mut o.attached)
                .into_iter()
                .filter(|a| a.ground && a.layer < 0)
                .collect()
        } else {
            Vec::new()
        };
        o.install_motion(c.path.clone(), Some(c.clip.clone()), now)?;
        o.attached = ground;
        Ok(())
    }

    /// 6AA10E 和 6A4063 保留原地面实例，第三帧回到第一帧。6AA4E7、6A5896 从第四帧退场。
    pub(super) fn cycle_ground(&self, o: &mut PassiveObject, now: i32, exit: bool) -> Result<()> {
        for layer in o.attached.iter_mut().filter(|a| a.ground && a.layer < 0) {
            if exit || GetAnimationFrameIndex(&layer.clock) == Some(3) {
                SetAnimationCurrentTimeByFrame(&mut layer.clock, if exit { 4 } else { 1 }, now)?;
                AnimationProc(&mut layer.clock, now)?;
            }
        }
        Ok(())
    }

    /// 地面层只调整实例的比例和层号，其他物件继续共享未缩放的 ANI。
    pub(super) fn attach(
        &self,
        o: &mut PassiveObject,
        index: usize,
        layer: i32,
        y: i32,
        ground: bool,
        scale: f32,
        now: i32,
    ) -> Result<()> {
        let Some(c) = self.clips.get(index).context("invalid Priest layer slot")? else {
            return Ok(());
        };
        let mut sub = c.start(now, 0.)?;
        sub.layer = layer;
        sub.offset = [0, y];
        sub.ground = ground;
        sub.scale = scale;
        // 6AAFBE、6AAFE4 和 6A53E1…6A59BE 的式神地面层均屏蔽转身镜像。
        // 只有白虎 ETC 24…26 随动画结束自动卸下，其他地面层由换段或注销清理。
        if ground && [u32::from(HYUNMOO), u32::from(BAEKHO)].contains(&self.def.index) {
            sub.clock.ignore_parent_direction = true;
            sub.clock.detach_on_finish = self.def.index == u32::from(BAEKHO) && matches!(index, 24..=26);
        }
        // 6A3904…6A3AB2 对本实例的四张地面图和落雷符背光调用 4BA080(3)。
        if matches!(self.def.index, 24010 | 24011)
            && (matches!(index, 2 | 5..=7) || self.def.index == 24011 && index == 4)
        {
            sub.clock.set_flip_type(3);
        }
        o.attached.push(sub);
        Ok(())
    }
}

impl Field {
    /// 6A3BA5 的 [int data] 每两个整数描述一套帧段，首对属于主体，其后与 ETC 下标一一对应。
    fn talisman_frame(
        &self,
        index: usize,
        clock: &mut CNRDAnimation,
        now: i32,
        exit: bool,
    ) -> Result<()> {
        let data = &self.res.def.document.int_data;
        let Some(&[first, last]) = data.get(index * 2..index * 2 + 2) else {
            return Ok(());
        };
        if exit || GetAnimationFrameIndex(clock).is_some_and(|n| n as i32 >= last) {
            SetAnimationCurrentTimeByFrame(clock, if exit { last + 1 } else { first }, now)?;
            AnimationProc(clock, now)?;
        }
        Ok(())
    }

    /// 6A2AE0 每个实例只读自己的时钟。即使 ETC 中间有空声明，也不压紧整数表。
    fn cycle_talisman(&self, o: &mut PassiveObject, now: i32) -> Result<()> {
        if let Some(clock) = &mut o.animation {
            self.talisman_frame(0, clock, now, false)?;
        }
        for (&i, layer) in self.slots.iter().zip(&mut o.attached) {
            self.talisman_frame(i + 1, &mut layer.clock, now, false)?;
        }
        Ok(())
    }

    /// 6A38B0、6A2E23、6A2C31 进场保留原本体。退场只卸下 +108 明确指定的层。
    fn talisman_motion(&mut self, o: &mut PassiveObject, state: u8, now: i32) -> Result<()> {
        let r = &self.res;
        let thunder = matches!(self.mode, Mode::Thunder { .. });
        let scale = (self.aura.aura.radius * 2) as f32 * (1. / 376.);
        if state == TALISMAN_ACTIVE {
            o.class_sound("LIGH_OPEN");
            for index in [2, 0, 1, 3, 4, 5, 6, 7, 14, 13, 15, 16, 17, 18, 11, 12] {
                if r.clips.get(index).and_then(Option::as_ref).is_none() {
                    continue;
                }
                let (layer, y, ground, size) = match index {
                    2 => (1, 0, true, scale),
                    5..=7 => (2, 0, true, scale),
                    13 | 14 => (2, 0, true, 1.),
                    3 | 4 => (if index == 4 { 4 } else { 3 }, -85, false, 1.),
                    11 => (1, if thunder { 0 } else { 25 }, false, 1.),
                    15..=18 => (if index < 17 { -1 } else { 4 }, -100, false, 1.),
                    _ => (1, 0, false, 1.),
                };
                r.attach(o, index, layer, y, ground, size, now)?;
                self.slots.push(index);
                o.attached.last_mut().unwrap().clock.detach_on_finish = false;
            }
        } else {
            self.aura.reset_members();
            o.damage_box_enabled = false;
            let previous = std::mem::take(&mut o.attached);
            r.motion(o, 8, now)?;
            for (index, mut layer) in self.slots.iter().copied().zip(previous) {
                if matches!(index, 0..=4 | 13 | 14) {
                    continue;
                }
                self.talisman_frame(index + 1, &mut layer.clock, now, true)?;
                o.attached.push(layer);
            }
            self.slots.retain(|&i| !matches!(i, 0..=4 | 13 | 14));
            r.attach(o, 9, 1, 0, false, 1., now)?;
            r.attach(o, 10, 2, 0, false, 1., now)?;
            if thunder {
                r.attach(o, 3, -1, -85, false, 1., now)?;
                let clock = &mut o.attached.last_mut().unwrap().clock;
                SetAnimationCurrentTimeByFrame(clock, 1, now)?;
                AnimationProc(clock, now)?;
            } else {
                r.attach(o, 19, 3, 0, false, 1., now)?;
            }
            o.class_sound(if thunder {
                "LIGH_BURN_01"
            } else {
                "LIGH_BURN_02"
            });
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 4FD040 的状态向量只由控制席提交，初始化阶段不重复发布状态二。
    pub(super) fn request_priest_state(
        &mut self,
        state: u8,
        arguments: &[i32],
        now: i32,
    ) -> Result<()> {
        if self.remote {
            return Ok(());
        }
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(PeerMessage {
                kind: 2,
                opcode: SET_STATE,
                body: SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: arguments.to_vec(),
                }
                .encode_body()?,
            });
        }
        self.priest_state(state, arguments, now)
    }

    /// 942C54 独立校验带参数的 05h，拒绝复用初始化状态以及非本阶段的目标编号。
    pub(crate) fn accepts_priest_field_state(&self, state: u8, args: &[i32]) -> Option<bool> {
        let f = self.additional.priest_field.as_ref()?;
        if state == crate::passive_object::state::DAMAGE {
            return Some(
                matches!(args,[_,hp,_,_,_,n,id] if *hp<=f.max_hp&&u16::try_from(*n).is_ok()&&u16::try_from(*id).is_ok()),
            );
        }
        Some(match &f.mode {
            Mode::Oppression { .. } | Mode::Thunder { .. } => {
                self.received_state == Some(TALISMAN_ACTIVE) && state == TALISMAN_END && args.is_empty()
            }
            Mode::HyunMoo(h) => h.accepts(self, state, args),
            Mode::BaekHo(b) => b.accepts(self, &f.res, state, args),
        })
    }

    /// 942C54 接收端复核当前物件类型、前置状态和参数后再更新实例。
    pub(in crate::passive_object) fn priest_state(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<()> {
        let mut field = self
            .additional
            .priest_field
            .take()
            .context("missing Priest field")?;
        let start = state == crate::passive_object::state::FIRST_CUSTOM && self.received_state.is_none() && args.is_empty();
        let result = match &mut field.mode {
            Mode::Oppression { .. } | Mode::Thunder { .. } => {
                if start || self.received_state == Some(TALISMAN_ACTIVE) && state == TALISMAN_END && args.is_empty() {
                    field.talisman_motion(self, state, now)
                } else {
                    Err(anyhow::anyhow!("invalid talisman state"))
                }
            }
            Mode::HyunMoo(h) => h.state(
                self,
                &field.res,
                state,
                args,
                now,
                start,
                field.aura.aura.radius,
            ),
            Mode::BaekHo(b) => b.state(
                self,
                &field.res,
                state,
                args,
                now,
                start,
                field.aura.aura.radius,
            ),
        };
        if result.is_ok() {
            field.phase_at = now;
            self.received_state = Some(state);
        }
        self.additional.priest_field = Some(field);
        result
    }

    /// 6A3440、6AB8D9、6A48FC 仅在相应状态内扫描。三种增益均以生成物件为独立来源。
    pub(in crate::passive_object) fn scan_priest(
        &mut self,
        now: i32,
        team: u16,
        actors: &[AuraActor],
        out: &mut AuraChanges,
    ) {
        let point = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        let source = AuraSource {
            actor: out.owner.unwrap_or(point.identity),
            object: Some((self.id, self.motion.spawn.at)),
        };
        let Some(field) = self.additional.priest_field.as_mut() else {
            return;
        };
        let a = &mut field.aura;
        match &mut field.mode {
            Mode::Oppression { rates, changes } if self.received_state == Some(TALISMAN_ACTIVE) => {
                let scan = a.scan_field(now, 250, point, actors, true, 0x2a, source, out);
                if !scan {
                    return;
                }
                for &target in &a.members {
                    let rate = match out.monster_types.get(&target).copied() {
                        Some((Some(index), _))
                            if crate::combat::target_kind::named_monster(index) =>
                        {
                            rates[1] as f32 * 0.01
                        }
                        Some((Some(_), 1 | 2)) => rates[0] as f32 * 0.01,
                        Some((Some(_), 3)) => rates[2] as f32 * 0.01,
                        _ => 1.,
                    };
                    let mut rows = changes.clone();
                    for row in &mut rows {
                        row.value *= rate;
                    }
                    let [first, second, third] = rows;
                    let magnitude = first.value.abs();
                    out.maintain_group(
                        source,
                        target,
                        0x2a,
                        true,
                        |old| old.abs() >= magnitude,
                        |_| ([first, second], Some(third)),
                    );
                }
            }
            Mode::Thunder {
                timer,
                limit,
                remaining,
                ..
            } if self.received_state == Some(TALISMAN_ACTIVE) => {
                if timer.isOnEvent(now)
                    && a.scan_field_members(now, 0, point, actors.iter().copied(), true, None, out)
                {
                    *remaining = *limit;
                    if !self.remote {
                        let mut targets = actors
                            .iter()
                            .filter(|t| a.members.contains(&t.identity))
                            .map(|t| t.position)
                            .collect::<Vec<_>>();
                        while targets.len() > *limit {
                            let i =
                                crate::random::next_time_random(None, &mut self.random, &mut || {
                                    now as u32
                                }) as usize
                                    % targets.len();
                            targets.remove(i);
                        }
                        field.pending.extend(targets);
                    }
                }
            }
            Mode::HyunMoo(h) if self.received_state != Some(hyunmoo::HYUNMOO_LEAVE) => {
                let scan = a.scan_field(now, 250, point, actors, false, 0x30, source, out);
                let row = a.aura.change.clone();
                out.maintain_single_field(source, 0x30, &a.members, scan, row.clone(), |old| {
                    old >= row.value
                });
                h.defense(actors, out);
            }
            Mode::BaekHo(b) if self.received_state == Some(baekho::BAEKHO_AURA) => {
                let scan = a.scan_field(now, 250, point, actors, false, 0x31, source, out);
                if scan {
                    for &target in &a.members {
                        out.maintain_pair(
                            source,
                            target,
                            0x31,
                            true,
                            |old| old >= a.aura.change.value,
                            |_| [a.aura.change.clone(), b.speed.clone()],
                        );
                    }
                }
            }
            _ => {
                a.members.clear();
            }
        }
    }

    /// 6A3458 与 +240 同时检查寿命和耐久，退场等待对应 ANI 结束。
    pub(in crate::passive_object) fn advance_priest(
        &mut self,
        now: i32,
        parent: [i32; 3],
        alive: bool,
        reference_hp: Option<i32>,
    ) -> Result<()> {
        let Some(mut field) = self.additional.priest_field.take() else {
            return Ok(());
        };
        let expired = self.hp.is_some_and(|v| v <= 0)
            || now.wrapping_sub(self.motion.spawn.at) >= field.duration;
        let finished = self.animation.as_ref().is_some_and(|v| IsEnd(v));
        let state = self.received_state.unwrap_or_default();
        let next = (|| -> Result<_> {
            Ok(match &mut field.mode {
                Mode::Oppression { .. } | Mode::Thunder { .. } => {
                    if state == TALISMAN_ACTIVE
                        && !field.looping
                        && self.attached.iter().any(|sub| {
                            field
                                .res
                                .clips
                                .get(2)
                                .and_then(Option::as_ref)
                                .is_some_and(|c| c.path == sub.path)
                                && GetAnimationFrameIndex(&sub.clock).is_some_and(|f| f >= 3)
                        })
                    {
                        self.play_motion_sound(
                            10000,
                            if matches!(field.mode, Mode::Thunder { .. }) {
                                "LIGH_CIRCLE_01_LOOP"
                            } else {
                                "LIGH_CIRCLE_02_LOOP"
                            },
                        );
                        field.looping = true;
                    }
                    if state == TALISMAN_ACTIVE {
                        field.cycle_talisman(self, now)?;
                    }
                    if state == TALISMAN_END
                        && field
                            .slots
                            .iter()
                            .zip(&self.attached)
                            .any(|(&i, layer)| i == 7 && IsEnd(&layer.clock))
                    {
                        self.destroy()?;
                    }
                    (state == TALISMAN_ACTIVE && expired).then_some((TALISMAN_END, vec![]))
                }
                Mode::HyunMoo(h) => h.advance(
                    self,
                    &field.res,
                    state,
                    field.phase_at,
                    now,
                    parent,
                    alive,
                    expired,
                    finished,
                    reference_hp,
                )?,
                Mode::BaekHo(b) => b.advance(
                    self,
                    &field.res,
                    state,
                    field.phase_at,
                    now,
                    alive,
                    expired,
                    finished,
                )?,
            })
        })();
        self.additional.priest_field = Some(field);
        if let Some((state, args)) = next? {
            self.request_priest_state(state, &args, now)?;
        }
        Ok(())
    }

    /// 6AB910 在普通命中确认后处理可抓受体，STUCK 不产生拘束。
    pub(in crate::passive_object) fn hyunmoo_hit(&mut self, now: i32) -> Result<()> {
        if self.remote
            || self.received_state != Some(hyunmoo::HYUNMOO_POUNCE)
            || self.definition.index != u32::from(HYUNMOO)
        {
            return Ok(());
        }
        if let Some(key @ (Key::Character(id) | Key::Monster(id))) = self.hit_target
            && self.hyunmoo_can_hold(key, id)
        {
            self.request_priest_state(hyunmoo::HYUNMOO_HOLD, &[packed(id)], now)?;
        }
        Ok(())
    }
}

/// 408890 以网络域作高字、场景对象编号作低字，51CCE0 读取同一值查找实例。
pub(super) fn packed([network, object]: Identity) -> i32 {
    (i32::from(network) << 16) | i32::from(object)
}

/// 6A3634 保存的预警坐标和未来落雷中心一致，落雷以场地为直接来源。
fn warning_at(
    w: &mut ObjectWorld,
    index: usize,
    at: [i32; 3],
    now: i32,
    remote: Option<Identity>,
) -> Result<()> {
    let o = &w.instances[index];
    let f = o
        .additional
        .priest_field
        .as_ref()
        .context("missing talisman")?;
    let Mode::Thunder { delay, bonus, .. } = f.mode else {
        anyhow::bail!("not a thunder talisman")
    };
    let res = f.res.clone();
    let (id, key, right) = (o.peer_id, o.candidate().key, o.motion.right);
    let warning = res.warning.as_ref().context("missing talisman warning")?;
    warning.install_directed(
        w,
        id,
        Some(key),
        [at[0], at[1]],
        at,
        right,
        res.child.clone().context("missing bolt")?,
        None,
        bonus,
        Vec::new(),
        now,
        remote,
        u8::from(right),
        delay,
    )?;
    Ok(())
}

impl ObjectWorld {
    /// 6A34B8、6A35B0 只在范围计时到达时抽取一次，预警结束后由公共工厂发射 24013。
    pub(in crate::passive_object) fn flush_priest_fields(&mut self, now: i32) -> Result<()> {
        for i in 0..self.instances.len() {
            let o = &mut self.instances[i];
            if o.dead || o.remote {
                continue;
            }
            let Some(field) = o.additional.priest_field.as_mut() else {
                continue;
            };
            for p in std::mem::take(&mut field.pending) {
                warning_at(self, i, p, now, None)?;
            }
            self.launch_baekho(i, now)?;
        }
        Ok(())
    }

    /// 944CEE 接受来自本席位现存落雷符的一次真实预警，不为观察端再次抽取随机目标。
    pub(crate) fn receive_talisman_warning(
        &mut self,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        now: i32,
    ) -> Result<bool> {
        let Ok(data) = <&[u8; 24]>::try_from(data) else {
            return Ok(false);
        };
        let Ok(header) = WarningData::header(data) else {
            return Ok(false);
        };
        let Some(index) = self.instances.iter().position(|o| {
            !o.dead && o.remote && o.peer_id == p.owner && o.received_state == Some(TALISMAN_ACTIVE)
        }) else {
            return Ok(false);
        };
        let o = &mut self.instances[index];
        let Some(f) = o.additional.priest_field.as_mut() else {
            return Ok(false);
        };
        let Mode::Thunder {
            delay,
            bonus,
            remaining,
            ..
        } = &mut f.mode
        else {
            return Ok(false);
        };
        let [x, y, z] = header.position;
        if p.parameter != 1
            || p.position != [x, y, 0]
            || header.index != BOLT
            || header.level != *bonus
            || header.speed as i32 != *delay
            || header.direction != u8::from(o.motion.right)
            || p.direction != o.motion.right.into()
            || header.encode() != *data
            || *remaining == 0
            || !crate::character::equipment_effects::object_in_range(
                o.motion.position.map(round_coordinate),
                [x, y, z].map(i32::from),
                f.aura.aura.radius,
            )
        {
            return Ok(false);
        }
        *remaining -= 1;
        warning_at(self, index, [x, y, z].map(i32::from), now, Some(p.identity))?;
        Ok(true)
    }
}
