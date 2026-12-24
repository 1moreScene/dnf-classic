//! 原87EDC0的逐层间距与旋转数据，不由当前CNDrawTail公式生成期待值。
use super::*;

/// 三档记录数及三种曲线直接比较原CPU有效位、坐标和旋转；旧技能接口继续独立保留透明度。
#[test]
fn noirpera_enhanced_draw_tail_native_records()->Result<()> {
    let data:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-objects.json"))?)?;
    for row in data["enhanced_tail_samples"].as_array().unwrap() {
        let size=row["size"].as_u64().unwrap() as usize;
        let mut tail=CNDrawTail::distance_records((0..size).map(|slot|(slot,9)).collect(),true);
        tail.path=row["points"].as_array().unwrap().iter().map(|p|std::array::from_fn(|i|p[i].as_i64().unwrap() as i32)).collect();
        let output=tail.rotated_samples().collect::<Vec<_>>();
        let expected=row["records"].as_array().unwrap().iter().enumerate().filter(|(_,r)|r["active"]==true).collect::<Vec<_>>();
        assert_eq!(output.len(),expected.len(),"{row}");
        for ((slot,alpha,position,rotation),(index,wanted)) in output.iter().zip(expected) {
            assert_eq!(*slot,index);assert_eq!(*alpha,255);
            assert_eq!(serde_json::json!(position),wanted["position"],"{row}");
            assert!((*rotation-wanted["rotation"].as_f64().unwrap() as f32).abs()<0.000001,"{row}");
        }
    }
    Ok(())
}
