//! User consent for a plugin to start a voice session.
use super::Host;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogStartRequest {
    pub allowed: bool,
}

impl Host {
    /// A manifest declaration alone never grants microphone access.
    pub fn dialog_start_allowed(&self, id: &str) -> bool {
        let g = self.inner.lock().unwrap();
        let Some(plugin) = g.plugins.get(id) else { return false };
        let m = &plugin.manifest;
        (m.kind == "lua" || (m.kind == "rust" && m.api == 2))
            && m.permissions.iter().any(|p| p == "dialog.start")
            && g.state.get(id).is_some_and(|s| s.enabled && !s.removed && s.dialog_start_allowed)
    }

    pub fn set_dialog_start_allowed(&self, id: &str, allowed: bool) -> Result<(), String> {
        let mut g = self.inner.lock().unwrap();
        let plugin = g.plugins.get(id).ok_or("Нет такого плагина")?;
        let m = &plugin.manifest;
        let supported = m.kind == "lua" || (m.kind == "rust" && m.api == 2);
        let declared = m.permissions.iter().any(|p| p == "dialog.start");
        let enabled = g.state.get(id).is_some_and(|s| s.enabled && !s.removed);
        if allowed && !(supported && declared && enabled) {
            return Err("Включите плагин с разрешением dialog.start".into());
        }
        let mut states = g.state.clone();
        states.get_mut(id).ok_or("Нет состояния плагина")?.dialog_start_allowed = allowed;
        let bytes = serde_json::to_vec_pretty(&states).map_err(|e| e.to_string())?;
        crate::settings::write_atomic(&self.state_path(), &bytes, 0o600).map_err(|e| e.to_string())?;
        g.state = states;
        Ok(())
    }
}

#[cfg(all(test, feature = "lua"))]
mod tests {
    use super::*;
    use crate::plugins::Hooks;
    use serde_json::json;

    #[tokio::test]
    async fn consent_is_explicit_persisted_and_revocable() {
        let dir = std::env::temp_dir().join(format!("dialog-access-{}", crate::settings::rand_hex(8)));
        let path = dir.join("plugins").join("talker");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("plugin.json"), json!({
            "id": "talker", "name": "talker", "kind": "lua", "category": "fun",
            "main": "main.lua", "permissions": ["dialog.start"]
        }).to_string()).unwrap();
        std::fs::write(path.join("main.lua"), "return {}").unwrap();
        let plain = dir.join("plugins").join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("plugin.json"), json!({
            "id": "plain", "name": "plain", "kind": "lua", "category": "fun", "main": "main.lua"
        }).to_string()).unwrap();
        std::fs::write(plain.join("main.lua"), "return {}").unwrap();
        let host = Host::new(dir.clone(), Hooks::default());
        host.load().await;
        assert!(!host.dialog_start_allowed("talker"));
        assert!(!host.dialog_start_allowed("missing"));
        assert!(!host.dialog_start_allowed("plain"));
        assert!(host.set_dialog_start_allowed("plain", true).is_err());
        assert!(host.set_dialog_start_allowed("missing", true).is_err());
        host.set_dialog_start_allowed("talker", true).unwrap();
        assert!(host.dialog_start_allowed("talker"));
        host.set_enabled("talker", false).await.unwrap();
        assert!(!host.dialog_start_allowed("talker"));
        host.set_enabled("talker", true).await.unwrap();
        assert!(host.dialog_start_allowed("talker"));
        host.stop("talker").await;
        host.stop("plain").await;
        drop(host);

        let host = Host::new(dir.clone(), Hooks::default());
        host.load().await;
        assert!(host.dialog_start_allowed("talker"));
        host.set_dialog_start_allowed("talker", false).unwrap();
        assert!(!host.dialog_start_allowed("talker"));
        host.stop("talker").await;
        host.stop("plain").await;
        drop(host);

        let host = Host::new(dir.clone(), Hooks::default());
        host.load().await;
        assert!(!host.dialog_start_allowed("talker"));
        host.uninstall("talker").await.unwrap();
        host.uninstall("plain").await.unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
