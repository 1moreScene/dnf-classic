//! CNG0LockOnMark（DD56A4）。控制方的计数和 1Ah 收到的标记分开，后者只提供目标与视觉。
use crate::global::animation::IsEnd;
use crate::global::object::{GetState, IsMyControlObject};
use crate::{
    character::runtime::CharacterRuntime,
    interval_timer::IntervalTimer,
    jobs::player::{PlayerCharacter, PlayerEffects},
    passive_object::{EffectClip, GraphicObject, GraphicReference, ObjectWorld, WorldAnimation},
};
use anyhow::{Result, ensure};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;

type Identity = [u16; 2];
type Notice = SkillEffectPacket<7>;

pub(crate) struct Marks {
    interval: i32,
    appear: [EffectClip; 3],
    normal: [EffectClip; 3],
    full: [EffectClip; 3],
    active: Vec<CNG0LockOnMark>,
    outgoing: Vec<Notice>,
}

struct CNG0LockOnMark {
    target: Identity,
    special: bool,
    limit: u8,
    timer: IntervalTimer,
    appearing: Vec<Appearance>,
    normal: Vec<WorldAnimation>,
    full: Vec<WorldAnimation>,
}

struct Appearance {
    layers: Vec<WorldAnimation>,
    triggered: bool,
}

/// 51CCE0、5D3656 与 5D38BE 以当前活动对象的脚底加一半身高确定锚点。
fn anchor(world: &ObjectWorld, target: Identity) -> Option<[i32; 3]> {
    let candidate = world
        .action_scene()
        .iter()
        .find(|c| c.network == Some(target) && c.alive)?;
    let body = world.hold_targets.iter().find(|t| t.key == candidate.key)?;
    let [x, y, z] = candidate.position;
    Some([x, y, z.wrapping_add(body.height / 2)])
}

impl Marks {
    /// 5D3B20 标记按来源动作或同一机体定义存续，收包与每帧撤销共用此条件。
    fn source_alive(r: &CharacterRuntime, world: &ObjectWorld) -> bool {
        !r.hp.dead && (GetState(&r.action) == super::state()
            || world.instances.iter().any(|o| {
                !o.dead && o.definition.index == u32::from(crate::passive_object::at_mechanic::BODY)
            }))
    }

    /// 708CAE 只在观察席按组合身份查找目标并挂接同一标记，不开启控制席准星或伤害。
    fn receive(&mut self, r: &CharacterRuntime, world: &ObjectWorld, packet: Notice) -> bool {
        if packet.skill != super::G0 as u8
            || IsMyControlObject(r)
            || r.network_identity != Some(packet.identity)
            || !Self::source_alive(r, world)
        {
            return false;
        }
        let [a, b, c, d, kind, count, limit] = packet.data;
        let target = [u16::from_le_bytes([c, d]), u16::from_le_bytes([a, b])];
        if kind > 1 || anchor(world, target).is_none() {
            return false;
        }
        self.attach(target, kind != 0, count, limit)
    }

