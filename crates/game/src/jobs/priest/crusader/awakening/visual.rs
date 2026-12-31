//! 5B5917、5B5B70 按 CNChangeStatus 视觉编号 37h、38h 装配受体附层，5DBDA0 属于来源。
use crate::global::animation::{AnimationProc, IsEnd, Rewind};
use super::*;
use crate::jobs::{common::Visual, player::PlayerCharacter};

pub(crate) struct Templates {
    aura: EffectClip,
    faith: [EffectClip; 2],
    apocalypse: [EffectClip; 3],
}
impl Templates {
    /// 预载一次模板。受体没有任何天启者技能时也能共享创建者的资源。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let load = |path| EffectClip::load(a, path);
        Ok(Self {
            aura: load("character/priest/effect/animation/auraoffaith/aura.ani")?,
            faith: [
                load("character/priest/effect/animation/auraoffaith/buff1.ani")?,
                load("character/priest/effect/animation/auraoffaith/buff2.ani")?,
            ],
            apocalypse: [
                load("passiveobject/character/priest/animation/apocalypse/buff1.ani")?,
                load("passiveobject/character/priest/animation/apocalypse/buff2.ani")?,
                load("passiveobject/character/priest/animation/apocalypse/buff3.ani")?,
            ],
        })
    }
}
#[derive(Default)]
struct Group {
    source: Option<AuraSource>,
    since: i32,
    rows: Vec<Visual>,
}
impl Group {
    /// 同一来源保持时钟。进入、接管和离开只影响本组。
    fn select(&mut self, source: Option<AuraSource>, now: i32) {
        if self.source != source {
            self.source = source;
            self.since = now;
            self.rows.clear();
        }
    }

    /// 5B2728 与 5B291F 取受体当前高度的一半，5DBDA0 的持有者光圈不作高度偏移。
    fn advance(
        &mut self,
        templates: &[EffectClip],
        r: &CharacterRuntime,
        now: i32,
        aura: bool,
    ) -> Result<()> {
        if self.source.is_none() {
            return Ok(());
        }
        if self.rows.is_empty() {
            for (i, clip) in templates
                .iter()
                .chain(templates.get(2).into_iter().cycle().take(2))
                .enumerate()
            {
                let mut v = Visual {
                    projected_height: 0.,
                    alpha: None,
                    path: clip.path,
                    animation: clip.start(self.since)?,
                    icon: None,
                    offset: [0; 3],
                };
                if i >= 2 {
                    spark(&mut v, r, self.since)?;
                }
                self.rows.push(v);
            }
        }
        for (i, v) in self.rows.iter_mut().enumerate() {
            AnimationProc(&mut v.animation, now)?;
            if i >= 2 {
                if IsEnd(&v.animation) {
                    spark(v, r, now)?;
                }
            } else if !aura {
                v.offset[2] = r.height / 2;
            }
        }
        Ok(())
    }
}

/// 5B5A85…5B5B65 和 5B27A1…5B288D。三颗亮点的横向跨度、纵深取受体高度，重启时独立改首帧延迟。
fn spark(v: &mut Visual, r: &CharacterRuntime, now: i32) -> Result<()> {
    let half = (r.height / 2).max(1);
    let mut clock = r.damage.clock;
    let mut random = |bound| {
        crate::random::next_time_random(None, &mut r.damage.random.borrow_mut(), &mut clock) as i32
            % bound
    };
    v.offset = [random(half) - half / 2, 0, random(r.height.max(1))];
    v.animation.setFrameDelay(0, random(1000))?;
    Rewind(&mut v.animation, now)?;
    AnimationProc(&mut v.animation, now)
}

#[derive(Default)]
pub(crate) struct Recipient {
    templates: Option<Arc<Templates>>,
    aura: Group,
    faith: Group,
    apocalypse: Group,
}
impl PlayerCharacter {
    /// 5DCA11 自己获得信念属性时选择零号视觉，只保留持有者的光圈。队友另用 38h。
    pub(crate) fn sync_awakening_auras(
        &mut self,
        scene: &AuraChanges,
        now: i32,
        templates: Option<&Arc<Templates>>,
    ) {
        let Some(id) = self
            .runtime
            .network_identity
            .filter(|_| !self.runtime.hp.dead)
        else {
            self.awakening_recipient = None;
            return;
        };
        let aura = self
            .priest_actions.crusader_awakening
            .as_ref()
            .and_then(|a| a.faith.as_ref())
            .map(|_| AuraSource {
                actor: id,
                object: None,
            });
        let faith = scene
            .installed_source(id, FAITH_GROUP)
            .filter(|s| s.actor != id);
        let apocalypse = scene.installed_source(id, 0x49);
        if [aura, faith, apocalypse].iter().all(Option::is_none) || templates.is_none() {
            self.awakening_recipient = None;
            return;
        }
        let v = self
            .awakening_recipient
            .get_or_insert_with(Default::default);
        if v.templates.is_none() {
            v.templates = templates.cloned();
        }
        v.aura.select(aura, now);
        v.faith.select(faith, now);
        v.apocalypse.select(apocalypse, now);
    }

    /// 使用受体自身的更新入口推进，通过统一 Result 传播倒退和资源错误。
    pub(crate) fn advance_awakening_auras(&mut self, now: i32) -> Result<()> {
        if self.runtime.hp.dead {
            self.awakening_recipient = None;
        }
        let Some(v) = &mut self.awakening_recipient else {
            return Ok(());
        };
        let Some(t) = &v.templates else { return Ok(()) };
        v.aura
            .advance(std::slice::from_ref(&t.aura), &self.runtime, now, true)?;
        v.faith.advance(&t.faith, &self.runtime, now, false)?;
        v.apocalypse
            .advance(&t.apocalypse, &self.runtime, now, false)
    }

    /// 5B2714…5B296A 前景使用 Buff1、亮点和来源光圈，背景使用 Buff2，所有 AD9230 的镜像参数为零。
    pub fn awakening_visuals(&self, behind: bool) -> impl Iterator<Item = &Visual> {
        self.awakening_recipient.iter().flat_map(move |v| {
            [&v.aura, &v.faith, &v.apocalypse]
                .into_iter()
                .flat_map(move |group| {
                    group.rows.iter().enumerate().filter_map(move |(i, v)| {
                        ((i == 1) == behind && !IsEnd(&v.animation)).then_some(v)
                    })
                })
        })
    }
}
