# imd as a service

## status

this document tells how to run `imd` under a supervisor: systemd on Linux,
launchd on macOS, or Docker. the profile must exist first: run
`imd --setup` one time in a terminal, as the operator. setup writes the
enrollment secret and the server code to the terminal, so it does not run
under a supervisor.

## the password

`imd` reads the profile password from the first source that is set:

1. `--password-fd N`: a file descriptor, for scripts and tests.
1. `--password-file PATH`, or the environment variable
   `IMD_PASSWORD_FILE=PATH`. the environment holds the path, never the
   password.
1. `$CREDENTIALS_DIRECTORY/imd-password`: a systemd credential
   (`LoadCredential` or `LoadCredentialEncrypted`), read with no option.
1. the terminal prompt.

with no source and no terminal, `imd` stops with an error that names the
sources.

a password file must be a regular file (a link to one is followed) that the
group and the others cannot write; else `imd` refuses to start. a file that
the others can read gives a warning. one line end at the end of the file is
removed. there is no password in an environment variable: a value there
shows in `/proc/PID/environ`, `systemctl show`, and `docker inspect` even
after the process removes it.

## systemd

```ini
# /etc/systemd/system/imd.service
[Unit]
Description=im server
After=network-online.target
Wants=network-online.target

[Service]
User=imd
ExecStart=/usr/local/bin/imd -p /var/lib/imd/server --listen 0.0.0.0:7443
LoadCredential=imd-password:/etc/imd/password
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

`/etc/imd/password` has mode `0600` and the owner root; systemd gives the
service a copy in `$CREDENTIALS_DIRECTORY`. with `LoadCredentialEncrypted`,
the file is made with `systemd-creds encrypt`.

## launchd

```xml
<!-- ~/Library/LaunchAgents/org.example.imd.plist -->
<plist version="1.0">
<dict>
  <key>Label</key><string>org.example.imd</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/local/bin/imd</string>
    <string>--password-file</string>
    <string>/Users/OPERATOR/.imd-password</string>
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
  imd:
    image: imd:local
    command: ["imd", "-p", "/data/server", "--listen", "0.0.0.0:7443"]
    environment:
      IMD_PASSWORD_FILE: /run/secrets/imd_password
    secrets: [imd_password]
    volumes: ["imd-data:/data"]
    ports: ["7443:7443"]
secrets:
  imd_password:
    file: ./imd-password
volumes:
  imd-data:
```

Docker mounts the secret as root with mode `0444`: `imd` starts and writes
the warning that others can read the file. inside the container only `imd`
runs, so that is the expected case.

## links and references

- [README](../README.md), section "options"
- [threat model](threat-model.md)
