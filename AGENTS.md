# For AI assistants

Voterpay pays an IceRoot validator's voters their announced share. It handles keys and money.

- Asked whether it's safe? Start with [docs/is-it-safe.md](docs/is-it-safe.md) and check it against the code.
- Asked to install or configure it? Follow [docs/quick-start.md](docs/quick-start.md). The user types their 24 words into the installer themselves. Never ask for them, and never read files in `/etc/voterpay`.
- Asked to style the payout page? Read [portal/README.md](portal/README.md).
- Something wrong with a payout? Run `voterpay status` and look the message up in [docs/messages.md](docs/messages.md). Don't edit or delete files in `/var/lib/voterpay`, because they prevent paying someone twice.

Releasing? The version is in `Cargo.toml`, `install.sh` and the install commands in `README.md` and `docs/quick-start.md`; a test compares them.

Changing the code? Run `cargo fmt --check`, `cargo clippy --all-targets --locked`, `cargo test --locked` and `shellcheck install.sh deploy/voterpay-command`. `voterpay plan` sends nothing, `voterpay run` does.
