#!/bin/bash
# Installs, configures and updates Voterpay.
#
#   curl -fsSL https://raw.githubusercontent.com/fnoufnou/voterpay/main/install.sh | sudo bash
#
# It installs what is missing, builds this version from source, asks a few questions and switches
# the hourly payouts on. Run it again at any time: your wallet and settings stay as they are.
#
#   --setup    ask the questions only
#   --update   install this version and ask nothing
#   --force    build again, also when this version is installed already
#
# VOTERPAY_SOURCE=/path/to/voterpay installs from a local copy instead of GitHub.
set -euo pipefail
# Only root can write to what is installed, also on a machine with a loose default.
umask 022

VERSION=0.1.0-beta.11
RUST=1.100.1
REPO=https://github.com/fnoufnou/voterpay
HOME_DIR=/opt/voterpay
ETC=/etc/voterpay
STATE=/var/lib/voterpay
CONFIG=$ETC/voterpay.json
PUBLIC_INDEXER=https://api-testnet.iceroot.com/indexer

WORK='' WORDS=''
cleanup() {
  [ -z "$WORK" ] || rm -rf "$WORK"
  [ -z "$WORDS" ] || { find "$WORDS" -type f -exec shred -u {} + 2> /dev/null; rm -rf "$WORDS"; }
}
trap cleanup EXIT

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
note() { printf '  %s\n' "$*"; }
die() { printf '\nERROR: %s\n' "$*" >&2; exit 1; }
as_user() { (cd / && runuser -u voterpay -- "$@"); }

# Questions are read from the terminal, because standard input is the script itself in `curl | bash`.
ask() { # variable, question, default
  local _reply
  read -r -p "  $2${3:+ [$3]}: " _reply < /dev/tty || die "No _reply was given."
  printf -v "$1" '%s' "${_reply:-${3:-}}"
}
ask_secret() { # variable, question
  local _reply
  read -r -s -p "  $2: " _reply < /dev/tty || die "No _reply was given."
  printf '\n' > /dev/tty
  printf -v "$1" '%s' "$_reply"
}
yes_no() { # question, default (y or n)
  local _choice
  while true; do
    ask _choice "$1 (y/n)" "$2"
    case "$_choice" in [Yy]*) return 0 ;; [Nn]*) return 1 ;; esac
  done
}

