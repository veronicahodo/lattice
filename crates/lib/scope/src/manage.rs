use anyhow::Result;
use rhex::Rhex;

use crate::{Scope, handlers};

impl Scope {
    /// # process_scope_changes(self, rhex)
    ///
    /// This takes a R⬢ and sees if it makes any modifications to
    /// the scope's access, ushers, and status.
    ///
    pub fn process_scope_changes(&mut self, rhex: &Rhex) -> Result<()> {
        match rhex.intent.rt.as_str() {
            "scope:request" => handlers::scope::walk::walk_scope_request(rhex)?,
            "scope:genesis" => handlers::scope::walk::walk_scope_genesis()?,
            "scope:end" => {}

            "key:grant" => handlers::key::walk::walk_key_grant(rhex, self)?,
            "key:revoke" => handlers::key::walk::walk_key_revoke(rhex, self)?,

            "usher:assign" => handlers::usher::walk::walk_usher_assign(rhex, self)?,
            "usher:dismiss" => handlers::usher::walk::walk_usher_dismiss(rhex, self)?,

            "policy:set" => handlers::policy::walk::walk_policy_set(rhex, self)?,
            _ => {}
        }

        Ok(())
    }

    pub fn process_scope_append(&mut self, rhex: &Rhex) -> Result<Vec<Rhex>> {
        let mut output = Vec::new();
        match rhex.intent.rt.as_str() {
            "scope:request" => output.push(handlers::scope::action::action_scope_request(rhex)?),
            "scope:genesis" => handlers::scope::action::action_scope_genesis()?,
            "scope:end" => {}

            "key:grant" => handlers::key::action::action_key_grant()?,
            "key:revoke" => handlers::key::action::action_key_revoke()?,

            "usher:assign" => handlers::usher::action::action_usher_assign(rhex)?,
            "usher:dismiss" => handlers::usher::action::action_usher_dismiss(rhex)?,

            "policy:set" => handlers::policy::action::action_policy_set()?,
            _ => {}
        }

        Ok(output)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScopeUpdateStatus {
    Success,
    NotUsed,
    Failed(String),
}

impl<T> From<anyhow::Result<T>> for ScopeUpdateStatus {
    fn from(res: anyhow::Result<T>) -> Self {
        match res {
            std::result::Result::Ok(_) => ScopeUpdateStatus::Success,
            std::result::Result::Err(err) => ScopeUpdateStatus::Failed(err.to_string()),
        }
    }
}
