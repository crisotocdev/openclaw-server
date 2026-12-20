//! One pending operation per random challenge, scoped to this router.
use crate::auth::Rol;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fmt,
    sync::Mutex,
    time::{Duration, Instant},
};

pub(crate) const TTL: Duration = Duration::from_secs(60);
const LIMIT: usize = 256;

#[derive(Default)]
pub(crate) struct Confirmations(Mutex<HashMap<[u8; 32], Instant>>);

pub(crate) struct Attempt<'a> {
    pub store: &'a Confirmations,
    pub token: &'a str,
    pub id: Option<&'a str>,
}

#[derive(PartialEq, Eq, serde::Serialize)]
pub(crate) struct ChallengeId(String);

impl fmt::Debug for ChallengeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl ChallengeId {
    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }
    fn generate() -> Result<Self, Rejection> {
        use fmt::Write;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| Rejection::Unavailable)?;
        let mut id = String::with_capacity(64);
        for byte in bytes {
            write!(id, "{byte:02x}").expect("writing to String");
        }
        Ok(Self(id))
    }
}

// Hash fixed-width digests so token/message boundaries cannot be shifted.
// Only this key and a monotonic deadline survive the request.
fn key(id: &str, role: Rol, token: &str, message: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(id)
        .chain_update(role.as_str())
        .chain_update(Sha256::digest(token.trim()))
        .chain_update(Sha256::digest(message))
        .finalize()
        .into()
}

impl Attempt<'_> {
    pub fn check(self, role: Rol, message: &str) -> Result<(), Rejection> {
        if let Some(id) = self.id {
            if id.len() != 64 || !id.is_ascii() {
                return Err(Rejection::Invalid);
            }
            let binding = key(id, role, self.token, message);
            let mut pending = self.store.0.lock().map_err(|_| Rejection::Unavailable)?;
            // Remove under the lock before any validation or side effects.
            return match pending.remove(&binding) {
                Some(deadline) if Instant::now() < deadline => Ok(()),
                _ => Err(Rejection::Invalid),
            };
        }

        let id = ChallengeId::generate()?;
        let binding = key(&id.0, role, self.token, message);
        let mut pending = self.store.0.lock().map_err(|_| Rejection::Unavailable)?;
        let now = Instant::now();
        pending.retain(|_, deadline| *deadline > now);
        if pending.len() >= LIMIT || pending.contains_key(&binding) {
            return Err(Rejection::Unavailable);
        }
        pending.insert(binding, now + TTL);
        Err(Rejection::Required(id))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Rejection {
    Required(ChallengeId),
    Invalid,
    Unavailable,
}
impl Rejection {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Required(_) => "CONFIRMATION_REQUIRED",
            Self::Invalid => "INVALID_CONFIRMATION",
            Self::Unavailable => "CONFIRMATION_UNAVAILABLE",
        }
    }
    pub fn id(&self) -> Option<&ChallengeId> {
        if let Self::Required(id) = self {
            Some(id)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MESSAGE: &str = "PS GET_TIME";

    fn issue(store: &Confirmations, token: &str) -> ChallengeId {
        let result = Attempt {
            store,
            token,
            id: None,
        }
        .check(Rol::Admin, MESSAGE);
        let Err(Rejection::Required(id)) = result else {
            panic!("expected fresh challenge")
        };
        id
    }

    #[test]
    fn expiry_rejects_and_removes_the_challenge() {
        let store = Confirmations::default();
        let token = std::process::id().to_string();
        let id = issue(&store, &token);
        let binding = key(&id.0, Rol::Admin, &token, MESSAGE);
        *store.0.lock().unwrap().get_mut(&binding).unwrap() = Instant::now();
        assert_eq!(
            Attempt {
                store: &store,
                token: &token,
                id: Some(&id.0)
            }
            .check(Rol::Admin, MESSAGE),
            Err(Rejection::Invalid)
        );
        assert!(store.0.lock().unwrap().is_empty());
    }

    #[test]
    fn binding_checks_token_and_role_and_does_not_disclose_id_in_debug() {
        let store = Confirmations::default();
        let token = std::process::id().to_string();
        let id = issue(&store, &token);
        assert!(!format!("{id:?}").contains(&id.0));
        let other = format!("{token}-other");
        let check = |role, token| {
            Attempt {
                store: &store,
                token,
                id: Some(&id.0),
            }
            .check(role, MESSAGE)
        };
        assert_eq!(check(Rol::Admin, &other), Err(Rejection::Invalid));
        assert_eq!(check(Rol::User, &token), Err(Rejection::Invalid));
        assert_eq!(check(Rol::Admin, &token), Ok(()));
    }

    #[test]
    fn full_store_fails_closed_and_reclaims_expired_entries() {
        let store = Confirmations::default();
        let token = std::process::id().to_string();
        for _ in 0..LIMIT {
            issue(&store, &token);
        }
        let result = Attempt {
            store: &store,
            token: &token,
            id: None,
        }
        .check(Rol::Admin, MESSAGE);
        assert_eq!(result, Err(Rejection::Unavailable));
        for deadline in store.0.lock().unwrap().values_mut() {
            *deadline = Instant::now();
        }
        issue(&store, &token);
        assert_eq!(store.0.lock().unwrap().len(), 1);
    }
}
