//! Python 原指令对照入口。帧和时钟由测试提供，分派、相交和透明度使用生产实现。
use anyhow::Result;
use dnf_game::passive_object::visibility::{FrameBounds, Transparency, transparent_on_meet_player};
use dnf_pvf::passive_object::PassiveObjectDocument;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Sample(i32, i32, i32, i32, i32, i32, i32, i32, i32, f32, f32, i16);

impl Sample {
    /// 分离世界坐标与帧内偏移，保留 IMG 裁剪和轴缩放。
    fn frame(&self) -> (FrameBounds, [i32; 3]) {
        (
            FrameBounds::new(
                [self.3, self.4],
                [self.5, self.6],
                [self.7, self.8],
                [self.9, self.10],
                self.11,
            ),
            [self.0, self.1, self.2],
        )
    }
}

#[derive(Deserialize)]
struct Case {
    objects: Vec<Sample>,
    steps: Vec<(u32, Sample)>,
}

/// 每一组持有独立的物件列表，共用一次相交计数。
fn main() -> Result<()> {
    let cases: Vec<Case> = serde_json::from_reader(std::io::stdin().lock())?;
    let enabled: Vec<_> = (0..=65535)
        .filter(|&i| transparent_on_meet_player(i, None))
        .collect();
    let mut tags = vec![];
    for text in [
        "[width]\n80\n15\n",
        "[transparent on meet player]\n0\n",
        "[transparent on meet player]\n1\n",
        "[transparent on meet player]\n2\n",
    ] {
        let doc = PassiveObjectDocument::parse(text.as_bytes())?;
        anyhow::ensure!(doc.diagnostics.is_empty(), "invalid OBJ");
        tags.push((
            doc.transparent,
            transparent_on_meet_player(273, doc.transparent),
            transparent_on_meet_player(5000, doc.transparent),
        ));
    }
    let mut results = vec![];
    for case in cases {
        let mut states = vec![Transparency::default(); case.objects.len()];
        let mut rows = vec![];
        for (now, player) in case.steps {
            let (p, pos) = player.frame();
            let mut count = 0;
            for (object, state) in case.objects.iter().zip(&mut states) {
                let (f, xyz) = object.frame();
                let overlap = f.meets(xyz, p, pos);
                count += u32::from(overlap);
                state.observe(now, overlap);
            }
            let colors: Vec<_> = states.iter_mut().map(|s| s.advance(now, count)).collect();
            rows.push((count, colors));
        }
        results.push(rows);
    }
    serde_json::to_writer(
        std::io::stdout().lock(),
        &json!({"enabled":enabled,"tags":tags,"results":results}),
    )?;
    Ok(())
}
