use super::*;
use kumo_proto::{PluginSummary, UiActionRequest, UiActionResponse, UiPanel};

impl KumoApiClient {
    pub async fn list_plugins(&self) -> Result<Vec<PluginSummary>, ClientError> {
        self.request(Method::GET, "/api/plugins", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn reload_plugin(
        &self,
        plugin_id: &str,
    ) -> Result<PluginSummary, ClientError> {
        let path = format!("/api/plugins/{}/reload", encode_path_segment(plugin_id));
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn approve_plugin(
        &self,
        plugin_id: &str,
    ) -> Result<PluginSummary, ClientError> {
        let path = format!("/api/plugins/{}/approve", encode_path_segment(plugin_id));
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_ui_panels(&self) -> Result<Vec<UiPanel>, ClientError> {
        self.request(Method::GET, "/api/ui/panels", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn dispatch_ui_action(
        &self,
        panel_id: &str,
        payload: &UiActionRequest,
    ) -> Result<UiActionResponse, ClientError> {
        let body = json_body(payload)?;
        let path = format!(
            "/api/ui/panels/{}/action",
            encode_path_segment(panel_id)
        );
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }
}
