#!/bin/sh
# Runs scripts/sign-gui.sh with stub tools and checks that the work
# directory with the private key is gone after the run, and that
# tnom-gui is signed and runs from its app bundle.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
box=$(mktemp -d)
trap 'rm -rf "$box"' EXIT
mkdir -p "$box/bin" "$box/tmp" "$box/home/Library/Keychains"
# security: no identity at first, then valid after the trust step.
cat >"$box/bin/security" <<'STUB'
#!/bin/sh
case "$1" in
find-identity) [ -f "$STATE/trusted" ] && echo '1) X "tnom local signing"' ;;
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
printf '#!/bin/sh\ntouch "$STATE/signed"\n' >"$box/bin/codesign"
printf '#!/bin/sh\necho "$0" >"$STATE/ran"\n' >"$box/tnom-gui"
chmod +x "$box/bin/"* "$box/tnom-gui"
mkdir -p "$box/state"
PATH="$box/bin:$PATH" TMPDIR="$box/tmp" HOME="$box/home" \
    STATE="$box/state" sh "$root/scripts/sign-gui.sh" "$box/tnom-gui"
left=$(ls -A "$box/tmp")
if [ -n "$left" ]; then
    echo "FAIL: left in TMPDIR: $left"
    exit 1
fi
if [ ! -f "$box/state/signed" ]; then
    echo "FAIL: tnom-gui was not signed"
    exit 1
fi
app="$box/Trust No One.app"
if [ ! -f "$app/Contents/Info.plist" ]; then
    echo "FAIL: no app bundle next to tnom-gui"
    exit 1
fi
if [ "$(cat "$box/state/ran")" != "$app/Contents/MacOS/tnom-gui" ]; then
    echo "FAIL: tnom-gui did not run from its bundle: $(cat "$box/state/ran")"
    exit 1
fi
echo "PASS: sign-gui signs and runs tnom-gui from its bundle, no key left"