    /// 5D338F 的间隔取自 SD，模板按 D486F8、D48680、D48880 的 1 至 3 号格式装载。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        macro_rules! group {
            ($name:literal) => {
                [
                    EffectClip::load(
                        a,
                        concat!(
                            "character/gunner/effect/animation/g0/lockonmark",
                            $name,
                            "1.ani"
                        ),
                    )?,
                    EffectClip::load(
                        a,
                        concat!(
                            "character/gunner/effect/animation/g0/lockonmark",
                            $name,
                            "2.ani"
                        ),
                    )?,
                    EffectClip::load(
                        a,
                        concat!(
                            "character/gunner/effect/animation/g0/lockonmark",
                            $name,
                            "3.ani"
                        ),
                    )?,
                ]
            };
        }
        Ok(Self {
            interval: sd.int("g0 lock on lock on term")?,
            appear: group!("appear"),
            normal: group!(""),
            full: group!("full"),
            active: Vec::new(),
            outgoing: Vec::new(),
        })
    }

    /// 5D3350 给此次锁定单独装配计时器。收发两端均不在此处增加 G-0 本体的攻击计数。
    fn attach(&mut self, target: Identity, special: bool, count: u8, limit: u8) -> bool {
        if count == 0 || count > limit || self.active.iter().any(|m| m.target == target) {
            return false;
        }
        self.active.push(CNG0LockOnMark {
            target,
            special,
            limit,
            timer: IntervalTimer::new(self.interval, count.into(), false, true),
            appearing: Vec::new(),
            normal: Vec::new(),
            full: Vec::new(),
        });
        true
    }

    /// 66BAEA 的目标用 +48 返回的 DWORD，按小端先写对象号，再写网络号。
    pub(crate) fn send(
        &mut self,
        r: &mut CharacterRuntime,
        target: Identity,
        special: bool,
        count: u8,
        limit: u8,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            return Ok(());
        }
        ensure!(count > 0 && count <= limit, "invalid G-0 lock count");
        if self.attach(target, special, count, limit)
            && let Some(identity) = r.network_identity
        {
            let [a, b] = target[1].to_le_bytes();
            let [c, d] = target[0].to_le_bytes();
            self.outgoing.push(Notice {
                identity,
                skill: super::G0 as u8,
                data: [a, b, c, d, u8::from(special), count, limit],
            });
        }
        Ok(())
    }

    /// 66A61B、66A66C 读取同源有效标记的 +7C，即 B2FA40 保存的次数上限，不是已经播放的圈数。
    pub(crate) fn targets(&self) -> impl Iterator<Item = (Identity, u8)> + '_ {
        self.active
            .iter()
            .map(|m| (m.target, m.timer.getEventMaxCount() as u8))
    }

    /// 5D3950 释放全部组。换房时旧房间尚未交给 NUDP 的通知也不能带入下一房间。
    pub(crate) fn reset(&mut self) {
        self.active.clear();
        self.outgoing.clear();
    }

    /// 5D3B20 只在来源状态或 G-0 存续期间更新，激光必须命中同一目标才撤销标记。
    pub(crate) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        _fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.active.is_empty() {
            return Ok(());
        }
        if !Self::source_alive(r, world) {
            self.active.clear();
            return Ok(());
        }
        for target in world.instances.iter().filter_map(|o| o.g0_laser_hit()) {
            self.active.retain(|m| m.target != target);
        }
        let mut error = Ok(());
        self.active.retain_mut(|mark| {
            let Some(point) = anchor(world, mark.target) else {
                return false;
            };
            if error.is_ok() {
                error = mark.update(r, point, &self.appear, &self.normal, &self.full);
            }
            true
        });
        error
    }
}

impl CNG0LockOnMark {
    /// 5D3442、5D3C89 的 ADDAC0 只乘本实例的图像尺寸，三层按原次序登记到目标前景。
    fn group(
        &self,
        clips: &[EffectClip; 3],
        now: i32,
        point: [i32; 3],
    ) -> Result<Vec<WorldAnimation>> {
        let mut layers = Vec::with_capacity(clips.len());
        let mut object = self
            .appearing
            .iter()
            .rev()
            .flat_map(|a| a.layers.iter().rev())
            .find(|l| !IsEnd(&l.animation))
            .map_or(GraphicObject::Network(self.target), |l| {
                GraphicObject::Animation(l.registration)
            });
        for clip in clips {
            let mut layer = clip.referenced(
                now,
                point,
                true,
                Some(GraphicReference {
                    object,
                    before: false,
                }),
            )?;
            object = GraphicObject::Animation(layer.registration);
            if !self.special {
                layer.scale = 0.75;
            }
            layers.push(layer);
        }
        Ok(layers)
    }

