//! Python 对照原地图通行消费者的无窗口入口。
use anyhow::Result;
use dnf_game::jobs::player::PlayerCharacter;
use dnf_game::world::{CNRDMap, CollisionFootprint, PassiveObjectCollision};
use dnf_pvf::{Archive, KeyMaterial};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    map: CNRDMap,
    object: CollisionFootprint,
    other: Option<CollisionFootprint>,
    #[serde(default)]
    obstacles: Vec<Obstacle>,
    #[serde(default)]
    floating_height: i32,
    motion: Option<(usize, f32, i32)>,
}
#[derive(Deserialize)]
struct Obstacle {
    position: [i32; 3],
    width: i32,
    depth: i32,
    team: i32,
    pass_type: Option<String>,
}
/// 批量返回地图通行结果与可选的公共地面足迹相交结果。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let pvf = cases
        .iter()
        .any(|case| case.motion.is_some())
        .then(|| Archive::open("dnf-client/Script.pvf", &KeyMaterial::default()))
        .transpose()?;
    let mut results = Vec::with_capacity(cases.len());
    for mut case in cases {
        let obstacles: Vec<_> = case
            .obstacles
            .iter()
            .filter_map(|o| {
                PassiveObjectCollision::new(
                    o.position,
                    Some([o.width, o.depth]),
                    o.pass_type.as_deref(),
                    Some(o.team),
                )
            })
            .collect();
        let mut result = json!({
            "can_move": case.map.can_place_character(&case.object, case.floating_height, &obstacles),
            "can_place": case.map.can_place(&case.object),
            "overlap": case.other.map(|other| case.object.overlaps(&other)),
        });
        if let (Some((axis, velocity, elapsed)), Some(pvf)) = (case.motion, &pvf) {
            let position = case.object.position.map(|v| v as f32);
            let mut actor = PlayerCharacter::load_job(pvf, 0, position, 0, 0, 1, 0)?;
            anyhow::ensure!(actor.runtime.footprint == [case.object.width, case.object.depth]);
            actor.runtime.floating_height = case.floating_height;
            // 原测试直接执行 520B50 单轴，此处固定另外两轴，避免起始动作的重力影响对照。
            for (motion, coordinate) in actor.runtime.physics.axes.iter_mut().zip(position) {
                motion.position = coordinate;
                motion.acceleration = 0;
                motion.velocity = 0.;
                motion.acceleration_remaining_ms = -1;
            }
            actor.runtime.physics.axes[axis].velocity = velocity;
            case.map.passive_objects.extend(obstacles);
            actor.runtime.advance_physics(elapsed, Some(&case.map))?;
            result["position"] = json!(actor.runtime.physics.axes.map(|a| a.position));
        }
        results.push(result);
    }
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}
