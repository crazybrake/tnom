#!/bin/sh
# Cargo runner on macOS (see .cargo/config.toml). It puts tnom-gui into an
# app bundle next to it ("Trust No One.app"), so that Cmd-Tab, the Dock, and
# the menu bar show the name of the app, signs the bundle with a stable
# local identity, so that the Keychain keeps "Always Allow" across builds,
# and then runs the program from the bundle. Other programs and tests run
# as is.
#
# The first run makes a self-signed code signing certificate in the login
# keychain. macOS then asks to trust it for code signing (one dialog, the
# user password). TNOM_NO_SIGN=1 skips the signature.
set -eu

name="tnom local signing"
program="$1"
root=$(cd "$(dirname "$0")/.." && pwd)

case "$(basename "$program")" in
tnom-gui) ;;
*) exec "$@" ;;
esac

shift
app="$(dirname "$program")/Trust No One.app"
inner="$app/Contents/MacOS/tnom-gui"
icon_png="$root/crates/im-gui/assets/app-icon.png"
icns="$app/Contents/Resources/AppIcon.icns"

# The icon file of the bundle, from the PNG that the app also loads.
make_icon() {
    work="$1"
    set="$work/AppIcon.iconset"
    mkdir -p "$set"
    for size in 16 32 128 256 512; do
        sips -z "$size" "$size" "$icon_png" \
            --out "$set/icon_${size}x${size}.png" >/dev/null
        double=$((size * 2))
        sips -z "$double" "$double" "$icon_png" \
            --out "$set/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$set" -o "$icns"
}

keychain="$HOME/Library/Keychains/login.keychain-db"

valid() {
    security find-identity -v -p codesigning 2>/dev/null |
        grep -q "\"$name\""
}

# The key exists on disk only in a fresh directory, which goes away
# after each step, also after an error: an EXIT trap does not run at
# the exec at the end of this script.
in_work() {
    work=$(mktemp -d "${TMPDIR:-/tmp}/tnom-sign.XXXXXX")
    status=0
    "$@" "$work" || status=$?
    rm -rf "$work"
    return "$status"
}

# The keys of the bundle come from crates/im-gui/Info.plist. A clone (cp -c)
# costs no disk space on APFS.
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/crates/im-gui/Info.plist" "$app/Contents/Info.plist"
rm -f "$inner"
/bin/cp -c "$program" "$inner" 2>/dev/null || /bin/cp "$program" "$inner"
if [ ! -f "$icns" ] || [ "$icon_png" -nt "$icns" ]; then
    in_work make_icon 2>/dev/null || echo "sign-gui: no app icon file" >&2
fi

# The Tor bridge programs live next to tnom-gui inside the bundle; build
# them with scripts/build-pt.sh.
arch=$(uname -m)
[ "$arch" = arm64 ] && arch=aarch64
programs="$root/target/pt/$arch-apple-darwin"
for pt in lyrebird snowflake-client; do
    if [ -f "$programs/$pt" ]; then
        rm -f "$app/Contents/MacOS/$pt"
        /bin/cp -c "$programs/$pt" "$app/Contents/MacOS/$pt" 2>/dev/null ||
            /bin/cp "$programs/$pt" "$app/Contents/MacOS/$pt"
    else
        echo "sign-gui: no $pt; Tor bridges need scripts/build-pt.sh" >&2
    fi
done

if [ "${TNOM_NO_SIGN:-}" = 1 ]; then
    exec "$inner" "$@"
fi

make_identity() {
    work="$1"
    cat >"$work/req.cnf" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF
    openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
        -config "$work/req.cnf" \
        -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
    # OpenSSL 3 and newer need -legacy for a PKCS#12 that macOS reads.
    legacy=""
    if openssl pkcs12 -help 2>&1 | grep -q -- -legacy; then
        legacy="-legacy"
    fi
    pass=$(openssl rand -hex 16)
    openssl pkcs12 -export $legacy -inkey "$work/key.pem" \
        -in "$work/cert.pem" -out "$work/id.p12" -passout "pass:$pass"
    security import "$work/id.p12" -k "$keychain" -P "$pass" \
        -T /usr/bin/codesign >/dev/null
    cp "$work/cert.pem" "$work/trust.pem"
    echo "sign-gui: trust the certificate \"$name\" for code signing" >&2
    security add-trusted-cert -p codeSign -k "$keychain" "$work/trust.pem"
}

trust_existing() {
    work="$1"
    security find-certificate -c "$name" -p "$keychain" >"$work/cert.pem"
    echo "sign-gui: trust the certificate \"$name\" for code signing" >&2
    security add-trusted-cert -p codeSign -k "$keychain" "$work/cert.pem"
}

if ! valid; then
    if security find-certificate -c "$name" "$keychain" >/dev/null 2>&1
    then
        in_work trust_existing || true
    else
        in_work make_identity || true
    fi
fi

if valid; then
    # the programs inside are signed first, then the bundle
    for pt in lyrebird snowflake-client; do
        if [ -f "$app/Contents/MacOS/$pt" ]; then
            codesign --force --sign "$name" "$app/Contents/MacOS/$pt" \
                2>/dev/null || echo "sign-gui: $pt is not signed" >&2
        fi
    done
    codesign --force --sign "$name" "$app" \
        2>/dev/null || echo "sign-gui: the signature failed" >&2
else
    echo "sign-gui: no trusted identity; tnom-gui runs unsigned" >&2
fi
exec "$inner" "$@"
