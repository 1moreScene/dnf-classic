//! 采用独立职业状态、CHR 额外动作和额外攻击资料的地面技能。
use super::gunner::{GunnerState, at_ranger_sonic::AirRaid};
use super::{basic, fighter, player::PlayerEffects, swordman};
use crate::character::{
    action_entry::{ActionEntryRequest, CommonActionState},
    motion_player::AttackSelection,
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::{CharacterState, GravityMode},
};
use crate::skill::SkillModifierChain;
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

pub(super) enum Melee {
    HardAttack,
    SingleKick,
    FastKnee { female: bool },
}
pub(super) struct MeleeMotion {
    kind: Melee,
    motion: usize,
    attack: u32,
    windmill:Option<super::gunner::windmill::Windmill>,
    pub(super) air_raid: Option<AirRaid>,
    triple_clutch:bool,
}
impl Melee {
    /// 794519 和 6F258D 的动作与 ATK 各自按声明索引装载。
    pub fn load(self, archive: &Archive, r: &mut CharacterRuntime) -> Result<MeleeMotion> {
        let (motion, index) = match self {
            Self::HardAttack => (1, 0),
            Self::SingleKick => (42, 12),
            Self::FastKnee { .. } => (14, 3),
        };
        let res = &mut r.resources;
        res.motions.load_extra(archive, motion, res.now_ms)?;
        let attack = res
            .load_attack(archive, AttackSelection::Extra(index))?
            .context("melee attack missing")?;
        let windmill=match self {Self::FastKnee {female}=>Some(super::gunner::windmill::Windmill::load(archive,r,female)?),_=>None};
        Ok(MeleeMotion {
            motion,
            attack,
            air_raid: match self {
                Self::FastKnee { female } => Some(AirRaid::load(archive, r, female)?),
                _ => None,
            },
            windmill,
            kind: self,
            triple_clutch:false,
        })
    }
}
impl MeleeMotion {
    /// 回旋取消窗口的生产来自普通攻击回调，适用于本机角色与 APC 的共同命中消费者。
    pub fn hit(&mut self,r:&mut CharacterRuntime,modifier:&mut SkillModifierChain,stuck:bool)->Result<()> {
        if self.air_raid.is_some() {AirRaid::contact(r,stuck)?;}
        if let Some(w)=&mut self.windmill {w.hit_window(r,modifier)?;}
        Ok(())
    }
    /// 恢复子阶段只有接收状态成功后才登记时间，失败报文不改允许窗口。
    pub fn state_entered(&mut self,r:&CharacterRuntime,modifier:&mut SkillModifierChain) {
        if let Some(w)=&mut self.windmill {w.enter_window(r,modifier);}
    }
    /// 公共检查器本帧取样之前更新，避免迟一帧启用后错过按下沿。
    pub fn frame_commands(&mut self,r:&mut CharacterRuntime)->Result<()> {
        if let Some(w)=&mut self.windmill {w.update_windows(r)?;}
        if r.controlling && self.triple_clutch && r.action.state==self.state()
            && let Some(skill)=r.skills.skills.get_mut(&super::gunner::LIFT_SHOT) {
            skill.set_enabled_for_state(true,&mut r.checker)?;
        }
        Ok(())
    }

    /// 一个职业缓存多项普通近战，按所属枚举选择，不将同号状态套给其他职业。
    pub fn handles(&self,state:CharacterState)->bool {
        state == self.state() || self.windmill.is_some()
            && matches!(state.job::<GunnerState>(), Some(GunnerState::Windmill | GunnerState::AirRaid))
    }

    /// 普通单段按主体结束；Windmill 的重复、收尾和历史重置由其原派生更新执行。
    pub fn advance(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        if let Some(w)=&mut self.windmill {w.advance(r,effects)?;}
        Ok(())
    }

