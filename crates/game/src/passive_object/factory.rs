//! 618E2A 的跳转表在实例化时选择派生类，不能按文件名或是否有字符串表推测。
use crate::jobs::constants::{fighter as fighter_id, job, mage as mage_id};
use crate::global::animation::{
    CreateAnimation, GetAnimationFrameIndex, GetCurrentTime, GetFrameStartTime, IsEnd, ProcAnimation,
    SetfRotateAngle,
};
use crate::global::attack::{
    SetCurrentAttackBonusRate, SetCurrentAttackDirection, SetCurrentAttackPower,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetState, GetZPos};
use crate::global::skill::GetIntData;
use crate::global::status::ReleaseActiveStatus;

// OBJ 表使用 DWORD，协议模板使用 WORD。在工厂入口扩宽，不截掉未知模板的高位。
use dnf_protocol::peer::SpitfireObject;
const SPIRAL_NEN: u32 = nen_guard::SPIRAL_NEN as u32;
const NEN_GUARD: u32 = nen_guard::NEN_GUARD as u32;
const ROSE_MANAGER: u32 = spitfire_squad_rose::ROSE_MANAGER as u32;
const ROSE_FIRST: u32 = spitfire_squad_rose::ROSE_FIRST as u32;
const ROSE_LAST: u32 = spitfire_squad_rose::ROSE_LAST as u32;
const SPEAR_OF_VICTORY: u32 = crate::jobs::player::SPEAR_OF_VICTORY as u32;
const GAEBOLG_PUNCH: u32 = dnf_protocol::peer::GAEBOLG_PUNCH as u32;
const DOUBLE_GUNHAWK: u32 = PassiveObject::DOUBLE_GUNHAWK as u32;
const G0_BODY: u32 = dnf_protocol::peer::G0_BODY as u32;
pub(super) const G0_MISSILE: u32 = dnf_protocol::peer::G0_MISSILE as u32;
pub(super) const G0_LASER: u32 = dnf_protocol::peer::G0_LASER as u32;
const FLASH_MINE: u32 = SpitfireObject::FlashMine as u32;
const FLASH_EXPLOSION: u32 = SpitfireObject::FlashExplosion as u32;
const C4_REMOTE: u32 = SpitfireObject::C4Remote as u32;
const NIEL_SCOPE: u32 = SpitfireObject::NielScope as u32;
const NIEL_HIT: u32 = SpitfireObject::NielHit as u32;
use super::*;
use crate::character::active_status::ActiveStatus;
use warning::Falling;

type IceWaveParticles = Box<[Arc<crate::particle_scene::GraphicSource>; 3]>;

/// 44ED96…44EE10 在 108C430、108C434、108C438 登记全局发射器，鬼剑士与精灵献祭共用。
fn ice_wave_particles(pvf: &Archive) -> Result<IceWaveParticles> {
    let particle = |suffix: &str| crate::global::particle::CreateParticleCreater(
        pvf, &format!("passiveobject/character/swordman/particle/icewaveparticle{suffix}.ptl"));
    Ok(Box::new([particle("smoke")?, particle("")?, particle("star")?]))
}

