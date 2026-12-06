//! The sign-in account's own settings, kept in Supabase's `user_metadata` (the page: web/src/arrange/keySet.ts (deleted with the web editor)):
//! the key set a person picked follows them as `togedaKeys`.

use std::time::Duration;

use serde_json::{json, Value};

use crate::{Error, Result};

fn http() -> reqwest::Client {
    crate::tls::init();
    reqwest::Client::builder().user_agent(concat!("togeda-editor/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(20)).build().expect("http client")
}

/// `togedaKeys` of a `/auth/v1/user` answer: only a code the editor knows.
pub fn keys_of(user: &Value) -> Option<String> {
    let v = user.get("user_metadata")?.get("togedaKeys")?.as_str()?;
    ["pt", "live", "logic"].contains(&v).then(|| v.to_string())
}

/// The account's key set (`pt`, `live`, `logic`), or None when it has none.
pub async fn keys(supabase: &str, apikey: &str, token: &str) -> Result<Option<String>> {
    let r = http().get(format!("{}/auth/v1/user", supabase.trim_end_matches('/'))).header("apikey", apikey).bearer_auth(token)
        .send().await.map_err(|e| Error::Network(e.to_string()))?;
    let status = r.status();
    if !status.is_success() { return Err(Error::Http { status: status.as_u16(), message: String::new() }); }
    Ok(keys_of(&r.json::<Value>().await.map_err(|e| Error::Protocol(e.to_string()))?))
}

/// Saves the key set with the account.
pub async fn set_keys(supabase: &str, apikey: &str, token: &str, set: &str) -> Result<()> {
    let r = http().put(format!("{}/auth/v1/user", supabase.trim_end_matches('/'))).header("apikey", apikey).bearer_auth(token)
        .json(&json!({ "data": { "togedaKeys": set } })).send().await.map_err(|e| Error::Network(e.to_string()))?;
    let status = r.status();
    if status.is_success() { Ok(()) } else { Err(Error::Http { status: status.as_u16(), message: String::new() }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_gives_back_only_a_key_set_it_knows() {
        assert_eq!(keys_of(&json!({ "user_metadata": { "togedaKeys": "live" } })).as_deref(), Some("live"));
        assert_eq!(keys_of(&json!({ "user_metadata": { "togedaKeys": "cubase" } })), None);
        assert_eq!(keys_of(&json!({ "user_metadata": {} })), None);
    }
}
