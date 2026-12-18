//! The build identity the binary reports: `/healthz`, `--version` and `cinnabar doctor`.
//!
//! CI stamps the image with `r<commit count>.<short sha>` as the `CINNABAR_VERSION` build arg, which
//! the Dockerfile turns into an environment variable for `cargo build`. `option_env!` reads it at
//! compile time and yields `Option<&'static str>`; the difference from `env!` is that a missing
//! variable is `None` rather than a compile error, so a plain `cargo build` on the laptop needs
//! nothing set and honestly says `dev`. Either way the string is baked into the binary, so answering
//! `/healthz` never reads a file or an environment variable at run time.

/// The version stamped at build time, or `dev` for a local build.
pub const VERSION: &str = match option_env!("CINNABAR_VERSION") {
    Some(stamped) => stamped,
    None => "dev",
};
