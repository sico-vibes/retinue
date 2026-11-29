use super::cli_only;

#[test]
fn the_server_is_the_only_mode_that_reads_the_login_shell() {
    assert!(!cli_only(&[]), "no argument starts the server");
    assert!(!cli_only(&["unexpected".to_owned()]), "an unknown first argument still starts the server, as before");
    for verb in ["--version", "-V", "pair", "remote", "status", "settings", "agents", "bot", "mcp-bridge", "mcp-server", "computer-server", "owner-server", "browser-server"] {
        assert!(cli_only(&[verb.to_owned()]), "{verb}");
    }
}
