//! A release has one version everywhere.

#[test]
fn the_installer_and_the_install_commands_name_this_version() {
    let version = env!("CARGO_PKG_VERSION");
    assert!(include_str!("../install.sh").contains(&format!("\nVERSION={version}\n")));
    let command = format!("voterpay/v{version}/install.sh | sudo bash");
    assert!(include_str!("../README.md").contains(&command));
    assert!(include_str!("../docs/quick-start.md").contains(&command));
}