impl PassiveObject {
    /// 6C1C10、6C1C60 在 4AAE90 前检查已由 4A8980/AD8290 推进的主体帧。
    pub(super) fn before_class_update(&mut self) -> Result<()> {
        if self.dead || !self.class_updates { return Ok(()); }
        // 6C9310 在原 4AAE90 前检查结束位，6C9290 的落地命中音不等待接收 17。
        match self.definition.class {
            // 6CAD90 在 4AAE90 前先查主体结束位。循环飞蛾仍按 PTL 终点回收。
            Class::CNMyojinFake if self.animation.as_ref().is_some_and(|a| IsEnd(a)) => {
                return self.finish_projectile();
            }
            // 6CE820 在公共更新前检查自身时钟。观察席关掉两框，等 17h 注销身份。
            Class::CNFallingStoneSpark(_, duration)
                if self.last.wrapping_sub(self.motion.spawn.at) >= duration =>
            {
                self.setEnableAttackBox(false);
                self.setEnableDamageBox(false);
                return self.finish_projectile();
            }
            // 6617AA…6617CB 队员单独观察离场 ANI 的结束位。管理者可能已按 SD 期限先行注销。
            Class::CNBlackRose(_) if self.received_state == Some(spitfire_squad_rose::ROSE_EXIT)
                && self.animation.as_ref().is_some_and(|a| IsEnd(a)) => return self.destroy_with_request(false),
            Class::CNBoneOnLand if self.animation.as_ref().is_some_and(|a| IsEnd(a))
                && self.native_controls() => return self.destroy(),
            Class::CNFallingBone(_) if GetZPos(self) <= 0 && !self.class_emitted => {
                self.class_emitted = true;
                self.class_sound("BONE_HIT_01");
            }
            _ => {}
        }
        if self.additional.tempester.is_some(){self.update_air_missile(self.last)?;}
        if self.mechanic_air.is_some() {
            let now=self.last;
            let mut random=self.random;
            self.update_air_field(now,&mut || crate::random::next_time_random(None,&mut random,&mut ||now as u32))?;
            self.random=random;
        }
        if matches!(self.definition.class,Class::CNThrowWeapon) {
            self.advance_priest_throw()?;
            if self.dead {return Ok(());}
        }
        if matches!(self.definition.class, Class::CNGraspHandOfAnger) {
            self.advance_grasp()?;
        }
        self.before_generator()?;
        self.advance_fireball()?;
        self.prepare_sunken();
        self.advance_overgrowth(self.last)?;
        self.advance_temporary()?;
        if self.dead {
            return Ok(());
        }
        let frame = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a));
        if self.definition.index == 814 {
            self.update_water_drop()?;
        } else if self.definition.map_native.is_some() && let Some(frame) = frame {
            self.update_digestive(frame);
        }
        let controls = !self.remote || self.peer_id.is_none();
        if matches!(self.definition.class, Class::CNAuxoRoot) {
            // 60FEC0 不调用 4AAE90：0、1 帧只播一次，超过 1 后走 +64 → 609D20，不发送 17。
            if !self.class_emitted && frame.is_some_and(|f| f < 2) {
                self.class_sound("AUXO_ROOT_ATK");
                self.class_emitted = true;
            }
            if frame.is_some_and(|f| f > 1) { self.deactivate(); }
        }
        if matches!(self.definition.class, Class::CNDarkSteelShockWave)
            && controls && frame.is_some_and(|f| f > 3)
            || matches!(self.definition.class, Class::CNDarkSteelLightning(_))
                && frame.is_some_and(|f| f > 5)
        {
            self.destroy()?;
        }
        Ok(())
    }

    /// 647370 按主体动作总长平分攻击间隔，创建时第一次攻击无需重置。
    pub(crate) fn install_lava(&mut self,count:u8,now:i32)->Result<()> {
        ensure!(count>0,"invalid lava count");
        let interval=self.animation.as_ref().context("missing lava animation")?.clip.duration_ms()/i32::from(count);
        self.hit_reset=Some((now.wrapping_add(interval),interval,count-1));
        Ok(())
    }

    /// 63CE40、63D2D0 从两个帧起点间的持续时间平分命中窗口。
    pub(crate) fn install_blood_blast(&mut self,skill:&crate::skill::CNRDSkill,modifier:&mut crate::skill::SkillModifierChain)->Result<()> {
        let (first,last,column)=match self.definition.index {
            20009=>{self.class_sound("BLOOD_CIRCLE_CREATE");(10,13,1)},
            20010=>(1,4,2),
            20031=>return Ok(()),
            _=>anyhow::bail!("invalid blood blast object"),
        };
        self.attack
            .as_mut()
            .context("missing blast attack")?
            .lift_up = GetIntData(skill, column, Some(modifier));
        let count = GetIntData(skill, 0, Some(modifier));
        if count > 1 {
            let a = self.animation.as_ref().context("missing blast motion")?;
            let start = GetFrameStartTime(a, first);
            let interval = (GetFrameStartTime(a, last) - start) / count;
            ensure!(interval > 0, "invalid blast interval");
            self.hit_reset = Some((
                self.motion.spawn.at.wrapping_add(start + interval),
                interval,
                (count - 1).try_into()?,
            ));
        }
        Ok(())
    }

    /// 643EF0 每次重置两份历史。首次取 +88C 更新攻击，+87C 留到物件自己更新时才开始计时。
    pub(crate) fn hundred_hit(&mut self, damage:i32) -> Result<()> {
        ensure!(matches!(self.definition.class,Class::HundredSword(_)) && !self.class_emitted,"inactive sword field");
        self.with_collision_history_mut(|h| h.reset_for_attack());
        self.setEnableAttackBox(true);
        self.last_class_reset = -1;
        if !self.field_fired {
            SetCurrentAttackPower(self.attack.as_mut().context("missing hundred sword attack")?, damage as f32);
            self.field_fired = true;
        }
        Ok(())
    }

    /// 643DF1 主体与附层同时换成消失动作，在主体播放结束后才回收。
    pub(crate) fn hundred_end(&mut self, now:i32) -> Result<()> {
        let Class::HundredSword(clips) = &self.definition.class else { anyhow::bail!("not a sword field") };
        if !self.class_emitted {
            // 两段消失动画的首帧分别接续原层的末帧，沿用各层的实例设置。
            // 643E15、643E3C 证实换动作，未见此处再次调用 4BA080，继承行为待实机复核。
            let body_flip = self.animation.as_ref().and_then(|clock| clock.flip_type);
            let mut layer = clips[2].start(now, 0.)?;
            if let Some(flip) = self.attached.iter().find(|entry| entry.path == clips[0].path)
                .and_then(|entry| entry.clock.flip_type)
            {
                layer.clock.set_flip_type(flip);
            }
            self.install_motion(clips[1].path.clone(), Some(clips[1].clip.clone()), now)?;
            if let Some(flip) = body_flip {
                self.animation.as_mut().context("missing sword field fade")?.set_flip_type(flip);
            }
            self.attached.push(layer);
            self.attack_enabled=false;
            self.class_emitted=true;
        }
        Ok(())
    }

    /// 6417A0 读两个独立的网络编号，直击仍由公共命中表去重。
    pub(crate) fn install_blast_target(&mut self, [a,b,c,d]: [u8; 4]) {
        self.blast_target = Some([u16::from_le_bytes([a,b]), u16::from_le_bytes([c,d])]);
    }

    /// 641720、641740 只在指定目标受击时临时将 +320 的倒地反应改成零。
    pub(crate) fn blast_target(&self, id: Identity) -> bool {
        self.blast_target == Some(id)
    }

    /// 641B90、641D60 在新建对象时安装第二层和两字节比例、间隔。
    pub(crate) fn grand_wave(&mut self, size: i32, interval: i32, now: i32) -> Result<()> {
        let Class::GrandWave(layer) = &self.definition.class else { anyhow::bail!("unexpected grand wave") };
        ensure!(size > 0 && interval > 0, "invalid grand wave data");
        self.attached.push(layer.start(now, 0.)?);
        self.attack.as_mut().context("missing grand wave attack")?.damage = self.level as f32;
        self.scale_motion(size as f32 * 0.01)?;
        self.hit_reset = Some((now.wrapping_add(interval), interval, 0));
        self.class_sound("AIR_SWORD");
        Ok(())
    }

    /// 641AF0 末尾二百毫秒同时修改主体和附层透明度。
    pub fn grand_wave_alpha(&self, now: i32) -> Option<u8> {
        if !matches!(self.definition.class, Class::GrandWave(_)) { return None; }
        let remaining = self.particle.as_ref()?.life? - self.motion.elapsed_ms(now);
        Some(GetUniformVelocity(0., 255., remaining, 200) as u8)
    }

    /// 645F00 是 D74FEC 的 +264，645F30 和 646080 经 +2B8 访问所有者装备。
    pub(crate) fn illusion_contact(&self) -> bool {
        matches!(self.definition.class, Class::IllusionMelee)
    }

    /// 944700 在攻击和受击回调前抽一次 92B830(0)，只改这份对象 ATK 的 +3A8。
    pub(crate) fn before_contact(&mut self, random: impl FnOnce() -> u32) {
        if (self.illusion_contact() || matches!(self.definition.class,Class::CNSwordRain(_)))
            && let Some(attack) = &mut self.attack {
            SetCurrentAttackDirection(attack, (random() % 3) as i32);
        }
    }

    /// 645EB0 将 15 的四字节动画速度恢复到主体，动作结束由 OBJ 销毁条件处理。
    pub(crate) fn illusion_melee(&mut self, speed: f32, now: i32) -> Result<()> {
        ensure!(matches!(self.definition.class, Class::IllusionMelee), "unexpected illusion object");
        self.animation.as_mut().context("missing illusion clip")?.setSpeedRate(speed, now)?;
        Ok(())
    }

    /// 646200 用方向选择底层，646384 按粒子寿命整除命中次数定期重置攻击记录。
    pub(crate) fn illusion_wave(&mut self, dir: u8, hits: u8, now: i32) -> Result<()> {
        let Class::IllusionWave(layers,_) = &self.definition.class else { anyhow::bail!("unexpected wave") };
        let life = self.particle.as_ref().and_then(|d| d.life).context("missing wave life")?;
        let interval = life.checked_div(i32::from(hits)).filter(|n| *n > 0).context("invalid wave count")?;
        self.attached.push(layers[usize::from(dir == 2)].start(now, 0.)?);
        self.hit_reset = Some((now.wrapping_add(interval), interval, hits - 1));
        // 646520 建立两个发射器。6463A0 按纵向输入选取前向距离，646400 分别偏离纵轴 30。
        let path = relative(&self.definition.owner, "Particle/IllusionSlash.ptl")?;
        let distances = match dir {
            2 => [20, 70],
            3 => [70, 20],
            _ => [50, 50],
        };
        let right = self.motion.right;
        for (forward, depth) in distances.into_iter().zip([-30, 30]) {
            let offset = [if right { forward } else { -forward }, depth, 0];
            self.outputs.push((
                self.id,
                self.position(),
                right,
                Command::FollowingParticle(path.clone(), offset),
            ));
        }
        Ok(())
    }
}
pub(super) enum Class {
    CNDeflectWall,
    CNFlashGlobe,
    CNSpearOfVictory,
    CNHammerOfContrition,
    CNJudgement,
    CNG0(Box<super::at_mechanic::Resources>),
    CNExsViperBullet(AttachedClip),
    CNTempesterGunBullet(AttachedClip),
    CNTempesterMissile(Box<super::mechanic_air::missile::Resources>),
    CNSparrowBullet(AttachedClip),
    CNUraniumBomb(Box<super::launcher_bomb::Uranium>),
    CNStinger(Box<super::launcher_bomb::Main>),
    CNStingerSub(Box<super::launcher_bomb::Sub>),
    CNNenFlowerBlast(Box<super::nen_flower::Clips>),
    CNSuplexSub(Box<[EffectClip]>),
    CNPokeThrowSub,
    CNDragonSpearExplosion,
    CNHoldUpSub,
    CNTyphoonSub(Box<super::grappler::Typhoon>),
    CNSuplexCyclonSub,
    CNGrabCannonSub,
    CNWildCannonSpikeSub,
    CNWildCannonSpikeExp(Box<super::grappler::Spike>),
    CNDoubleGunhawk(Box<super::ranger_hawk::Clips>),
    CNAncientTrigger(Box<super::at_launcher::Resources>),
    CNTreadShootSub,
    CNVeiledCut,
    TwinBullet(EffectClip),
    TwinBlade(Box<super::at_ranger::Blade>),
    CNCrossShoot,
    CNBlackRoseManager(Box<super::spitfire_squad_rose::Manager>),
    CNBlackRose(Box<super::spitfire_squad_rose::Member>),
    CNBlackRoseBulletShotGun,
    CNBlackRoseBulletRifle,
    CNBlackRoseBulletGrenade(Box<super::spitfire_squad_rose::Grenade>),
    CNMantis(Box<super::mantis::Mantis>),
    QuakeArea,
    Apocalypse(Box<super::apocalypse::Resources>),
    WillDriver(Vec<AttachedClip>),
    CNThrowWeapon,
    CNRepeatedSmashSub(Vec<AttachedClip>),
    CNChargeWeaponSub,
    CNAntiairUpperBlade,
    CNAntiairUpperQuake,
    CNGraspHandOfAnger,
    CNRisingArea,
    KallaShadow(Box<[EffectClip; 2]>),
    KallaFire(Vec<AttachedClip>),
    CNGhost(Box<khazan::FieldMotions>),
    CNEpidemicRasaCreater(Box<khazan::FieldMotions>),
    CNEpidemicRasa(Box<epidemic_rasa::Motions>),
    Generic,
    CNRDPassiveObject,
    CNEarthBreak,
    CNBlockBusterSub(EffectClip, Arc<crate::particle_scene::GraphicSource>),
    CNStrongestLowKickSub,
    CNClosePunchSub,
    CNSacrificeOfDrakeSlower,
    CNDrakeChain,
    Blast(Vec<AttachedClip>),
    ChargeCrashSub,
    BluntMasterySub,
    AshenForkSub,
    GuardWave,
    ReleaseWave,
    Hellbenter(Vec<AttachedClip>,Box<AttackInfo>,Box<hellbenter::Sources>),
    OutRageFloor(Vec<AttachedClip>, Box<EffectClip>),
    BloodyRave,
    StandAloneWave,
    OutRageBlood(Box<eruption::Eruption>),
    BlastBlood(Vec<AttachedClip>, Option<Box<[EffectClip;2]>>),
    GrabBlastBlood(Vec<AttachedClip>),
    GrandWave(AttachedClip),
    HundredSword(Box<[AttachedClip; 3]>),
    HopSmashSub(Box<[EffectClip; 2]>),
    NormalWave,
    ShockWaveArea(Box<wave_area::Resources>),
    WaveSpinArea(Box<wave_area::Resources>),
    WaveEye(Box<wave_eye::Sources>),
    ReflectGuardBead(Box<[EffectClip;2]>),
    IceWave(IceWaveParticles),
    FireWaveBig(AttachedClip),
    VaneSlash(Box<(AttachedClip,AttackInfo)>),
    CNGhostHardAttackCharge(Box<ghost_drive::Resources>),
    GoreCross,
    IllusionMelee,
    IllusionWave([AttachedClip;2],EffectClip),
    DashAttackMultiHitSub,
    Laser(i32),
    ChargedLaser(i32),
    EyeQuake,
    EyeMissile,
    EyeFloor(AttachedClip, Arc<ObjectDefinition>),
    CNBronzeGolemBullets(AttachedClip, Arc<ObjectDefinition>),
    CNZepplinBullet(Box<[EffectClip; 4]>),
    CNKagelBomb(AttachedClip, Arc<ObjectDefinition>),
    CNBoomerang { interval: i32, remove_on_return: bool },
    CNDarkElfSpiritHunterArrow {
        trail: AttachedClip,
        trail_interval: i32,
        speed: i32,
        steering_interval: i32,
    },
    CNNugolNeedle(Vec<AttachedClip>),
    CNNugolBall(Box<super::nugol_ball::Resources>),
    CNC4Remote(Box<super::spitfire_tactical::c4::Remote>),
    CNNielSnipingScope(Box<super::spitfire_tactical::niel::Scope>),
    CNNielSnipingHit(Box<super::spitfire_tactical::niel::Hit>),
    CNFlashMine(Box<super::spitfire_tactical::FlashMine>),
    CNEmp(Box<at_spitfire_emp::Resources>),
    CNEmpLightningHit(EffectClip),
    CNEmpBombSub(AttachedClip),
    CNEmpBombExp(Box<at_spitfire_emp::Explosion>),
    GSeries(Box<super::mechanic_gseries::Resources>),
    CNNapalmBomb(Box<super::spitfire_napalm::Resources>),
    CNNapalmBombExplosion(Box<AttachedClip>),
    CNGrenade(Box<super::grenade::Resources>),
    CNGaebolgPunch(Box<super::mechanic_gaebolg::Resources>),
    TombStone(Box<crate::skill::CNRDSkill>),
    StandaloneWarning,
    CNKagelBombSub(Vec<Arc<crate::particle_scene::GraphicSource>>, std::ops::Range<usize>),
    CNMyojinFake,
    CNFireMissile([Arc<crate::particle_scene::GraphicSource>; 2], Arc<ObjectDefinition>),
    EarthFire(Arc<crate::particle_scene::GraphicSource>),
    AraclothoMissile(Arc<crate::particle_scene::GraphicSource>),
    OnLand(Arc<ObjectDefinition>,i32),
    CNCreateOnDestroyObject(Option<Arc<ObjectDefinition>>,i32),
    CNExplosiveOil(super::explosive_oil::Definition),
    CNOlreksExplosiveOil(super::explosive_oil::Definition),
    CNBentinckExplosiveOil(super::explosive_oil::Definition),
    CNThrowWebByMonster(Box<crate::skill::CNRDSkill>),
    TemporaryHit,
    EarthQuake,
    DendroidNeedle,
    DendroidSeed(Option<Arc<ObjectDefinition>>),
    CNZombieEye,
    CNZombieEyeExplode,
    HunterSpittle(AttachedClip),
    EntangleVine(AttachedClip),
    MountSub(EffectClip),
    RedRock,
    CNHeadlessSkeletonHead,
    LaunchJol {
        path: Arc<ParticleDocument>,
        moving: AttachedClip,
        fire: AttachedClip,
        explosion: Arc<ObjectDefinition>,
    },
    LaunchFrostHead(Arc<mage::FrostDefinition>),
    LaunchFluorescent,
    CNEnergyBall(Box<super::fighter::EnergyBall>),
    CNEnergyField,
    CNThrowSand,
    CNPoisonMistArea,
    CNPoisonMistExplosion,
    CNVenomExplosion,
    CNPoisonMasteryBlood,
    CNJunkSpinObject,
    LaunchBlackCat(Arc<mage::BlackCatDefinition>),
    SunBurst(Arc<mage::SunBurstDefinition>),
    BlackHole(Arc<mage::BlackHoleDefinition>),
    ProvocationDollCreater(Arc<Vec<AttachedClip>>),
    CNTargetItBall,
    CNGunnerLaser(Arc<[AttachedClip]>),
    CNExtruder(Arc<super::launcher_extruder::Definition>),
    CNSingleIceWave(Vec<AttachedClip>, IceWaveParticles),
    Potion(Arc<mage::PotionDefinition>),
    Decoy(Box<crate::skill::CNRDSkill>),
    BroomSpinCrash(Arc<super::broom_spin::Resources>),
    FlameStrike(Arc<mage::FlameDefinition>),
    Device(Arc<mage::DeviceDefinition>),
    Storm(Arc<mage::StormDefinition>),
    CNElementalShower(Arc<mage::ShowerDefinition>),
    HalloweenBuster(Arc<mage::HalloweenDefinition>),
    HalloweenBusterSub(Arc<mage::HalloweenSubDefinition>),
    EnhancedMagicMissile(Arc<mage::EnhancedDefinition>),
    CNChaser(Arc<mage::ChaserDefinition>),
    CNChasersExplosion(EffectClip),
    CNDollMasterBubble(EffectClip),
    CNForceField(Box<[EffectClip;4]>),
    CNGhoulSkull(EffectClip),
    GhoulSkullBomb(Arc<ObjectDefinition>),
    GhoulSkullBombSub(Vec<AttachedClip>),
    IceNiddleGroup,
    IceWaveUp,
    TrackingIceWave(Vec<AttachedClip>, Arc<ParticleDocument>),
    Void,
    PierceHeadLegOfLotus,
    GrabLegOfLotus(Box<lotus::Leg>),
    Cage(Box<cage::Cage>),
    SweepingLegOfLotus(AttachedClip),
    CNDroppingRockTrigger(dropping_rock::Resources),
    CNToyEraser(Arc<[EffectClip;3]>),
    CNBlizzard(Box<super::blizzard::Resources>),
    CNIceMissile(Box<super::ice_missile::Resources>),
    DroppingRock(Vec<AttachedClip>),
    CircleDisenchant,
    MagicMirrorObserver(i32,i32,Arc<ObjectDefinition>),
    MagicMirrorSpark,
    CNCosmoFiendAdorGeneratorExp,
    CNDarkSteelShootingStarExp,
    CNDarkSteelSteel(Arc<super::darksteel::Steel>),
    CNDarkSteelDarkCloud(Arc<super::vapor::Cloud>),
    CNDarkSteelLightning(Vec<AttachedClip>),
    CNDarkSteelShockWave,
    CNAuxoRoot,
    CNPoisonBug(Arc<crate::particle_scene::GraphicSource>),
    CNSunkenRock(Box<super::sunken::Resources>),
    CNFallingStone(Box<super::falling_stone::Resources>),
    CNFallingStoneSpark(Box<[AttachedClip; 2]>, i32),
    CNRisingBone(Arc<super::bone::Rising>),
    CNFallingBone(Arc<ObjectDefinition>),
    CNBoneOnLand,
    CNDropBomb(Box<super::drop_bomb::Resources>),
    CNSuccubusTrident(Arc<ParticleDocument>),
    CNMonsterFlowerSummoner(Arc<super::overgrowth::Resources>),
    CNOvergrowthSeed(Arc<super::overgrowth::Resources>),
    CNOvergrowthSun(Arc<super::overgrowth::Resources>),
    CNOvergrowthEntangle(Arc<super::overgrowth::Resources>),
    CNOvergrowthBug(Arc<super::overgrowth::Resources>),
    CNDarkCloud(Arc<super::vapor::Cloud>),
    CNCosmoFiendShootingStar(Arc<ObjectDefinition>),
    CNCosmoFiendShootingStarExp(Arc<ObjectDefinition>,Arc<ObjectDefinition>),
    CNCosmoFiendAdorGenerator(Arc<ObjectDefinition>),
    CNCosmoFiendFireBall(AttachedClip),
    CNBubbleBullet(Arc<super::vapor::Bubble>),
    CNVehomosNenGuard(Box<super::nen_guard::Guard>),
    CNVehomosNenGuardReverse(Box<super::nen_guard::Guard>),
    CNNenGuard(Box<[AttachedClip; 2]>),
    CNSpiralNen(Box<[EffectClip;4]>),
    CNSteamChaser(Arc<super::vapor::Steam>),
    CNFlyBombSub(Vec<AttachedClip>),
    CNSpriitHigherLightThunder(Box<super::higher_spirit::Thunder>),
    CNSpiritHigherWaterIce(Box<super::higher_spirit::Ice>),
    CNSpriitHigherFireWave,
    CNBabyDragonNiddle,
    CNBabyDragonFireball,
    CNIcePillar,
    CNSpikeKingGrandWave,
    CNSpikeKingLaserManager(Box<super::spike_king::Clips>),
    CNFireBallCommon(EffectClip,Arc<ObjectDefinition>),
    CNSwordRain(Box<super::sword_rain::Clips>),
    /// 5F0E80 切换主体，60D690 则只切换附层。两类的子对象均取自 OBJ 整数表。
    Mine(Option<AttachedClip>, Arc<ObjectDefinition>, i32),
    DangerousGas {
        path: String,
        status: ActiveStatus,
        table: Box<dnf_pvf::active_status::ActiveStatusTable>,
    },
    ShootingStar(Arc<ObjectDefinition>),
    ShootingStarExplosion,
    SnowFall,
    FireExplosion(Vec<String>),
    ThunderBolt(ThunderBolt),
}
pub(super) enum ThunderBolt {
    Interpolate,
    Damage,
    Bonus,
    EarthQuake(EffectClip),
}
impl Class {
    /// 固定样本中的构造器和 RTTI 由 tools/passive_lifecycle_evidence.py 取回。
    pub(super) fn load(
        pvf: &Archive,
        index: u32,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Self> {
        Ok(match index {
            // 613646 → 5F27E0，6136BC → 5F28C0。
            21002 => Self::CNEnergyBall(super::fighter::EnergyBall::load(pvf,owner,d)?),
            21004 => Self::CNThrowSand,
            21018 => Self::CNPoisonMistArea,
            21019 => Self::CNPoisonMistExplosion,
            21028 => Self::CNVenomExplosion,
            21020 => Self::CNPoisonMasteryBlood,
            21029 => Self::CNJunkSpinObject,
            21006 => Self::CNEnergyField,
            SPIRAL_NEN => Self::CNSpiralNen(super::nen_guard::SpiralTail::load(pvf)?),
            21021 => Self::CNNenFlowerBlast(super::nen_flower::Clips::load(pvf,owner,d)?),
            // 613A3E → 5F7870，D6942C 继承 4AAE90。未声明销毁条件，透明末帧保留身份。
            21022 => Self::CNStrongestLowKickSub,
            // 61377E → 5F3560，D5FC9C 的独立命中历史。
            21009 => Self::CNClosePunchSub,
            NEN_GUARD => Self::CNNenGuard(Box::new(super::nen_guard::Guard::layers(pvf, owner, d)?)),
            // 613382 → 5F23F0。原类的首帧尘土独立登记，不能与冲击波共享寿命。
            21001 | 21003 | 21008 | 21016 => Self::CNSuplexSub(super::grappler::clips(pvf,index)?),
            21012 => Self::CNGrabCannonSub,
            21017 => Self::CNTyphoonSub(super::grappler::Typhoon::load(pvf)?),
            21033 => Self::CNHoldUpSub,
            21034 => Self::CNWildCannonSpikeSub,
            21038 => Self::CNWildCannonSpikeExp(super::grappler::Spike::load(pvf,owner,d)?),
            21039 | 21040 => Self::CNSuplexCyclonSub,
            // 613524、61355E 都调 5FDDB0，构造后由 64E050 按 ETC 表决定表现。
            21031 | 21032 => Self::CNEarthBreak,
            // 64DC54 逐粒子挂 -1 层。D48D70 是附加旋转角的原单精度常量。
            21013 => {
                let dust=EffectClip::load(pvf,"passiveobject/character/fighter/animation/blockbusterdust.ani")?;
                let glow=EffectClip::load(pvf,"passiveobject/character/fighter/animation/blockbusterpieceglow.ani")?;
                let mut pieces=crate::global::particle::CreateParticleCreater(pvf,"passiveobject/character/fighter/particle/blockbusterpiece.ptl")?;
                Arc::make_mut(&mut pieces).oriented_layer(glow.path,glow.clip,-1,f32::from_bits(0x4048f5c3));
                Self::CNBlockBusterSub(dust,pieces)
            }
            // 610710 → 6046B0、604750 分别创建 6D21C0 与 6D2250。
            30004 => Self::CNZombieEye,
            30005 => Self::CNZombieEyeExplode,
            // 616FF5、618783 一起进入 5EEF60，伤害和异常取各自 OBJ 的整数表。
            30057 | 30058 | 30262 | 30265 | 42001 | 42002 => {
                Self::CNIceMissile(super::ice_missile::Resources::load(pvf)?)
            }
            // 608A30、608950 两种不同的精灵攻击，保留原 RTTI 中的拼写。
            30560 => Self::CNSpriitHigherLightThunder(super::higher_spirit::Thunder::load(pvf, owner, d)?),
            30561 => Self::CNSpiritHigherWaterIce(super::higher_spirit::Ice::load(pvf, owner, d)?),
            // 608B10…608D14 保留原工厂 RTTI 名称与对应的附加数据入口。
            30564 => Self::CNSpriitHigherFireWave,
            30565 => Self::CNBabyDragonFireball,
            30566 => Self::CNBabyDragonNiddle,
            30554 => Self::CNIcePillar,
            30553 => Self::CNSpikeKingGrandWave,
            30555 => Self::CNSpikeKingLaserManager(super::spike_king::Clips::load(pvf,owner,d)?),
            // 60FFE0 → 6C9A50，6C99BF 的爆炸定义取自 OBJ 的第三项整数。
            30360 => Self::CNFireBallCommon(
                EffectClip::load(pvf,"passiveobject/monster/soceress/animation/fireballstart.ani")?,
                Arc::new(ObjectDefinition::load(pvf,d.int_data[2].try_into()?)?)),
            30567 => Self::CNSwordRain(super::sword_rain::Clips::load(pvf,owner,d)?),
            // 606F40、607A90 的两类爆炸共用 6C6730/6C6AC0 的三个发射器和主体结束消费者。
            30506 => Self::CNCosmoFiendAdorGeneratorExp,
            60002 | 60009 => Self::CNMantis(super::mantis::Mantis::load(pvf, owner, d)?),
            30495 => Self::CNDarkSteelShootingStarExp,
            30417 => Self::CNRisingBone(super::bone::Rising::load(pvf, d)?),
            30418 => Self::CNFallingBone(Arc::new(ObjectDefinition::load(pvf,
                (*d.destroy.indexes.first().context("missing CNFallingBone landing")?).try_into()?)?)),
            30535 => Self::CNBoneOnLand,
            30496 => Self::CNDarkSteelSteel(super::darksteel::Steel::load(pvf,owner,d)?),
            30497 => Self::CNDarkSteelDarkCloud(super::vapor::Cloud::load(pvf,owner,d)?),
            // 607830 → 6C2F80：前、后光层各自保留动画和原层号。
            30498 => Self::CNDarkSteelLightning(
                d.motions.iter().take(2).zip([1, -1])
                    .map(|(name, layer)| AttachedClip::load(pvf, owner, name, 0, layer))
                    .collect::<Result<_>>()?,
            ),
            30499 => Self::CNDarkSteelShockWave,
            30545=>Self::CNNugolNeedle(d.motions.iter().map(|name|AttachedClip::load(pvf,owner,name,0,0)).collect::<Result<_>>()?),
            8663 | 30544 => Self::CNNugolBall(Box::new(super::nugol_ball::Resources::load(pvf,owner,d)?)),
            G0_BODY | G0_MISSILE | G0_LASER => Self::CNG0(super::at_mechanic::Resources::load(pvf, owner, d, index)?),
            GAEBOLG_PUNCH => Self::CNGaebolgPunch(super::mechanic_gaebolg::Resources::load(pvf,owner,d)?),
            mechanic_gseries::CORONA_MANAGER..=mechanic_gseries::DRONE => Self::GSeries(Box::new(super::mechanic_gseries::Resources::load(pvf,owner,d,index)?)),
            22209 | 22258 => Self::CNNapalmBomb(super::spitfire_napalm::Resources::load(pvf,owner,d,index==22258)?),
            22210 | 22259 => Self::CNNapalmBombExplosion(Box::new(AttachedClip::load(pvf,owner,
                d.motions.first().context("missing NapalmBombExplosion layer")?,0,-1)?)),
            // 613E75 与 618112 共用 5F7950 → 6753E0，飞行、滚动、爆炸都保留同一物件。
            22219..=22221 | super::grenade::STATUE_GRENADE =>
                Self::CNGrenade(Box::new(super::grenade::Resources::load(pvf,owner,d,index)?)),
            // 610710 分别选择 602630、602970、6027B0、602890。
            22278 => Self::CNEmp(at_spitfire_emp::Resources::load(pvf,owner,d)?),
            22279 => Self::CNEmpLightningHit(EffectClip::load(pvf,
                "character/gunner/effect/animation/empstorm/effect_emp_lightning_hit.ani")?),
            22280 => Self::CNEmpBombSub(AttachedClip::load(pvf,owner,
                d.motions.first().context("missing CNEmpBombSub layer")?,0,1)?),
            22281 => Self::CNEmpBombExp(at_spitfire_emp::Explosion::load(pvf,owner,d)?),
            30351 => Self::CNAuxoRoot,
            30516 => Self::CNSuccubusTrident(super::moving::load_motion(pvf,"passiveobject/monster/succubus/particle/trident.ptl")?),
            30520 => Self::CNMonsterFlowerSummoner(super::overgrowth::Resources::load(pvf,owner,d,super::overgrowth::Kind::CNMonsterFlowerSummoner)?),
            30521 => Self::CNOvergrowthSeed(super::overgrowth::Resources::load(pvf,owner,d,super::overgrowth::Kind::CNOvergrowthSeed)?),
            30522 => Self::CNOvergrowthSun(super::overgrowth::Resources::load(pvf,owner,d,super::overgrowth::Kind::CNOvergrowthSun)?),
            30525 => Self::CNOvergrowthEntangle(super::overgrowth::Resources::load(pvf,owner,d,super::overgrowth::Kind::CNOvergrowthEntangle)?),
            30527 => Self::CNOvergrowthBug(super::overgrowth::Resources::load(pvf,owner,d,super::overgrowth::Kind::CNOvergrowthBug)?),
            30515 => Self::CNDarkCloud(super::vapor::Cloud::load(pvf,owner,d)?),
            30500 => Self::CNCosmoFiendShootingStar(Arc::new(ObjectDefinition::load(pvf,30501)?)),
            30501 => Self::CNCosmoFiendShootingStarExp(Arc::new(ObjectDefinition::load(pvf,40003)?),Arc::new(ObjectDefinition::load(pvf,30503)?)),
            30503 => Self::CNCosmoFiendAdorGenerator(Arc::new(ObjectDefinition::load(pvf,30506)?)),
            30502 => Self::CNCosmoFiendFireBall(AttachedClip::load(pvf,owner,d.motions.first().context("missing fireball loop")?,0,0)?),
            30513 => Self::CNBubbleBullet(super::vapor::Bubble::load(pvf,owner,d)?),
            // 607F30 经 607DC0 装载相同的生命、持续时间和动画，仅替换判定目标的虚方法。
            8588 => Self::CNVehomosNenGuardReverse(super::nen_guard::Guard::load(pvf, owner, d)?),
            30517 => Self::CNVehomosNenGuard(super::nen_guard::Guard::load(pvf, owner, d)?),
            30514 => Self::CNSteamChaser(super::vapor::Steam::load(pvf,owner,d)?),
            C4_REMOTE => Self::CNC4Remote(super::spitfire_tactical::c4::Remote::load(pvf,owner,d)?),
            NIEL_SCOPE => Self::CNNielSnipingScope(super::spitfire_tactical::niel::Scope::load(pvf,owner,d)?),
            NIEL_HIT => Self::CNNielSnipingHit(super::spitfire_tactical::niel::Hit::load(pvf,owner,d)?),
            FLASH_MINE => Self::CNFlashMine(super::spitfire_tactical::FlashMine::load(pvf,owner,d)?),
            22206 => Self::CNUraniumBomb(super::launcher_bomb::Uranium::load(pvf,owner,d)?),
            22240 | 22260 => Self::CNStinger(super::launcher_bomb::Main::load(pvf,owner,d)?),
            22241 | 22261 => Self::CNStingerSub(super::launcher_bomb::Sub::load(pvf,owner,d,index == 22261)?),
            DOUBLE_GUNHAWK => Self::CNDoubleGunhawk(super::ranger_hawk::Clips::load(pvf)?),
            22270 => Self::CNAncientTrigger(super::at_launcher::Resources::load(pvf, owner, d)?),
            22207 => Self::CNTreadShootSub,
            // 610710 → 603B00，六个入口共用 CNVeiledCut。
            22263..=22268 => Self::CNVeiledCut,
            TWIN_BLADE | TWIN_TRACE => Self::TwinBlade(super::at_ranger::Blade::load(pvf, index==TWIN_TRACE)?),
            TWIN_GUN..=TWIN_JUMP_GUN => Self::TwinBullet(EffectClip::load(pvf,
                "passiveobject/character/gunner/animation/twingunblade/gunhit.ani")?),
            ROSE_MANAGER => Self::CNBlackRoseManager(super::spitfire_squad_rose::Manager::load(pvf)?),
            ROSE_FIRST..=ROSE_LAST => Self::CNBlackRose(super::spitfire_squad_rose::Member::load(pvf,owner,d)?),
            22234 => Self::CNBlackRoseBulletShotGun,
            22235 => Self::CNBlackRoseBulletRifle,
            spitfire_squad_rose::ROSE_GRENADE => Self::CNBlackRoseBulletGrenade(super::spitfire_squad_rose::Grenade::load(pvf,owner,d)?),
            22253 => Self::CNCrossShoot,
            8172 | 22205 | 30423 => Self::CNDropBomb(super::drop_bomb::Resources::load(pvf,owner,index,d)?),
            30068 | 30069 | 48009 => Self::CNSunkenRock(super::sunken::Resources::load(pvf,owner,d)?),
            // 610B91、6170DD 同调 605FE0，6170A3 才转 606080。
            344 | 8856 | 30390 => Self::CNFallingStone(falling_stone::Resources::load(pvf, owner)?),
            30389 => Self::CNFallingStoneSpark(
                Box::new([
                    AttachedClip::load(pvf, owner, "Animation/FallingStoneGlow.ani", 0, 100)?,
                    AttachedClip::load(pvf, owner, "Animation/FallingSpark.ani", 0, 200)?,
                ]),
                *d.int_data.first().context("缺少落石火花时长")?,
            ),
            // 60FD60、6CCE00：同类两份 OBJ 共用原 PoisonBug.ptl，创建参数传给发射器方向。
            30349 | 30350 => Self::CNPoisonBug(crate::global::particle::CreateParticleCreater(
                pvf, "passiveobject/monster/monsterflower/particle/poisonbug.ptl")?),
            // 5F0670、5EC690：创建参数覆盖本实例攻击力，前两份地面附层和可选的闪光分开绘制。
            30022 | 50590 => Self::CNFlyBombSub(
                d.motions.iter().take(3).zip([2, 1, 1])
                    .map(|(name, layer)| AttachedClip::load(pvf, owner, name, 0, layer))
                    .collect::<Result<_>>()?,
            ),
            // 61895C → 5EF210，6B578E、6B583F 的绝对资源路径。第一层位于父对象后方。
            30511 => Self::CNDrakeChain,
            30396 => {
                ensure!(d.int_data.len()>=2 && d.int_data[1]>0,"invalid CNSacrificeOfDrakeSlower");
                Self::CNSacrificeOfDrakeSlower
            }
            48001 => Self::Blast(
                [("Blast1.ani", -1), ("Blast2.ani", 1)]
                    .into_iter()
                    .map(|(name, layer)| {
                        AttachedClip::load(pvf, owner, &format!("../../Common/CommonEffect/Animation/{name}"), 0, layer)
                    })
                    .collect::<Result<_>>()?,
            ),
            // 61508D → 6158DD → 5F8150，D6AA34+374 指向 5F81B0。
            24001 => Self::QuakeArea,
            // 610710 → 5F86D0 / 603DF0。两者分别持有 D6B524 与 D86084。
            24014 => Self::CNThrowWeapon,
            24015 => Self::CNRepeatedSmashSub(super::exorcist_weapon::repeated_layers(pvf,owner,d)?),
            24016 => Self::CNChargeWeaponSub,
            24017 => Self::CNAntiairUpperBlade,
            24018 => Self::CNAntiairUpperQuake,
            24003 => Self::CNGraspHandOfAnger,
            24032 => Self::CNRisingArea,
            24029 => Self::Apocalypse(super::apocalypse::Resources::load(pvf,owner,d)?),
            // 61592D→61ADFC。附加区由 CNPriest 和收到的 15 共用。
            24004 => Self::CNDeflectWall,
            24005 => Self::CNFlashGlobe,
            SPEAR_OF_VICTORY => Self::CNSpearOfVictory,
            24023 => Self::CNHammerOfContrition,
            24026 => Self::CNJudgement,
            24002 => {
                ensure!(d.motions.len() >= 10, "missing WillDriver motion");
                Self::WillDriver(d.motions.iter().zip([5,1,4,1,3,2,1,2,3,1])
                    .map(|(name, layer)| AttachedClip::load(pvf, owner, name, 0, layer))
                    .collect::<Result<_>>()?)
            }
            // 5FBD90、5FCA90 的参数分别是百分比修正和固定伤害。
            20015 => Self::TombStone(Box::new(tombstone::skill(pvf)?)),
            n if u16::try_from(n).is_ok_and(|id| super::kalla::SHADOWS.contains(&id)) => Self::KallaShadow(Box::new([
                EffectClip::load(pvf, "character/swordman/effect/animation/kalla/expeffect1.ani")?,
                EffectClip::load(pvf, "character/swordman/effect/animation/kalla/expeffect2.ani")?,
            ])),
            20047 => {
                ensure!(d.motions.len() >= 3, "missing Kalla fire layers");
                Self::KallaFire(d.motions.iter().zip([1, 2, 3])
                    .map(|(name, layer)| AttachedClip::load(pvf, owner, name, 0, layer))
                    .collect::<Result<_>>()?)
            }
            20020 => Self::DashAttackMultiHitSub,
            20030 => Self::ChargeCrashSub,
            20059 => Self::BluntMasterySub,
            20016 => Self::AshenForkSub,
            20039 => Self::GuardWave,
            20050 => Self::HopSmashSub(Box::new([
                EffectClip::load(pvf, "passiveobject/character/swordman/animation/hopsmashsubback1.ani")?,
                EffectClip::load(pvf, "passiveobject/character/swordman/animation/hopsmashsubback2.ani")?,
            ])),
            20017 | 20049 => Self::GrabBlastBlood(d.motions.iter().enumerate()
                .map(|(i, name)| AttachedClip::load(pvf, owner, name, 0, i as i32 + 1))
                .collect::<Result<_>>()?),
            20009 | 20010 | 20031 => {
                // 63D0B0、63D420 依次使用 OBJ 的附加动画数组。
                let layers:&[i32]=match index {20009=>&[-1,1,0,1,2],20031=>&[1],_=>&[]};
                ensure!(d.motions.len()==layers.len(),"invalid blast blood layers");
                // D5E34C +268 → 63D4A0 只有中心物件在地面目标处创建两层受击动画。
                let hit = if index == 20010 {
                    Some(Box::new([
                        EffectClip::load(pvf,"passiveobject/character/swordman/animation/blastbloodhit1.ani")?,
                        EffectClip::load(pvf,"passiveobject/character/swordman/animation/blastbloodhit2.ani")?,
                    ]))
                } else { None };
                Self::BlastBlood(d.motions.iter().zip(layers).map(|(name,&layer)|
                    AttachedClip::load(pvf,owner,name,0,layer)).collect::<Result<_>>()?,hit)
            }
            20018 => Self::ReleaseWave,
            20023 => Self::CNGhostHardAttackCharge(ghost_drive::Resources::load(pvf,owner,d)?),
            20008 | 20019 => Self::GrandWave(AttachedClip::load(pvf, owner,
                d.motions.first().context("missing grand wave layer")?, 0, 2)?),
            20011..=20013 => Self::CNGhost(khazan::FieldMotions::ghost(pvf, owner, &d.motions)?),
            20040 => Self::CNEpidemicRasaCreater(khazan::FieldMotions::rasa(pvf, owner, &d.motions)?),
            20042 => Self::CNEpidemicRasa(epidemic_rasa::Motions::load(pvf, owner, &d.motions)?),
            20043 => Self::OutRageFloor(d.motions.iter().enumerate().map(|(i,name)|
                AttachedClip::load(pvf,owner,name,0,i as i32+1)).collect::<Result<_>>()?,
                Box::new(EffectClip::load(pvf,"passiveobject/character/swordman/animation/outragebreak/floor_impact_ldodge.ani")?)),
            20041 => Self::BloodyRave,
            20027 => Self::StandAloneWave,
            20044 => Self::OutRageBlood(Box::new(eruption::Eruption::load(pvf)?)),
            20052 => {
                ensure!(d.motions.len()==10,"invalid hellbenter motions");
                let name = d.attacks.first().context("missing hellbenter final attack")?;
                let attack = ResourceCheck::default().attack(pvf, &relative(owner, name)?)?
                    .context("missing hellbenter final ATK")?;
                Self::Hellbenter(d.motions.iter().zip([-1,0,1,-1,0,-1,0,1,1,0])
                    .map(|(name,layer)|AttachedClip::load(pvf,owner,name,0,layer)).collect::<Result<_>>()?,Box::new(attack),Box::new(hellbenter::Sources::load(pvf)?))
            }
            20022 => {
                let name = d.attacks.first().context("missing vane final attack")?;
                let attack = ResourceCheck::default().attack(pvf, &relative(owner, name)?)?
                    .context("missing vane final ATK")?;
                let clip = AttachedClip::load(pvf,owner,d.motions.first().context("missing vane layer")?,0,-1)?;
                Self::VaneSlash(Box::new((clip,attack)))
            }
            20001 => Self::NormalWave,
            20021 => Self::ShockWaveArea(wave_area::Resources::load(pvf,owner,d,false)?),
            20038 => Self::WaveSpinArea(wave_area::Resources::load(pvf,owner,d,true)?),
            20002..=20007 => Self::IceWave(ice_wave_particles(pvf)?),
            // 6401D5、6402F5 把第零附层装在主体之前，两个对象各自使用 OBJ 的独立 ATK。
            20024 | 20025 => Self::FireWaveBig(AttachedClip::load(
                pvf,
                owner,
                d.motions.first().context("missing fire wave back layer")?,
                0,
                -1,
            )?),
            20028 => Self::GoreCross,
            20032 => Self::ReflectGuardBead(Box::new([
                EffectClip::load(pvf,"passiveobject/character/swordman/animation/reflectguardbead/eg-ball-end.ani")?,
                EffectClip::load(pvf,"passiveobject/character/swordman/animation/reflectguardbead/damage.ani")?,
            ])),
            20055..=20058 => Self::WaveEye(Box::new(wave_eye::Sources::load(pvf, index, owner, d)?)),
            20051 => Self::HundredSword(Box::new([
                AttachedClip::load(pvf,owner,"Animation/HundredSwordHitLayer.ani",0,1)?,
                AttachedClip::load(pvf,owner,"Animation/HundredSwordHitDisappear1.ani",0,1)?,
                AttachedClip::load(pvf,owner,"Animation/HundredSwordHitDisappear2.ani",0,1)?,
            ])),
            20033..=20036 => Self::IllusionMelee,
            20037 => Self::IllusionWave([
                AttachedClip::load(pvf,owner,"Animation/IllusionSlashWaveBottom1.ani",0,1)?,
                AttachedClip::load(pvf,owner,"Animation/IllusionSlashWaveBottom2.ani",0,1)?,
            ], EffectClip::load(pvf, "passiveobject/character/swordman/animation/illusionslashwavehit.ani")?),
            // 612528…6126E4、6161CB…618186、619576 均构造 604860。6CB990 从 +544 读取两条绝对路径。
            8340 | 8342 | 8344 | 8346 | 30008 | 30020 | 30024 | 30032 | 30035 | 30064
            | 30078 | 30371 | 30548 | 50200..=50204 => {
                let paths = d.string_data.get(..2).context("missing bomb particles")?;
                Self::CNKagelBombSub(
                    paths
                        .iter()
                        .map(|p| {
                            crate::global::particle::CreateParticleCreater(pvf, &p.to_ascii_lowercase())
                        })
                        .collect::<Result<_>>()?,
                    0..0,
                )
            }
            // 605985、D8D598。烟雾按导弹背后的偏移持续产生，运动 PTL 仍由投掷者提供。
            30200 => Self::AraclothoMissile(crate::global::particle::CreateParticleCreater(
                pvf, "passiveobject/monster/spider/particle/bossmissilesmog.ptl",
            )?),
            // 606930 → D90F94，6CAD90 只读取当前主体动画。
            30526 | 30530 | 30531 => Self::CNMyojinFake,
            // 6B9610 各建两个独立的发射器。6B9594 只区分两枚赤哥布林火弹。
            30047 | 30049 | 30263 | 30266 | 40001 => {
                let child = match index {
                    30047 => 30048,
                    30049 => 30050,
                    _ => 40003,
                };
                Self::CNFireMissile([
                    crate::global::particle::CreateParticleCreater(pvf, "passiveobject/common/particle/firemissileparticle.ptl")?,
                    crate::global::particle::CreateParticleCreater(pvf, "passiveobject/common/particle/firemissileparticlelight.ptl")?,
                ], Arc::new(ObjectDefinition::load(pvf, child)?))
            }
            // 616FC8 → 6186D3 和 61861A 均为有时限地火，6B7910 两种样式共用同一粒子。
            8176 | 30046 | 30048 | 30050 | 30051 | 30052 | 40003 | 40006 => Self::EarthFire(crate::global::particle::CreateParticleCreater(
                pvf,
                "passiveobject/common/particle/firemissileparticlefloor.ptl",
            )?),
            // 616A21、6CB7F0。落地只切换动作，切换后的动画播放完才爆炸。
            // 60DAB0 在投掷物接地后创建 340，参数与 7EA7BF 的地面地雷独立。
            // 5F0580 → 6B70B0 / 6B7000：原工厂共用创建器，缺少整数时保留 FFFF 哨兵。
            30021|30323|50580|50581|50700..=50706|60004|60006 => {
                let child=d.int_data.first().copied().unwrap_or(0xffff);
                Self::CNCreateOnDestroyObject(if child==0xffff{None}else{Some(ObjectDefinition::load(pvf,child.try_into()?)?.into())},d.int_data.get(1).copied().unwrap_or_default())
            }
            30110 => Self::CNThrowWebByMonster(Box::new(crate::skill::learning::load_skill(
                pvf, job::FIGHTER, fighter_id::WEB,
            )?)),
            // 619782 → 60A8F0 与两个派生类共用 6B7FC0，+390 对创建者和队伍的处理不同。
            50750..=50754 => Self::CNExplosiveOil(super::explosive_oil::Definition::load(pvf,index,owner,d)?),
            30322 => Self::CNOlreksExplosiveOil(super::explosive_oil::Definition::load(pvf,index,owner,d)?),
            50755 | 50756 => Self::CNBentinckExplosiveOil(super::explosive_oil::Definition::load(pvf,index,owner,d)?),
            343 => Self::OnLand(ObjectDefinition::load(pvf,340)?.into(),100),
            // 616205、604B90、6C0860 取 ETC 0，6C07C0 用创建者请求爆炸。
            30009 => Self::CNBronzeGolemBullets(
                AttachedClip::load(pvf,owner,d.motions.first().context("missing ExBullet")?,0,0)?,
                ObjectDefinition::load(pvf,30045)?.into()),
            // 5F02D0 → 6D22E0 / 6D2520。只有原怪物用的两项，物品投掷仍走自己的入口。
            30411 | 30571 => Self::CNBoomerang {
                interval: d.int_data.first().copied().unwrap_or(-1),
                remove_on_return: d.int_data.get(1).is_some_and(|v| *v > 0),
            },
            // 617B67 → 5F1E10。6C7610 依次读图形间隔、速度和改向间隔。
            30570 => {
                let &[trail_interval, speed, steering_interval, ..] = d.int_data.as_slice() else {
                    anyhow::bail!("missing spirit hunter arrow data")
                };
                let name = d.motions.first().context("missing spirit hunter arrow ETC 0")?;
                Self::CNDarkElfSpiritHunterArrow {
                    trail: AttachedClip::load(pvf, owner, name, 0, 0)?,
                    trail_interval, speed, steering_interval,
                }
            }
            // 616327 → 604F70。604FA0 在弹体注销时按高度与朝向选取独立特效。
            30018 => Self::CNZepplinBullet(Box::new([
                EffectClip::load(pvf, "passiveobject/monster/zepplin/ani/bulletblast.ani")?,
                EffectClip::load(pvf, "passiveobject/monster/zepplin/ani/bulletsmoke.ani")?,
                EffectClip::load(pvf, "passiveobject/monster/zepplin/ani/bulletsmoker.ani")?,
                EffectClip::load(pvf, "passiveobject/monster/zepplin/ani/bulletsmokel.ani")?,
            ])),
            // 6047F0 第二实参经 6CB8A0 保存到 +87C。61953C 将五档投掷爆弹映射到对应的爆炸。
            8339 | 8341 | 8343 | 8345 | 30006 | 30019 | 30023 | 30077 | 30370 | 50100..=50104 => {
                let child = match index {
                    50100..=50104 => index + 100,
                    30006 => 30008,
                    _ => index + 1,
                };
                let motion = AttachedClip::load(pvf, owner, d.motions.first().context("missing bomb landing motion")?, 0, 0)?;
                Self::CNKagelBomb(motion, ObjectDefinition::load(pvf, child)?.into())
            }
            30303 => {
                let motion = AttachedClip::load(pvf, owner, d.motions.first().context("missing end motion")?, 0, 0)?;
                let child = *d.int_data.first().context("missing small laser")?;
                Self::EyeFloor(motion, ObjectDefinition::load(pvf, child.try_into()?)?.into())
            }
            // 30301、30546 同经 6C8C90 → 6C8650 铺设横向两层，30304 按 6C8950 纵向铺设。
            30301 | 30304 | 30546 => Self::ChargedLaser(*d.int_data.first().context("missing laser interval")?),
            30302 => Self::EyeMissile,
            30305 => Self::EyeQuake,
            30034 => Self::OnLand(ObjectDefinition::load(pvf, 30035)?.into(), 0),
            30037 => Self::OnLand(ObjectDefinition::load(pvf, 30046)?.into(), 5),
            30015 | 30036 | 46003 | 48029 => {
                Self::Laser(*d.int_data.first().context("missing laser interval")?)
            }
            30310 | 48080 => {
                // 61937B → 5F1630 → 6BFDD3。动画按 OBJ 的顺序循环，移动模板由构造器装入。
                let clips = d
                    .motions
                    .iter()
                    .map(|name| AttachedClip::load(pvf, owner, name, 0, 0))
                    .collect::<Result<Vec<_>>>()?;
                ensure!(!clips.is_empty(), "missing tracking wave animations");
                let path = relative(owner, "Particle/IceWaveMovePath.ptl")?;
                let doc = crate::global::particle::GetParticleInfo(pvf, &path)?;
                ensure!(doc.diagnostics.is_empty(), "invalid IceWaveMovePath");
                Self::TrackingIceWave(clips, Arc::new(doc))
            }
            21023 | 30053 | 30054 | 48002 | 48051 => Self::EarthQuake,
            // 616533 共享构造，6052C0 仅爆裂种子注销时触发 30033。
            30030 => Self::DendroidSeed(None),
            30031 => Self::DendroidSeed(Some(Arc::new(ObjectDefinition::load(pvf,30033)?))),
            // 6165A7 → 49C040。仅无动作脚本、无销毁条件且透明收尾的基础类可释放运行时。
            30033 if d.basic_action.is_none() && d.actions.is_empty() && d.last_action.is_none()
                && d.effects.is_empty() && d.particles.is_empty() && d.sounds.is_empty()
                && d.destroy.condition.is_empty() && d.destroy.time_limit.is_none()
                && let Some(path) = d.basic_motion.as_deref()
                && Animation::parse_for_playback(&pvf.read(&relative(owner,path)?)?)?.frames.last()
                    .and_then(|f|f.parameters.iter().rev().find(|p|p.code==9))
                    .is_some_and(|p|matches!(p.value,dnf_pvf::ani::Value::Rgba([_,_,_,0]))) => Self::CNRDPassiveObject,
            30038..=30040 => Self::DendroidNeedle,
            30540 => Self::CNHeadlessSkeletonHead,
            30065 | 30321 | 40007 => Self::RedRock,
            // 68C85F 直接查 5658E0(3,3)，ACT 的创建者也可以是没有职业技能表的怪物。
            23001 => Self::Decoy(Box::new(crate::skill::learning::load_skill(
                pvf, job::MAGE, mage_id::WARP_ON_DAMAGE,
            )?)),
            23008 => {
                let [moving, _, fire, ..] = d.motions.as_slice() else {
                    anyhow::bail!("missing JOL motions")
                };
                Self::LaunchJol {
                    path: moving::load_motion(pvf, "character/mage/particle/launchjol.ptl")?,
                    moving: AttachedClip::load(pvf, owner, moving, 0, 0)?,
                    fire: AttachedClip::load(pvf, owner, fire, 0, -1)?,
                    explosion: ObjectDefinition::load(pvf, 0x59e8)?.into(),
                }
            }
            23009 => Self::LaunchFrostHead(mage::FrostDefinition::load(pvf,owner,&d.motions)?),
            23010 => Self::LaunchFluorescent,
            23011 => Self::LaunchBlackCat(mage::BlackCatDefinition::load(pvf,owner,&d.motions)?),
            23013 => Self::HalloweenBuster(mage::HalloweenDefinition::load(pvf,owner,&d.motions)?),
            23014 => Self::HalloweenBusterSub(mage::HalloweenSubDefinition::load(pvf)?),
            23015 => Self::SunBurst(mage::SunBurstDefinition::load(pvf,owner)?),
            23025 => Self::BlackHole(mage::BlackHoleDefinition::load(pvf,owner,d)?),
            23017 => Self::ProvocationDollCreater(Arc::new(d.motions.iter().map(|name|AttachedClip::load(pvf,owner,name,0,1)).collect::<Result<Vec<_>>>()?)),
            // 610710 → 5F3AB0，CNGunnerLaser 的空主体在 67A280 首次更新时按蓄电状态选取。
            22224 => Self::CNTempesterGunBullet(AttachedClip::load(pvf,owner,d.motions.first().context("missing Tempester gun ETC 0")?,0,1)?),
            22225 => Self::CNTempesterMissile(super::mechanic_air::missile::Resources::load(pvf,owner,d)?),
            22256 => Self::CNSparrowBullet(AttachedClip::load(pvf,owner,d.motions.first().context("missing Sparrow bullet")?,0,1)?),
            22016 => Self::CNExsViperBullet(AttachedClip::load(pvf,owner,d.motions.first().context("missing Ex-S ETC motion")?,0,1)?),
            22237 => Self::CNExtruder(super::launcher_extruder::Definition::load(pvf, owner, d)?),
            22017 => Self::CNGunnerLaser(super::launcher_laser::motions(pvf, owner, d, 12)?),
            23018 => Self::CNTargetItBall,
            30552 => Self::CNSingleIceWave(
                d.motions.iter().map(|name|AttachedClip::load(pvf,owner,name,0,1)).collect::<Result<Vec<_>>>()?,
                ice_wave_particles(pvf)?),
            23041|23042|23044|23046 => Self::Potion(mage::PotionDefinition::load(pvf,index,owner,&d.motions)?),
            23040 => Self::BroomSpinCrash(super::broom_spin::Resources::load(pvf)?),
            23028 => Self::CNPokeThrowSub,
            23031 | 23032 => Self::CNDragonSpearExplosion,
            23043 => Self::EnhancedMagicMissile(mage::EnhancedDefinition::load(pvf,owner,&d.motions)?),
            23002..=23006|23037=>Self::CNChaser(mage::ChaserDefinition::load(pvf,owner,&d.motions,index)?),
            23030=>Self::CNChasersExplosion(EffectClip::load(pvf,"passiveobject/character/mage/animation/chasersexplosion/exp.ani")?),
            23023 => Self::FlameStrike(mage::FlameDefinition::load(pvf,owner,&d.motions)?),
            device::ANTI_GRAVITY_STARTER..=23049
            | device::MEGA_DRILL..=device::FLUORE_COLLIDER
            | device::HEATING_FURNACE | 23058 | device::FLUORE_RASA | device::LANTERN_FACTORY
            | device::FROST_SPIN_MACHINE..=device::FUSION_END => Self::Device(mage::DeviceDefinition::load(pvf,index,owner,&d.motions)?),
            23020..=23022|23027=>Self::Storm(mage::StormDefinition::load(pvf,index,owner,&d.motions)?),
            23033..=23036 => Self::CNElementalShower(mage::ShowerDefinition::load(pvf,owner,d)?),
            21024..=21027 => Self::MountSub(EffectClip::load(
                pvf,
                match index {
                    21024 | 21025 => "character/fighter/effect/animation/crazymountdown.ani",
                    21026 => "passiveobject/character/fighter/animation/crazymounthandleft.ani",
                    _ => "passiveobject/character/fighter/animation/crazymounthandright.ani",
                },
            )?),
            1030 => {
                let name = d
                    .motions
                    .first()
                    .context("missing vine release animation")?;
                Self::EntangleVine(AttachedClip::load(pvf, owner, name, 0, 0)?)
            }
            30003 | 30016 | 30017 | 30101 => {
                let name = d
                    .motions
                    .first()
                    .context("missing spittle landing animation")?;
                Self::HunterSpittle(AttachedClip::load(pvf, owner, name, 0, 0)?)
            }
            // 6B7620 读取 OBJ 的第一个完整路径，独立图形与其他 EffectClip 共用静态资源名。
            48010 | 48014 => {
                let name=d.string_data.first().context("missing bubble impact")?;
                let path=["passiveobject/common/animation/stonebubbleend.ani",
                    "passiveobject/common/animation/blindbubbleend.ani"].into_iter()
                    .find(|path|name.eq_ignore_ascii_case(path)).context("unknown bubble impact")?;
                Self::CNDollMasterBubble(EffectClip::load(pvf,path)?)
            }
            48013=>Self::CNForceField(Box::new([
                EffectClip::load(pvf,"passiveobject/common/animation/forcefield/dirt.ani")?,
                EffectClip::load(pvf,"passiveobject/common/animation/forcefield/blast.ani")?,
                EffectClip::load(pvf,"passiveobject/common/animation/forcefield/chargecircle.ani")?,
                EffectClip::load(pvf,"passiveobject/common/animation/forcefield/field.ani")?,
            ])),
            30089 | 30095 => Self::CNGhoulSkull(EffectClip::load(pvf,
                "passiveobject/monster/ghoul/animation/skullsub.ani")?),
            30090 | 48079 => Self::GhoulSkullBomb(Arc::new(ObjectDefinition::load(pvf, 30093)?)),
            30092 | 30093 => {
                // 6BA50F..6BA57E 分别将前三个额外动画加入层 2、1、1。
                let clips = d
                    .motions
                    .iter()
                    .zip([2, 1, 1])
                    .map(|(name, layer)| AttachedClip::load(pvf, owner, name, 0, layer))
                    .collect::<Result<_>>()?;
                Self::GhoulSkullBombSub(clips)
            }
            30059 | 30084 | 30364 | 48004 => Self::IceNiddleGroup,
            30025 | 30094 | 30380 | 48032 | 48055 => Self::IceWaveUp,
            23012 | 48062 => Self::Void,
            340 | 30043 => {
                let &[child,level,..]=d.int_data.as_slice() else { anyhow::bail!("missing mine parameters") };
                let active = if index==30043 {
                    Some(AttachedClip::load(pvf,owner,d.motions.first().context("missing BombMineActive")?,0,0)?)
                } else { None };
                Self::Mine(active, ObjectDefinition::load(pvf,child.try_into()?)?.into(),level)
            }
            48043 => Self::CircleDisenchant,
            30401 => {
                let &[duration, radius, ..] = d.int_data.as_slice() else { anyhow::bail!("missing MagicMirrorObserver parameters") };
                Self::MagicMirrorObserver(duration, radius, ObjectDefinition::load(pvf,30391)?.into())
            }
            30391 => Self::MagicMirrorSpark,
            1025 | 1072 => Self::SweepingLegOfLotus(AttachedClip::load(
                pvf, owner, d.motions.first().context("missing Lotus sweep layer")?, 0, 100,
            )?),
            1028 => Self::CNDroppingRockTrigger(dropping_rock::Resources::load(pvf, d)?),
            // 626BA0…626C43 以创建参数索引绝对路径表，不使用空的基本动画。
            30419 => {
                ensure!(d.int_data.first().is_some_and(|r|*r>0),"missing CNToyEraser radius");
                Self::CNToyEraser(Arc::new([
                    EffectClip::load(pvf,"passiveobject/monster/toy/animation/toyerasedust.ani")?,
                    EffectClip::load(pvf,"passiveobject/monster/toy/animation/toyerasesmoke.ani")?,
                    EffectClip::load(pvf,"passiveobject/monster/toy/animation/toyerasewave.ani")?,
                ]))
            }
            30510 => Self::CNBlizzard(super::blizzard::Resources::load(pvf,d)?),
            1029 => Self::DroppingRock(d.string_data.iter().map(|name| {
                let path = name.replace('\\', "/").to_ascii_lowercase();
                let ani = Animation::parse_for_playback(&pvf.read(&path)?)?;
                Ok(AttachedClip {path, clip: AnimationClip::from_animation(&ani)?.into(), frame: 0, layer: 0})
            }).collect::<Result<_>>()?),
            267 => Self::Cage(Box::new(cage::Cage::load(pvf,owner,d)?)),
            30028 => Self::GrabLegOfLotus(Box::new(lotus::Leg::load(pvf,owner,d)?)),
            30029 => Self::PierceHeadLegOfLotus,
            // 5EF418 传入工厂模式，6B7275 对应异常。6B743A 固定以 Common 为基准。
            48003 | 48019..=48023 | 48025 | 48058 => {
                let status = match index {
                    48003 | 48058 => ActiveStatus::Poison,
                    48019 => ActiveStatus::Stone,
                    48020 => ActiveStatus::Sleep,
                    48021 => ActiveStatus::Confuse,
                    48022 => ActiveStatus::Blind,
                    48023 | 48025 => ActiveStatus::Freeze,
                    _ => unreachable!(),
                };
                let name = d
                    .string_data
                    .first()
                    .context("missing dangerous gas particle")?;
                let path = relative(owner, name)?;
                Self::DangerousGas {
                    path,
                    status,
                    table: Box::new(dnf_pvf::active_status::ActiveStatusTable::load(pvf)?),
                }
            }
            30312
            | 30313
            | 42003..=42006
            | 46002
            | 48011
            | 48033..=48042
            | 48050
            | 48065..=48069
            | 48081 => Self::TemporaryHit,
            30066 | 30362 | 40004 | 48030 | 48057 => {
                Self::ShootingStar(Arc::new(ObjectDefinition::load(pvf, index + 1)?))
            }
            // 618743、6BBFAD 的模式 1 跳过随机派生，仍插值攻击力并在主体结束后回收。
            n if super::shooting_star_explosion(n) => Self::ShootingStarExplosion,
            48045 | 48049 | 48053 => Self::SnowFall,
            1070
            | 8175
            | 8198
            | 20048
            | 21014
            | 22208
            | 22213..=22216
            | 22218
            | 22222
            | 22226
            | 22227
            | 22239
            | FLASH_EXPLOSION
            | 22257
            | 22262
            | 23016
            | 23024
            | 23026
            | 23038
            | 23039
            | 23045
            | 23050
            | 23051
            | 23055
            | 23057
            | 23059
            | 23060
            | 23061
            | 23064
            | 30044
            | 30045
            | 30055
            | 30056
            | 30320
            | 30361
            | 30381
            | 30424
            | 30512
            | 30523
            | 30550
            | 30551
            | 30563
            | 30569
            | 40002
            | 40009
            | 44001
            | 46004
            | 48044
            | 48052
            | 48054
            | 48060
            | 48061
            | 48064
            | 48071
            | 48072
            | 48075
            | 48077
            | 48084..=48086 => {
                let paths = d
                    .string_data
                    .iter()
                    .map(|s| relative(owner, s))
                    .collect::<Result<Vec<_>>>()?;
                Self::FireExplosion(paths)
            }
            // 5EF088 接收工厂第三个实参。相同的 OBJ 路径也可能使用不同构造方式。
            30070..=30074 => Self::ThunderBolt(ThunderBolt::Interpolate),
            21011 | 24012 | 44002 | 46001 | 48059 | 48082 | 48083 => {
                Self::ThunderBolt(ThunderBolt::Damage)
            }
            23019 | 24013 | 30562 => Self::ThunderBolt(ThunderBolt::Bonus),
            30311 | 48056 | 48070 | 48078 => Self::ThunderBolt(ThunderBolt::EarthQuake(
                EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani")?,
            )),
            _ => Self::Generic,
        })
    }
}
/// 6BBE9B、6BC269、6BEF2B 对 [int data] 共用的按等级插值。43E640 缺项取零。
pub(super) fn level_value(values: &[i32], level: i32, i: usize) -> f64 {
    let get = |slot: usize| values.get(slot).copied().unwrap_or(0);
    crate::random::interpolate_range(
        get(i) as f32,
        get(i + 1) as f32,
        level.wrapping_sub(1),
        get(0).wrapping_sub(1),
    )
}
/// 6BAF4C、6BEED0 都写入 +5D8 内攻击力、首个异常概率和等级，保留 ATK 中的种类和时长。
pub(super) fn interpolate_attack(attack: &mut AttackInfo, level: i32, values: &[i32]) {
    let pair = |i| level_value(values, level, i);
    SetCurrentAttackPower(attack, pair(1) as f32);
    attack.active_status[0].probability = pair(3) as f32;
    attack.active_status[0].level = crate::numeric::truncate_i32(pair(5));
}
impl ThunderBolt {
    /// 按工厂第三个实参选择插值、固定攻击力、加成或地震附层。
    fn install(&self, attack: &mut AttackInfo, level: i32, values: &[i32]) {
        match self {
            Self::Interpolate => interpolate_attack(attack, level, values),
            Self::Damage => SetCurrentAttackPower(attack, level as f32),
            Self::Bonus => SetCurrentAttackBonusRate(attack, level),
            Self::EarthQuake(_) => {}
        }
    }
}
impl Class {
    /// 6B7C06、6BB22B、5EC879 与 6BBDED 使用 +104 挂同一时钟起点的独立动画。
    pub(super) fn attach(
        &mut self,
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
        basic: &mut ObjectAction,
        check: &mut ResourceCheck,
    ) -> Result<()> {
        let clip = match self {
            // 5EBF57 → 4A8C30。ETC 0 的二进制图形效果 6 在 ADBF73 失败，仅结束该层。
            Self::TwinBlade(_) if !doc.motions.is_empty() => AttachedClip::load(
                pvf, owner, &doc.motions[0], 0, 1,
            )?,
            Self::CNVeiledCut => {
                let path = relative(owner, doc.motions.first().context("missing VeiledCut ETC")?)?;
                let Some(clip) = check.animation(pvf, &path)? else { return Ok(()) };
                AttachedClip { path, clip, frame: 0, layer: -1 }
            }
            // 6D21C0、6D2250 和 6BAD6D 都把第一份 ETC 动作挂在主体前一层。
            Self::CNPokeThrowSub | Self::CNVenomExplosion |
            // 6C0740、6C0770 两枚幼龙投射物在基础图层上追加首个 ETC。
            Self::CNBabyDragonFireball | Self::CNBabyDragonNiddle |
            Self::CNBlackRoseBulletRifle | Self::CNZombieEye | Self::CNZombieEyeExplode | Self::CNIceMissile(_) => AttachedClip::load(
                pvf, owner, doc.motions.first().context("missing first ETC motion")?, 0, 1,
            )?,
            // 5EBC0A 将首个附层置于主体后方。实例在最低画质撤下此层。
            Self::CNPoisonMistExplosion | Self::CNSpikeKingGrandWave => AttachedClip::load(
                pvf, owner, doc.motions.first().context("missing PoisonMist layer")?, 0, -1,
            )?,
            // 655544…65558B 的下层和上层属于同一个攻击体。
            // 6AE570 的升天阵依次挂接 ETC 0…2，亦从第一层排起。
            Self::CNSuplexCyclonSub | Self::CNWildCannonSpikeExp(_) | Self::CNIcePillar | Self::CNRisingArea => {
                for (i,name) in doc.motions.iter().enumerate() {
                    basic.attached.push(AttachedClip::load(pvf,owner,name,0,i as i32+1)?);
                }
                return Ok(());
            }
            // 5F820C、5F8231 两层均在主体后方，使用原尺寸和各自的翻转。
            Self::QuakeArea => {
                for name in doc.motions.get(..2).context("missing QuakeArea ETC")? {
                    basic.attached.push(AttachedClip::load(pvf, owner, name, 0, -2)?);
                }
                return Ok(());
            }
            // 639D40 和 64E07B…64E0C2 将前两个 ETC 动画分别挂到第 1、2 层。
            Self::AshenForkSub | Self::CNEarthBreak => {
                for (i, name) in doc.motions.iter().take(2).enumerate() {
                    basic.attached.push(AttachedClip::load(pvf, owner, name, 0, i as i32 + 1)?);
                }
                return Ok(());
            }
            // 603160 的两个独立前后层，顺序源自 60320F、6032FC。
            Self::BluntMasterySub => {
                for (name, layer) in [
                    ("Animation/BluntMasterySub/Sub1.ani", 5),
                    ("Animation/BluntMasterySub/Sub2.ani", -5),
                ] {
                    basic
                        .attached
                        .push(AttachedClip::load(pvf, owner, name, 0, layer)?);
                }
                return Ok(());
            }
            // 63D760 把第一份额外动画作为前景装入。
            Self::ChargeCrashSub => AttachedClip::load(
                pvf,
                owner,
                doc.motions.first().context("missing charge crash layer")?,
                0,
                1,
            )?,
            Self::CNKagelBombSub(_, ground) => {
                // 6CB8E0 按原槽决定地面层。ADE024 缺片只使本层结束，不允许把第三层提前到地面。
                *ground = basic.attached.len()..basic.attached.len();
                for (slot, layer) in [(0, 2), (1, 1), (2, 1)] {
                    let path = relative(owner, doc.motions.get(slot).context("missing bomb layer")?)?;
                    if let Some(clip) = check.animation(pvf, &path)? {
                        basic.attached.push(AttachedClip {path, clip, frame: 0, layer});
                        if slot < 2 {ground.end += 1;}
                    }
                }
                return Ok(());
            }
            Self::TombStone(_) => {
                // 648BFB 从 1 开始依次挂接全部额外层。
                for (i, name) in doc.motions.iter().enumerate() {
                    basic
                        .attached
                        .push(AttachedClip::load(pvf, owner, name, 0, (i + 1) as i32)?);
                }
                return Ok(());
            }
            // 6C87E0、6C8830。附层和主体只占用一份物件及命中记录。
            Self::EyeMissile | Self::CNCrossShoot | Self::ChargedLaser(_) => {
                let layers: &[i32] = match self {
                    Self::EyeMissile | Self::CNCrossShoot => &[1,-1],
                    _ => &[0,0,0],
                };
                for (name,layer) in doc.motions.iter().zip(layers) {
                    basic.attached.push(AttachedClip::load(pvf,owner,name,0,*layer)?);
                }
                return Ok(());
            }
            Self::EyeFloor(..) => AttachedClip::load(pvf,owner,&doc.motions[1],0,0)?,
            Self::Laser(_) => AttachedClip::load(
                pvf,
                owner,
                doc.motions.first().context("missing laser tile")?,
                0,
                0,
            )?,
            Self::LaunchJol { .. } => AttachedClip::load(pvf, owner, &doc.motions[1], 0, -2)?,
            Self::CNCosmoFiendShootingStar(_) | Self::ShootingStar(_) | Self::Void | Self::RedRock | Self::LaunchFluorescent => {
                let name = doc.motions.first().context("missing attached motion")?;
                AttachedClip::load(
                    pvf,
                    owner,
                    name,
                    0,
                    if matches!(self, Self::Void | Self::RedRock | Self::LaunchFluorescent) {
                        1
                    } else {
                        -1
                    },
                )?
            }
            Self::EarthQuake | Self::IceNiddleGroup => {
                let (path, layer) = if matches!(self, Self::EarthQuake) {
                    ("passiveobject/common/animation/earthquakering.ani", -1)
                } else {
                    ("passiveobject/common/animation/iceniddleglow.ani", 1)
                };
                let effect = EffectClip::load(pvf, path)?;
                AttachedClip {
                    path: path.into(),
                    clip: effect.clip,
                    frame: 0,
                    layer,
                }
            }
            _ => return Ok(()),
        };
        basic.attached.push(clip);
        Ok(())
    }
}
impl PassiveObject {
    /// 4AAE9F 的构造声音和派生类的一次性声音都交给场景中的同一对象声道。
    pub(super) fn class_sound(&mut self, name: &str) {
        self.outputs.push((
            self.id,
            self.sound_position(),
            self.motion.right,
            Command::Sound(name.into()),
        ));
    }
    /// 4AAE9F..4AAED8 在首次更新时播放构造器写入 +7C8 的声音，并置位 +7E4。
    fn first_update_sound(&mut self, name: &str) {
        if !self.class_emitted {
            self.class_sound(name);
            self.class_emitted = true;
        }
    }

