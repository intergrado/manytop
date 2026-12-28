//! Completion assets for Cargo and the portable CPU path. The Rattle compiler
//! receives the same files through its --env interface in tools/build.
macro_rules! script {
    ($file:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/completions/", $file))
    };
}

pub const BASH: &str = script!("manytop.bash");
pub const ZSH: &str = script!("_manytop");
pub const FISH: &str = script!("manytop.fish");
pub const POWERSHELL: &str = script!("manytop.ps1");
pub const NUSHELL: &str = script!("manytop.nu");
pub const ELVISH: &str = script!("manytop.elv");
