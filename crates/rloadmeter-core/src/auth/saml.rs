use async_trait::async_trait;
use scraper::{Html, Selector};

use super::{AuthContext, AuthProvider};

pub struct SamlAuthProvider {
    idp_url: String,
    username: String,
    password: String,
    #[allow(dead_code)]
    sp_entity_id: String,
    relay_state: Option<String>,
}

impl SamlAuthProvider {
    pub fn new(
        idp_url: String,
        username: String,
        password: String,
        sp_entity_id: String,
        relay_state: Option<String>,
    ) -> Self {
        Self {
            idp_url,
            username,
            password,
            sp_entity_id,
            relay_state,
        }
    }
}

/// Parse SAMLResponse and ACS URL from the IdP HTML response.
/// Done in a non-async function so `Html` (which is !Send) doesn't live across await.
fn parse_saml_response(
    html: &str,
    default_relay_state: Option<&str>,
) -> anyhow::Result<(String, String, Option<String>)> {
    let doc = Html::parse_document(html);
    let form_selector = Selector::parse("form").unwrap();
    let input_selector = Selector::parse("input").unwrap();

    let mut saml_response = None;
    let mut acs_url = None;
    let mut relay_state = default_relay_state.map(|s| s.to_string());

    for form in doc.select(&form_selector) {
        if let Some(action) = form.value().attr("action") {
            acs_url = Some(action.to_string());
        }
        for input in form.select(&input_selector) {
            let name = input.value().attr("name").unwrap_or("");
            let value = input.value().attr("value").unwrap_or("");
            match name {
                "SAMLResponse" => saml_response = Some(value.to_string()),
                "RelayState" if relay_state.is_none() => {
                    relay_state = Some(value.to_string());
                }
                _ => {}
            }
        }
    }

    let saml_response =
        saml_response.ok_or_else(|| anyhow::anyhow!("SAMLResponse not found in IdP response"))?;
    let acs_url =
        acs_url.ok_or_else(|| anyhow::anyhow!("ACS URL not found in IdP response form"))?;

    Ok((saml_response, acs_url, relay_state))
}

#[async_trait]
impl AuthProvider for SamlAuthProvider {
    fn auth_type(&self) -> &str {
        "saml"
    }

    async fn authenticate(&self) -> anyhow::Result<AuthContext> {
        let client = reqwest::Client::builder()
            .cookie_store(true)
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()?;

        // Step 1: POST credentials to IdP login endpoint
        let login_params = [
            ("username", self.username.as_str()),
            ("password", self.password.as_str()),
        ];
        let login_resp: reqwest::Response = client
            .post(&self.idp_url)
            .form(&login_params)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("SAML IdP login request failed: {}", e))?;

        let login_body: String = login_resp
            .text()
            .await
            .map_err(|e| anyhow::anyhow!("Failed to read SAML IdP response: {}", e))?;

        // Step 2: Parse SAMLResponse (synchronous, Html is !Send)
        let (saml_response, acs_url, relay_state) =
            parse_saml_response(&login_body, self.relay_state.as_deref())?;

        // Step 3: POST SAMLResponse to SP's ACS endpoint
        let mut form_data: Vec<(&str, &str)> = vec![("SAMLResponse", &saml_response)];
        if let Some(ref rs) = relay_state {
            form_data.push(("RelayState", rs.as_str()));
        }

        let acs_resp: reqwest::Response = client
            .post(&acs_url)
            .form(&form_data)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("SAML ACS POST failed: {}", e))?;

        // Step 4: Capture session cookies for replay
        let cookies: Vec<(String, String)> = acs_resp
            .cookies()
            .map(|c: reqwest::cookie::Cookie| (c.name().to_string(), c.value().to_string()))
            .collect();

        if cookies.is_empty() {
            tracing::warn!("No cookies captured from SAML ACS response. Session may not work.");
        }

        Ok(AuthContext {
            cookies,
            ..Default::default()
        })
    }
}
