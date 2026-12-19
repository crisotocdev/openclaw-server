use std::env;

const ADMIN_TOKEN_ENV: &str = "MERIBOT_ADMIN_TOKEN";
const USER_TOKEN_ENV: &str = "MERIBOT_USER_TOKEN";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Rol {
    User,
    Admin,
}

pub type ConfigLookup = fn(&str) -> Option<String>;

pub(crate) fn environment(name: &str) -> Option<String> {
    env::var(name).ok()
}

pub fn rol(token: &str) -> Option<Rol> {
    resolve_role(environment, token)
}

pub(crate) fn resolve_role(config: ConfigLookup, token: &str) -> Option<Rol> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    // Preserve legacy precedence if both configured tokens match.
    [(ADMIN_TOKEN_ENV, Rol::Admin), (USER_TOKEN_ENV, Rol::User)]
        .into_iter()
        .find_map(|(key, role)| {
            config(key)
                .filter(|value| value.trim() == token)
                .map(|_| role)
        })
}

impl Rol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "ADMIN",
            Self::User => "USER",
        }
    }
}
