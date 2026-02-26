use async_trait::async_trait;

use super::{AuthContext, AuthProvider};

pub struct BearerAuthProvider {
    token: String,
}

impl BearerAuthProvider {
    pub fn new(token: String) -> Self {
        Self { token }
    }
}

#[async_trait]
impl AuthProvider for BearerAuthProvider {
    fn auth_type(&self) -> &str {
        "bearer"
    }

    async fn authenticate(&self) -> anyhow::Result<AuthContext> {
        let mut headers = std::collections::HashMap::new();
        headers.insert(
            "Authorization".to_string(),
            format!("Bearer {}", self.token),
        );

        Ok(AuthContext {
            headers,
            bearer_token: Some(self.token.clone()),
            ..Default::default()
        })
    }
}
