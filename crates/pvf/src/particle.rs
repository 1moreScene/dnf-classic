//! 0x912CEB..913545 的粒子声明及 GunnerDefaultGunInfo.etc。
use crate::passive_object::{Declaration, declarations};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Axis {
    pub kind: String,
    pub first: [i32; 2],
    pub second: [i32; 2],
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct ParticleDocument {
    pub axes: [Axis; 3],
    pub creation_pos: [i32; 3],
    pub changing_term: i32,
    pub changing_type: String,
    pub gravity: i32,
    pub rotation: [i32; 3],
    pub life: Option<i32>,
    pub landing: String,
    pub transparency: Option<[i32; 2]>,
    pub frequency: Option<f32>,
    pub max_count: i32,
    pub max_time: i32,
    pub area: [i32; 3],
    pub area_rotation: [i32; 3],
    pub range_type: String,
    pub angle: [i32; 2],
    pub random_range: i32,
    pub correct: bool,
    pub order: String,
    pub kind: String,
    pub objects: Vec<(String, i32)>,
    pub layer: Option<String>,
    pub effect_rate: Option<[i32; 3]>,
    pub sound: Option<String>,
    pub declarations: Vec<Declaration>,
    pub diagnostics: Vec<String>,
}
impl ParticleDocument {
    /// 逐条保留原值和原拼写。轴标签切换后续两个运动参数的归属。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::read(raw, false)
    }
    /// 912CA5 轴下标从零开始。播放时保留 4496A0 的初值，严格审计仍报告漏写的轴。
    pub fn parse_for_playback(raw: &[u8]) -> Result<Self> {
        Self::read(raw, true)
    }
    /// 严格与播放入口共用声明表和赋值分支，原始字段不因错位或忽略而丢失。
    fn read(raw: &[u8], playback: bool) -> Result<Self> {
        let fields = declarations(raw)?;
        let mut result = Self::default();
        if playback {
            // 913D30 → 450740。仅播放入口安装默认值，严格入口仍可区分缺省声明。
            result.kind = "[animation]".into();
            result.order = "[randomize]".into();
            result.range_type = "[rectangle]".into();
        }
        let mut axis = playback.then_some(0);
        let mut inputs = fields.iter();
        while let Some(d) = inputs.next() {
            if playback
                && matches!(
                    d.tag.to_ascii_lowercase().as_str(),
                    "[transparent value]" | "[투명도]"
                )
                && d.values.len() == 1
                && let Ok(start) = d.integer(0)
            {
                // 9130B8 → 899580 消耗下个令牌，非数值返回 0。89ADB0 接着寻找下一个标签。
                inputs.next();
                result.transparency = Some([start, 0]);
                continue;
            }
            if let Err(e) = result.apply(d, &mut axis, playback) {
                result.diagnostics.push(format!("{} {} {e}", d.line, d.tag));
            }
        }
        result.declarations = fields;
        Ok(result)
    }
    /// 归档中的韩语旧声明保留在原始记录中，已配对字段单独解码。
    fn apply(&mut self, d: &Declaration, axis: &mut Option<usize>, playback: bool) -> Result<()> {
        let one = || d.integer(0);
        let name = || -> Result<String> {
            Ok(match d.first()? {
                "직선" => "[straight line]",
                "sin" => "[sin]",
                "cos" => "[cos]",
                "변화 유지" | "변화유지" => "[keep changing]",
                "최종값 유지" => "[keep last value]",
                "사라짐" => "[vanish]",
                "사각" => "[rectangle]",
                "원형" => "[circle]",
                "애니메이션" => "[animation]",
                other => other,
            }
            .to_owned())
        };
        match d.tag.to_ascii_lowercase().as_str() {
            "[x axis]" | "[x축]" => *axis = Some(0),
            "[y axis]" | "[y축]" => *axis = Some(1),
            "[z axis]" | "[z축]" => *axis = Some(2),
            "[move type]" | "[이동 타입]" => {
                // 912E57 未匹配四种移动类型时直接继续读标签，不覆盖已有类型。
                let kind = name()?;
                if !playback
                    || matches!(
                        kind.as_str(),
                        "[stop]" | "[straight line]" | "[sin]" | "[cos]"
                    )
                {
                    self.axes[axis.context("missing axis")?].kind = kind;
                }
            }
            "[move variable 1]" | "[이동 변수1]" => {
                self.axes[axis.context("missing axis")?].first = d.numbers()?
            }
            "[move variable 2]" | "[이동 변수2]" => {
                self.axes[axis.context("missing axis")?].second = d.numbers()?
            }
            "[creation pos]" | "[생성 좌표]" => self.creation_pos = d.numbers()?,
            "[changing term]" | "[변화 간격]" => self.changing_term = one()?,
            "[changing type]" | "[변화 타입]" => {
                let kind = name()?;
                if !playback
                    || matches!(
                        kind.as_str(),
                        "[keep changing]" | "[keep last value]" | "[ping pong]"
                    )
                {
                    self.changing_type = kind;
                }
            }
            "[gravity]" => self.gravity = one()?,
            "[rotation angle]" | "[회전각]" => self.rotation = d.numbers()?,
            "[life time]" | "[수명]" => self.life = Some(one()?),
            "[landing type]" | "[착지 타입]" => {
                // 913088 未命中时保持原值，不能把相近拼写当成消失。
                let kind = name()?;
                if !playback
                    || matches!(
                        kind.as_str(),
                        "[pierce]" | "[slide]" | "[stop]" | "[vanish]"
                    )
                {
                    self.landing = kind;
                }
            }
            "[transparent value]" | "[투명도]" => self.transparency = Some(d.numbers()?),
            "[creation frequency]" | "[생성 빈도]" => {
                let value: f32 = d.first()?.parse()?;
                ensure!(value.is_finite(), "invalid particle frequency");
                self.frequency = Some(value);
            }
            "[maximum create number]" | "[최대 생성수]" => self.max_count = one()?,
            "[maximum create time]" | "[최대 생성시간]" => self.max_time = one()?,
            "[create area size]" | "[생성공간 크기]" => self.area = d.numbers()?,
            "[create area rotation angle]" => self.area_rotation = d.numbers()?,
            "[rotation angle range type]" | "[생성각 범위 타입]" => {
                let value = name()?;
                if !playback || matches!(value.as_str(), "[rectangle]" | "[circle]") {
                    self.range_type = value;
                }
            }
            "[rotation angle variable]" | "[생성각 변수]" => self.angle = d.numbers()?,
            "[random range]" | "[랜덤 범위]" => self.random_range = one()?,
            "[create pos correct]" => self.correct = one()? != 0,
            "[how to create object]" => {
                let value = name()?;
                if !playback || matches!(value.as_str(), "[randomize]" | "[in order]") {
                    self.order = value;
                }
            }
            "[object type]" | "[오브젝트 타입]" => {
                let value = name()?;
                if !playback || matches!(value.as_str(), "[animation]" | "[passive object]") {
                    self.kind = value;
                }
            }
            "[object]" | "[오브젝트]" => {
                // 913438 在读取每个新对象表之前清空上一个表。
                self.objects.clear();
                ensure!(d.values.len().is_multiple_of(2), "incomplete object pair");
                for i in (0..d.values.len()).step_by(2) {
                    self.objects.push((d.values[i].clone(), d.integer(i + 1)?));
                }
            }
            "[/object]" | "[/오브젝트]" => {}
            "[layer]" => self.layer = Some(name()?),
            "[display effect rate]" => self.effect_rate = Some(d.numbers()?),
            "[start sound]" => self.sound = Some(name()?),
            _ => bail!("unknown PTL field"),
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct GunInfo {
    pub integers: [i32; 10],
    pub strings: [String; 7],
}
impl GunInfo {
    /// 705710 按 sub type 选取默认十个整数与七条字符串；前三条分别为平射、下射、跳射。
    pub fn load(archive: &crate::Archive, kind: usize) -> Result<Self> {
        let mut selected = false;
        let mut ints = None;
        let mut strings = None;
        for d in declarations(&archive.read("etc/gunnerdefaultguninfo.etc")?)? {
            match d.tag.as_str() {
                "[sub type]" => selected = usize::try_from(d.integer(0)?)? == kind,
                "[integer]" if selected => {
                    ensure!(d.values.len() == 10, "invalid gun parameter count");
                    ints = Some(d.numbers()?);
                }
                "[string]" if selected => {
                    strings = Some(
                        d.values
                            .try_into()
                            .map_err(|_| anyhow::anyhow!("invalid gun string count"))?,
                    )
                }
                "[integer]" | "[/integer]" | "[string]" | "[/string]" => {}
                _ => bail!("unknown gun info field {}", d.tag),
            }
        }
        Ok(Self {
            integers: ints.context("missing gun parameters")?,
            strings: strings.context("missing gun strings")?,
        })
    }
}