    /// ADABE0、AD8290 按动画自己的时钟进帧，每个进入帧只交付一次原 ANI 声音。
    fn advance_group(
        layers: &mut [WorldAnimation],
        r: &mut CharacterRuntime,
        point: [i32; 3],
    ) -> Result<()> {
        for layer in layers {
            layer.position = point;
            layer.advance(r.resources.now_ms)?;
            if let Some(tag) = layer.animation.take_frame_sound() {
                r.resources.play(tag);
            }
        }
        Ok(())
    }

    /// 5D373B 仅在每组 Appear1 首次结束时重播 Mark，达到该类上限的最后一组再启动 Full。
    fn update(
        &mut self,
        r: &mut CharacterRuntime,
        point: [i32; 3],
        appear: &[EffectClip; 3],
        normal: &[EffectClip; 3],
        full: &[EffectClip; 3],
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.timer.isOnEvent(now) {
            self.appearing.push(Appearance {
                layers: self.group(appear, now, point)?,
                triggered: false,
            });
        }
        let mut refresh = false;
        let mut complete = false;
        for (index, group) in self.appearing.iter_mut().enumerate() {
            Self::advance_group(&mut group.layers, r, point)?;
            if !group.triggered && IsEnd(&group.layers[0].animation) {
                group.triggered = true;
                refresh = true;
                complete |= index + 1 == usize::from(self.limit);
            }
        }
        if refresh {
            self.normal = self.group(normal, now, point)?;
        }
        if complete {
            self.full = self.group(full, now, point)?;
            // 5D389D 先画普通层再画满锁定层。对相同纵深，插到上一组末尾。
            crate::global::animation::AddObjectTarget(&mut self.full[0], Some(GraphicReference {
                object: GraphicObject::Animation(self.normal[2].registration),
                before: false,
            }));
        }
        Self::advance_group(&mut self.normal, r, point)?;
        Self::advance_group(&mut self.full, r, point)
    }

    /// 5D3607 跳过已结束的出现层，5D389D 及 5D38F1 的两组则一直保留末帧。
    fn layers(&self) -> impl Iterator<Item = &WorldAnimation> {
        self.appearing
            .iter()
            .flat_map(|a| &a.layers)
            .filter(|a| !IsEnd(&a.animation))
            .chain(&self.normal)
            .chain(&self.full)
    }
}

impl PlayerCharacter {
    /// 4F8E50 的可靠外层复用 SkillEffectPacket，单人同样清出本帧已在本地挂接的通知。
    pub(crate) fn take_g0_marks(&mut self) -> Vec<Notice> {
        self.gunner_actions.at_mechanic
            .as_mut()
            .map(|m| std::mem::take(&mut m.marks.outgoing))
            .unwrap_or_default()
    }

    /// 708CAE…708D79 只按收到的身份查找活动对象，旁观席没有准星搜索和伤害入口。
    pub fn receive_g0_mark(&mut self, packet: Notice) -> bool {
        self.gunner_actions.at_mechanic.as_mut().is_some_and(|m| {
            m.marks.receive(&self.runtime, &self.objects, packet)
        })
    }

    /// 5D3520 把标记交给当前地图的目标前景绘制批次，随角色注销，不另占攻击物件号。
    pub fn g0_mark_layers(&self) -> impl Iterator<Item = &WorldAnimation> {
        self.gunner_actions.at_mechanic
            .iter()
            .flat_map(|m| &m.marks.active)
            .flat_map(CNG0LockOnMark::layers)
    }

    /// 5D34A0 只在 Mark3 播放时使用其当前插值透明度，颜色投影由通用 AD7F30 绘制器完成。
    pub fn g0_mark_flashes(&self) -> impl Iterator<Item = (Identity, &WorldAnimation)> {
        self.gunner_actions.at_mechanic
            .iter()
            .flat_map(|m| &m.marks.active)
            .filter_map(|mark| {
                mark.normal
                    .get(2)
                    .filter(|l| !IsEnd(&l.animation))
                    .map(|l| (mark.target, l))
            })
    }
}

#[cfg(test)]
#[path = "marks/marks_test.rs"]
mod tests;