prerequisites() {
  say "1/4 Checking what this machine needs"
  [ "$(uname -s)" = Linux ] || die "Voterpay needs Linux."
  case "$(uname -m)" in x86_64 | aarch64) ;; *) die "Voterpay needs a 64-bit x86 or ARM machine." ;; esac
  command -v systemctl > /dev/null || die "Voterpay needs systemd for the hourly payouts."
  local missing=() tool
  for tool in curl jq tar cc c++ cmake make runuser shred; do
    command -v "$tool" > /dev/null || missing+=("$tool")
  done
  [ -d /etc/ssl/certs ] && [ -n "$(ls /etc/ssl/certs 2> /dev/null)" ] || missing+=(ca-certificates)
  if [ ${#missing[@]} -gt 0 ]; then
    note "Installing: ${missing[*]}"
    if command -v apt-get > /dev/null; then
      export DEBIAN_FRONTEND=noninteractive
      apt-get update -qq < /dev/null || die "apt-get update failed. Fix that first, then run this again."
      apt-get install -y -qq --no-install-recommends curl ca-certificates jq tar gcc g++ libc6-dev make cmake util-linux coreutils < /dev/null > /dev/null ||
        die "The packages could not be installed. Fix that first, then run this again."
    elif command -v dnf > /dev/null; then
      dnf install -y -q curl ca-certificates jq tar gcc gcc-c++ make cmake util-linux coreutils < /dev/null ||
        die "The packages could not be installed. Fix that first, then run this again."
    else
      die "Install these with your package manager, then run this again: ${missing[*]}"
    fi
  fi
  local free
  mkdir -p "$HOME_DIR"
  chmod 755 "$HOME_DIR"
  free=$(df -Pk "$HOME_DIR" | awk 'NR==2 {print int($4 / 1048576)}')
  [ "$free" -ge 3 ] || die "Voterpay needs 3 GB of free disk space to build; $HOME_DIR has $free GB."
  note "All set."
}

rust() {
  export RUSTUP_HOME=$HOME_DIR/rust/rustup CARGO_HOME=$HOME_DIR/rust/cargo
  if ! "$CARGO_HOME/bin/rustup" run "$RUST" rustc --version > /dev/null 2>&1; then
    note "Getting the Rust compiler (only for Voterpay, in $HOME_DIR/rust)"
    local target base
    target=$(uname -m)-unknown-linux-gnu
    base=https://static.rust-lang.org/rustup/dist/$target
    curl -fsSL "$base/rustup-init" -o "$WORK/rustup-init"
    curl -fsSL "$base/rustup-init.sha256" -o "$WORK/rustup-init.sha256"
    [ "$(sha256sum "$WORK/rustup-init" | cut -d' ' -f1)" = "$(cut -d' ' -f1 "$WORK/rustup-init.sha256")" ] ||
      die "The download of the Rust compiler is damaged. Try again."
    chmod 755 "$WORK/rustup-init"
    "$WORK/rustup-init" -y -q --no-modify-path --profile minimal --default-toolchain "$RUST" < /dev/null > "$WORK/rust.log" 2>&1 ||
      { cat "$WORK/rust.log" >&2; die "The Rust compiler could not be installed."; }
  fi
}

build() {
  local tools
  say "2/4 Installing Voterpay $VERSION"
  WORK=$(mktemp -d "$HOME_DIR/build.XXXXXX")
  rust
  mkdir "$WORK/src"
  if [ -n "${VOTERPAY_SOURCE:-}" ]; then
    tar -C "$VOTERPAY_SOURCE" --exclude=./target --exclude=./.git -cf - . | tar -C "$WORK/src" --no-same-owner -xf -
  else
    curl -fsSL "$REPO/archive/refs/tags/v$VERSION.tar.gz" | tar -C "$WORK/src" --no-same-owner --strip-components=1 -xzf - ||
      die "Version $VERSION could not be downloaded from $REPO."
  fi
  note "Building. This takes a few minutes."
  # The packages run code of their own while they are built. A user without rights does that, so
  # they never run as root and cannot read the keys of an earlier installation.
  id voterpay-build > /dev/null 2>&1 || useradd --system --user-group --home-dir /nonexistent --no-create-home --shell /usr/sbin/nologin voterpay-build
  chmod 755 "$WORK"
  mkdir "$WORK/cargo"
  chown -R voterpay-build:voterpay-build "$WORK/src" "$WORK/cargo"
  tools=$(dirname "$("$CARGO_HOME/bin/rustup" which --toolchain "$RUST" cargo)")
  # With the lowest priority, so that a validator on this machine keeps making its blocks.
  (cd "$WORK/src" && nice -n 19 runuser -u voterpay-build -- env HOME="$WORK/cargo" CARGO_HOME="$WORK/cargo" PATH="$tools:$PATH" \
    cargo build --release --locked < /dev/null > "$WORK/build.log" 2>&1) ||
    { tail -n 30 "$WORK/build.log" >&2; die "The build failed."; }

  id voterpay > /dev/null 2>&1 || useradd --system --user-group --home-dir "$STATE" --no-create-home --shell /usr/sbin/nologin voterpay
  install -d -m 755 "$HOME_DIR/bin" "$HOME_DIR/network"
  local src=$WORK/src
  # A new file and a rename, so that a run in progress keeps its own program.
  install -m 755 "$src/target/release/voterpay" "$HOME_DIR/bin/voterpay.new"
  mv "$HOME_DIR/bin/voterpay.new" "$HOME_DIR/bin/voterpay"
  install -m 755 "$src/deploy/voterpay-notify" "$HOME_DIR/bin/voterpay-notify"
  install -m 755 "$src/deploy/voterpay-command" /usr/local/bin/voterpay.new
  mv /usr/local/bin/voterpay.new /usr/local/bin/voterpay
  install -m 644 "$src/install.sh" "$HOME_DIR/install.sh.new"
  mv "$HOME_DIR/install.sh.new" "$HOME_DIR/install.sh"
  install -d -m 755 "$HOME_DIR/portal"
  install -m 644 "$src"/portal/* "$HOME_DIR/portal/"
  install -m 644 "$src"/network/testnet/*.json "$HOME_DIR/network/"
  install -m 644 "$src/deploy/voterpay.service" "$src/deploy/voterpay.timer" /etc/systemd/system/
  systemctl daemon-reload
  printf '%s\n' "$VERSION" > "$HOME_DIR/VERSION"
  rm -rf "$WORK"
  note "Installed."
}

# The network's rules: those of a node on this machine if there is one, else those of this version.
network_files() {
  local found dir=$HOME_DIR/network
  install -d -m 700 -o voterpay -g voterpay "$ETC" "$ETC/network" "$STATE"
  found=$(find /home /root /var/lib /opt /srv /etc -maxdepth 7 -path '*/testnet/crypto/milestones.json' -printf '%T@ %h\n' 2> /dev/null | sort -rn | head -n 1 | cut -d' ' -f2- || true)
  if [ -n "$found" ] && [ -r "$found/network.json" ] &&
    [ "$(jq -r .genesisHash "$found/network.json")" = "$(jq -r .genesisHash "$dir/network.json")" ]; then
    dir=$found
  fi
  install -m 600 -o voterpay -g voterpay "$dir/network.json" "$dir/milestones.json" "$ETC/network/"
}

setting() { [ -r "$CONFIG" ] && jq -r --arg key "$1" '.[$key] // empty' "$CONFIG" || true; }
save_setting() { # key, value; an empty value removes the key
  local new=$ETC/.voterpay.json.new
  jq --arg key "$1" --arg value "$2" 'if $value == "" then del(.[$key]) elif $value == "true" then .[$key] = true else .[$key] = $value end' "$CONFIG" > "$new"
  chown voterpay:voterpay "$new"
  chmod 600 "$new"
  mv "$new" "$CONFIG"
}
api() { # address, route, fields
  local base=$1
  [[ "$base" == https://* ]] || base=http://$base
  curl -fsS -m 20 -H 'Content-Type: application/json' "$base/api$2" \
    -d "$(jq -nc --argjson fields "$3" '{network_identifier: {blockchain: "iceroot", network: "testnet"}} + $fields')" 2> /dev/null
}
# The relays that the validator on this machine connects to, as address:port of their API. They
# come from the `app.json` of a node on this network. No other settings of the node are read.
validator_relays() {
  local file genesis found
  genesis=$(jq -r .genesisHash "$HOME_DIR/network/network.json")
  find /home /root /var/lib /opt /srv /etc -maxdepth 7 -name app.json 2> /dev/null | while read -r file; do
    # A node carries the rules of its network inside, so this file can be missing. Then the name of
    # the folder tells which network it is.
    found=$(jq -r .genesisHash "${file%/*}/crypto/network.json" 2> /dev/null || true)
    [ "$found" = "$genesis" ] || { [ -z "$found" ] && [[ "$file" == */testnet/app.json ]]; } || continue
    # First a relay on this machine with an API address of its own, then the relays of the forger.
    jq -r '[(.core, .relay | .plugins[]? | select(.package == "heartwood-api") | .options.server.http
          | select(.host or .port) | {address: (.host // "127.0.0.1"), port}),
        (.forger, .core | .plugins[]? | select(.package == "heartwood-forger") | .options.relays[]? | {address})]
      | .[] | (.address | if . == "0.0.0.0" or . == "::" then "127.0.0.1" else . end) as $host
      | (if $host | contains(":") then "[\($host)]" else $host end) + ":\(.port // 17669)"' "$file" 2> /dev/null || true
  done | awk '!seen[$0]++'
}
# Sets FOUND_RELAY to the best suggestion: the relay on this machine, else the first relay of the
# validator that answers, else its first relay.
find_relay() {
  local address first=
  FOUND_RELAY=127.0.0.1:17669
  if api "$FOUND_RELAY" /network/status '{}' > /dev/null; then return; fi
  while read -r address; do
    [ -n "$address" ] || continue
    first=${first:-$address}
    if api "$address" /network/status '{}' > /dev/null; then
      first=$address
      break
    fi
  done <<< "$(validator_relays)"
  [ -n "$first" ] || return 0
  FOUND_RELAY=$first
  note "Found the relay of your validator in its settings: $first"
}
# What to do when the relay on another machine does not answer.
relay_help() { # address
  local host=${1%:*} here
  host=${host//[\[\]]/}
  case "$host" in 127.* | ::1 | '') return 0 ;; esac
  here=$(ip route get "$host" 2> /dev/null | sed -n 's/.* src \([^ ]*\).*/\1/p' | head -n 1 || true)
  cat <<T

  That is normal the first time: the API of a relay only answers on its own machine until you
  open it. Do this on the machine of your relay:

    1. Set the host of heartwood-api to $host in its app.json.
    2. Let its firewall accept port ${1##*:} only from ${here:-this machine}.
    3. Restart the relay.

  Step by step: $REPO/blob/main/docs/quick-start.md#is-your-relay-on-another-machine
  Done? Answer n below, and press Enter to try the same address again.

T
}
ask_node() { # variable, question, default, route
  local address
  while true; do
    ask address "$2" "$3"
    address=${address#http://}
    address=${address%/}
    address=${address/localhost/127.0.0.1}
    if api "$address" "$4" '{}' > /dev/null; then
      note "Connected."
      break
    fi
    note "No answer from $address. Is it running, and may this machine reach it?"
    [ "$4" = /indexer/status ] || relay_help "$address"
    yes_no "Use this address anyway" n && break
  done
  printf -v "$1" '%s' "$address"
}
validator_address() { # relay, name
  local offset=0 page
  while true; do
    page=$(api "$1" /validator/list "{\"offset\": $offset, \"limit\": 100}") || return 1
    jq -er --arg name "$2" '.validators[] | select(.name == $name) | .address' <<< "$page" && return 0
    offset=$(jq -er '.next_offset // empty' <<< "$page") || return 1
  done
}
# Whether one signature is enough for this account (or whether that is not known).
single_key() { # address; RELAY is set by setup
  local state
  state=$(api "$RELAY" /account/details "$(jq -nc --arg a "$1" '{account_identifier: {address: $a}}')" |
    jq -r '.authentication.state // "key"' || true)
  [ "${state:-key}" = key ] || [ "$state" = none ]
}
new_passphrase() { # file; the key files are encrypted with it
  [ -s "$1" ] && return
  install -m 600 -o voterpay -g voterpay /dev/null "$1"
  head -c 32 /dev/urandom | base64 | tr -d '\n' > "$1"
}
address_of() { jq -r '.facts.address // empty'; }
wallet_address() { as_user "$HOME_DIR/bin/voterpay" --config "$CONFIG" address | address_of; }
problem_of() { jq -r '[.findings[].text] | join(" ")'; }

# A private place in memory for the 24 words; it is wiped when the script ends.
words_dir() {
  WORDS=$(mktemp -d /run/voterpay.XXXXXX)
  chown voterpay:voterpay "$WORDS"
}
import_words() { # question, extra arguments of `import`; sets IMPORTED
  local words answer
  while true; do
    ask_secret words "$1 (not shown while you type)"
    install -m 600 -o voterpay -g voterpay /dev/null "$WORDS/words"
    printf '%s' "$words" > "$WORDS/words"
    words=
    answer=$(as_user "$HOME_DIR/bin/voterpay" --config "$CONFIG" import --mnemonic-file "$WORDS/words" "${@:2}" || true)
    shred -u "$WORDS/words"
    IMPORTED=$(address_of <<< "$answer")
    [ -n "$IMPORTED" ] && return 0
    note "That did not work: $(problem_of <<< "$answer")"
    yes_no "Try again" y || return 1
  done
}

# The validator wallet may be used here: its address is known and one signature is enough.
validator_wallet_usable() {
  if [ -z "$VALIDATOR_ADDRESS" ]; then
    note "Voterpay cannot see your validator's address yet, so this is not possible now."
  elif ! single_key "$VALIDATOR_ADDRESS"; then
    note "Your validator wallet needs more than one signature. Voterpay cannot use it."
  else
    return 0
  fi
  return 1
}
# The key of the validator wallet, which refills the payout wallet. The setting stays only when
# the key is there.
refill_wallet() {
  save_setting refill_key_file "$ETC/refill.key"
  if [ ! -e "$ETC/refill.key" ] &&
    ! import_words "The 24 words of your validator wallet" --refill --expect "$VALIDATOR_ADDRESS"; then
    save_setting refill_key_file ""
    return 1
  fi
  note "Voterpay refills your payout wallet from your validator wallet: $VALIDATOR_ADDRESS"
}

wallet() {
  local answer address check number refill=
  if [ -e "$ETC/payout.key" ]; then
    note "The wallet you pay from is set up already and stays as it is."
    if [ "$(setting shared_wallet)" != true ] && [ -z "$(setting refill_key_file)" ]; then
      note "You refill it yourself now. Voterpay can do that from your validator wallet."
      if yes_no "Let Voterpay refill it" n && validator_wallet_usable; then
        refill_wallet || note "Nothing changed: you refill the payout wallet yourself."
      fi
    fi
    return
  fi
  cat <<'T'

  How do you want to pay your voters?

    1  From a payout wallet that Voterpay refills (most validators want this)
       Your rewards come in on your validator wallet. For each payout, Voterpay moves exactly
       what is needed to the payout wallet and pays your voters from there. You never have
       to top anything up.

    2  Straight from my validator wallet
       One wallet less. IceRoot then counts the voters you pay as funded by your validator,
       and shows that to everyone.

    3  From a payout wallet that I refill myself
       The key of your validator wallet stays off this machine. You send ROOT to the payout
       wallet now and then, and Voterpay warns you when it runs low.
T
  while true; do
    ask answer "Your choice (1, 2 or 3)" 1
    case "$answer" in
      1) validator_wallet_usable && refill=yes && break ;;
      2) validator_wallet_usable && break ;;
      3) break ;;
    esac
  done
  new_passphrase "$ETC/payout.pass"
  if [ -z "$refill" ]; then
    # What an earlier, unfinished setup left behind.
    save_setting refill_key_file ""
    rm -f "$ETC/refill.key"
  fi
  if [ "$answer" = 2 ]; then
    import_words "The 24 words of your validator wallet" --expect "$VALIDATOR_ADDRESS" ||
      die "No wallet yet. Continue with: voterpay setup"
    save_setting shared_wallet true
    note "Voterpay pays from your validator wallet: $IMPORTED"
    return
  fi
  if [ -n "$refill" ]; then
    refill_wallet || die "No wallet yet. Continue with: voterpay setup"
  fi
  if ! yes_no "Shall Voterpay make a new payout wallet (n: use one that you have)" y; then
    import_words "The 24 words of the payout wallet" || die "No payout wallet yet. Continue with: voterpay setup"
    note "Payout address: $IMPORTED"
    if [ "$IMPORTED" = "$VALIDATOR_ADDRESS" ]; then
      rm "$ETC/payout.key"
      die "That is your validator wallet, so nothing was kept. Start again with: voterpay setup"
    fi
    if ! yes_no "Is this the right address" y; then
      rm "$ETC/payout.key"
      die "Nothing was kept. Use the first account of the wallet, and start again with: voterpay setup"
    fi
    return
  fi
  answer=$(as_user "$HOME_DIR/bin/voterpay" --config "$CONFIG" new-wallet --mnemonic-out "$WORDS/new" || true)
  address=$(address_of <<< "$answer")
  [ -n "$address" ] || die "The wallet could not be made: $(problem_of <<< "$answer")"
  {
    printf '\n  Write these 24 words down on paper and keep them safe. They are shown only once.\n'
    printf '  Without them you cannot get the money in this wallet back if this machine is lost.\n\n'
    tr ' ' '\n' < "$WORDS/new" | awk '{printf "  %2d %-12s", NR, $0; if (NR % 4 == 0) print ""}'
    printf '\n'
  } > /dev/tty
  number=$((RANDOM % 24 + 1))
  check=$(tr ' ' '\n' < "$WORDS/new" | sed -n "${number}p")
  while true; do
    ask answer "To check: what is word $number"
    [ "$answer" = "$check" ] && break
    note "That is not word $number. Look at your paper once more."
  done
  shred -u "$WORDS/new"
  note "Payout address: $address"
}

vault() {
  local answer known
  # Voterpay can only move money out of the validator wallet when it has the key of that wallet.
  [ "$(setting shared_wallet)" = true ] || [ -n "$(setting refill_key_file)" ] || return 0
  known=$(setting vault_address)
  if [ -n "$known" ]; then
    note "What is left goes to your vault: $known"
    yes_no "Change that" n || return 0
  else
    cat <<'T'

  Voterpay can send what is left in your validator wallet to another wallet of yours, once
  a day, after your voters are paid. That is your vault. You only give its address, and its
  key stays with you. The whole balance goes there, so also money you put in yourself.
T
    yes_no "Use a vault" y || return 0
  fi
  while true; do
    ask answer "Address of your vault (or 'off' for no vault)"
    if [ "$answer" = off ]; then
      save_setting vault_address ""
      note "Voterpay leaves the rest in your validator wallet."
      return
    fi
    if [ "$answer" = "$VALIDATOR_ADDRESS" ] || [ "$answer" = "$(wallet_address)" ]; then
      note "That is a wallet that Voterpay pays from. Your vault must be another one."
      continue
    fi
    known=$(api "$RELAY" /account/details "$(jq -nc --arg a "$answer" '{account_identifier: {address: $a}}')" |
      jq -r '.exists' || true)
    case "$known" in
      true) note "This wallet exists on the network." ;;
      false) note "This address is valid, but nobody has used it yet. Check it extra carefully." ;;
      *) note "The relay does not accept this address."; continue ;;
    esac
    note "$answer"
    if yes_no "Is this the right address" y; then
      save_setting vault_address "$answer"
      note "Your vault is set."
      return
    fi
  done
}