    /// 646610 非 STUCK 时在接触框的 X、Z 中点和目标 Y 上创建独立命中动画。
    pub(crate) fn contact_effect(&mut self,contact:crate::collision::CollisionBox,target:super::ContactTarget,now:i32)->Result<()>{
        self.twin_impact(contact, &target, now)?;
        self.gaebolg_contact(&target,now)?;
        if matches!(self.definition.class,Class::CNEnergyBall(_)) {
            self.energy_contact(contact,target.position[1],now)?;
        }
        self.emp_contact_effect(&target,now)?;
        let [x, y, z]=target.position;
        self.record_multiple_contact(target.identity);
        // 679BFC…679C6F 对多段直接命中按每个目标单独确定角度、面向和两份图形的先后。
        let mut before=true;
        if self.multiple_contacts.is_some() {
            let origin=self.position();
            before=y<=origin[1];
            let angle=super::projectile_direction(origin,target.position);
            self.motion.right=!(90<angle && angle<270);
            let angle=if self.motion.right{angle}else{180-angle};
            self.gunner_rotation=Some(-crate::global::math::ToRadian(f64::from(angle)) as f32);
        }
        if let Some(clips)=&self.gunner_headshot {
            // 679440 的两份 ANI 独立登记在目标前后，位置读取目标原身高。
            let position = [
                x + if self.motion.right { 15 } else { -15 },
                y,
                z + target.height - 10,
            ];
            for (i, clip) in clips.iter().enumerate() {
                let reference = target.identity.map(|id| super::GraphicReference {
                    object: super::GraphicObject::Network(id),
                    before: (i == 0) == before,
                });
                let mut effect = clip.referenced(now, position, self.motion.right, reference)?;
                SetfRotateAngle(
                    &mut effect.animation,
                    self.gunner_rotation.unwrap_or_default(),
                );
                self.contact_effects.push(effect);
            }
        }
        if self.bead.is_some() {
            self.bead_contact(contact,now)?;
        }
        if matches!(self.definition.class, Class::KallaShadow(_)) {
            self.kalla_explosion(now)?;
        }
        if let Class::BlastBlood(_,Some(clips))=&self.definition.class && z == 0 {
            for clip in clips.iter() {
                self.contact_effects.push(clip.CreatePooledObject(now,target.position,self.motion.right)?);
            }
        }
        if let Class::IllusionWave(_, clip) = &self.definition.class {
            let [x, _, z] = contact.center();
            let mut fx = clip.CreatePooledObject(now, [x, y, z], self.motion.right)?;
            let random =
                crate::random::next_time_random(None, &mut self.random, &mut || now as u32);
            SetfRotateAngle(
                &mut fx.animation,
                crate::random::interpolate_range(-0.8, 0.8, (random % 100) as i32, 99) as f32,
            );
            self.contact_effects.push(fx);
        }
        Ok(())
    }
    /// 684930、66DF20、65ED60、675120 经 +2A0 请求换段。下一次运动前在接触坐标提交，
    /// 不让 05h 在本次飞行 13h 前发出，也不让一次遍历中后面的目标提前使用爆炸 ATK。
    pub(super) fn apply_impact_request(&mut self, now: i32) -> Result<()> {
        if self.additional.tempester.is_some() {
            self.air_missile_contact(now)
        } else if self.short_fuse_contact() {
            self.request_action(ActionTarget::Custom(2), now)
        } else if matches!(self.definition.class, Class::CNBlackRoseBulletGrenade(_)) {
            self.rose_grenade_contact(now)
        } else {
            self.g_bullet_contact(now)
        }
    }

