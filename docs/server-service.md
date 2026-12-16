# tnomd as a service

## status

this document tells how to run `tnomd` under a supervisor: systemd on
Linux, launchd on macOS, or Docker. for a server behind Tor, see
[a tnom server in the Tor network](tor-server.md). the profile must exist
first: run `tnomd --setup` one time in a terminal, as the operator. setup
writes the enrollment secret and the server code to the terminal only. a
setup under a supervisor, with no terminal, makes the profile and serves,
but it shows no secret: it writes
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

[a tnom server in the Tor network](tor-server.md) tells how to put `tnomd`
behind a Tor onion service on Linux (with or without Docker) and on macOS,
and the rules of `tnomd` for an onion endpoint.

## links and references

- [README](../README.md), section "options"
- [threat model](threat-model.md)