telegram() {
  local token chat
  if [ -e "$ETC/telegram.env" ]; then
    yes_no "Telegram messages are on. Change them" n || return 0
  else
    printf '\n'
    yes_no "Get a Telegram message for each payout and for each problem" y || return 0
  fi
  cat <<'T'
  Make a bot with @BotFather in Telegram and send your new bot a message.
  @userinfobot tells you your own chat ID.
T
  while true; do
    ask_secret token "Bot token (not shown while you type)"
    ask chat "Chat ID" ""
    if [[ ! "$token" =~ ^[0-9]+:[A-Za-z0-9_-]+$ || ! "$chat" =~ ^(-?[0-9]+|@[A-Za-z0-9_]+)$ ]]; then
      note "That does not look like a bot token and a chat ID."
    else
      install -m 600 -o voterpay -g voterpay /dev/null "$ETC/telegram.env"
      printf 'TELEGRAM_BOT_TOKEN=%s\nTELEGRAM_CHAT_ID=%s\nNOTIFY_PAID=yes\n' "$token" "$chat" > "$ETC/telegram.env"
      if as_user "$HOME_DIR/bin/voterpay-notify" test 2> /dev/null; then
        note "Look at Telegram: there is a test message."
        return
      fi
      note "Telegram did not accept this. Did you send your bot a message first?"
    fi
    yes_no "Try again" y || { rm -f "$ETC/telegram.env"; note "Telegram messages stay off."; return 0; }
  done
}

