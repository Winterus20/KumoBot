use super::*;
use kumo_proto::{
    ProviderCatalogEntry, ProviderInstallAction, ProviderInstallRequest, ProviderInstallResponse,
    ProviderLoginRequest, ProviderLoginResponse, ProviderModelInfo, ProviderTestRequest,
    ProviderTestResponse,
};

impl KumoApiClient {
    pub async fn list_providers(&self) -> Result<Vec<ProviderCatalogEntry>, ClientError> {
        self.request(Method::GET, "/api/providers", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn provider_login(
        &self,
        payload: &ProviderLoginRequest,
    ) -> Result<ProviderLoginResponse, ClientError> {
        let body = json_body(payload)?;
        self.request(
            Method::POST,
            "/api/providers/login",
            Some(&body),
            PROVIDER_LOGIN_TIMEOUT,
        )
        .await
    }

    pub async fn install_provider(
        &self,
        rail_id: &str,
        action: ProviderInstallAction,
    ) -> Result<ProviderInstallResponse, ClientError> {
        let payload = ProviderInstallRequest {
            rail_id: rail_id.to_string(),
            action,
        };
        let body = json_body(&payload)?;
        self.request(
            Method::POST,
            "/api/providers/install",
            Some(&body),
            PROVIDER_INSTALL_TIMEOUT,
        )
        .await
    }

    pub async fn list_provider_models(
        &self,
        query: &ProviderModelsQuery,
    ) -> Result<Vec<ProviderModelInfo>, ClientError> {
        let mut params: Vec<(String, String)> =
            vec![("provider".to_string(), enum_wire(&query.provider))];
        if let Some(preset) = &query.acp_preset {
            params.push(("acp_preset".to_string(), enum_wire(preset)));
        }
        if let Some(base_url) = trimmed_non_empty(&query.base_url) {
            params.push(("base_url".to_string(), base_url));
        }
        if let Some(bot_id) = trimmed_non_empty(&query.bot_id) {
            params.push(("bot_id".to_string(), bot_id));
        }
        if let Some(model) = trimmed_non_empty(&query.model) {
            params.push(("model".to_string(), model));
        }
        let path = format!("/api/providers/models{}", build_query(&params));
        self.request(Method::GET, &path, None, PROVIDER_MODELS_TIMEOUT)
            .await
    }

    pub async fn test_provider(
        &self,
        payload: &ProviderTestRequest,
    ) -> Result<ProviderTestResponse, ClientError> {
        let body = json_body(payload)?;
        self.request(
            Method::POST,
            "/api/providers/test",
            Some(&body),
            PROVIDER_TEST_TIMEOUT,
        )
        .await
    }
}
