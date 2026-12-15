use std::path::PathBuf;

use anyhow::{Result, bail};
use lattice::scope::rhex;

pub fn view(input: String, full: bool) -> Result<()> {
    let path = PathBuf::from(&input);
    if input.ends_with(".rhex") {
        let rhex = rhex::Rhex::single_disk_get(&input);
        println!("{}", rhex.pretty_print_with(full));
        let valid = rhex.validate()?;
        match valid {
            true => println!("✅ Valid"),
            false => println!("❌ Invalid"),
        }
    } else if path.is_dir() {
        let rhex = rhex::Rhex::chain_from_disk(&input)?;
        let mut count = 0;
        for r in rhex {
            println!("R⬢ #{} in chain:", count);
            println!("{}", r.pretty_print_with(full));
            if r.validate()? {
                println!("✅ Valid");
            } else {
                println!("❌ Invalid");
            }
            count += 1;
        }
    } else {
        bail!("Invalid file extension (must end in 'rhex' or 'rchain')")
    };
    Ok(())
}
