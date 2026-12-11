# tnomd as a service

## status

this document tells how to run `tnomd` under a supervisor: systemd on
Linux, launchd on macOS, or Docker. the profile must exist first: run
`tnomd --setup` one time in a terminal, as the operator. setup writes the
enrollment secret and the server code to the terminal only. a setup under a
supervisor, with no terminal, makes the profile and serves, but it shows no
secret: it writes
`Profile created at PATH. The enrollment secret is not shown: no terminal. Show it with tnomd --show-enrollment on a terminal.`
on standard error, so the secret never goes to a log. then run
`tnomd --show-enrollment` in a terminal for the secret and the server code.

## the password

`tnomd` reads the profile password from the first source that is set:

1. `--password-fd N`: a file descriptor, for scripts and tests.
1. `--password-file PATH`, or the environment variable
   `TNOMD_PASSWORD_FILE=PATH`. the environment holds the path, never the
   password.
1. `$CREDENTIALS_DIRECTORY/tnomd-password`: a systemd credential
   (`LoadCredential` or `LoadCredentialEncrypted`), read with no option.
1. the terminal prompt.

with no source and no terminal, `tnomd` stops with an error that names the
sources.

a password file must be a regular file (a link to one is followed) that the
group and the others cannot write; else `tnomd` refuses to start. a file
that the others can read gives a warning. one line end at the end of the
file is removed. there is no password in an environment variable: a value
there shows in `/proc/PID/environ`, `systemctl show`, and `docker inspect`
even after the process removes it.

## systemd

```ini
# /etc/systemd/system/tnomd.service
[Unit]
Description=tnom server
After=network-online.target
Wants=network-online.target

[Service]
User=tnomd
ExecStart=/usr/local/bin/tnomd -p /var/lib/tnomd/server --listen 0.0.0.0:7443
LoadCredential=tnomd-password:/etc/tnomd/password
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

the limits of large objects and of all records are flags too, for example a
smaller disk:
`ExecStart=/usr/local/bin/tnomd -p /var/lib/tnomd/server --listen 0.0.0.0:7443 --total-bytes 2GiB --transfer-total-bytes 1GiB --transfer-log-bytes 512MiB`.
`--max-connections` (default 10000) and `--idle-timeout` (default 120 s)
bound the connections; for example `--max-connections 2000`. the defaults
are `--transfer-log-bytes 2GiB`, `--transfer-rate 64MiB`,
`--transfer-total-bytes 4GiB` (less than the total), and
`--total-bytes 8GiB` (README.md, "limits of large objects and of all
records").

`/etc/tnomd/password` has mode `0600` and the owner root; systemd gives the
service a copy in `$CREDENTIALS_DIRECTORY`. with `LoadCredentialEncrypted`,
the file is made with `systemd-creds encrypt`.

## launchd

```xml
<!-- ~/Library/LaunchAgents/org.example.tnomd.plist -->
<plist version="1.0">
<dict>
  <key>Label</key><string>org.example.tnomd</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/local/bin/tnomd</string>
    <string>--password-file</string>
    <string>/Users/OPERATOR/.tnomd-password</string>
  </array>
  <key>KeepAlive</key><true/>
</dict>
</plist>
```

the password file has mode `0600`.

## Docker

```yaml
# compose.yaml
services:
  tnomd:
    image: tnomd:local
    command: ["tnomd", "-p", "/data/server", "--listen", "0.0.0.0:7443"]
    environment:
      TNOMD_PASSWORD_FILE: /run/secrets/tnomd_password
    secrets: [tnomd_password]
    volumes: ["tnomd-data:/data"]
    ports: ["7443:7443"]
secrets:
  tnomd_password:
    file: ./tnomd-password
volumes:
  tnomd-data:
```

Docker mounts the secret as root with mode `0444`: `tnomd` starts and
writes the warning that others can read the file. inside the container only
`tnomd` runs, so that is the expected case.

## Tor onion service

`tnomd` has no Tor code. in [`deploy/tor`](../deploy/tor/compose.yaml) a
standard `tor` publishes it as an onion service: `tnomd` is only on an
internal network with no published port and no route out, and `tor` reaches
it at a fixed address (`HiddenServicePort` takes an IP address, not a
name).

1. build the image `tnomd:local`, put the password into
   `deploy/tor/tnomd-password` (mode `0600`), and start `tor` alone:
   `docker compose -f deploy/tor/compose.yaml up -d tor`. `TNOM_ONION` can
   be any value for this step.
1. read the onion name:
   `docker compose -f deploy/tor/compose.yaml exec tor cat /var/lib/tor/tnomd/hostname`.
1. start all with the name:
   `TNOM_ONION=NAME.onion:443 docker compose -f deploy/tor/compose.yaml up -d`.
1. make vouchers with the same `--public-endpoint NAME.onion:443`.

the volume `tor-keys` holds the key of the onion service: the onion address
is that key. keep it with the data of `tnomd`; a lost key is a new address,
and each code of the old address stops working.

`--public-endpoint` and `--objects-endpoint` must be `HOST:PORT`: with no
port, `tnomd` stops with exit 64 "An endpoint must be HOST:PORT", because a
client cannot reach it. `--public-endpoint` must be a v3 onion name (56
characters), else `tnomd` stops with exit 64 "The onion address must be a
v3 address". with an onion public endpoint, `--objects-endpoint` (default
none) must be an onion address too, else exit 64 "With an onion public
endpoint, the objects endpoint must be an onion address": a direct objects
endpoint gives away the host.

## links and references

- [README](../README.md), section "options"
- [threat model](threat-model.md)
