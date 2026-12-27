//! The texts and checks that the GUI and the terminal share when a new
//! profile starts from a link code.

use im_core::client::{Client, DeviceProblem, DeviceView, RedeemProblem};
use im_core::group::extension::valid_device_name;
use im_wire::voucher::{
    has_voucher_magic, VoucherCode, VoucherError, VOUCHER_PREFIX,
};

/// The devices view of a profile with no self group.
pub const NO_SELF_DEVICES: &str =
    "Other devices need access to a server. Ask a member for access.";
pub const LINK_START: &str = "Link to my other device";
pub const LINK_CODE: &str = "Paste the link code from your other device";
pub const LINK_NAME: &str = "Name of this device";
pub const COMPARE: &str = "Compare this code with your other device.";
/// The first start of a profile says what a backup is for (release
/// 0.1, scenario 13).
pub const NO_BACKUP: &str =
    "Without a backup, a lost device is a lost profile. After your first \
     chat you can make a recovery key.";
pub const NOT_LINK_CODE: &str = "This is not a link code";
pub const BAD_NAME: &str = "Use a short name without line breaks";
pub const LINK_FAILED: &str =
    "The profile could not link; use a new link code";

/// Checks a link code without a network call. The text may be a
/// secret, so the error is a fixed text.
pub fn check_link_code(text: &str) -> Result<(), &'static str> {
    match Client::link_connection(text) {
        Ok(_) => Ok(()),
        Err(error) => Err(match error.downcast_ref::<DeviceProblem>() {
            Some(problem) => problem.description(),
            None => NOT_LINK_CODE,
        }),
    }
}

/// The text is a voucher code: the old `imv1:` prefix, or an `tnom:`
/// code with the magic stem `IMVCH`, in the envelope with any number (a
/// newer one gets its own text from `check_voucher_code`) or in the old
/// plain form.
pub fn is_voucher_code(text: &str) -> bool {
    text.trim().starts_with(VOUCHER_PREFIX) || has_voucher_magic(text)
}

/// The text is a contact code or a group code, by its magic (an old
/// plain code too). A link code and a voucher are no chat code.
pub fn is_chat_code(text: &str) -> bool {
    im_core::group::contact::is_chat_code(text)
}

/// Checks a voucher code without a network call. The text is a
/// secret, so the error is a fixed text.
/// A voucher whose server address has no port: no client reaches it.
pub const NO_ADDRESS: &str =
    "The code has no valid server address (HOST:PORT); ask for a new code";

pub fn check_voucher_code(text: &str) -> Result<(), &'static str> {
    let code = VoucherCode::decode_checked(text).map_err(|error| {
        match error {
            VoucherError::Invalid => RedeemProblem::Invalid,
            VoucherError::Older => RedeemProblem::Older,
            VoucherError::Newer => RedeemProblem::Newer,
        }
        .description()
    })?;
    if !im_net::valid_endpoint(&code.endpoint) {
        return Err(NO_ADDRESS);
    }
    Ok(())
}

pub fn check_device_name(name: &str) -> Result<(), &'static str> {
    if valid_device_name(name.trim()) {
        Ok(())
    } else {
        Err(BAD_NAME)
    }
}

/// The text in place of "link a device" on a device that is not the
/// primary; None on the primary or with no self group.
pub fn link_elsewhere(devices: &[DeviceView]) -> Option<String> {
    let this = devices.iter().find(|device| device.this)?;
    if this.primary {
        return None;
    }
    let primary = devices.iter().find(|device| device.primary)?;
    Some(format!("Link a new device on {}.", primary.name))
}