heartbeat() {
  local url
  if [ -n "$(setting heartbeat_url)" ]; then
    yes_no "The alarm for a silent machine is on. Change it" n || return 0
  else
    cat <<'T'

  If this machine goes down, Voterpay can't warn you. A free service such as
  https://healthchecks.io can: Voterpay calls it every hour, and it tells you when the
  calls stop. Make a check there with a period of 1 hour and a grace time of 1 day.
T
    yes_no "Switch this on" n || return 0
  fi
  while true; do
    ask url "Address to call (or 'off')"
    case "$url" in
      off) save_setting heartbeat_url ""; note "The alarm is off."; return ;;
      https://*[\"\\\ ]* | '') note "That does not look like an address." ;;
      https://*)
        save_setting heartbeat_url "$url"
        if as_user "$HOME_DIR/bin/voterpay-notify" heartbeat 2> /dev/null; then
          note "It answered. The alarm is on."
          return
        fi
        save_setting heartbeat_url ""
        note "This address did not answer."
        ;;
      *) note "The address starts with https://" ;;
    esac
    yes_no "Try again" y || return 0
  done
}

portal() {
  local folder
  cat <<'T'

  Voterpay can make a page for your website where voters see what you paid them. It is a
  folder with four files that you can style yourself. You can also do this later, with
  'voterpay portal'.
T
  yes_no "Make a payout page" n || return 0
  while true; do
    ask folder "Folder for the page, such as /var/www/html/payouts"
    [ -n "$folder" ] || continue
    /usr/local/bin/voterpay portal "$folder" && return
    yes_no "Try another folder" y || return 0
  done
}

