use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct PluginConfig {
    /// Address to bind the gRPC server on
    pub grpc_bind_addr: String,
}

impl PluginConfig {
    pub fn load(path: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let raw = std::fs::read_to_string(path)?;
        // strip the top-level "libpath" key that the validator injects
        let mut val: serde_json::Value = serde_json::from_str(&raw)?;
        if let Some(obj) = val.as_object_mut() {
            obj.remove("libpath");
        }
        Ok(serde_json::from_value(val)?)
    }
}