//! The texts and checks that the GUI and the terminal share when a new
//! profile starts from a link code.

use im_core::client::{Client, DeviceProblem};
use im_core::group::extension::valid_own_name;

pub const LINK_START: &str = "Link to my other device";
pub const LINK_CODE: &str = "Paste the link code from your other device";
pub const LINK_NAME: &str = "Name of this device";
pub const COMPARE: &str = "Compare this code with your other device.";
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

pub fn check_device_name(name: &str) -> Result<(), &'static str> {
    if valid_own_name(name.trim()) {
        Ok(())
    } else {
        Err(BAD_NAME)
    }
}