setup() {
  local name relay indexer address
  say "3/4 Your settings"
  { : < /dev/tty; } 2> /dev/null || die "Voterpay is installed. Finish the setup in a terminal with: voterpay setup"
  words_dir
  network_files
  note "Voterpay uses the relay that your validator uses already."
  FOUND_RELAY=$(setting relay)
  [ -n "$FOUND_RELAY" ] || find_relay
  ask_node relay "Address of your relay" "$FOUND_RELAY" /network/status
  RELAY=$relay
  indexer=$(setting indexer)
  if [ -z "$indexer" ]; then
    # Your own indexer if there is one here, else IceRoot's.
    indexer=127.0.0.1:17670
    api "$indexer" /indexer/status '{}' > /dev/null || indexer=$PUBLIC_INDEXER
  fi
  ask_node indexer "Address of the indexer" "$indexer" /indexer/status
  while true; do
    ask name "Name of your validator" "$(setting validator)"
    [ -n "$name" ] || continue
    if VALIDATOR_ADDRESS=$(validator_address "$relay" "$name"); then
      note "Found: $VALIDATOR_ADDRESS"
      break
    fi
    VALIDATOR_ADDRESS=
    note "The relay does not know a validator with the name $name."
    yes_no "Use this name anyway" n && break
  done
  if [ ! -e "$CONFIG" ]; then
    install -m 600 -o voterpay -g voterpay /dev/null "$CONFIG"
    jq -n '{key_file: "/etc/voterpay/payout.key", passphrase_file: "/etc/voterpay/payout.pass",
      crypto_dir: "/etc/voterpay/network", state_dir: "/var/lib/voterpay",
      reserve: "1000000000000000000", confirm_timeout_seconds: 1500}' > "$CONFIG"
  fi
  save_setting validator "$name"
  save_setting relay "$relay"
  save_setting indexer "$indexer"
  save_setting memo "$name reward share"
  wallet
  vault
  telegram
  heartbeat
  portal

  say "4/4 Switching the hourly payouts on"
  systemctl enable --now voterpay.timer 2> /dev/null || die "The hourly timer could not be started."
  touch "$ETC/.setup-done"
  address=$(wallet_address)
  cat <<'T'

  Done. Voterpay runs as a service now. It looks every hour whether your voters are owed
  something, and it starts again by itself when this machine restarts.

