use async_trait::async_trait;
use base64::Engine;

use super::{AuthContext, AuthProvider};

pub struct BasicAuthProvider {
    username: String,
    password: String,
}

impl BasicAuthProvider {
    pub fn new(username: String, password: String) -> Self {
        Self { username, password }
    }
}

#[async_trait]
impl AuthProvider for BasicAuthProvider {
    fn auth_type(&self) -> &str {
        "basic"
    }

    async fn authenticate(&self) -> anyhow::Result<AuthContext> {
        let encoded = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", self.username, self.password));

        let mut headers = std::collections::HashMap::new();
        headers.insert("Authorization".to_string(), format!("Basic {}", encoded));

        Ok(AuthContext {
            headers,
            bind_dn: Some(self.username.clone()),
            bind_password: Some(self.password.clone()),
            ..Default::default()
        })
    }
}
