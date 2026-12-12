use super::*;
use kumo_proto::{
    ProviderCatalogEntry, ProviderInstallAction, ProviderInstallRequest, ProviderInstallResponse,
    ProviderInstallStatusRequest, ProviderInstallStatusResponse, ProviderLoginRequest,
    ProviderLoginResponse, ProviderLogoutRequest, ProviderLogoutResponse, ProviderModelInfo,
    ProviderTestRequest, ProviderTestResponse, UiModelPrefs,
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

    pub async fn provider_logout(
        &self,
        payload: &ProviderLogoutRequest,
    ) -> Result<ProviderLogoutResponse, ClientError> {
        let body = json_body(payload)?;
        self.request(
            Method::POST,
            "/api/providers/logout",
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
        self.install_provider_with_background(rail_id, action, false)
            .await
    }

    /// `POST /api/providers/install` with an explicit background flag:
    /// `background: true` starts the install as a daemon job and returns
    /// immediately with a `session_id` to poll via [`Self::install_status`].
    pub async fn install_provider_with_background(
        &self,
        rail_id: &str,
        action: ProviderInstallAction,
        background: bool,
    ) -> Result<ProviderInstallResponse, ClientError> {
        let payload = ProviderInstallRequest {
            rail_id: rail_id.to_string(),
            action,
            background,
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

    /// `POST /api/providers/install/status`: poll (or cancel) a background
    /// install session. A poll is a cheap in-memory snapshot, so it uses
    /// the default timeout rather than the install timeout.
    pub async fn install_status(
        &self,
        payload: &ProviderInstallStatusRequest,
    ) -> Result<ProviderInstallStatusResponse, ClientError> {
        let body = json_body(payload)?;
        self.request(
            Method::POST,
            "/api/providers/install/status",
            Some(&body),
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `GET /api/ui/model-prefs`: header model-picker preferences shared
    /// across UI surfaces (empty default when never saved).
    pub async fn get_model_prefs(&self) -> Result<UiModelPrefs, ClientError> {
        self.request(Method::GET, "/api/ui/model-prefs", None, DEFAULT_TIMEOUT)
            .await
    }

    /// `PUT /api/ui/model-prefs`: persist and echo back the preferences.
    pub async fn put_model_prefs(
        &self,
        prefs: &UiModelPrefs,
    ) -> Result<UiModelPrefs, ClientError> {
        let body = json_body(prefs)?;
        self.request(
            Method::PUT,
            "/api/ui/model-prefs",
            Some(&body),
            DEFAULT_TIMEOUT,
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