    /// 6B7620 在转入 4AA6D0 前播放破裂动画和声音，接触时的 STUCK 不跳过这一步。
    pub(super) fn class_contact(&mut self, now: i32) -> Result<()> {
        // 6C76F0 在 4AA6D0 之前经 +170(0) 结束。接收席仍须等创建席的 17h。
        if matches!(self.definition.class, Class::CNDarkElfSpiritHunterArrow { .. }) {
            self.request_native_removal()?;
        }
        // 6C99A7 先登记后继，再将包括 STUCK 在内的本次接触交回公共 4AA6D0。
        if matches!(self.definition.class,Class::CNFireBallCommon(..)) {self.contact_created=true;}
        if matches!(self.definition.class, Class::CNSpiralNen(_)) {
            self.spiral_contact()?;
        }
        if self.short_fuse_contact()
            || self.received_state == Some(crate::passive_object::state::FIRST_CUSTOM)
                && (self.additional.tempester.is_some() || self.definition.index == mechanic_gseries::CORONA_BULLET)
            || self.received_state != Some(spitfire_squad_rose::ROSE_DETONATE)
                && matches!(self.definition.class, Class::CNBlackRoseBulletGrenade(_))
        {
            self.pending_impact = true;
        }
        // 6C92E3 先放命中音，再走 4AA6D0。
        if matches!(self.definition.class, Class::CNFallingBone(_)) {
            self.class_sound("BONE_HIT_02");
        }
        // 6CBB40 在 4AA6D0 检查 STUCK 前置 +884，不回拨 6CBC9F 的初始时钟。
        if matches!(self.definition.class, Class::Laser(_)) {
            self.class_emitted = true;
        }
        if let Class::CNDollMasterBubble(clip) = &self.definition.class {
            self.contact_effects.push(clip.CreateDrawOnlyObject(now, self.position(), self.motion.right)?);
            self.class_sound("CLAY_HIT");
        }
        Ok(())
    }

