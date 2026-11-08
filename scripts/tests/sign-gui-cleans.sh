#!/bin/sh
# Runs scripts/sign-gui.sh with stub tools and checks that the work
# directory with the private key is gone after the run.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
box=$(mktemp -d)
trap 'rm -rf "$box"' EXIT
mkdir -p "$box/bin" "$box/tmp" "$box/home/Library/Keychains"
# security: no identity at first, then valid after the trust step.
cat >"$box/bin/security" <<'STUB'
#!/bin/sh
case "$1" in
find-identity) [ -f "$STATE/trusted" ] && echo '1) X "im local signing"' ;;
find-certificate) exit 1 ;;
add-trusted-cert) touch "$STATE/trusted" ;;
esac
exit 0
STUB
cat >"$box/bin/openssl" <<'STUB'
#!/bin/sh
for a in "$@"; do
    case "$prev" in -keyout|-out) echo key >"$a" ;; esac
    prev="$a"
done
case "$1" in rand) echo 00 ;; esac
exit 0
STUB
printf '#!/bin/sh\nexit 0\n' >"$box/bin/codesign"
printf '#!/bin/sh\nexit 0\n' >"$box/im-gui"
chmod +x "$box/bin/"* "$box/im-gui"
mkdir -p "$box/state"
PATH="$box/bin:$PATH" TMPDIR="$box/tmp" HOME="$box/home" \
    STATE="$box/state" sh "$root/scripts/sign-gui.sh" "$box/im-gui"
left=$(ls -A "$box/tmp")
if [ -n "$left" ]; then
    echo "FAIL: left in TMPDIR: $left"
    exit 1
fi
echo "PASS: sign-gui leaves no key on disk"
