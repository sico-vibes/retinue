//! The ACP providers `retinue-adapter-acp` serves, from one table.
//!
//! OpenCode is not a row here: it has its own discovery path (a stored
//! credential read, a sign-in probe against its background service) and its own
//! launch flags, and its behaviour must not change. A row is a provider that
//! works through the same adapter with nothing provider-specific left to do.
//!
//! Antigravity and Grok Build are the two optional providers (owner decision,
//! 3 December 2026). Gemini CLI was removed on 3 November 2026; Qwen Code and
//! the old Cursor CLI (`agent acp`) on 3 December 2026; Retinue no longer looks
//! for any of them.
//!
//! The three main providers (claude, codex, opencode) are always on; every
//! provider in this table is optional and off until the owner turns it on
//! (11 November 2026).

/// One provider the ACP adapter runs.
#[derive(Debug, Clone, Copy)]
pub struct AcpProvider {
    /// The provider id stored on runtimes, bots and sessions.
    pub provider: &'static str,
    pub display_name: &'static str,
    /// The executable name looked up on `PATH`.
    pub command: &'static str,
    /// The arguments that put the CLI into ACP mode, after the adapter's own.
    pub args: &'static [&'static str],
    /// What the owner runs in a terminal to sign in. It holds no secret.
    pub sign_in_command: &'static str,
    pub install_hint: &'static str,
    /// Text that the CLI's `--help` prints when it can run in ACP mode: the proof discovery looks for.
    pub probe_token: &'static str,
}

pub const ACP_PROVIDERS: &[AcpProvider] = &[
    // Google's Antigravity CLI documents `agy acp` as an Agent Client Protocol
    // server over stdin/stdout (antigravity.google/docs/ide/extensions/acp), and
    // `agy acp --login` as the in-terminal sign-in.
    //
    // VERIFIED ON WINDOWS (21 November 2026, agy 1.5.13): `agy --help` lists the
    // `acp` subcommand, and `agy acp` answers `initialize` with `authMethods`
    // (four Google sign-in methods) whether or not anyone is signed in. The
    // sign-in evidence is `session/new`: it opens a session and reports the
    // account's tier under `_meta.antigravity.tier` when the CLI holds a
    // keyring sign-in, and a server with nothing signed in refuses with `-32000`
    // "Authentication required". `retinue-runtime` asks exactly that, without
    // reading the keyring.
    //
    // Its sign-in is the CLI's own keyring flow: Retinue never reads it, and the
    // provider is single-account (the machine's own sign-in).
    AcpProvider {
        provider: "antigravity",
        display_name: "Antigravity",
        command: "agy",
        args: &["acp"],
        sign_in_command: "agy acp --login",
        install_hint: "Install the Antigravity CLI from antigravity.google/docs/getting-started",
        probe_token: "acp",
    },
    // xAI's Grok Build is the renamed Cursor CLI: the CLI is `grok` and its docs
    // run the ACP server with `grok agent stdio` (3 December 2026, owner decision;
    // Cursor's `agent acp` id is retired).
    AcpProvider {
        provider: "grok",
        display_name: "Grok Build",
        command: "grok",
        args: &["agent", "stdio"],
        sign_in_command: "grok login",
        install_hint: "Install the Grok Build CLI from x.ai/cli",
        probe_token: "agent",
    },
];

/// The providers that are always on (owner decision, 11 November 2026): Claude
/// Code, Codex and OpenCode. Every other provider is optional and off until the
/// owner turns it on; `runtimes.disabled` cannot switch these three off.
pub const MAIN_PROVIDERS: [&str; 3] = ["claude", "codex", "opencode"];

/// Whether a provider is one of the three that are always on.
pub fn is_main_provider(provider: &str) -> bool {
    MAIN_PROVIDERS.contains(&provider)
}

/// Every provider behind the owner's switch: all of them but the three main ones.
pub fn optional_providers() -> Vec<&'static str> {
    discovery_ids().into_iter().filter(|id| !is_main_provider(id)).collect()
}

/// The row for a table provider.
pub fn acp_provider(provider: &str) -> Option<&'static AcpProvider> {
    ACP_PROVIDERS.iter().find(|row| row.provider == provider)
}

/// Whether a provider is served by `retinue-adapter-acp`: OpenCode, or a table
/// row. This is the single answer for "does this provider speak ACP", used by
/// discovery, capabilities, attachments and images.
pub fn is_acp_provider(provider: &str) -> bool {
    provider == "opencode" || acp_provider(provider).is_some()
}

/// The arguments that put a provider's CLI into ACP mode. OpenCode 1.x and 2.x
/// take the `acp` subcommand; a table row names its own flag.
pub fn acp_launch_args(provider: &str) -> &'static [&'static str] {
    match acp_provider(provider) {
        Some(row) => row.args,
        // OpenCode, and the adapter's own default: the `acp` subcommand.
        None => &["acp"],
    }
}

/// A provider's own arguments with the ACP launch flags removed, keeping an
/// npm shim's script: `grok agent stdio` becomes the bare `grok`. `--version`
/// and `usage --json` must reach the bare CLI, because `grok agent stdio
/// --version` is refused as an unknown argument.
pub fn without_acp_launch_args(provider: &str, args: &[String]) -> Vec<String> {
    let acp = acp_launch_args(provider);
    let mut args = args.to_vec();
    if !acp.is_empty()
        && args.len() >= acp.len()
        && args[args.len() - acp.len()..]
            .iter()
            .map(String::as_str)
            .eq(acp.iter().copied())
    {
        args.truncate(args.len() - acp.len());
    }
    args
}