    /// 650FD0 在公共 4AA6D0 之前播放独立的命中效果。
    pub(super) fn class_hit(&mut self) -> Result<()> {
        match &self.definition.class {
            Class::CNNugolBall(_) => self.burst_nugol_ball(self.last)?,
            Class::ChargedLaser(_) => self.class_emitted = true,
            Class::WaveSpinArea(_) => self.wave_spin_hit()?,
            Class::MountSub(_) => self.class_sound("CV_HIT_FIN"),
            Class::FlameStrike(_) => self.class_sound("FLAMES_HIT"),
            // 60FF20 在非 STUCK 的成功回调中播放，再进入公共 4AA6D0。
            Class::CNAuxoRoot => self.class_sound("TRAP_GRASS_HIT"),
            // 648C49 将成功命中音效写入 +7C8。
            Class::TombStone(_) => self.class_sound("TOMBSTONE_DROP"),
            // 6BBBDD 先移出普通销毁粒子，6BBA40 仅在命中回调中交给场景一次。
            Class::RedRock if !self.rock_hit => {
                self.emit_destroy_particle()?;
                self.rock_hit = true;
            }
            _ => {}
        }
        Ok(())
    }
    /// 627AA4..627BB0 只接受地面活动对象。先用 +42C 设置状态，同一目标只登记一次。
    pub fn bind_vine(
        &mut self,
        target: &mut crate::character::runtime::CharacterRuntime,
    ) -> Result<()> {
        use crate::character::state::CharacterState;
        if GetZPos(target) != 0
            || matches!(
                GetState(&target.action),
                CharacterState::Jump | CharacterState::JumpAttack
            )
        {
            return Ok(());
        }
        let Some(id) = target.network_identity else {
            return Ok(());
        };
        if let Some(binding) = self.register_vine(id) {
            binding.apply(target)?;
        }
        Ok(())
    }
    /// 627AA4 的地面检查由受击方完成，角色和怪物共用物件上的目标列表。
    pub(crate) fn register_vine(&mut self, id: Identity) -> Option<VineBinding> {
        if !matches!(self.definition.class, Class::EntangleVine(_)) || self.dead {
            return None;
        }
        self.class_sound("TIE_VINE");
        let binding = VineBinding {
            target: id,
            source: self.local_identity(),
            parent: self.owner,
            ended: false,
        };
        if !self.vine_targets.iter().any(|t| t.target == id) {
            self.vine_targets.push(binding);
        }
        Some(binding)
    }
    /// 6CB990 的火星由爆炸本身发射。是否需要推进粒子与谁负责命中无关。
    pub(crate) fn character_native_particles(&self) -> bool {
        matches!(self.definition.class, Class::CNKagelBombSub(..))
            || self.target_controlled_field() || self.napalm_aura().is_some()
    }

