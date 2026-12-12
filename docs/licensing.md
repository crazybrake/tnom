# licensing and distribution

## original project work

original project code and documentation use the [MIT license](../LICENSE).
the copyright holder is named there. keep the copyright and permission
notice with copies or substantial portions of the software. third-party
code, assets, and dependencies retain their own terms.

## dependency inventory

[the machine-readable inventory](dependency-licenses.json) records exact
Rust package versions, declared SPDX expressions, source archives, and
targets inspected during preparation. it includes resolved build and test
packages, so it is broader than the libraries linked into any one binary.
it is not a complete binary-distribution notice bundle.

the workspace metadata was checked for macOS and Linux. iOS metadata came
from the existing locked mobile build graph, including its prepared
backend. no Android build exists yet; do not infer Android coverage from
this inventory. refresh the inventory when a dependency or feature changes.

the licenses that the dependency graph may use are listed in
[`deny.toml`](../deny.toml). `cargo deny check` (each week in CI, see
[testing](../TESTING.md#checks-on-github)) fails when a crate brings a
license out of that list: read its terms and the notes below before it is
added.

## third-party obligations

- GPUI and its components declare Apache-2.0. retain their license and
  applicable notices. the pinned mobile backend offers GPL-3.0-or-later OR
  AGPL-3.0-or-later OR Apache-2.0; this project uses the Apache-2.0
  alternative. retain its notices and document the preparation patches.
- MPL-2.0 packages include `hpke-rs` and its provider crates and
  `option-ext`. binary recipients must be told how to obtain the covered
  source, including any modifications, under MPL-2.0. the source archive
  links in the inventory identify the registry versions. the MIT license
  for original project code does not replace these obligations.
- SQLCipher and OpenSSL have their own notices in addition to the Rust
  wrapper licenses. inspect vendored native source, not just Cargo fields.
- Go bridge programs, their transitive modules, and the Go runtime need
  their own notice inventory. their pinned top-level versions are in
  [the bridge build](../scripts/build-pt.sh).
- the iOS IPtProxy package and embedded transport code need notices for the
  pinned binary distribution, not only its Swift wrapper. the existing host
  includes its MIT notice; audit the complete binary before release.
- Lucide icons keep the existing [ISC notice][icons]. the app launcher icon
  is separate from the Lucide assets. preserve applicable font and image
  notices in the GUI dependency resources too.

## binary release gate

before distributing a binary, assemble and review the exact license and
notice bundle for that binary's dependencies and resources. include the
project MIT license, upstream notices, and source-availability information
for covered source. verify the bundle inside the installed artifact.

some registry packages omit standalone license files. a declared SPDX
expression alone is not proof that all attribution was collected. check
notices from the exact upstream revision or source archive. record any
unresolved component as a distribution blocker rather than treating a
missing file as permission to omit it.

## future store submissions

MIT permits commercial distribution and does not require source disclosure
for original project code. it does not guarantee store acceptance.

before a store submission:

1. complete the exact binary license and source-availability checks above.
2. classify the app's encryption and supply the required Apple export
   compliance declarations and documents. do not assume embedded messaging
   encryption is exempt because HTTPS alone can be exempt.
3. prepare an accurate privacy policy, Apple App Privacy answers, and
   Google Play Data safety answers for the actual build and its SDKs.
4. check the user-generated-content rules for private chats and groups,
   including blocking and reporting features where required.
5. give reviewers disposable service access, without personal profiles,
   production vouchers, or operator credentials.

these are future submission gates. iOS and Android store publication are
outside the scope of release 0.1.

## links and references

- [MIT text, Open Source Initiative](https://opensource.org/license/mit)
- [MPL 2.0 FAQ, Mozilla](https://www.mozilla.org/en-US/MPL/2.0/FAQ/)
- [Apple encryption compliance](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations)
- [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/)
- [Google Data safety](https://support.google.com/googleplay/android-developer/answer/10787469)
- [Google user-generated content](https://support.google.com/googleplay/android-developer/answer/9876937)
- [release scope](release.md)

[icons]: ../crates/im-gui/assets/icons/LICENSE