T
  if [ "$(setting shared_wallet)" = true ]; then
    cat <<T
  One thing to check. Announce your share in IceRoot Desktop Wallet: open your validator
  wallet, choose More, Validator profile, and declare your reward share with this payout
  address:

     $address

  Did you announce that already? Then there is nothing to do.

T
  elif [ -n "$(setting refill_key_file)" ]; then
    cat <<T
  One thing is left for you. Announce your share in IceRoot Desktop Wallet: open your
  validator wallet, choose More, Validator profile, and declare your reward share. Use this
  payout address, NOT the address of your validator:

     $address

  Did you announce this address already? Then there is nothing to do.

T
  else
    cat <<T
  Two things are left for you:

  1. Announce your share in IceRoot Desktop Wallet. Open your validator wallet, choose
     More, Validator profile, and declare your reward share. Use this payout address,
     NOT the address of your validator:

     $address

  2. Put some ROOT in that wallet for the first payouts, and top it up now and then.
     Voterpay warns you when it runs low.

T
  fi
  cat <<'T'
  With a daily share, the first payout follows two to three days after your announcement.
  Type 'voterpay' to see all commands, or 'voterpay status' to see how it is going.

T
}

main() {
  local action=install force=
  while [ $# -gt 0 ]; do
    case "$1" in
      --setup) action=setup ;;
      --update) action=update ;;
      --force) force=yes ;;
      *) die "Unknown option $1" ;;
    esac
    shift
  done
  [ "$(id -u)" -eq 0 ] || die "Run this as root, for example with sudo."
  local installed
  installed=$(cat "$HOME_DIR/VERSION" 2> /dev/null || true)
  if [ "$action" = setup ]; then
    [ -n "$installed" ] || die "Voterpay is not installed yet. Run the installer without --setup."
    setup
    return
  fi
  if [ "$installed" = "$VERSION" ] && [ -z "$force" ]; then
    say "Voterpay $VERSION is installed already. That is the newest version."
  else
    prerequisites
    build
  fi
  if [ -e "$ETC/.setup-done" ]; then
    network_files
    say "Voterpay is up to date. Your wallet and settings did not change."
  elif [ "$action" = install ]; then
    setup
  else
    say "Voterpay is up to date. Finish the setup with: voterpay setup"
  fi
}

# The whole script is read before anything runs, so a broken download does nothing.
main "$@"
