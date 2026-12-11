use anyhow::Result;
use rhex::{
    Rhex,
    data::RhexData,
    rt_structs::{policy::RtPolicySet, scope::RtScopeGenesis},
};

use crate::scope::{Scope, membership::Membership};

impl Scope {
    pub fn process_scope_genesis(&mut self, rhex: &Rhex) -> Result<()> {
        let policy = RtPolicySet::default_scope_policy();
        let time = match &rhex.context {
            None => time::get_current_time(),
            Some(context) => context.at,
        };
        if let Ok(RhexData::Json(j)) = RhexData::from_slice(&rhex.data)
            && let Ok(sg) = RtScopeGenesis::from_slice(&j)
        {
            if let Some(pat) = sg.parent_at
                && time < pat
            {
                anyhow::bail!("scope:genesis context.at ({time}) precedes parent scope:create ({pat})");
            }
            self.parent_create_hash = sg.parent_create_hash;
            self.parent_at = sg.parent_at;
        }
        self.add_membership(
            "creator".to_string(),
            vec![rhex.intent.author.clone()],
            Membership {
                issued: time,
                eff: time,
                exp: 1_000_000_000_000_000,
                by: rhex.intent.author.clone(),
            },
        )?;
        self.policy_map.push((time, policy));
        Ok(())
    }
}
