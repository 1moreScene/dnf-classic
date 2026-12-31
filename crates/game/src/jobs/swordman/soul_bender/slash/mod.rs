//! 鬼影闪。物件负责第一次判交，收招时从同一批命中目标发出本体攻击。
use crate::jobs::constants::swordman as skill_id;
use crate::global::motion::FindLastMovablePos;
use crate::global::object::{GetDirection, GetState, GetXPos, GetZPos, IsMyControlObject};
use super::*;
use crate::character::action_effects::MonoLayer;
use crate::collision::CollisionBox;
use dnf_pvf::town::Layer;

#[derive(Default)]
pub(super) struct Slash {
    dust: Option<EffectClip>,
    pub(super) distance: i32,
    landing: Option<([i32; 3], i32, i32)>,
    skull: Option<EffectClip>,
    slash: Vec<EffectClip>,
    deadlines: [i32; 3],
    cut: bool,
    no_targets: bool,
}

impl Techniques {
    /// 796B29 的地图与阻挡物由当前帧提供。只在动作切换边界求一次可达位置。
    pub(crate) fn prepare_slash_move(
        &mut self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
        map: Option<&CNRDMap>,
        modifier: &mut SkillModifierChain,
    ) {
        let Some(map) = map else {
            return;
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let distance = v.fixed(skill_id::GHOST_STEP_SLASH, 0);
        let target = Slash::target(r, distance);
        let bodies = w
            .instances
            .iter()
            .filter_map(crate::world::PassiveObjectCollision::from_instance)
            .collect::<Vec<_>>();
        self.ghost.slash.landing = Some((
            r.position(),
            target,
            FindLastMovablePos(r, 0, target, Some(map), &bodies),
        ));
    }

    /// 7969D6..796B4B 先创建 20026，随后原地放尘土并瞬移。796C48 在进入收招的同一帧创建骷髅。
    pub(crate) fn commit_slash_stage(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let slash = &mut self.ghost.slash;
        match self.ghost.phase {
            GHOST_RELEASE => {
                let now = r.resources.now_ms;
                let right = GetDirection(&r.resources) == Direction::Right;
                let origin = r.position();
                w.effects.push(
                    slash
                        .dust
                        .as_ref()
                        .context("missing slash dust")?
                        .CreateDrawOnlyObject(now, origin, right)?,
                );
                let x = Slash::target(r, slash.distance);
                let destination = slash
                    .landing
                    .take()
                    .filter(|&(from, to, _)| from == origin && to == x)
                    .map_or(x, |(_, _, actual)| actual);
                r.physics.axes[0].position = destination as f32;
            }
            GHOST_CUT => slash.advance(r, fx, w)?,
            _ => {}
        }
        Ok(())
    }
}

/// 78709D 的集合在角色收到 13h 时才写入，能否拘束和能否被斩击分别检查。
impl CharacterRuntime {
    /// 7870CE 先去重加入目标集合，再由 +310 决定是否可拘束。
    pub(crate) fn record_ghost_slash(
        &mut self,
        target: [u16; 2],
        point: [i32; 3],
        height: i32,
        can_grab: bool,
    ) {
        if GetState(&self.action).job::<State>() == Some(State::GhostStepSlash)
            && self.common_skills.delayed_hits.collecting
        {
            self.common_skills
                .delayed_hits
                .targets
                .entry(target)
                .or_insert((point, height, can_grab));
        }
    }

    /// 788B08 通过施法者控制权检查后以当前脚底加目标高度的一半作为直接接触点。
    pub fn ghost_slash_contact(
        &self,
        id: [u16; 2],
        p: [i32; 3],
        height: i32,
    ) -> Option<CollisionBox> {
        let hits = &self.common_skills.delayed_hits;
        (IsMyControlObject(self) && hits.striking && hits.targets.contains_key(&id))
            .then(|| {
                let (x,z)=hits.direct_offset.map_or((p[0],p[2]+height/2),|[dx,dz]|(p[0]+dx,GetZPos(self)+dz));
                crate::global::attack::GetBoundRect(x,p[1],z)
            })
    }
}

impl Slash {
    /// 796AC8 按当前朝向读取静态列 0，计算尚未检查地图的目标坐标。
    fn target(r: &CharacterRuntime, distance: i32) -> i32 {
        GetXPos(r)
            + if GetDirection(&r.resources) == Direction::Right {
                distance
            } else {
                -distance
            }
    }

    /// 782990 释放旧目标后清空上次施放的换段标记，不卸载动画。
    pub(super) fn clear(&mut self) {
        self.landing = None;
        self.no_targets = false;
        self.cut = false;
    }

    /// 796922..7969A1 以起手位置决定该观察者是否创建屏幕效果。
    pub(super) fn begin(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        self.clear();
        r.common_skills.delayed_hits = Default::default();
        // 5C4A3D..5C4A53 令 +84 为 2、3 时的附加对象保持有效，退出后按原时钟结束。
        r.common_skills.held_effect = Some(skill_id::GHOST_STEP);
        fx.mono_layer = Some(MonoLayer::new(r.position(), Layer::Bottom, 0, 128));
    }

