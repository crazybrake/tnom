# a tnom server in the Tor network

## status

this document tells how to put `tnomd` behind a Tor onion service: on Linux
with the `tor` package (Ubuntu), on Linux in Docker, and on macOS with
Homebrew `tor` (no Docker). the clients reach such a server only through
Tor: the codes hold only the onion address, so the server host stays
hidden, and the server does not see the network address of a client.

checked live:

- macOS with Homebrew `tor` 0.4.9 (2026-12-13): an onion service to
  `tnomd`, `--setup` and a voucher with the onion endpoint, and a `tnom`
  that starts by the voucher through Tor (23 s) and makes a chat. `tor` ran
  as `tor -f` with the lines of this document and its own folders, not as
  `brew services`, so that the check did not change the host.
- Ubuntu 24.04 with the `tor` package: the server of the owner runs this
  way since 2026-12-11; on 2026-12-13 its onion name and its
  `--public-endpoint` were the same.
- Linux in Docker (2026-12-13, Docker 29.2 in a Linux VM of colima,
  aarch64): each command of the section, then a `tnom` that starts by the
  voucher through Tor (15 s) and makes a chat.

## how it works

`tnomd` has no Tor code. a standard `tor` on the same host publishes an
onion service: `NAME.onion:443` goes to `127.0.0.1:7443`, where `tnomd`
listens (its default). no port of the host is open to the network.

`tnomd` must know its onion name: `--public-endpoint NAME.onion:443` puts
it into each code that it makes (the server code and each voucher). the
clients have Tor built in (Arti), so a person needs no other program: the
first connection takes 10 to 30 s. where the network blocks Tor, a client
uses a bridge ([usage](usage.md), section "Tor").

the key of the onion service is its address. keep the folder of the onion
service with the profile of `tnomd`: a lost key is a new address, and each
code of the old address stops working.

rules of `tnomd` for an onion server:

- `--public-endpoint` must be a v3 onion name (56 characters) with a port,
  else `tnomd` stops with exit 64 "The onion address must be a v3 address".
- `--objects-endpoint` (default none) must be an onion address too, else
  exit 64 "With an onion public endpoint, the objects endpoint must be an
  onion address": a direct objects endpoint gives away the host.
- an endpoint with no port stops `tnomd` with exit 64 "An endpoint must be
  HOST:PORT".

## Linux with the tor package (Ubuntu 24.04)

build `tnomd` as the [README](../README.md#build-requirements) says, then
install `tor`:

```sh
sudo apt-get install tor
```

add the onion service at the end of `/etc/tor/torrc`. the folder must be
under `/var/lib/tor`: the AppArmor profile of the `tor` package
(`system_tor`) does not let `tor` write anywhere else.

```text
HiddenServiceDir /var/lib/tor/tnomd/
HiddenServicePort 443 127.0.0.1:7443
```

restart `tor` (a reload does not make the folder), and read the onion name:

```sh
sudo systemctl restart tor
sudo cat /var/lib/tor/tnomd/hostname
```

make the profile of `tnomd` with the onion name. `--setup` shows the server
code and then serves; stop it with Ctrl-C:

```sh
./target/release/tnomd --setup \
  --public-endpoint NAME.onion:443
```

make vouchers while the server is stopped, with the same endpoint:

```sh
./target/release/tnomd --voucher 1 --qr \
  --public-endpoint NAME.onion:443
```

run `tnomd` with `--public-endpoint NAME.onion:443` as a systemd service:
see [tnomd as a service](server-service.md), section "systemd". keep a copy
of `/var/lib/tor/tnomd/` (the files `hs_ed25519_secret_key` and
`hs_ed25519_public_key`) with the copy of the profile.

## macOS with Homebrew tor

build `tnomd` as the [README](../README.md#build-requirements) says, then
install `tor` with Homebrew:

```sh
brew install tor
```

Homebrew `tor` reads `$(brew --prefix)/etc/tor/torrc`. make that file
(Homebrew installs only `torrc.sample`) with the onion service. on Apple
silicon the prefix is `/opt/homebrew`; `tor` needs a full path:

```text
HiddenServiceDir /opt/homebrew/var/lib/tor/tnomd/
HiddenServicePort 443 127.0.0.1:7443
```

`tor` makes the last folder of the path, not its parents. make the parent,
start `tor` as a service of the user (launchd, at each login), and read the
onion name:

```sh
mkdir -p /opt/homebrew/var/lib/tor
brew services restart tor
cat /opt/homebrew/var/lib/tor/tnomd/hostname
```

then make the profile and the vouchers as on Ubuntu:

```sh
./target/release/tnomd --setup \
  --public-endpoint NAME.onion:443
./target/release/tnomd --voucher 1 --qr \
  --public-endpoint NAME.onion:443
```

run `tnomd` with `--public-endpoint NAME.onion:443` under launchd: see
[tnomd as a service](server-service.md), section "launchd". keep a copy of
`/opt/homebrew/var/lib/tor/tnomd/` with the copy of the profile.

## Linux in Docker

[`deploy/tor/compose.yaml`][deploy] runs two containers: `tnomd` on an
internal network with no published port and no route out, and `tor`, which
publishes it as `NAME.onion:443`. `tor` reaches `tnomd` at a fixed address
(`HiddenServicePort` takes an IP address, not a name). the image of `tnomd`
builds from the source of the repository ([`Dockerfile`][image]). use it on
a Linux host; on macOS, use the section "macOS with Homebrew tor".

run each command from `deploy/tor`. put the password of the server into
`tnomd-password` there (git and Docker ignore this file), and build:

```sh
cd deploy/tor
printf '%s\n' 'A PASSWORD OF 12 OR MORE BYTES' > tnomd-password
chmod 600 tnomd-password
TNOM_ONION=x docker compose build
```

compose needs `TNOM_ONION` for each command; before the onion name is
known, any value works. start `tor` alone and read the onion name:

```sh
TNOM_ONION=x docker compose up -d tor
docker compose exec tor cat /var/lib/tor/tnomd/hostname
export TNOM_ONION=NAME.onion:443
```

make the profile in the volume. the password comes from the file, and the
terminal shows the server code; stop with Ctrl-C after `Listening:`:

```sh
docker compose run --rm tnomd \
  tnomd -p /data/server --listen 0.0.0.0:7443 \
  --public-endpoint "$TNOM_ONION" --setup
```

start the server, and make vouchers while it is stopped:

```sh
docker compose up -d
docker compose stop tnomd
docker compose run --rm tnomd \
  tnomd -p /data/server --public-endpoint "$TNOM_ONION" --voucher 1 --qr
docker compose start tnomd
```

the volume `tor-keys` holds the key of the onion service, and the volume
`tnomd-data` holds the profile: keep a copy of both.

## check

on another machine, start `tnom` and paste a voucher code at the first
start. the bottom line shows "Tor: connecting N%", then "Tor: ready", and
the profile opens. `tnom-gui` shows the same line while it opens the
profile.

## links and references

- [tnomd as a service](server-service.md)
- [usage](usage.md)
- [Tor design](superpowers/specs/2026-12-10-tor-design.md)
- [threat model](threat-model.md)

[deploy]: ../deploy/tor/compose.yaml
[image]: ../deploy/tnomd/Dockerfile
