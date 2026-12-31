//! 865335、863980 的 CNAuraChangeStatusMasterBeastMaster，21 的参数一选择第二个附加动作。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::IsEnd;
use crate::global::object::IsInCategory;
use super::*;
use crate::character::{equipment_effects::AuraActor, native_aura::CNAuraChangeStatusMaster};
use crate::particle_scene::{GraphicSource, ParticleScene};
use dnf_pvf::equipment::ChangeStatus;

const BEAST: State = State::Custom(5);

pub(super) struct Definition {
    chance: i32,
    cooldown: i32,
    pub(super) duration: i32,
    changes: Vec<ChangeStatus>,
    pub(super) contact: Vec<ChangeStatus>,
    pub(super) counter: i32,
    crystal: EffectClip,
    particles: [Arc<GraphicSource>; 4],
}

#[derive(Default)]
pub(super) struct Buff {
    start: i32,
    emitted: bool,
    pub(super) master: Option<(i32, CNAuraChangeStatusMaster)>,
}

impl Definition {
    /// 863B61…863D44 五个百分数的类别顺序固定为 0、3、10、11、30，整数槽十五是时长。
    pub(super) fn load(
        pvf: &Archive,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Self> {
        custom.insert(
            5,
            motion("[etc motion]", 1)?.context("missing BeastAura motion")?,
        );
        let row = mob.field("[int data]")?;
        // 863267…8632A9 给沙凡特单独挂接时，两项速度改取十七和十八。
        let group = |slots: [usize; 5]| {
            [stat::STRENGTH, stat::VITALITY, stat::ATTACK_SPEED, stat::MOVE_SPEED, stat::EXTRA_SPEED_RATE]
                .into_iter()
                .zip(slots)
                .map(|(kind, slot)| {
                    Ok(crate::global::status::CreateChangeStatus(
                        kind,
                        true,
                        row.integer(slot)? as f32,
                    ))
                })
                .collect::<Result<Vec<_>>>()
        };
        let particle = |name: &str| {
            crate::global::particle::CreateParticleCreater(
                pvf,
                &format!("monster/bantu/bmlanimation/beastaura/{name}.ptl"),
            )
        };
        Ok(Self {
            chance: row.integer(7)?,
            cooldown: row.integer(8)?,
            duration: row.integer(15)?,
            changes: group([10, 11, 12, 13, 14])?,
            contact: group([10, 11, 17, 18, 14])?,
            counter: row.integer(21)?,
            crystal: EffectClip::load(pvf, "monster/bantu/bmlanimation/beastaura/crystal.ani")?,
            particles: [
                particle("effect-r")?,
                particle("effect-g")?,
                particle("target-g")?,
                particle("target-r")?,
            ],
        })
    }
}

impl Monster {
    /// 8651DB 的模式四要求目标存在且原状态零；整数槽六为零，仍先消耗召唤分支的一次抽取。
    pub(super) fn roll_beast(&mut self, now: i32, mut draw: impl FnMut() -> u32) -> Result<()> {
        if !matches!(self.state, State::Waiting | State::Moving) {
            return Ok(());
        }
        let a = &self.data.looger.as_ref().unwrap().aura;
        let _ = draw();
        let start = self.bones.as_ref().unwrap().buff.start;
        if ((draw() % 100) as i32) < a.chance && now.wrapping_sub(start) > a.cooldown {
            self.switch(BEAST, now)?;
        }
        Ok(())
    }

    /// 865570 进入参数一时开始冷却和台词，864760 在施放者当前位置挂接 Crystal。
    pub(super) fn enter_beast(&mut self, now: i32) -> Result<()> {
        if self.beast_cast() {
            let buff = &mut self.bones.as_mut().unwrap().buff;
            buff.start = now;
            buff.emitted = false;
            self.request_speech(24, Some(3), false);
            self.native.sounds.push("LOOGER_BUFF_VOICE");
            let p = self.position();
            self.objects.effects.push(
                self.data
                    .looger
                    .as_ref()
                    .unwrap()
                    .aura
                    .crystal
                    .AddDrawOnlyAniFromParent(now, p, [0; 3], self.right)?,
            );
        }
        Ok(())
    }

    /// 86442A 给状态二十一的两种参数都安装霸体。
    pub(in crate::dungeon::battle) fn beast_cast(&self) -> bool {
        self.bones.is_some() && self.state == BEAST
    }

    /// 8643B4 以实际动作时间严格超过 750 毫秒为界，先发两套场景粒子，再启用原范围模块。
    pub(in crate::dungeon::battle) fn advance_beast(
        &mut self,
        party: &PartyFrame<'_>,
        scene: &mut ParticleScene,
        now: i32,
    ) -> Result<()> {
        let pos = self.position();
        let source = self.identity();
        let [x, y, z] = pos;
        let cast = self.beast_cast();
        let def = &self.data.looger.as_ref().unwrap().aura;
        let buff = &mut self.bones.as_mut().unwrap().buff;
        if cast
            && !buff.emitted
            && self.animation.frame_start_ms + self.animation.frame_elapsed_ms() > 750
        {
            buff.emitted = true;
            let sign = if self.right { 1 } else { -1 };
            for (clip, point) in def.particles.iter().zip([
                [x + 80 * sign, y - 4, z + 65],
                [x + 50 * sign, y + 12, z + 65],
            ]) {
                scene.emit_at_position(clip, point, self.right, now);
            }
            self.native.sounds.push("LOOGER_BUFF");
            buff.master = Some((now, CNAuraChangeStatusMaster::new(700, def.changes.clone())));
        }
        if let Some((start, aura)) = &mut buff.master {
            if self.hp <= 0 || self.acknowledged || now.wrapping_sub(*start) >= def.duration {
                buff.master = None;
            } else {
                // E7C6CC+0C→5E4C10 检查 1F8 的类别一，5E5260 给首次入场的受体发送两份粒子。
                let beasts = party
                    .before
                    .iter()
                    .chain(party.after.iter())
                    .filter(|m| {
                        m.active()
                            && IsInCategory(&m.display().categories, 1)
                            && !m.has_source_change(source, &def.changes, now)
                    })
                    .map(|m| AuraActor {
                        identity: m.identity(),
                        position: m.position(),
                        team: m.team(),
                        excluded: m.hp <= 0 || m.acknowledged,
                    });
                aura.advance_selected(now, pos, beasts, |a| {
                    let [x, y, z] = a.position;
                    for g in &def.particles[2..] {
                        scene.emit_at_position(g, [x, y, z + 65], true, now);
                    }
                });
            }
        }
        if cast && party.controller && IsEnd(&self.animation) {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }

    /// 主体退场后不再向装备及技能共用的属性汇总提供变化。
    pub(in crate::dungeon::battle) fn has_beast_aura(&self) -> bool {
        self.bones.as_ref().is_some_and(|b| b.buff.master.is_some())
            && self.hp > 0
            && !self.acknowledged
    }

    /// 5E5260 对同一目标只挂一组数值，离开范围后由公共汇总撤销。
    pub(in crate::dungeon::battle) fn collect_beast_aura(
        &self,
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        if self.has_beast_aura()
            && let Some((_, aura)) = &self.bones.as_ref().unwrap().buff.master
        {
            aura.collect(out);
        }
    }
}