    /// +104 的层号与图像路径分开保存，Windmill 的两层灰尘在主体之前绘制。
    pub fn layer(&self,index:usize)->i32 {
        if self.windmill.is_some() {match index {1=>-1,2=>-2,3=>2,_=>1}} else {1}
    }
    /// 分别按职业解释状态，避免把其他职业的同号状态当成鬼斩。
    pub fn state(&self) -> CharacterState {
        match self.kind {
            Melee::HardAttack => {
                CharacterState::for_job(swordman::state::SwordmanState::HardAttack)
            }
            Melee::SingleKick => CharacterState::for_job(fighter::FighterState::SingleKick),
            Melee::FastKnee { .. } => CharacterState::for_job(super::gunner::GunnerState::FastKnee),
        }
    }
    /// 原 +104 挂接的动画按原顺序缓存，切换时不影响其他技能。
    pub fn paths(&self) -> &'static [&'static str] {
        match self.kind {
            Melee::HardAttack => &[
                "character/swordman/effect/animation/hardattack1.ani",
                "character/swordman/effect/animation/hardattack2.ani",
            ],
            Melee::SingleKick => &["character/fighter/effect/animation/singlekick.ani"],
            Melee::FastKnee { female:false } => &["character/gunner/effect/animation/fastknee.ani",
                "character/gunner/effect/animation/windmilldust1.ani","character/gunner/effect/animation/windmilldust2.ani",
                "character/gunner/effect/animation/windmilldodge.ani",
                "character/gunner/effect/animation/airraid.ani"],
            Melee::FastKnee { female:true } => &["character/gunner/effect/animation/atfastknee.ani",
                "character/gunner/effect/animation/windmilldust1.ani","character/gunner/effect/animation/windmilldust2.ani",
                "character/gunner/effect/animation/windmilldodgeat.ani",
                "character/gunner/effect/animation/atairraid.ani"],
        }
    }
    /// 仅接收初始角色可达的无蓄力鬼斩及前踢，参数在切换主体前检查。
    pub fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        quality:usize,
    ) -> Result<()> {
        if request.state.job::<super::gunner::GunnerState>()==Some(super::gunner::GunnerState::Windmill)
            && let Some(w)=&mut self.windmill {
            return w.enter(r,request,modifier,effects);
        }
        let after_windmill=self.windmill.is_some() && r.action.state.job::<super::gunner::GunnerState>()==Some(super::gunner::GunnerState::Windmill);
        self.triple_clutch=after_windmill;
        if matches!(self.kind,Melee::FastKnee{..}) && after_windmill && quality>0 {
            use crate::character::action_effects::{FrameAfterimages,FrameAfterimageParameters};
            // 70E709/70E738 两档共用 240/40/100 与橙色端点，最高档的复合层由现有绘制器选取。
            let mut frames=FrameAfterimages::new(FrameAfterimageParameters {duration:240,interval:40,rgb_ms:100,
                colors:[[200,80,20,255],[200,80,20,0]]});
            frames.capture(r,effects.snapshot_layers())?;
            effects.frame_afterimages=Some(frames);
        }
        let (id, args, damage_column) = match self.kind {
            Melee::HardAttack => (swordman::HARD_ATTACK, &[0, 0][..], 0),
            Melee::SingleKick => (fighter::SINGLE_KICK, &[][..], 2),
            Melee::FastKnee { .. } => (super::gunner::FAST_KNEE, &[][..], 6),
        };
        ensure!(
            request.arguments == args,
            "unsupported melee state arguments"
        );
        basic::begin_motion(r, self.motion, self.attack)?;
        let skill = r.skills.skills.get(&id).context("melee skill missing")?;
        let percent = skill.attack_percent(damage_column, Some(modifier));
        let fixed = skill.fixed_damage(if matches!(self.kind,Melee::FastKnee{..}) {0} else {damage_column+1}, Some(modifier));
        let info = &mut r.resources.motions.attack;
        basic::set_skill_damage(info, percent, fixed)?;
        if matches!(self.kind,Melee::FastKnee{..}) && after_windmill
            && let Some(triple)=r.skills.skills.get(&32).filter(|s|s.level>0) {
            let additional=triple.level_data(0,triple.level,Some(modifier));
            basic::multiply_skill_damage(info,additional);
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let stopped = MovementDirection::Stopped;
        let (scale, offset) = match self.kind {
            Melee::HardAttack => {
                // 794542..79459A，水平固定倍率，主体按攻速；静态列零只缩放两层刀光。
                let scale = skill.static_data(0, Some(modifier)) as f32 * 0.01;
                r.resources.play("R_SM_GUE");
                r.resources.weapon_attack(0, 2);
                r.movement.set_rates(
                    [0, 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::directions(r, [stopped; 2])?;
                (scale, [40, 0])
            }
            Melee::SingleKick => {
                // 6F261A..6F26F4，非控制端从位置同步取得速度，不能使用本机方向键。
                info.push_aside = skill.level_data(0, skill.level, Some(modifier));
                info.lift_up = skill.level_data(1, skill.level, Some(modifier));
                let facing = r.resources.facing;
                let input = r.resources.input_directions[0];
                if r.controlling && (input == stopped || input == facing) {
                    let column = if input == stopped { 0 } else { 2 };
                    let speed = skill.static_data(column, Some(modifier));
                    let acceleration = skill.static_data(column + 1, Some(modifier));
                    basic::decelerate(r, 0, speed, acceleration)?;
                }
                r.movement.set_rates(
                    [2; 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::directions(r, [facing, stopped])?;
                r.physics.set_velocity(2, 0.)?;
                r.action.set_gravity(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                r.resources.play("FT_HAMMER_KICK");
                (1., [0; 2])
            }
            Melee::FastKnee { .. } => {
                // 70E983…70EA35 分别写概率、状态等级、时长及 hit info 的缩放，不改 STUCK。
                let values=std::array::from_fn::<_,6,_>(|column|skill.level_data(column as i32,skill.level,Some(modifier)));
                let info=&mut r.resources.motions.attack;
                info.active_status[0].probability=values[2] as f32 * 0.1_f32;
                info.active_status[0].level=values[3];
                info.active_status[0].duration=values[4];
                info.hit_scale=values[5] as f32 * 0.01_f32;
                let rate=values[1] as f32 * 0.01_f32 + 1.;
                r.movement.set_rates([3;2],[1000;2],[rate;2],&mut r.physics,&mut r.resources)?;
                basic::directions(r,[stopped;2])?;
                r.resources.play("MACH_SWING");
                (1.,[0;2])
            }
        };
        basic::finish_motion(r, request)?;
        effects.attach_melee_range(r,scale,offset,0..if self.windmill.is_some(){1}else{self.paths().len()})
    }
}