    /// 793549 未斩击时换为 200 毫秒黑色淡出，已切至第三段的白色层独立收尾。
    pub(super) fn exit(&mut self, fx: &mut PlayerEffects, now: i32) {
        if !self.cut
            && let Some(layer) = &mut fx.mono_layer
        {
            layer.fade(now, 200, Layer::Bottom, 0, 128, true);
        }
        self.clear();
    }

    /// 796CB4、796DAE、796DC3 以骷髅第三帧起点和两个 SD 时长决定攻击、解除和站立时刻。
    pub(super) fn load(&mut self, a: &Archive) -> Result<()> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
        self.dust = Some(EffectClip::load(
            a,
            "character/swordman/effect/animation/ghoststepslash/dust.ani",
        )?);
        let skull = EffectClip::load(
            a,
            "character/swordman/effect/animation/ghoststepslash/skull.ani",
        )?;
        let cut = skull.frame_time(3);
        let release = cut + sd.int("gss release delay")?;
        self.deadlines = [cut, release, release + sd.int("gss after delay")?];
        self.skull = Some(skull);
        for name in [
            "character/swordman/effect/animation/ghoststepslash/slash1.ani",
            "character/swordman/effect/animation/ghoststepslash/slash2.ani",
        ] {
            self.slash.push(EffectClip::load(a, name)?);
        }
        Ok(())
    }

    /// 796C48 延续移动动作的末帧，收招阶段使用新的状态时钟。
    pub(super) fn start(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        request: &StateRequest,
    ) -> Result<()> {
        let mut e = ActionEntryRequest::from(request);
        e.reset_body_motion = false;
        basic::finish_motion(r, e)?;
        let hits = &mut r.common_skills.delayed_hits;
        hits.collecting = false;
        self.cut = false;
        self.no_targets = hits.targets.is_empty();
        if let Some(layer) = &mut fx.mono_layer {
            let duration = if self.no_targets {
                -1
            } else {
                self.deadlines[0]
            };
            layer.fade(r.resources.now_ms, duration, Layer::Bottom, 0, 128, false);
        }
        Ok(())
    }

    /// 786E4D → 782870 移除已离场的登记项。场景快照是当前目标存续、位置和高度的来源。
    pub(super) fn refresh_targets(&self, r: &mut CharacterRuntime, w: &ObjectWorld) {
        let targets = &mut r.common_skills.delayed_hits.targets;
        if targets.is_empty() {
            return;
        }
        targets.retain(|&id, (pos, height, _)| {
            let Some(c) = w
                .action_scene()
                .iter()
                .find(|c| c.network == Some(id) && c.alive)
            else {
                return false;
            };
            *pos = c.position;
            if let Some(h) = w.target_body_height(c.key) {
                *height = h;
            }
            true
        });
    }

    /// 788AB9 按当前目标的坐标与高度绘制。51F090 的独立动画不复制命中。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.refresh_targets(r, w);
        let age = ChargeTime::elapsed(&r.resources);
        let now = r.resources.now_ms;
        let hits = &mut r.common_skills.delayed_hits;
        let right = GetDirection(&r.resources) == Direction::Right;
        for (pos, height, _) in hits.targets.values() {
            let mut place = |clip: &EffectClip, z: i32, scale: f32| -> Result<()> {
                let mut e = clip.CreatePooledObject(now, [pos[0], pos[1], pos[2] + z], right)?;
                e.independent = true;
                e.scale = scale;
                w.effects.push(e);
                Ok(())
            };
            if !hits.started {
                place(self.skull.as_ref().context("missing skull")?, *height, 1.)?;
            }
            if !self.cut && age >= self.deadlines[0] {
                let scale = crate::random::interpolate_range(1., 4., *height - 60, 180) as f32;
                for clip in &self.slash {
                    place(clip, *height / 2, scale)?;
                }
            }
        }
        hits.started = true;
        hits.striking = !self.no_targets && !self.cut && age >= self.deadlines[0];
        if hits.striking
            && let Some(layer) = &mut fx.mono_layer
        {
            layer.fade(now, 300, Layer::Close, 1, 255, true);
        }
        self.cut |= hits.striking;
        if age >= self.deadline(1) && !hits.striking {
            hits.targets.clear();
        }
        Ok(())
    }

    /// 796C5F 未登记目标时 +3480 保留 -1，后两个时刻在此基础上加 SD 的延时。
    fn deadline(&self, i: usize) -> i32 {
        self.deadlines[i]
            - if self.no_targets {
                self.deadlines[0] + 1
            } else {
                0
            }
    }

    /// 78E5ED 只在动作的最后一段按 SD 读出的收招时刻恢复站立。
    pub(super) fn finished(&self, res: &CharacterResources) -> bool {
        ChargeTime::elapsed(res) >= self.deadline(2)
    }
}
