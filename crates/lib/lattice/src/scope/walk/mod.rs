use anyhow::{Result, bail};
use iroh::PublicKey;
use rhex::{Rhex, check::CheckStatus, rt_structs::policy::RtPolicySet};
use transform::{
    descriptor::DescriptorAction, output::TransformOutput, registry::TransformRegistry,
};
use crate::util::verbose_println;

use crate::scope::{Scope, membership::Membership};

impl Scope {
    /// # walk(self, init_key, rhex)
    ///
    /// This walks a scope and collects all the necessary R⬢ to build
    /// the scope. This is called on startup or anytime we get a new
    /// scope in our cache
    ///
    pub fn walk_rhex(
        name: &String,
        init_key: PublicKey,
        rhex: &Vec<Rhex>,
        trans_reg: &TransformRegistry,
        verbose: bool,
    ) -> Result<Self> {
        // build the inital Scope

        verbose_println(format!("Constructing scope {}...", name), verbose);

        let mut scope = Scope::new(name, &init_key)?;

        // We set the initial policy. These defaults will set the
        // state for that `lattice:genesis`/`scope:genesis` R⬢
        let (group, policy) = if scope.name.as_str() == "" {
            (
                "world_line_zero".to_string(),
                RtPolicySet::default_lattice_policy(),
            )
        } else {
            ("creator".to_string(), RtPolicySet::default_scope_policy())
        };
        let init_sigil = rhex::signature::sigil_bytes_for_pk(init_key.as_bytes());
        let membership = Membership {
            issued: 0,
            eff: 0,
            exp: 1_000_000_000_000_000,
            by: init_sigil,
        };
        scope.add_membership(group, vec![init_sigil], membership)?;

        // FIXME: Well, this isn't right. The only policy that should
        // ever be 0 is the faux one created by `lattice:genesis`
        scope.policy_map.push((0, policy));

        // If `rhex` has zero R⬢, we're done so return.
        if rhex.len() == 0 {
            return Ok(scope);
        }

        // Now we make sure the first R⬢ is set and signed by the
        // `init_key`, which is either the lattice master key (mine)
        // or the scope creator's.
        if verbose {
            println!("Checking initial author...");
        }
        let first_author = rhex[0].intent.author;
        if init_sigil != first_author && init_sigil != rhex::signature::sigil_bytes_for_pk(&first_author) {
            bail!("Chain doesn't start with the specified author");
        }

        // Walk and validate per R⬢, while building the part of the
        // scope and keys
        if verbose {
            println!("Beginning walk...");
        }
        let mut pos = 0;
        for r in rhex {
            let status = scope.final_check(&mut r.clone(), &r.context.clone().unwrap().at)?;
            if status[0] != CheckStatus::Success {
                bail!(format!("Position: {}, Error: {:?}", pos, status[0]));
            }
            let _result = scope.process_scope_changes(r)?;
            /* match result {
                ScopeUpdateStatus::Failed(err) => {
                    bail!(format!(
                        "Update Scope Failed - Position: {}, Error: {}",
                        pos, err
                    ));
                }
                _ => { /* ??? */ }
            } */

            // Get the transforms we need for this scope/rt combo
            let triggers = trans_reg.triggers.get(&DescriptorAction::Validate);
            if triggers.is_some() {
                let mount = triggers.unwrap().get(&r.intent.scope);
                if mount.is_some() {
                    let rt = mount.unwrap().get(&r.intent.rt);
                    if rt.is_some() {
                        // iterate and run
                        for trans in rt.unwrap() {
                            let trans_out_bin = trans_reg.run(trans, &r.data)?;
                            let trans_output: TransformOutput = cbor2::from_slice(&trans_out_bin)?;
                            if trans_output.fatal_error() {
                                // FIXME: Figure out how we're gonna error out of this shit
                                // As is, it's REALLY BAD

                                bail!(format!(
                                    "R⬢ pos: {}, Transform Errors from {:?}: {:?}",
                                    pos,
                                    trans,
                                    trans_output.err.unwrap()
                                ));
                            }
                        }
                    }
                }
            }

            if verbose {
                println!("Processed R⬢ #{}", pos);
            }
            pos += 1;
        }

        if verbose {
            println!("Scope loaded!");
        }
        Ok(scope)
    }
}