/// The sentence that a leave or a delete confirmation adds when the
/// self group has more than one device; empty otherwise.
pub fn all_devices_note(devices: &[DeviceView]) -> &'static str {
    if devices.len() > 1 {
        " This happens on all your devices."
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, this: bool, primary: bool) -> DeviceView {
        DeviceView {
            name: name.into(),
            this,
            primary,
            leaf: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            added_at: 0,
        }
    }

    #[test]
    fn a_chat_code_is_found_by_its_magic() {
        use im_core::group::contact::ContactCode;
        use im_core::group::GroupKind;
        use im_wire::Fixed;
        use zeroize::Zeroizing;
        let code = ContactCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: 1,
            kind: GroupKind::Direct,
            title: None,
            admission: None,
            right: None,
            note: None,
        }
        .encode()
        .unwrap();
        assert!(is_chat_code(&code));
        assert!(is_chat_code(&format!("  {}\n", code.as_str())));
        // An older and a newer magic are chat codes too: the start then
        // gives the text of their age. An old plain code too.
        assert!(is_chat_code(&sealed(b"IMINV004")));
        assert!(is_chat_code(&sealed(b"IMINV099")));
        assert!(is_chat_code(&plain(b"IMINV007")));
        assert!(!is_chat_code(&sealed(b"IMLNK005")));
        assert!(!is_chat_code(&plain(b"IMLNK004")));
        assert!(!is_chat_code("hello"));
        assert!(!is_chat_code("imv1:AAAA"));
    }

    /// A body with the magic and padding, in the envelope.
    fn sealed(magic: &[u8; 8]) -> String {
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&[0; 24]);
        im_wire::envelope::seal(&bytes).unwrap().to_string()
    }

    /// The same body in the plain form before the envelope.
    fn plain(magic: &[u8; 8]) -> String {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&[0; 24]);
        format!(
            "{}{}",
            im_wire::envelope::PREFIX,
            URL_SAFE_NO_PAD.encode(bytes)
        )
    }

    fn voucher() -> String {
        use im_wire::{voucher::VoucherCode, Fixed};
        VoucherCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        }
        .encode()
        .to_string()
    }

    #[test]
    fn an_im_voucher_is_no_chat_code_and_no_link_code() {
        let text = voucher();
        assert!(is_voucher_code(&text));
        assert!(is_voucher_code(&format!(" {text}\n")));
        assert!(!is_chat_code(&text));
        assert!(!im_core::group::link_code::is_link_code(&text));
        assert!(check_voucher_code(&text).is_ok());
    }

    #[test]
    fn a_chat_code_and_a_link_code_are_no_voucher() {
        assert!(!is_voucher_code(&sealed(b"IMINV008")));
        assert!(!is_voucher_code(&sealed(b"IMLNK005")));
        assert!(!is_voucher_code(&plain(b"IMINV005")));
        // An old plain voucher is a voucher by its magic.
        assert!(is_voucher_code(&plain(b"IMVCH001")));
        assert!(!is_voucher_code("hello"));
        assert!(is_voucher_code("imv1:damaged"));
    }

    #[test]
    fn a_voucher_with_no_port_is_refused_at_once() {
        use im_wire::{voucher::VoucherCode, Fixed};
        let text = VoucherCode {
            endpoint: "abc.onion".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        }
        .encode()
        .to_string();
        assert!(is_voucher_code(&text));
        assert_eq!(check_voucher_code(&text), Err(NO_ADDRESS));
    }

    #[test]
    fn a_newer_voucher_gets_the_newer_text() {
        // IMVCH003 and padding: a voucher form, from a newer version.
        let newer = sealed(b"IMVCH003");
        assert!(is_voucher_code(&newer));
        assert_eq!(
            check_voucher_code(&newer),
            Err("This code is from a newer version; update the app")
        );
        assert_eq!(
            check_voucher_code("imv1:damaged"),
            Err("This code is damaged; ask for a new code")
        );
    }

    #[test]
    fn an_older_voucher_gets_the_older_text() {
        let older =
            "This code is from an older version; ask for a new code";
        // The plain form before the envelope, and an older number in it.
        assert_eq!(check_voucher_code(&plain(b"IMVCH001")), Err(older));
        assert_eq!(check_voucher_code(&sealed(b"IMVCH001")), Err(older));
    }

    #[test]
    fn only_a_device_that_is_not_primary_links_elsewhere() {
        assert_eq!(link_elsewhere(&[]), None);
        let on_primary =
            [device("Laptop", true, true), device("Phone", false, false)];
        assert_eq!(link_elsewhere(&on_primary), None);
        let on_phone =
            [device("Laptop", false, true), device("Phone", true, false)];
        assert_eq!(
            link_elsewhere(&on_phone).as_deref(),
            Some("Link a new device on Laptop.")
        );
    }

    #[test]
    fn the_note_names_all_devices_only_with_many() {
        let one = [device("Laptop", true, true)];
        assert_eq!(all_devices_note(&[]), "");
        assert_eq!(all_devices_note(&one), "");
        let two =
            [device("Laptop", true, true), device("Phone", false, false)];
        assert_eq!(
            all_devices_note(&two),
            " This happens on all your devices."
        );
    }
}
