use anyhow::Result;
use rhex::Rhex;

pub fn walk_request_rhex(_rhex: &Rhex) -> Result<()> {
    // Stub. If we are storing requests to walk over, it's for logging
    // purposes only so we don't need to take action here.
    Ok(())
}

pub fn walk_request_head(_rhex: &Rhex) -> Result<()> {
    // Another stub, because request.
    Ok(())
}

pub fn walk_request_policy(_rhex: &Rhex) -> Result<()> {
    // All the stubs.
    Ok(())
}
