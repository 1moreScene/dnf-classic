//! CNBlizzard 的大冰块、随行粒子及注销反馈。626A60 的命中分支与 CNDroppingRock 共用。
use super::*;
use crate::particle_scene::{GraphicSource, MotionEmitter};

pub(super) struct Resources {
    body: Vec<AttachedClip>,
    trails: [Arc<GraphicSource>; 2],
    splinter: String,
    dust: String,
}

impl Resources {
    /// 627010 读取绝对路径表。869C00 只传参数零，另两个尺寸由粒子持有，不再创建可命中物件。
    pub(super) fn load(pvf: &Archive, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(
            d.string_data.len() >= 11 && d.int_data.len() >= 3,
            "invalid CNBlizzard table"
        );
        let names: Vec<_> = d
            .string_data
            .iter()
            .map(|s| s.replace('\\', "/").to_ascii_lowercase())
            .collect();
        let mut body = Vec::with_capacity(6);
        for path in &names[..6] {
            let ani = Animation::parse_for_playback(&pvf.read(path)?)?;
            body.push(AttachedClip {
                path: path.clone(),
                clip: AnimationClip::from_animation(&ani)?.into(),
                frame: 0,
                layer: 100,
            });
        }
        let trail = |n: usize| -> Result<_> {
            let mut p = crate::global::particle::CreateParticleCreater(pvf, &names[9 + n])?;
            Arc::make_mut(&mut p).animation_layer(&names[4 + n], body[4 + n].clip.clone());
            Ok(p)
        };
        Ok(Box::new(Self {
            trails: [trail(0)?, trail(1)?],
            body,
            splinter: names[6].clone(),
            dust: names[8].clone(),
        }))
    }
}

impl PassiveObject {
    /// 6270B1、627128、627142 主体和 100 层附加动画共用同一 Z 轴加速度。
    pub(super) fn start_blizzard(&mut self) -> Result<()> {
        let def = self.definition.clone();
        let factory::Class::CNBlizzard(r) = &def.class else {
            return Ok(());
        };
        let i = usize::try_from(self.level)?;
        ensure!(i < 3, "invalid CNBlizzard argument");
        let body = &r.body[i];
        self.install_motion(body.path.clone(), Some(body.clip.clone()), self.last)?;
        self.attached.push(r.body[3 + i].start(self.last, 0.)?);
        self.z_acceleration = Some(-1200);
        self.rock_contact(None);
        if i == 0 {
            for p in &r.trails {
                crate::global::particle::AddParticleObject(MotionEmitter::new(p, self.position(), 1., self.last), &mut self.motion_emitters);
            }
        }
        Ok(())
    }

    /// 626CA0 的两个 +28 在发射前覆盖当前创建位置，已经飞出的冰屑独立运动。
    pub(super) fn advance_blizzard(&mut self) {
        let point = self.position();
        for stream in &mut self.motion_emitters {
            crate::global::particle::SetCNRDObjectParticlePos(stream, point);
        }
    }

    /// 627190 在参数零时替换 OBJ 的破碎粒子。626F40 在注销自身时额外调用一次烟尘发射器。
    pub(super) fn finish_blizzard(&mut self) -> bool {
        let factory::Class::CNBlizzard(r) = &self.definition.class else {
            return false;
        };
        let pos = self.position();
        for path in (self.level == 0)
            .then_some(&r.splinter)
            .into_iter()
            .chain([&r.dust])
        {
            self.outputs.push((
                self.id,
                pos,
                self.motion.right,
                Command::Particle(path.clone(), [0; 3]),
            ));
        }
        self.level == 0
    }
}
