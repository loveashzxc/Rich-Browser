//! What this window installs. Filled in by `build.rs`.

pub const PRODUCT: &str = env!("RICH_PRODUCT");
/// The browser's identity, which its data is kept under.
pub const IDENTIFIER: &str = env!("RICH_IDENTIFIER");
pub const VERSION: &str = env!("RICH_VERSION");
pub const PUBLISHER: &str = env!("RICH_PUBLISHER");
/// The browser's file in its folder.
pub const PROGRAM: &str = concat!(env!("RICH_BINARY"), ".exe");
/// What NSIS names its uninstaller.
pub const UNINSTALLER: &str = "uninstall.exe";
