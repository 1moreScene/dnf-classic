//! CNFireBomb：5B8E30、5B8CC0、5B8BA0。接触计数、衰减和无所有者爆炸供原生调用者共用。
use crate::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use crate::global::object::IsMyControlObject;
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    jobs::player::PlayerCharacter,
    passive_object::ObjectDefinition,
};
use anyhow::{Result, ensure};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use dnf_pvf::{Archive, ani::Animation};
use std::sync::Arc;

pub struct Definition {
    limit: usize,
    interval: i32,
    parameter: i32,
    object: Arc<ObjectDefinition>,
    animations: [Arc<AnimationClip>; 3],
}

const PATHS: [&str; 3] = [
    "common/commoneffect/animation/darkfire.ani",
    "common/commoneffect/animation/darkfireaura.ani",
    "common/commoneffect/animation/darkfireexp.ani",
];

pub struct CNFireBomb {
    definition: Arc<Definition>,
    marks: Vec<(i32, [CNRDAnimation; 3])>,
    since: i32,
    expected: Option<[i32; 3]>,
}

pub struct Visual {
    pub path: &'static str,
    pub clock: CNRDAnimation,
    pub offset: [i32; 3],
    pub alpha: u8,
    pub dodge: bool,
}

impl Definition {
    /// 5B8A30 将上限限制到十，三个动画只解析一次，实例各自保存标记时间。
    pub fn load(pvf: &Archive, limit: i32, interval: i32, parameter: i32) -> Result<Arc<Self>> {
        ensure!(
            limit > 0 && interval > 0 && parameter >= 0,
            "invalid CNFireBomb"
        );
        let clip = |p: &str| -> Result<_> {
            Ok(Arc::new(AnimationClip::from_animation(&Animation::parse(
                &pvf.read(p)?,
            )?)?))
        };
        Ok(Arc::new(Self {
            limit: limit.min(10) as usize,
            interval,
            parameter,
            object: ObjectDefinition::load(pvf, 40008)?.into(),
            animations: [clip(PATHS[0])?, clip(PATHS[1])?, clip(PATHS[2])?],
        }))
    }
}

impl CNFireBomb {
    /// 5B8D4B 比较的当前接触格数，供相同附加效果消费者使用。
    pub fn count(&self) -> usize {
        self.marks.len()
    }
    /// 5B8685 以当前格数/上限把红色单色叠画透明度从零插值到二百。
    pub fn body_overlay(&self) -> Option<(i16, [u8; 4])> {
        (!self.marks.is_empty()).then_some((
            2,
            [
                255,
                0,
                0,
                (self.marks.len() * 200 / self.definition.limit) as u8,
            ],
        ))
    }
    /// 5B85A0 收到 CNShootingStarExp 的接触通知后撤销整个计数效果，包括尚未凑满的标记。
    pub(crate) fn explosion_contact(&mut self, index: u32) {
        if crate::passive_object::shooting_star_explosion(index) {
            self.marks.clear();
        }
    }
    /// 5B8C40 首次安装已经有一格；后续命中才调用 5B8CC0 的递增路径。
    fn new(definition: Arc<Definition>, now: i32) -> Result<Self> {
        let mut value = Self {
            definition,
            marks: Vec::new(),
            since: now,
            expected: None,
        };
        value.push(now)?;
        Ok(value)
    }
    /// 每格的三份时钟只共享不可变 ANI，不共享当前帧、透明度和翻转缓存。
    fn push(&mut self, now: i32) -> Result<()> {
        let mut clocks = [
            CreateAnimation(self.definition.animations[0].clone(), now)?,
            CreateAnimation(self.definition.animations[1].clone(), now)?,
            CreateAnimation(self.definition.animations[2].clone(), now)?,
        ];
        for clock in &mut clocks {
            ProcAnimation(clock, now)?;
        }
        self.marks.push((now, clocks));
        self.since = now;
        Ok(())
    }
    /// 5B8BA0 每次到期最多扣两格，长帧仍从本次更新时间重新开始下一周期。
    fn advance(&mut self, now: i32) -> Result<()> {
        if now.wrapping_sub(self.since) >= self.definition.interval {
            self.marks.truncate(self.marks.len().saturating_sub(2));
            self.since = now;
        }
        for (_, clocks) in &mut self.marks {
            for clock in clocks {
                ProcAnimation(clock, now)?;
            }
        }
        Ok(())
    }
    /// 5B8650 以十五像素间隔居中；出现动画和末两格光环仍使用各自原 ANI。
    pub fn visuals(&self, height: i32, now: i32) -> Vec<Visual> {
        let mut out = Vec::new();
        let count = self.marks.len();
        for (i, (born, clocks)) in self.marks.iter().enumerate() {
            let offset = [(15 - 15 * count as i32) / 2 + 15 * i as i32, 0, height + 20];
            let mut alpha = ((now.wrapping_sub(*born).max(0).min(200) * 255) / 200) as u8;
            if i + 2 >= self.definition.limit {
                alpha = (i32::from(alpha)
                    * (self.definition.interval - now.wrapping_sub(self.since))
                        .clamp(0, self.definition.interval)
                    / self.definition.interval) as u8;
            }
            if !IsEnd(&clocks[2]) {
                out.push(Visual {
                    path: PATHS[2],
                    clock: clocks[2].clone(),
                    offset,
                    alpha: 255,
                    dodge: false,
                });
            }
            for slot in 0..2 {
                out.push(Visual {
                    path: PATHS[slot],
                    clock: clocks[slot].clone(),
                    offset,
                    alpha,
                    dodge: slot == 1 && alpha != 255,
                });
            }
        }
        out
    }
}