    /// 原生物件共用 CNRDParticle 的发射时钟、方向、随机和公共场景消费者，粒子不复制物件命中。
    pub(crate) fn native_particles(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        let point = self.position();
        if self.dead { return Ok(()); }
        if self.additional.napalm.is_some(){self.napalm_particles(scene,now)?;}
        if self.hurricane.is_some() { self.hurricane_particles(scene,now)?; }
        self.flash_particles(scene,now)?;
        self.steam_particles(scene,now)?;
        match &self.definition.class {
            // 6C7852…6C792C 严格越过间隔时只登记一份独立 ETC 0，坐标保留在本帧。
            Class::CNDarkElfSpiritHunterArrow { trail, trail_interval, .. } => {
                let last = self.next_visual.unwrap_or(self.motion.spawn.at);
                if now.wrapping_sub(last) > *trail_interval {
                    scene.animation(&trail.path, &trail.clip, point, now)?;
                    self.next_visual = Some(now);
                }
            }
            Class::CNDropBomb(r) => {
                if let Some(source) = &r.tail {
                    let clock = self.vehicle_emitter.get_or_insert_with(|| Box::new(scene.emitter(self.motion.spawn.at)));
                    let [x, y, z] = point;
                    scene.emit_following(source, clock, [x, y, z + 70], now, None)?;
                }
            }
            Class::CNNugolBall(r) if self.received_state == Some(nugol_ball::NUGOL_FLYING) => {
                let clock = self.vehicle_emitter.get_or_insert_with(|| Box::new(scene.emitter(self.motion.spawn.at)));
                scene.emit_directed(&r.trail, clock, point, self.motion.right, now, None)?;
            }
            Class::CNPoisonBug(source) => {
                // 6CCE00 安装 50 毫秒；6CCD10 到期重置同一发射器后只调用一次 +5C。
                let clock = self.vehicle_emitter.get_or_insert_with(|| Box::new(scene.emitter(self.motion.spawn.at)));
                if now.wrapping_sub(self.last_class_reset) >= 50 {
                    self.last_class_reset = now;
                    clock.restart(now);
                    // 456940 → +12C；93BDA0 的 0/1 分支分别固定向左、向右，不读取当下怪物朝向。
                    scene.emit_directed(source, clock, point, self.level != 0, now, None)?;
                }
            }
            Class::CNKagelBombSub(groups, _) if !self.class_emitted => {
                for group in groups {
                    scene.emit_at(group, point, self.motion.right, now)?;
                }
                self.class_emitted = true;
            }
            Class::AraclothoMissile(source) => {
                let [x, y, z] = point;
                let clock = self.vehicle_emitter.get_or_insert_with(|| Box::new(scene.emitter(self.motion.spawn.at)));
                scene.emit_following(source, clock, [x + if self.motion.right { -24 } else { 24 }, y, z], now, None)?;
            }
            // 6B94DF…6B956C 只有在空中才调用两个发射器，已发出的粒子继续独立播放。
            Class::CNFireMissile(..) => {
                for stream in &mut self.motion_emitters {
                    stream.enabled = point[2] > 0;
                    crate::global::particle::SetCNRDObjectParticlePos(stream, point);
                }
            }
            Class::EarthFire(source) => {
                let clock = self
                    .vehicle_emitter
                    .get_or_insert_with(|| Box::new(scene.emitter(now)));
                scene.emit_following(source, clock, point, now, None)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 只创建一次派生类的发射器。6B8610 的默认粒子比例为百分之百。
    pub(super) fn start_class(&mut self) -> Result<()> {
        self.start_bone();
        self.start_nugol_ball()?;
        self.start_nugol_needle()?;
        self.start_c4()?;
        self.start_sniping_hit()?;
        self.start_flash_mine()?;
        self.start_grenade();
        self.start_emp()?;
        self.start_gaebolg()?;
        self.start_sunken()?;
        self.start_falling_stone()?;
        self.start_overgrowth()?;
        self.start_temporary();
        self.start_cloud()?;
        self.start_meteor()?;
        self.start_bubble()?;
        self.start_nen_guard()?;
        self.start_steam()?;
        self.start_flame()?;
        self.start_storm()?;
        self.start_potion()?;
        self.start_halloween()?;
        self.start_enhanced()?;
        self.start_decoy()?;
        if let Some(max)=self.darksteel_max_durability(){self.hp=Some(max);}

        // 6553F0 与 5EB930 均写固定攻击、关闭攻击停顿并对主体调用 4BA080(3)。
        if matches!(self.definition.class,Class::BroomSpinCrash(_) | Class::CNSuplexSub(_)) {self.apply_native_damage_parameter();}
        // 5EC350 和 5EBA90 只设置构造攻击力及 +214，保留主体和附层各自的翻转属性。
        if matches!(
            self.definition.class,
            Class::CNPokeThrowSub | Class::CNDragonSpearExplosion
        ) {
            self.native_hit_pause = Some(false);
            if let Some(attack) = &mut self.attack {
                SetCurrentAttackPower(attack, self.level as f32);
            }
        }
        match &self.definition.class {
            // 6C9A7B 调 BC7400 截断百分比再安装主体和独立起手时钟。
            Class::CNFireBallCommon(..) => {
                let ints = &self.definition.document.int_data;
                let scale = GetUniformVelocity(ints[0] as f32, ints[1] as f32, self.level, 25)
                    as f32
                    * 0.01;
                self.scale_motion(scale)?;
                self.class_sound("NEN_BEGIN");
            }
            Class::CNSpikeKingGrandWave=>self.class_sound("AIR_SWORD"),
            // 5EC950、5F8207 关闭物件命中停顿，固定攻击用构造参数，只有主体双轴展开。
            Class::QuakeArea => {
                self.apply_native_damage_parameter();
                self.class_sound("SAJAHU_SPREAD");
            }
            // 65553B、65557F 通过 4BA080 分别覆盖主动画和两个附层，碰撞仍属于一个物件。
            Class::CNSuplexCyclonSub => {
                self.animation.as_mut().context("missing SuplexCyclonSub motion")?.set_flip_type(3);

            }
            // 65A194 主体双轴展开。65A808 只把第四附层的运行时枚举写成 4。
            Class::CNWildCannonSpikeSub => {
                self.animation.as_mut().context("missing WildCannonSpikeSub motion")?.set_flip_type(3);
            }

            Class::CNIcePillar=>self.class_sound("ARCTICF_ICE_IN"),
            // 655160 的创建参数是半径，不能写入固定伤害。双轴翻转只作用于显示。
            Class::CNStrongestLowKickSub => {
                self.animation.as_mut().context("missing StrongestLowKickSub motion")?.set_flip_type(3);
                self.scale_motion((f64::from(self.level) * f64::from(0.004032258_f32)) as f32)?;
            }
            // 64E06C → 4BA080 仅在没有 ETC 时覆盖主体全部帧。两种对象各自只保留一套命中记录。
            Class::CNEarthBreak if self.definition.document.motions.is_empty() => {
                self.animation.as_mut().context("missing earth break motion")?.set_flip_type(3);
            }
            // 5EBEF0 清 +214、写 +5EC，主动画和 ETC 均不额外翻转。
            Class::TwinBullet(_) | Class::TwinBlade(_) => {
                self.attack.as_mut().context("missing TwinGunblade ATK")?.damage = self.level as f32;
            }
            Class::CNVeiledCut => {
                self.native_hit_pause = Some(false);
                self.attack.as_mut().context("missing VeiledCut ATK")?.damage_bonus = self.level;
            }
            // 64D970、5F874B 将定点创建参数写入 +5DC，不覆盖动作翻转。
            Class::CNBlockBusterSub(..) | Class::CNGraspHandOfAnger => {
                self.attack.as_mut().context("missing stationary ATK")?.damage=self.level as f32;
            }
            // 64DDF0 只设置 +5EC，原主动画未调用 4BA080。
            Class::CNClosePunchSub => {
                self.attack.as_mut().context("missing ClosePunchSub ATK")?.damage_bonus=self.level;
            }
            // 6333E0 安装第零个附层；6331C0 只在首槽为一时覆盖创建方向。
            Class::SweepingLegOfLotus(layer) => {
                self.attached.push(layer.start(self.last, 0.)?);
                self.team = Some(100);
                if self.definition.document.int_data.first() == Some(&1) {
                    self.motion.right = false;
                }
            }
            // 6D21C0 使用工厂实参写入绝对攻击力，6D2250 的致盲只使用原始异常槽。
            Class::CNZombieEye => self.attack.get_or_insert_with(AttackInfo::default).damage = self.level as f32,
            Class::CNZombieEyeExplode => self.attack.get_or_insert_with(AttackInfo::default).damage = 0.,
            Class::CNDropBomb(r) => {
                // 663572…6635BE 写 Z 初速和加速度，交给公共移动和碰撞。
                self.motion.velocity[2] = r.motion[0] as f32;
                self.z_acceleration = Some(r.motion[1]);
            }
            Class::CNSpiritHigherWaterIce(ice) => self.attached.push(ice.appear.start(self.last, 0.)?),
            Class::CNFlyBombSub(layers) => {
                self.attack.get_or_insert_with(AttackInfo::default).damage = self.level as f32;
                for (i, layer) in layers.iter().enumerate() {
                    let mut sub = layer.start(self.last, 0.)?;
                    sub.ground = i < 2;
                    self.attached.push(sub);
                }
                self.class_sound("SAJAHU_SPREAD");
            }
            Class::CNDarkSteelLightning(layers) => {
                for layer in layers { self.attached.push(layer.start(self.last, 0.)?); }
            }
            Class::CNCosmoFiendAdorGeneratorExp | Class::CNDarkSteelShootingStarExp => {
                for path in [
                    "passiveobject/common/particle/shootingstarexpsmoke.ptl",
                    "passiveobject/common/particle/shootingstarexp.ptl",
                    "passiveobject/monster/cosmofiend/particle/shootingstarexp.ptl",
                ] {
                    self.outputs.push((self.id, self.position(), self.motion.right,
                        Command::AttachedParticle(path.into())));
                }
            }
            // 6B5957 模式 2 跳过角色反馈，6B598B 的第三项直接播放 SHOUTING。
            Class::Blast(clips) if matches!(self.level, 1..=3) => {
                if self.level == 2 && self.master.is_none() {
                    return self.destroy();
                }
                for clip in clips {
                    self.attached.push(clip.start(self.motion.spawn.at, 0.)?);
                }
                // 6B59A9 的模式 3 先由 +2EC → 43E480 关闭攻击，再播放同一声音。
                if self.level == 3 { self.attack_enabled = false; }
                self.class_sound(if self.level == 1 { "LEVEL_UP" } else { "SHOUTING" });
            }
            // 63D6B0、5ECCB0 只改实例的 ATK 副本。
            Class::GrabBlastBlood(clips) | Class::OutRageFloor(clips,_) | Class::BlastBlood(clips,_) => {
                for (index, clip) in clips.iter().enumerate() {
                    // 63D106..63D170 的后三层及 63D470 的准备附层，+104 第六个参数为 1。
                    let ground = matches!((self.definition.index, index), (20009, 2..) | (20031, 0));
                    clip.addCustomAnimation(&mut self.attached, self.motion.spawn.at, ground)?;
                }
                self.attack.as_mut().context("missing blood blast attack")?.damage = self.level as f32;
            }
            Class::BloodyRave | Class::StandAloneWave => {
                self.attack.as_mut().context("missing swordman attack")?.damage_bonus=self.level;
            }
            Class::OutRageBlood(_) | Class::ReleaseWave | Class::ChargeCrashSub | Class::BluntMasterySub | Class::HopSmashSub(_) | Class::AshenForkSub => {
                // 602FF5 → 5EC9D0 也用创建参数写固定伤害。
                self.attack
                    .as_mut()
                    .context("missing impact attack")?
                    .damage = self.level as f32;
                // 639DF3 写入 +7C8，639CF3 调用的 4AAE9F 只在首次更新播放。
                if matches!(self.definition.class, Class::AshenForkSub) {
                    self.class_sound("SAJAHU_SPREAD");
                }
            }
            Class::DashAttackMultiHitSub | Class::GuardWave | Class::GoreCross | Class::IllusionMelee | Class::IllusionWave(..) => {
                self.attack
                    .as_mut()
                    .context("missing dash attack")?
                    .damage_bonus = self.level;
            }
            Class::VaneSlash(data) => {
                self.attached.push(data.0.start(self.motion.spawn.at, 0.)?);
                self.attack.as_mut().context("missing vane attack")?.damage_bonus=self.level;
            }
            // 643CB0 初次伤害为创建参数，初次攻击开放至主体第二帧后 50 毫秒。
            Class::HundredSword(clips) => {
                self.attack.as_mut().context("missing hundred sword attack")?.damage = self.level as f32;
                let now = self.motion.spawn.at;
                // 643D36、643D4B 分别设置基础动作与第零附层，不能修改共享 ANI。
                let body = self.animation.as_mut().context("missing hundred sword clip")?;
                body.set_flip_type(3);
                let mut layer = clips[0].start(now, 0.)?;
                layer.clock.set_flip_type(3);
                self.attached.push(layer);
                self.last_class_reset = -1;
            }
            // 6D22E0 的 +87C 是相对主体动画起点的时间。
            Class::CNBoomerang { .. } => self.last_class_reset = 0,
            // 6CB8A0 设置首次更新音效。6CB8E0 在爆炸物实例上另设一次音效。
            Class::CNKagelBomb(..) => self.class_sound("THROW_BOMB"),
            Class::CNKagelBombSub(..) => self.class_sound("BOMB_EXPLOSION"),
            Class::KallaShadow(_) => self.class_sound("KALA_THROW"),
            Class::KallaFire(layers) => {
                self.attack.as_mut().context("missing Kalla fire ATK")?.damage = self.level as f32;
                self.attached.push(layers[0].start(self.motion.spawn.at, 0.)?);
            }
            Class::CNFireMissile(trails, _) => {
                for source in trails {
                    let stream = crate::particle_scene::MotionEmitter::new(
                        source, self.position(), 1., self.motion.spawn.at,
                    );
                    crate::global::particle::AddParticleObject(stream, &mut self.motion_emitters);
                }
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    level_value(&self.definition.document.int_data, self.level, 1) as f32;
                self.class_sound("SIZZLE_CREATE");
            }
            Class::EarthFire(_) => {
                // 61861A、6186D3 的有时限构造。6B77E0 先插值，再以 2000 为模作随机偏移。
                let data = &self.definition.document.int_data;
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    level_value(data, self.level, 1) as f32;
                let duration = level_value(data, self.level, 3) as f32
                    + (self.random.next_value() % 2000) as f32
                    - 1000.;
                self.last_class_reset = self
                    .motion
                    .spawn
                    .at
                    .wrapping_add(duration as i32)
                    .wrapping_add(100);
                self.start_object_loop("EARTHFIRE_LOOP");
            }
            Class::RedRock => {
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    level_value(&self.definition.document.int_data, self.level, 1) as f32;
                self.class_sound("THROW_FIRELOCK");
            }
            Class::LaunchJol { .. } => self.class_sound("LANTURN_FIRE"),
            Class::CNEnergyBall(_) => {
                self.received_state = Some(fighter::ENERGY_FLYING);
                self.class_sound("NEN_BEGIN");
            }
            Class::CNThrowSand => self.class_sound("SAND_SPREAD"),
            Class::CNVenomExplosion => self.class_sound("VM_CRASH"),
            Class::CNSpiralNen(_) => self.attack.as_mut().context("missing SpiralNen attack")?.damage_bonus=self.level,
            Class::MountSub(_) => {
                // 651019..65105C 将整数创建参数写入两份受保护的攻击力。
                self.attack.get_or_insert_with(AttackInfo::default).damage = self.level as f32;
            }
            Class::GhoulSkullBombSub(clips) => {
                if GetZPos(self) == 0 {
                    for clip in clips {
                        let now = self.motion.spawn.at;
                        let mut clock = CreateAnimation(clip.clip.clone(), now)?;
                        ProcAnimation(&mut clock, now)?;
                        self.attached.push(AttachedAnimation {
                            offset: [0; 2],
                            scale: 1.,
                            ground: false,
                            path: clip.path.clone(),
                            clock,
                            layer: clip.layer,
                        });
                    }
                    self.attached.sort_by_key(|a| a.layer);
                }
                // 6BA612 和 6BA64C 传入的前两项为 PVF 绝对路径。
                for path in self.definition.document.string_data.iter().take(2) {
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::Particle(path.clone(), [0; 3]),
                    ));
                }
                self.class_sound("BOMB_EXPLOSION");
            }
            Class::CNDollMasterBubble(_)=>self.class_sound("CLAY_SHOOT"),
            Class::CNForceField(_)=>self.class_sound("FORCE_FIELD_CIRCLE"),
            Class::EarthQuake => self.class_sound("TAU_CRASH"),
            Class::DendroidNeedle => self.class_sound("DENDROID_DRIVE_02"),
            Class::MagicMirrorObserver(..) => self.mirror=Some(Default::default()),
            // 6CE56F 将创建参数左移两位后写入 +238 的浮点伤害字段。
            Class::MagicMirrorSpark => {
                self.attack.as_mut().context("missing MagicMirrorSpark ATK")?.damage = (self.level << 2) as f32;
            }
            Class::CNToyEraser(_) => self.play_motion_sound(0,"THROW_GRENADE_LOOP"),
            Class::CNBlizzard(_) => self.start_blizzard()?,
            Class::CNIceMissile(_) => self.start_ice_missile()?,
            Class::DroppingRock(variants) => {
                let clip = variants.get(usize::try_from(self.level)?).context("invalid rock variant")?;
                self.install_motion(clip.path.clone(), Some(clip.clip.clone()), self.last)?;
                self.z_acceleration = Some(-1200);
                ensure!(self.definition.document.int_data.get(self.level as usize).is_some(), "missing rock damage");
                self.rock_contact(None);
            }
            // 6CA503 保存起始高度并写入 Z 速度。
            Class::Cage(_) => self.start_cage()?,
            Class::GrabLegOfLotus(_) => {
                self.origin_height = GetZPos(self);
                self.motion.velocity[2] = -750.;
                self.class_sound("TRAP_OCTOPUS_SWING");
            }
            Class::PierceHeadLegOfLotus => {
                self.origin_height = GetZPos(self);
                self.z_acceleration = Some(-3000);
                self.class_sound("LOTUS_THRUST");
            }
            Class::SunBurst(_) => self.class_sound("SUN_BURST"),
            Class::BlackHole(_) => self.start_black_hole()?,
            Class::Void => {
                self.attack
                    .get_or_insert_with(AttackInfo::default)
                    .damage_bonus = self.level;
                self.class_sound("VOID");
            }
            Class::IceWaveUp | Class::IceWave(_) => self.class_sound("G_ICEWAVE_MOVING"),
            Class::FireWaveBig(back) => {
                self.attached.push(back.start(self.motion.spawn.at, 0.)?);
            }
            Class::IceNiddleGroup => {
                let values = &self.definition.document.int_data;
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    level_value(values.get(1..).unwrap_or_default(), self.level, 1) as f32;
                self.class_sound("ICE_NIDDLE_HIT");
            }
            Class::DangerousGas {
                path,
                status,
                table,
            } => {
                let attack = self.attack.get_or_insert_with(AttackInfo::default);
                SetCurrentAttackPower(
                    attack,
                    level_value(&self.definition.document.int_data, self.level, 1) as f32,
                );
                // 6B72DC 合并创建者等级和传入等级。时长与参数按未合并的等级查询，概率沿用原槽。
                let defaults = status.parameters(table, self.level, 0);
                for slot in &mut attack.active_status {
                    if !slot.is_empty() {
                        slot.level = self.source_level.wrapping_add(self.level);
                        slot.duration = defaults.duration;
                        slot.parameters.clone_from(&defaults.parameters);
                    }
                }
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::GasParticle(path.clone()),
                ));
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound("CLOUD_KILL_LOOP".into()),
                ));
            }
            Class::ShootingStar(impact) | Class::CNCosmoFiendShootingStar(impact) => {
                if matches!(self.definition.class,Class::ShootingStar(_)) {self.falling = Some(Falling::ShootingStar(impact.clone()));}
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    level_value(&self.definition.document.int_data, self.level, 1) as f32;
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound("SSTAR_DROP".into()),
                ));
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::AttachedParticle(
                        "passiveobject/common/particle/shootingstarfire.ptl".into(),
                    ),
                ));
            }
            Class::ShootingStarExplosion | Class::CNCosmoFiendShootingStarExp(..) => {
                self.attack.get_or_insert_with(AttackInfo::default).damage =
                    level_value(&self.definition.document.int_data, self.level, 1) as f32;
                if matches!(self.definition.class,Class::ShootingStarExplosion) {self.falling = Some(Falling::Explosion);}
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound("SSTAR_HIT".into()),
                ));
                for path in [
                    "shootingstarexpsmoke",
                    "shootingstarexp",
                    "shootingstarexpetc",
                ] {
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::AttachedParticle(format!(
                            "passiveobject/common/particle/{path}.ptl"
                        )),
                    ));
                }
            }
            Class::SnowFall => {
                if GetZPos(self) > 0 {
                    let speed = *self
                        .definition
                        .document
                        .int_data
                        .first()
                        .context("missing snow speed")?;
                    self.motion.velocity[2] = -(speed as f32);
                }
                self.falling = Some(Falling::SnowFall);
            }
            Class::TombStone(skill) => {
                // 648C70 至 648F9A 按创建等级安装魔法伤害及诅咒四项属性。
                let value = |column| crate::global::skill::GetLevelData(skill, column, self.level, None);
                let atk = self.attack.as_mut().context("missing tombstone attack")?;
                SetCurrentAttackPower(atk, value(3) as f32);
                let status = &mut atk.active_status[0];
                status.level = value(4);
                status.probability = value(5) as f32 * 0.1;
                status.duration = value(6);
                status.parameters = vec![value(7); 4];
            }
            Class::ThunderBolt(mode) => {
                // 6BF3B9、6BF3D4 仅对这两种符咒在首轮更新时选一次主体。
                if let Some(variants) = &self.definition.thunder_variants {
                    let draw = crate::random::next_time_random(None, &mut self.random, &mut || {
                        self.last as u32
                    }) % 3;
                    if draw != 0 {
                        let v = &variants[draw as usize - 1];
                        let mut clock = CreateAnimation(v.clip.clone(), self.last)?;
                        self.pending_frames = ProcAnimation(&mut clock, self.last)?;
                        self.motion_path = Some(v.path.clone());
                        self.animation = Some(clock);
                    }
                }
                mode.install(
                    self.attack.get_or_insert_with(AttackInfo::default),
                    self.level,
                    &self.definition.document.int_data,
                );
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound("THUNDER_STRIKE".into()),
                ));
            }
            Class::FireExplosion(paths) => {
                // 6B91E8 保留首个整数为正时的 ATK 数值，否则按创建参数写入浮点伤害。
                if self
                    .definition
                    .document
                    .int_data
                    .first()
                    .copied()
                    .unwrap_or(0)
                    <= 0
                {
                    self.attack.get_or_insert_with(AttackInfo::default).damage = self.level as f32;
                }
                let sound = match self.definition.index {
                    0x56c2 => "NAPALM_EXPLOSION",
                    0x59f0 => "ASTORM_EXP_LIGHT",
                    0x56ca => "BOMB_03",
                    _ => "FIRE_EXPLOSION_CREATE",
                };
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound(sound.into()),
                ));
                for path in paths {
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::AttachedParticle(path.clone()),
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 5F5219..5F5293 仅有 PTL 时运行。寿命最后 300 毫秒转入第八帧，此前在第七帧回到第三帧。
    fn advance_void(&mut self, now: i32) -> Result<()> {
        let Some(doc) = &self.particle else {
            return Ok(());
        };
        let Some(clock) = &mut self.animation else {
            return Ok(());
        };
        let Some(frame) = GetAnimationFrameIndex(clock) else {
            return Ok(());
        };
        let end = doc.life.unwrap_or_default().wrapping_sub(300);
        let target = if self.motion.elapsed_ms(now) >= end {
            if frame >= 8 {
                return Ok(());
            }
            8
        } else if frame == 7 {
            3
        } else {
            return Ok(());
        };
        // 4F87CC 和 4A6EB1 在判交及绘制前经 ADABE0 取当帧，定位后不可留下帧号 −1。
        clock.sample_elapsed(GetFrameStartTime(clock, target), now)?;
        if let Some(sub) = AttachedAnimation::layer_animation_mut(&mut self.attached, 1) {
            sub.sample_elapsed(GetFrameStartTime(sub, target), now)?;
        }
        Ok(())
    }
    /// 6B89B0 将发射器原点更新到主体。6B8A64、6BF582 在主体结束时提交销毁。
    pub(super) fn update_class(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
        map:Option<&crate::world::CNRDMap>,
        bodies:&[MovementBody],
        source: Option<&crate::skill::SkillSource<'_>>,
    ) -> Result<()> {
        let frame = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a));
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        let controls = !self.remote || self.peer_id.is_none();
        if matches!(self.definition.class,Class::CNSingleIceWave(..)) {
            return self.advance_summoner_water(now);
        }
        if matches!(self.definition.class,Class::CNWildCannonSpikeExp(_)){
            return self.advance_spike(now,finished);
        }
        if self.additional.twin.is_some() { return self.advance_twin(now); }
        if self.additional.extruder.is_some() {return self.advance_extruder(now,finished,effects,map,source);}
        if matches!(self.definition.class,Class::CNTyphoonSub(_)) {
            return self.advance_typhoon(now,finished);
        }
        if matches!(self.definition.class,Class::CNNenFlowerBlast(_)) {
            return self.update_nen_blast(now,map,finished);
        }
        if matches!(self.definition.class,Class::CNThrowSand | Class::CNEnergyBall(_)) {
            return self.advance_fighter_projectile(finished, now);
        }
        // 652530 只由控制端在主体结束时注销，接收端等待同一物件号的销毁通知。
        if controls && finished && matches!(self.definition.class, Class::CNPoisonMasteryBlood) {
            return self.destroy();
        }
        // 659D10 的 21028 没有 OBJ 销毁标签，主体动画结束由派生类回收。
        if matches!(self.definition.class,Class::CNVenomExplosion) && finished {
            return self.destroy();
        }
        if matches!(self.definition.class,Class::CNEnergyField){
            return self.advance_energy_field(now,finished,frame);
        }
        // D61D0C+194 → 684CE0 以出生时启动的 300 毫秒计时器为准。
        if matches!(self.definition.class, Class::CNTreadShootSub) && now.wrapping_sub(self.motion.spawn.at) >= 300 {
            return self.destroy();
        }
        if self.advance_nugol_ball(now,finished)? {return Ok(());}
        if self.advance_c4(now,finished)? {return Ok(());}
        if self.advance_sniping(now,map)? {return Ok(());}
        if self.advance_flash(now,finished)? {return Ok(());}
        if matches!(self.definition.class, Class::CNCrossShoot) {self.advance_cross_shoot();}
        if self.additional.g0.is_some() { return self.advance_g0(now); }
        if matches!(self.definition.class, Class::CNGaebolgPunch(_)) { return self.advance_gaebolg(now); }
        if matches!(self.definition.class, Class::CNEmp(_) | Class::CNEmpLightningHit(_) | Class::CNEmpBombSub(_) | Class::CNEmpBombExp(_)) && self.advance_emp(now,effects)? {return Ok(());}
        if self.definition.index==mechanic_gseries::CORONA_BULLET {return self.advance_g_bullet(now,finished);}
        if self.advance_rose_grenade(now,finished)? {return Ok(());}
        if matches!(self.definition.class,Class::CNNapalmBomb(_) | Class::CNNapalmBombExplosion(_)) {
            self.advance_napalm(now,finished)?;
            return Ok(());
        }
        if self.advance_grenade(now,finished)? {return Ok(());}
        self.advance_sunken()?;
        // 663434…663453 仅在首次更新时调用 +118。
        if matches!(self.definition.class, Class::CNDropBomb(_)) && !self.class_emitted {
            self.class_sound("BOMB_DROP");
            self.class_emitted = true;
        }
        // 6D0290 控制端在火焰波动画结束后注销。
        if matches!(self.definition.class, Class::CNSpriitHigherFireWave) && finished && self.native_controls(){return self.destroy();}
        if matches!(self.definition.class,Class::CNSwordRain(_)){return self.advance_sword_rain(now,effects);}
        if matches!(self.definition.class,Class::CNSpikeKingLaserManager(_)){return self.advance_king_laser(now,effects,map);}
        if let Class::CNFireBallCommon(clip,_) = &self.definition.class && self.visual_index==0 {
            let mut burst=clip.CreateDrawOnlyObject(now,self.position(),self.motion.right)?;
            burst.scale=self.body_scale();
            effects.push(burst);
            self.visual_index=1;
        }
        if matches!(self.definition.class,Class::CNIcePillar) && finished && self.native_controls() {return self.destroy()}
        if matches!(self.definition.class,Class::CNSpikeKingGrandWave)
            && let Some((next,interval,_))=&mut self.hit_reset && now.wrapping_sub(*next)>=0 {
            self.history.reset_for_attack();
            *next=now.wrapping_add(*interval);
        }
        if matches!(self.definition.class, Class::CNSpiritHigherWaterIce(_) | Class::CNSpriitHigherLightThunder(_)) {
            return self.advance_higher_spirit(now, effects, finished);
        }
        if matches!(self.definition.class,Class::CNDarkSteelDarkCloud(_)){self.advance_darksteel_cloud(now,map,bodies)?;}else{self.advance_cloud(now)?;}
        self.advance_meteor(now)?;
        self.advance_bubble(now)?;
        self.advance_nen_guard(now)?;
        if matches!(self.definition.class, Class::CNSpiralNen(_)) && self.additional.reset_due(now) {
            self.history.reset_for_attack();
        }
        self.advance_steam(now)?;
        self.advance_flame(now,effects)?;
        self.advance_storm(now,effects)?;
        if self.mage_device.is_some() {self.advance_device(now,effects)?;}
        self.advance_halloween()?;
        self.advance_enhanced(now,effects)?;
        self.advance_chaser(now,effects)?;
        self.advance_broom_crash(now,effects)?;
        self.advance_darksteel_steel(now,effects,map,bodies)?;
        self.advance_mantis(now, effects, map, bodies)?;
        if self.creature_motion.is_some(){ self.advance_creature(now,map,bodies)?; }
        if self.dead { return Ok(()) }
        self.emit_independent(now, effects)?;
        match &self.definition.class {
            // 655850 取所有帧攻击框的最大宽度，655F2A 仅对新建的尘土实例应用其百分数。
            Class::CNSuplexSub(dust) => {
                if !self.class_emitted {
                    let body = self.animation.as_ref().context("missing SuplexSub motion")?;
                    let width = body.clip.frames.iter().flat_map(|f| &f.attack_boxes)
                        .map(|b| b[3]).max().unwrap_or_default();
                    super::grappler::emit(self,&dust[2..],width,now,effects)?;
                    // 656608→655BB0。只有第二个强化附层由 655D09 运行时指定双轴翻转。
                    if self.body_scale() > 1. {
                        for (i, clip) in dust[..2].iter().enumerate() {
                            let mut effect = clip.CreateDrawOnlyObject(now, self.position(), self.motion.right)?;
                            effect.scale = width as f32 / 348.;
                            if i == 1 { effect.animation.set_flip_type(3); }
                            effects.push(effect);
                        }
                    }
                    self.class_emitted = true;
                }
                // 656628…656644 在两端根据本地主体结束位回收，独立图形留在场景中。
                if finished { self.destroy()?; }
            }
            // 64F250、6554D0、655500 和 655E90 均在当前动作结束时注销。
            Class::CNHoldUpSub | Class::CNSuplexCyclonSub | Class::CNGrabCannonSub if finished => self.destroy()?,
            // 5ECCF8 和 6BCA8D 分别写入 D4CAB0 和 DCAC54，收包实例也走相同的首次更新。
            Class::DashAttackMultiHitSub => self.first_update_sound("THRUST_BEAMS"),
            Class::SnowFall => self.first_update_sound("R_SNOW_SLIDE"),
            // 6D20A0 首次更新播放声音，只有创建席在主体播完后注销。
            Class::CNZombieEyeExplode => {
                if !self.class_emitted {
                    self.class_emitted = true;
                    self.class_sound("ZOMBIE_EYEEXPLOTION");
                }
                if controls && finished { self.destroy()?; }
            }
            // 6B9EB0 独立图形不跟随之后的移动，+87C 的 dirt 注销后控制端才销毁攻击实体。
            Class::CNForceField(clips)=>{
                let duration=clips[0].clip.duration_ms();
                if !self.class_emitted {
                    for clip in clips.iter(){effects.push(clip.CreateDrawOnlyObject(now,self.position(),true)?);}
                    self.class_emitted=true;
                    self.last_class_reset=now;
                }else if frame==Some(1)&&!self.field_fired{
                    self.class_sound("FORCE_FIELD_FIRE");
                    self.field_fired=true;
                }
                if controls && now.wrapping_sub(self.last_class_reset)>=duration {self.destroy()?;}
            }
            // 6091F0 先执行公共推进，再用主体结束位回收对象；不等附层结束。
            Class::CNFlyBombSub(_) |Class::CNThrowWebByMonster(_) if finished => self.destroy()?,
            Class::CNCosmoFiendAdorGeneratorExp | Class::CNDarkSteelShootingStarExp if finished => self.destroy()?,
            Class::Hellbenter(..) => self.advance_column(now,frame,finished)?,
            Class::VaneSlash(_) => self.advance_vane(now)?,
            Class::KallaFire(_) => self.advance_kalla(now)?,
            // 6B52C0、6B59D3。第一层注销后由控制端广播销毁，副本等待原 17h。
            Class::Blast(_) if matches!(self.level, 1..=3) && controls
                && !self.attached.iter().any(|layer| layer.layer == -1) =>
            {
                self.destroy()?;
            }
            // 6CEC3D、6CE55D 分别比较独立计时器和火花的当前帧。
            Class::MagicMirrorObserver(duration,..) if now.wrapping_sub(self.motion.spawn.at)>=*duration => self.destroy()?,
            Class::MagicMirrorSpark if frame.is_some_and(|f|f>=4) => self.destroy()?,
            // 639CF0 使用第一份附加动画的结束位。
            Class::CircleDisenchant => self.destroy()?,
            Class::DroppingRock(_) | Class::CNBlizzard(_) if controls && GetZPos(self) <= 0 => self.destroy()?,
            Class::CNBlizzard(_) => self.advance_blizzard(),
            Class::CNIceMissile(_) => self.advance_ice_missile(),
            Class::GrabLegOfLotus(_) => self.advance_leg(now)?,
            Class::AshenForkSub if self.class_emitted => self.destroy()?,
            // 64E020 在 4AAE90 返回后只看主体 +168 的结束位，两端各自执行 +170(0)。
            Class::CNEarthBreak if finished => self.destroy()?,
            // 64DA50 在首个帧一触发，主体结束后独立尘土与已发射的碎片由各自时钟回收。
            Class::CNBlockBusterSub(dust,pieces)=>{
                if !self.class_emitted && frame.is_some_and(|i|i>=1){
                    self.class_emitted=true;
                    effects.push(dust.CreateDrawOnlyObject(now,self.position(),self.motion.right)?);
                    crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(pieces,self.position(),1.,now), &mut self.motion_emitters);
                    self.class_sound("BRICK_BREAK");
                }
                if finished{self.destroy()?;}
            }
            Class::CNClosePunchSub if finished => self.destroy()?,
            Class::TombStone(_) => {
                // 648B40、648B9B 两个独立的首次过帧标志，跳帧时按顺序补齐。
                if !self.class_emitted && frame.is_some_and(|i| i >= 2) {
                    self.class_emitted = true;
                    // 648B71 把 OBJ 的前两项直接传给 548E20。
                    let data = &self.definition.document.int_data;
                    let shake: [i32; 2] = data
                        .get(..2)
                        .context("missing tombstone shake")?
                        .try_into()?;
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::Shake(shake),
                    ));
                    self.class_sound("TOMBTONE_STUCK");
                }
                if !self.tombstone_dug && frame.is_some_and(|i| i >= 4) {
                    self.tombstone_dug = true;
                    self.class_sound("TOMBSTONE_DIG");
                }
                if finished {
                    self.destroy()?;
                }
            }
            // 64054C 核对控制权，640566 在主体结束后由控制端销毁。
            Class::CNGhostHardAttackCharge(_) if finished && controls => self.destroy()?,
            // 6CBB08 在动画结束后经 4A8E70 判断，观察席等待创建席的 17h。
            Class::CNKagelBombSub(..) if finished && controls => self.destroy()?,
            Class::CNBoomerang { interval, remove_on_return } => {
                self.advance_boomerang(now, *interval, *remove_on_return)?;
            }
            Class::ReleaseWave | Class::NormalWave | Class::ChargeCrashSub if finished => {
                self.destroy()?
            }
            // 6CBDB5 的 FFFF 仅跳过创建，6CBEC7 仍注销预警。
            Class::StandaloneWarning if finished && (controls || self.map_source_level.is_none()) => self.destroy()?,
            Class::ChargedLaser(_) | Class::EyeQuake if finished => self.destroy()?,
            Class::ChargedLaser(interval) if self.class_emitted && now.wrapping_sub(self.last_class_reset) > *interval => {
                self.history.reset_for_attack();
                self.last_class_reset = now;
            }
            // 6C8AB9 两个发生器使用当前坐标，每次只提交一批。
            Class::EyeQuake if now.wrapping_sub(self.last_class_reset) >= 60 => {
                self.last_class_reset = now;
                for name in ["vib_rock","vib_dust"] {
                    let path = relative(&self.definition.owner, &format!("Particle/{name}.ptl"))?;
                    self.outputs.push((self.id,self.position(),self.motion.right,Command::Particle(path,[0;3])));
                }
            }
            Class::EyeFloor(end,_) if finished => {
                if self.motion_path.is_none() {
                    self.install_motion(end.path.clone(),Some(end.clip.clone()),now)?;
                } else { self.destroy()?; }
            }
            Class::CNKagelBomb(land, _) if GetZPos(self) <= 0 && self.motion_path.is_none() => {
                self.install_motion(land.path.clone(), Some(land.clip.clone()), now)?;
                self.attack_enabled = false;
            }
            // 6B7A60 → 4ABA40 → 4A5DD0(0) 只有控制端发送 17。副本不能按自己的随机寿命抢先回收。
            Class::EarthFire(_) if controls && now.wrapping_sub(self.last_class_reset) > 0 => self.destroy()?,
            // 6CBB90 只在第一次接触后重置命中历史，6CBBF7 由创建席等主体结束再发 17h。
            Class::CNGunnerLaser(_) if finished && controls => self.destroy()?,
            Class::Laser(_) if finished && controls => self.destroy()?,
            Class::Laser(interval) if self.class_emitted && now.wrapping_sub(self.last_class_reset) > *interval => {
                self.history.reset_for_attack();
                self.last_class_reset = now;
            }
            Class::CNGhost(_) | Class::CNEpidemicRasaCreater(_) => self.update_field_motion(now)?,
            Class::HundredSword(_) => {
                if self.class_emitted {
                    if finished { self.destroy()?; }
                } else if self.attack_enabled {
                    // 643E59 的初击取主体 ANI 时间，643EA1 的连斩取首次有效更新的对象时间。
                    let elapsed = if self.field_fired {
                        if self.last_class_reset == -1 { self.last_class_reset = now; }
                        now.wrapping_sub(self.last_class_reset)
                    } else {
                        let body = self.animation.as_ref().context("missing hundred sword clip")?;
                        GetCurrentTime(body).wrapping_sub(GetFrameStartTime(body, 1))
                    };
                    if elapsed >= 50 { self.setEnableAttackBox(false); }
                }
            }
            Class::GrabBlastBlood(_) if finished => self.destroy()?,
            Class::GrandWave(_) => {
                // 641C30 两个独立时钟，一个每百毫秒发尘，另一个按施法参数重置命中。
                if let Some((next, interval, _)) = self.hit_reset.as_mut()
                    && now.wrapping_sub(*next) >= 0 {
                    self.history.reset_for_attack();
                    *next = now.wrapping_add(*interval);
                }
                if now.wrapping_sub(self.last_class_reset) >= 100 {
                    self.last_class_reset = now;
                    let mut position = self.position();
                    position[0] += if self.motion.right { -40 } else { 40 };
                    self.outputs.push((self.id, position, !self.motion.right,
                        Command::Particle("common/commoneffect/particle/dustmove.ptl".into(), [0; 3])));
                }
            }
            Class::OutRageFloor(..) if finished => {
                // 647A85 第一批落滴从地裂动画完成时起播，粒子在母对象销毁后继续运动。
                self.outputs.push((self.id,self.position(),self.motion.right,Command::Particle(
                    "passiveobject/character/swordman/particle/outragebreak_drops.ptl".into(),[0;3])));
                self.destroy()?;
            }
            Class::OutRageFloor(..) if self.floor_erupting() && !self.class_emitted => {
                self.class_emitted=true;
                self.class_sound("OUTRAGE_CRASH");
                // 64799F 在创建子物件的同一帧提交发光粒子。
                self.outputs.push((self.id,self.position(),self.motion.right,Command::Particle(
                    "passiveobject/character/swordman/particle/outragebreak_light_part.ptl".into(),[0;3])));
                self.outputs.push((self.id,self.position(),self.motion.right,Command::Shake([5,500])));
            }
            Class::OutRageBlood(_) => self.reset_timed_hits(now),
            Class::BlastBlood(..) if finished => self.destroy()?,
            Class::IllusionWave(..) | Class::BlastBlood(..) => {
                if self.definition.index == 20009 && !self.class_emitted && frame.is_some_and(|n|n>=8) {
                    self.class_emitted=true;
                    self.class_sound("FIRE_PILLAR_UP");
                }
                self.reset_timed_hits(now);
            }
            Class::EarthQuake if !self.class_emitted && frame.is_some_and(|n| n >= 1) => {
                let amplitude = crate::numeric::truncate_i32(f64::from(self.level) * 7.5);
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Shake([amplitude, self.level.wrapping_mul(750)]),
                ));
                self.class_sound("TAU_EQUAKE");
                self.class_sound("TAU_STONEDROP");
                self.class_emitted = true;
            }
            Class::LaunchJol { moving, fire, .. } if !self.class_emitted && self.particle.is_some() => {
                // 69B9FD 已安装装备 PTL 时跳过 69B7EA 的技能投射物创建，直接换两层移动动画。
                let attachment = AttachedAnimation {
                    offset: [0; 2],
                    scale: 1.,
                    ground: false,
                    path: fire.path.clone(),
                    clock: CreateAnimation(fire.clip.clone(), now)?,
                    layer: fire.layer,
                };
                self.install_motion(moving.path.clone(), Some(moving.clip.clone()), now)?;
                if let Some(spec)=&self.jol {self.scale_motion(spec.scale)?;}
                self.attached.push(attachment);
                ProcAnimation(&mut self.attached[0].clock, now)?;
                // 69BA69…69BABC 的平面投影，69B1D0 对主体及火焰层写入同一弧度。
                if self.jol.is_some() && let Some(doc)=&self.particle {
                    let yaw=doc.rotation[0]*29/100;
                    let pitch=doc.rotation[1];
                    let angle=if pitch.abs()>yaw.abs(){pitch}else{-yaw};
                    self.rotate_motion(Some(crate::global::math::ToRadian(angle as f64) as f32));
                }
                self.class_emitted = true;
            }
            Class::MountSub(effect) => {
                if !self.class_emitted {
                    let mut frame = effect.CreatePooledObject(now, self.position(), self.motion.right)?;
                    // 6511B9…651200 仅第二个构造编号把同一倍率传给独立动画。
                    if self.definition.index == 0x5221 {
                        frame.scale = self.body_scale();
                    }
                    effects.push(frame);
                    self.class_emitted = true;
                }
                if finished {
                    self.destroy()?;
                }
            }
            Class::EntangleVine(release) => {
                // 6277E0 无目标时检查首个整数指定的帧，有目标时等待整段抓取动画。
                if self.motion_path.as_deref() == Some(release.path.as_str()) {
                    if finished && controls {
                        self.destroy()?;
                    }
                } else {
                    let gate = self
                        .definition
                        .document
                        .int_data
                        .first()
                        .copied()
                        .unwrap_or(0);
                    let parent_lost =
                        self.master.is_some() && !self.master_position(self.position(), true).1;
                    if parent_lost
                        || (if self.vine_targets.is_empty() {
                            frame.is_some_and(|i| i as i32 >= gate)
                        } else {
                            finished
                        })
                    {
                        self.install_motion(release.path.clone(), Some(release.clip.clone()), now)?;
                    }
                }
            }
            Class::HunterSpittle(land) => {
                // 6CAB94 先判当前动作，再检查地面。900840 → 4AC85B 和 6CABCF 写入同一贯穿力。
                if self.motion_path.as_deref() != Some(land.path.as_str()) {
                    if GetZPos(self) <= 0 {
                        self.install_motion(land.path.clone(), Some(land.clip.clone()), now)?;
                        self.piercing_power = Some(1000);
                    }
                } else if finished && controls {
                    self.destroy()?;
                }
            }
            Class::CNGhoulSkull(_) if controls && GetZPos(self) <= 0 => {
                self.land_ghoul_skull(now)?;
            }
            Class::GhoulSkullBomb(_) => {
                // 6BA37D..6BA3E2 与 ACT 的透明度插值共用 AD7F30。6BA4AB 要求染色与主体均结束。
                let elapsed = now.wrapping_sub(self.motion.spawn.at);
                if elapsed > 3000 {
                    self.action_color =
                        Some((self.motion.spawn.at.wrapping_add(3000), [255, 0, 0]));
                    if elapsed >= 3700 && finished && controls {
                        self.destroy()?;
                    }
                }
            }
            Class::GhoulSkullBombSub(_) if finished => self.destroy()?,
            Class::SunBurst(_) => self.advance_sunburst(now)?,
            Class::BlackHole(_) => self.advance_black_hole(now)?,
            Class::Void => {
                self.advance_void(now)?;
                if self.additional.reset_due(now) {
                    self.history.reset_for_attack();
                    if let Some(hits)=&mut self.additional.void_hits {hits.clear();}
                }
            }
            Class::IceWaveUp if !self.class_emitted => {
                self.class_sound("ICEWAVE_CREATE");
                self.class_emitted = true;
            }
            Class::IceNiddleGroup
                if !finished && now.wrapping_sub(self.last_class_reset) > 2000 =>
            {
                self.history.reset_for_attack();
                self.last_class_reset = now;
            }
            Class::PierceHeadLegOfLotus => {
                if self.z_acceleration.is_some_and(|a| a < 0) && GetZPos(self) <= 50 {
                    self.z_acceleration = Some(crate::physics::BASE_GRAVITY.abs() * 3);
                }
                if self.z_acceleration.is_some_and(|a| a >= 0)
                    && GetZPos(self) > self.origin_height
                    && controls
                {
                    self.destroy()?;
                }
            }
            _ => {}
        }
        if finished
            && (matches!(self.definition.class, Class::EarthQuake | Class::IceWaveUp)
                || (controls
                    && matches!(
                        self.definition.class,
                        Class::DendroidNeedle | Class::IceNiddleGroup
                    )))
        {
            self.destroy()?;
        }
        // 6BF406 以当前 ANI 帧为门槛，跳帧也只能生成一次。6BF550 将地震动画放在 Y-1。
        if let Class::ThunderBolt(mode) = &self.definition.class
            && !self.class_emitted
            && self
                .animation
                .as_ref()
                .and_then(|a| GetAnimationFrameIndex(a))
                .is_some_and(|f| f >= 1)
        {
            let [x, y, z] = self.position();
            if let ThunderBolt::EarthQuake(clip) = mode {
                effects.push(clip.CreatePooledObject(now, [x, y.wrapping_sub(1), z], self.motion.right)?);
            }
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake([2, 150]),
            ));
            self.class_emitted = true;
        }
        if finished && matches!(self.definition.class, Class::DangerousGas { .. }) {
            // 6B755F 仅关闭攻击。生成器完成时才走销毁和停声分支。
            self.attack_enabled = false;
        }
        // 6B8A91 与地火共用 +170(0)。观察端在动画末帧和 17 之间仍可按实际编号接收 13。
        if finished && (matches!(self.definition.class, Class::ThunderBolt(_))
            || controls && matches!(self.definition.class, Class::FireExplosion(_)))
        {
            self.destroy()?;
        }
        Ok(())
    }
}
impl ObjectWorld {
    /// 6BC9DD、4FA8F0 在低于 395 时仅发一次同类子对象，参数递减、Z 增加 5。
    pub(super) fn snow_children(&mut self, now: i32) -> Result<()> {
        let mut children = vec![];
        for o in &mut self.instances {
            if !o.dead
                && !(o.remote && o.peer_id.is_some())
                && !o.snow_emitted
                && matches!(o.definition.class, Class::SnowFall)
                && o.level > 0
                && GetZPos(o) < 395
            {
                o.snow_emitted = true;
                let mut position = o.position();
                position[2] += 5;
                children.push((
                    o.definition.clone(),
                    position,
                    o.motion.right,
                    o.level - 1,
                    o.peer_id,
                    o.candidate().key,
                ));
            }
        }
        for (d, pos, right, level, parent, key) in children {
            let spawn = ObjectSpawn { definition: d, level, master: Some(key) };
            if let Some(id) = parent {
                crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(self, id, id[0], spawn, pos, right.into(), now)?;
            } else {
                self.stationary_with_binding(spawn, pos, right, now, None)?;
            }
        }
        Ok(())
    }
}

