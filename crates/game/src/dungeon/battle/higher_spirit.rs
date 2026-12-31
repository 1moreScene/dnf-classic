//! CNWaterSpiritHigher、CNLightSpiritHigher 的 +238 保存目标，+194 在控制端向 4FAA40 提交预警。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use crate::interval_timer::IntervalTimer;
use dnf_protocol::peer::{StationaryObjectPacket, WarningData, passive_network};

pub(super) enum Parameters {
    Water(i32),
    Light {
        count: i32,
        offset: i32,
        stride: i32,
        interval: i32,
        target: [i32; 4],
        line: [i32; 4],
    },
}

pub(super) struct Cast {
    target: [i32; 2],
    timer: Option<IntervalTimer>,
    emitted: i32,
}

impl Parameters {
    /// 43E640 允许精简版 MOB 的 [int data] 缺项，越界读取零。使用原 +1D8 下标。
    pub(super) fn load(id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        let p = match id {
            604 | 60020 => Self::Water(mob.field("[int data]")?.integer(0)?),
            607 | 60022 => {
                let row = mob.field("[int data]")?;
                let read = |i: usize| -> Result<i32> {
                    if i < row.values.len() {
                        row.integer(i)
                    } else {
                        Ok(0)
                    }
                };
                Self::Light {
                    count: read(0)?,
                    offset: read(1)?,
                    stride: read(2)?,
                    interval: read(3)?,
                    target: [read(5)?, read(6)?, read(7)?, read(8)?],
                    line: [read(9)?, read(10)?, read(11)?, read(12)?],
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(Box::new(p)))
    }

    /// 8255AA、826254 用浮点加成开头。82604B 先写单字节零，跳过召唤师技能引用块。
    fn extra(&self, index: u16) -> Option<Vec<u8>> {
        let (mut data, fields) = match (self, index) {
            (Self::Water(_), 30561) => return Some(0f32.to_le_bytes().to_vec()),
            (Self::Light { target, .. }, 30560) => (0f32.to_le_bytes().to_vec(), target),
            (Self::Light { line, .. }, 30562) => (vec![0], line),
            _ => return None,
        };
        let [chance, level, duration, value] = fields.map(|v| v as f32);
        data.extend(
            [chance * 0.1, level, duration, value]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
        Some(data)
    }
}

impl Monster {
    /// +2430 使用本次已选定的目标，目标失效时不在此处重新抽取。
    fn spirit_target(&self) -> Option<[i32; 2]> {
        let key = self.control.target?;
        let [x, y, _] = self.vapor.scene.iter().find(|c| c.key == key)?.position;
        Some([x, y])
    }

    /// 828CB6、828F21 先取自身再用选定目标覆盖。828ED7 给连续落雷另起一个 B2FA70 计时器。
    pub(super) fn enter_higher_spirit(&mut self) {
        let State::Attack(i) = self.state else { return };
        let timer = match (
            self.data.higher_spirit.as_deref(),
            self.data.skills[i].index,
        ) {
            (Some(_), 0) => None,
            (
                Some(Parameters::Light {
                    interval, offset, ..
                }),
                1,
            ) => {
                let mut clock = IntervalTimer::new(*interval, *offset, true, false);
                clock.resetInstant(0);
                Some(clock)
            }
            _ => return,
        };
        let [x, y, _] = self.position();
        self.attack_motion.spirit = Some(Box::new(Cast {
            target: self.spirit_target().unwrap_or([x, y]),
            timer,
            emitted: 0,
        }));
    }

    /// 8255CE 读取直接创建者，普通地图精灵只创建一枚。825F2B 的上限独立于周期计数。
    fn spirit_limit(&self) -> i32 {
        match self.data.higher_spirit.as_deref() {
            Some(Parameters::Water(_))
                if self.summon.as_ref().is_some_and(|s| s.source.is_some()) =>
            {
                3
            }
            Some(Parameters::Light { count, .. })
                if self
                    .attack_motion
                    .spirit
                    .as_ref()
                    .is_some_and(|s| s.timer.is_some()) =>
            {
                *count
            }
            _ => 1,
        }
    }

    /// 825627、8260DB、8262EE 预警在地面，冰块高度写在内层。线状落雷先递增序号再计算偏移。
    fn spirit_warning(&self, target: [i32; 2], ordinal: i32) -> Option<WarningData> {
        let cast = self.attack_motion.spirit.as_ref()?;
        let (index, [x, y], z, speed) = match self.data.higher_spirit.as_deref()? {
            Parameters::Water(step) => (30561, target, step * ordinal, 200),
            Parameters::Light { offset, stride, .. } if cast.timer.is_some() => {
                let [x, y, _] = self.position();
                let dx = offset + stride * ordinal;
                (30562, [if self.right { x + dx } else { x - dx }, y], 0, 100)
            }
            Parameters::Light { .. } => (30560, target, 0, 100),
        };
        Some(WarningData {
            index,
            // 82600B 把 L7−100 写入传给 4FAA40 的参数，同一光系的单发则写入附加浮点。
            level: self.data.summon_skill.as_ref().filter(|_|index==30562)
                .map_or(0, |s|s.columns[3]-100),
            position: [x as i16, y as i16, z as i16],
            direction: 1,
            speed,
        })
    }

    /// 825527、826212 比较缓存与施放者的两轴，任一轴相等均保留缓存。跳帧不补发多轮闪电。
    pub(super) fn advance_higher_spirit(&mut self, now: i32) {
        if !GetAnimationFrameIndex(&self.animation).is_some_and(|frame| frame >= 4) {
            return;
        }
        let limit = self.spirit_limit();
        let [x, y, _] = self.position();
        let current = self.spirit_target();
        let Some(cast) = self.attack_motion.spirit.as_mut() else {
            return;
        };
        if cast.emitted >= limit {
            return;
        }
        let last = if let Some(timer) = &mut cast.timer {
            if !timer.isOnEvent(now) {
                return;
            }
            cast.emitted + 1
        } else {
            if cast.target[0] != x
                && cast.target[1] != y
                && let Some(target) = current
            {
                cast.target = target;
            }
            limit
        };
        let first = cast.emitted + 1;
        let target = cast.target;
        cast.emitted = last;
        for ordinal in first..=last {
            if let Some(data) = self.spirit_warning(target, ordinal) {
                self.native.lotus.push(data);
            }
        }
    }

    /// 4FAA40 的附加区跟随对象编号，接收端使用本地 MOB 复算字节。
    pub(super) fn higher_spirit_data(&self, index: u16) -> Option<Vec<u8>> {
        if let Some(extra)=self.contract_warning_data(index) {return Some(extra)}
        let mut data=self.data.higher_spirit.as_deref()?.extra(index)?;
        if let Some(skill)=&self.data.summon_skill {
            let cols=&skill.columns;
            // 825596、826145：水、光普通攻击使用 L6−100。连续落雷首字节仍为零。
            if index!=30562 {data[..4].copy_from_slice(&((cols[2]-100) as f32).to_le_bytes());}
            if index!=30561 {
                let (header,first)=if index==30562 {(1,8)}else{(4,4)};
                data.truncate(header);
                for (i,&value) in cols[first..first+4].iter().enumerate() {
                    let v=value as f32*if i==0 {0.1}else{1.};
                    data.extend(v.to_le_bytes());
                }
            }
        }
        Some(data)
    }
}

impl Battle {
    /// 15h 先验证控制者、攻击次数、落点和完整标记数据。接收席只安装标记，后续仍等待带比例的子包。
    pub fn receive_spirit_warning(
        &mut self,
        pvf: &Archive,
        sender: u16,
        body: &[u8],
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        let (owner, id, [x, y, z]) = if let Ok(p) = StationaryObjectPacket::<28>::decode_body(body)
        {
            (p.owner, p.identity, p.position)
        } else if let Ok(p) = StationaryObjectPacket::<44>::decode_body(body) {
            (p.owner, p.identity, p.position)
        } else if let Ok(p) = StationaryObjectPacket::<41>::decode_body(body) {
            (p.owner, p.identity, p.position)
        } else if let Ok(p) = StationaryObjectPacket::<26>::decode_body(body) {
            (p.owner, p.identity, p.position)
        } else if let Ok(p) = StationaryObjectPacket::<29>::decode_body(body) {
            (p.owner, p.identity, p.position)
        } else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || id[0] != passive_network(seat as u8)
            || id[1] == u16::MAX
            || self.has_object(id)
            || z != 0
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == owner && m.master() == Some(sender) && m.hp > 0 && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let target = [i32::from(x), i32::from(y)];
        if matches!(m.info.monster_index,902|904) {return m.receive_contract_marker(pvf,id,target,body,map,now)}
        let Some(cast) = m.attack_motion.spirit.as_ref() else {
            return Ok(false);
        };
        let ordinal = cast.emitted + 1;
        if ordinal > m.spirit_limit() || !m.warning_in_bounds(map, target[0], target[1]) {
            return Ok(false);
        }
        let Some(data) = m.spirit_warning(target, ordinal) else {
            return Ok(false);
        };
        let Some(extra) = m.higher_spirit_data(data.index) else {
            return Ok(false);
        };
        let p = StationaryObjectPacket {
            direction: m.right.into(),
            ..zealot::lotus_warning(m.identity(), id, data)
        };
        if p.message_with_additional_data(&data.with_additional_data(None, &extra))
            .body
            != body
        {
            return Ok(false);
        }
        m.objects
            .monster_warning_with_data(pvf, m.identity(), &p, extra, true, now)?;
        m.attack_motion.spirit.as_mut().unwrap().emitted = ordinal;
        Ok(true)
    }
}