impl PlayerCharacter {
    /// 80E020 查询同一 CNFireBomb，而非按施加者重复叠加；STUCK 仍是接触通知。
    pub(crate) fn fire_bomb_contact(
        &mut self,
        definition: Arc<Definition>,
        now: i32,
    ) -> Result<bool> {
        if self.fire_bomb.as_ref().is_none_or(|b| b.marks.is_empty()) {
            self.fire_bomb = Some(Box::new(CNFireBomb::new(definition, now)?));
            return Ok(false);
        }
        let bomb = self.fire_bomb.as_mut().unwrap();
        bomb.advance(now)?;
        bomb.push(now)?;
        if bomb.marks.len() != bomb.definition.limit {
            return Ok(false);
        }
        let [x, y, z] = self.runtime.position();
        let pos = [x, y, z - 10];
        bomb.marks.clear();
        bomb.expected = Some(pos);
        if IsMyControlObject(&self.runtime) {
            let net = 0;
            self.objects.create_unowned(
                bomb.definition.object.clone(),
                bomb.definition.parameter,
                pos,
                ObjectDirection::Neutral,
                now,
                net,
                None,
                true,
            )?;
            bomb.expected = None;
        }
        Ok(true)
    }
    /// 5B8BA0 不随攻击者收招停止；房间与角色仍沿用同一个附加效果生命周期。
    pub(crate) fn advance_fire_bomb(&mut self, now: i32) -> Result<()> {
        if let Some(b) = &mut self.fire_bomb {
            b.advance(now)?;
        }
        Ok(())
    }
    /// 944CEC 只接收本次 CNFireBomb 已触发的无父对象创建，禁止绕开计数凭模板发包。
    pub fn receive_fire_bomb(
        &mut self,
        p: &StationaryObjectPacket<0>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(b) = &mut self.fire_bomb else {
            return Ok(false);
        };
        let net = dnf_protocol::peer::passive_network(seat);
        if p.owner.is_some()
            || p.index != 40008
            || p.parameter != b.definition.parameter
            || p.direction != ObjectDirection::Neutral
            || p.identity[0] != net
            || b.expected != Some(p.position.map(i32::from))
        {
            return Ok(false);
        }
        self.objects.create_unowned(
            b.definition.object.clone(),
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            now,
            net,
            Some(p.identity[1]),
            false,
        )?;
        b.expected = None;
        Ok(true)
    }
}
