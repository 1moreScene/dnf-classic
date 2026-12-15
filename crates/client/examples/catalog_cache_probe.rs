//! 核对完整装备注册与客户端保留策略的所有运行投影、原始说明字段及注册规则。
use anyhow::{Result, ensure};

/// 对每个已注册装备比较完整字段树，释放缓存不能省略原始声明或改变派生数据。
fn main() -> Result<()> {
    let archive = dnf_pvf::Archive::open("dnf-client/Script.pvf", &Default::default())?;
    let full = dnf_pvf::equipment::Catalog::load(&archive)?;
    let runtime = dnf_pvf::equipment::Catalog::load_runtime(&archive)?;
    ensure!(
        full.0.len() == runtime.0.len(),
        "registered equipment count changed"
    );
    ensure!(
        format!("{:?}", full.1) == format!("{:?}", runtime.1),
        "registration rules changed"
    );
    for (&id, item) in &full.0 {
        let mut expected = serde_json::to_value(item)?;
        if let Some(parameters) = expected["parameters"].as_object_mut() {
            parameters.insert("fields".into(), serde_json::json!([]));
        }
        ensure!(
            expected == serde_json::to_value(runtime.get(id)?)?,
            "runtime metadata changed: {id}"
        );
        ensure!(
            serde_json::to_value(full.item_info(&archive, id)?)?
                == serde_json::to_value(runtime.item_info(&archive, id)?)?,
            "item fields changed: {id}"
        );
    }
    println!(
        "{{\"passed\":true,\"equipment\":{},\"all_fields_compared\":true}}",
        full.0.len()
    );
    Ok(())
}