/// 6275B0 的释放以原施加者为条件。其他来源的束缚不能被离场藤蔓带走。
#[derive(Clone, Copy)]
pub struct VineBinding {
    pub target: Identity,
    source: Identity,
    parent: Option<Identity>,
    pub(super) ended: bool,
}
impl VineBinding {
    /// 6275B0 只解除自身留下的束缚，其他藤蔓在下次复查时才可以接替。
    fn releases(&self, statuses: &crate::character::active_status::ActiveStatuses) -> bool {
        statuses.get(ActiveStatus::Hold).instances.iter()
            .any(|s| crate::global::status::GetAppendageAttacker(s) == Some(self.source))
    }
    /// 直接施加时保留藤蔓和创建者两个身份。
    fn source(&self) -> crate::character::active_status::ActiveStatusSource {
        crate::character::active_status::ActiveStatusSource {
            identity: Some(self.source), parent: self.parent, ..Default::default()
        }
    }
    /// 怪物使用同一 +42C 直接设置路径，不进行概率抽取或发送 0E。
    pub(crate) fn apply_monster(&self, statuses: &mut crate::character::active_status::ActiveStatuses, now: i32) -> Result<()> {
        let kind = ActiveStatus::Hold;
        if self.ended {
            if self.releases(statuses) {
                statuses.set_monster(kind, &Default::default(), self.source(), now)?;
            }
        } else if !statuses.has(kind) {
            let slot = kind.parameters(&statuses.table, statuses.table.max_level, 0);
            statuses.set_monster(kind, &slot, self.source(), now)?;
        }
        Ok(())
    }
    /// 6278E8 和 627B38 直接使用 114F790 的异常最大等级与 9388C0 的持续时间，不发送概率请求。
    pub fn apply(&self, target: &mut crate::character::runtime::CharacterRuntime) -> Result<()> {
        if target.network_identity != Some(self.target) {
            return Ok(());
        }
        let statuses = &target.resources.statuses;
        let kind = ActiveStatus::Hold;
        if self.ended {
            if self.releases(statuses) {
                ReleaseActiveStatus(target, kind, false)?;
            }
        } else if !statuses.has(kind) {
            let table = &statuses.table;
            let slot = kind.parameters(table, table.max_level, 0);
            target.set_active_status(kind, slot.level, slot.duration, &slot.parameters, self.source())?;
        }
        Ok(())
    }
}
impl ObjectWorld {
    /// 先交付本帧的释放，再检查存活藤蔓。受体离场后立即解除引用。
    pub fn collect_vine_bindings(&mut self, out: &mut Vec<VineBinding>) {
        out.append(&mut self.released_vines);
        for o in &mut self.instances {
            o.vine_targets.retain(|t| {
                self.scene
                    .iter()
                    .any(|c| c.alive && matches!(c.key, Key::Character(id) | Key::Monster(id) if id == t.target))
            });
            if !o.dead {
                out.extend_from_slice(&o.vine_targets);
            }
        }
    }
}
