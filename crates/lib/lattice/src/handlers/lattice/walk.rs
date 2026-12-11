use anyhow::{Result, bail};
use iroh::PublicKey;
use crate::scope::{
    Scope,
    membership::Membership,
    rhex::{
        Rhex,
        data::RhexData,
        rt_structs::policy::{RtPolicySet, Rule},
    },
};
use crate::util::verbose_println;

use crate::{Lattice, handlers::lattice::verify};

impl Lattice {
    pub fn walk_lattice_genesis(&mut self, rhex: &Rhex, verbose: &bool) -> Result<PublicKey> {
        /* let init_policy = RtPolicySet::default_lattice_policy();  {
        desc: "Initial Genesis Policy".to_string(),
        rules: vec![Rule {
        append: vec!["world_line_zero".to_string()],
        k: 1,
        o: 1,
        quorum: vec!["world_line_zero".to_string()],
        delay: 1_000,
        rt: vec!["policy:set".to_string(), "query:*".to_string()],
        window: 25_000,
        }],
        eff: 0,
        exp: 1_000_000_000_000_000,
        tags: vec!["lattice".to_string(), "bootstrap".to_string()],
        issued: 0,
        }; */
        self.reset();
        let genesis = match RhexData::from_slice(&rhex.data) {
            Err(e) => bail!("Genesis RhexData returned {:?}", e),
            Ok(data) => verify::verify_lattice_genesis(&data)?,
        };
        let scope_name = "".to_string();
        let genesis_pubkey = PublicKey::from_bytes(&genesis.genesis_key)?;
        let mut new_scope = Scope::new_with_sigil(&scope_name, rhex.intent.author, &genesis_pubkey)?;
        let at = rhex.context.as_ref().map(|c| c.at).unwrap_or(0);
        new_scope.policy_map.push((
            at,
            crate::scope::rhex::rt_structs::policy::RtPolicySet {
                desc: "Post-Lattice-Genesis Policy".to_string(),
                rules: vec![
                    crate::scope::rhex::rt_structs::policy::Rule {
                        append: vec!["world_line_zero".to_string()],
                        k: 1,
                        o: 1,
                        quorum: vec!["world_line_zero".to_string()],
                        delay: 1_000_000_000_000,
                        rt: vec!["policy:set".to_string()],
                        window: 25_000,
                    },
                    crate::scope::rhex::rt_structs::policy::Rule {
                        append: vec!["world_line_zero".to_string()],
                        k: 1,
                        o: 1,
                        quorum: vec!["world_line_zero".to_string()],
                        delay: 0,
                        rt: vec!["query:*".to_string()],
                        window: 25_000,
                    },
                ],
                eff: at,
                exp: 1_000_000_000_000_000,
                tags: vec!["lattice".to_string(), "genesis".to_string()],
                issued: at,
            },
        ));
        new_scope.add_membership(
            "world_line_zero".to_string(),
            vec![rhex.intent.author],
            Membership {
                issued: 0,
                eff: 0,
                exp: 1_000_000_000_000_000,
                by: rhex.intent.author,
            },
        )?;
        verbose_println(format!("Zeroing time at {}", genesis.at), verbose.clone());
        let _ = time::set_global_genesis(genesis.at);
        verbose_println(
            format!(
                "Current Time: {}",
                time::print_gt(&time::get_current_time())
            ),
            verbose.clone(),
        );
        let policy_set_policy = RtPolicySet {
            desc: "Post lattice:genesis policy".to_string(),
            rules: vec![
                Rule {
                    append: vec!["world_line_zero".to_string()],
                    k: 1,
                    o: 1,
                    quorum: vec!["world_line_zero".to_string()],
                    delay: 10_000,
                    rt: vec!["policy:set".to_string()],
                    window: 25_000,
                },
                Rule {
                    append: vec!["world_line_zero".to_string()],
                    k: 1,
                    o: 1,
                    quorum: vec!["world_line_zero".to_string()],
                    delay: 0,
                    rt: vec!["query:*".to_string()],
                    window: 25_000,
                },
            ],
            eff: 0,
            exp: 1_000_000_000_000_000,
            tags: vec!["bootstrap".to_string(), "genesis".to_string()],
            issued: 0,
        };

        new_scope.policy_map.push((0, policy_set_policy));

        new_scope.process_scope_changes(rhex)?;
        self.add_scope(&new_scope);

        Ok(genesis_pubkey)
    }
}