/// Every provider Retinue looks for on `PATH`, in display order.
pub fn discovery_ids() -> [&'static str; 5] {
    ["claude", "codex", "opencode", ACP_PROVIDERS[0].provider, ACP_PROVIDERS[1].provider]
}

/// The sentence Settings shows for a provider that is not installed, or that
/// needs a sign-in command of its own.
pub fn install_hint(provider: &str) -> Option<&'static str> {
    acp_provider(provider).map(|row| row.install_hint)
}

/// The command the owner runs in a terminal to sign in to the provider's CLI.
pub fn sign_in_command(provider: &str) -> Option<&'static str> {
    acp_provider(provider).map(|row| row.sign_in_command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_names_the_flags_the_clis_ask_you_to_use() {
        assert_eq!(acp_launch_args("antigravity"), &["acp"]);
        assert_eq!(acp_launch_args("grok"), &["agent", "stdio"]);
        // OpenCode keeps the subcommand it has always used.
        assert_eq!(acp_launch_args("opencode"), &["acp"]);
        // `--version` and `usage --json` ask the bare CLI, keeping an npm shim's script.
        let grok = vec!["agent".to_string(), "stdio".to_string()];
        assert!(without_acp_launch_args("grok", &grok).is_empty());
        let shim = vec!["C:/npm/grok.js".to_string(), "agent".to_string(), "stdio".to_string()];
        assert_eq!(without_acp_launch_args("grok", &shim), vec!["C:/npm/grok.js"]);
        assert_eq!(without_acp_launch_args("antigravity", &["acp".to_string()]), Vec::<String>::new());
        assert_eq!(without_acp_launch_args("grok", &["agent".to_string()]), vec!["agent"]);
        for row in ACP_PROVIDERS {
            assert!(!row.args.is_empty() && !row.probe_token.is_empty());
            assert!(row.sign_in_command.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-'), "the sign-in command has no shell syntax");
            assert!(!row.display_name.is_empty() && !row.install_hint.is_empty());
        }
    }

    // Antigravity (11 November 2026): the command line is Google's, not a run.
    #[test]
    fn antigravity_is_an_optional_acp_provider_launched_as_its_documentation_says() {
        let row = acp_provider("antigravity").expect("Antigravity is a table row");
        assert_eq!(row.command, "agy");
        assert_eq!(row.args, &["acp"]);
        assert_eq!(acp_launch_args("antigravity"), &["acp"]);
        assert_eq!(row.sign_in_command, "agy acp --login");
        assert!(is_acp_provider("antigravity"));
        assert!(discovery_ids().contains(&"antigravity"));
        assert!(!is_main_provider("antigravity"), "it is behind the owner's switch");
    }

    // 3 December 2026: the Cursor CLI became Grok Build (`grok`, ACP mode
    // `grok agent stdio`). Its old `agent acp` id is gone.
    #[test]
    fn grok_build_is_the_renamed_cursor_cli() {
        let row = acp_provider("grok").expect("Grok Build is a table row");
        assert_eq!(row.display_name, "Grok Build");
        assert_eq!(row.command, "grok");
        assert_eq!(row.args, &["agent", "stdio"]);
        assert_eq!(row.install_hint, "Install the Grok Build CLI from x.ai/cli");
        assert!(discovery_ids().contains(&"grok"));
        assert!(acp_provider("cursor").is_none(), "the old Cursor id is retired");
    }

    #[test]
    fn the_first_three_providers_are_the_only_ones_that_are_always_on() {
        assert_eq!(MAIN_PROVIDERS, ["claude", "codex", "opencode"]);
        for main in MAIN_PROVIDERS { assert!(is_main_provider(main), "{main}"); }
        for optional in ["antigravity", "grok", "cursor", "qwen", "pi", "gemini", ""] {
            assert!(!is_main_provider(optional), "{optional}");
        }
        assert_eq!(optional_providers(), ["antigravity", "grok"]);
    }

    #[test]
    fn only_opencode_and_the_table_rows_speak_acp() {
        assert!(is_acp_provider("opencode"));
        assert!(is_acp_provider("antigravity") && is_acp_provider("grok"));
        for provider in ["claude", "codex", "", "gemini", "qwen", "pi", "cursor"] {
            assert!(!is_acp_provider(provider), "{provider}");
            assert!(acp_provider(provider).is_none(), "{provider}");
        }
        assert_eq!(discovery_ids(), ["claude", "codex", "opencode", "antigravity", "grok"]);
    }

    // 3 December 2026: the owner kept five coding agents and removed the rest.
    #[test]
    fn removed_providers_are_no_longer_discovered_or_described() {
        for provider in ["pi", "qwen", "gemini", "cursor", "kimi", "goose", "amp", "copilot", "droid"] {
            assert!(!discovery_ids().contains(&provider), "{provider}");
            assert_eq!(install_hint(provider), None, "{provider}");
            assert_eq!(sign_in_command(provider), None, "{provider}");
        }
        // A kept provider keeps its own answers.
        assert_eq!(install_hint("antigravity"), Some(ACP_PROVIDERS[0].install_hint));
        assert_eq!(sign_in_command("grok"), Some(ACP_PROVIDERS[1].sign_in_command));
    }
}
