use super::{KeychainError, Platform};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use zeroize::Zeroizing;

/// In-memory platform for tests. A queued result replaces the next
/// read, so a test can force a cancel or a failure.
#[derive(Default)]
pub struct FakePlatform {
    items: Mutex<HashMap<PathBuf, Zeroizing<String>>>,
    reads: Mutex<VecDeque<Result<Zeroizing<String>, KeychainError>>>,
    save_error: Mutex<Option<KeychainError>>,
}

impl FakePlatform {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fail_next_save(&self, error: KeychainError) {
        *self.save_error.lock().unwrap() = Some(error);
    }

    /// Queues the result of a later `read_password` call.
    pub fn queue_read(
        &self,
        result: Result<Zeroizing<String>, KeychainError>,
    ) {
        self.reads.lock().unwrap().push_back(result);
    }
}

impl Platform for FakePlatform {
    fn read_password(
        &self,
        profile: &Path,
    ) -> Result<Zeroizing<String>, KeychainError> {
        if let Some(result) = self.reads.lock().unwrap().pop_front() {
            return result;
        }
        let items = self.items.lock().unwrap();
        items
            .get(profile)
            .map(|value| Zeroizing::new(value.to_string()))
            .ok_or(KeychainError::NotFound)
    }

    fn save_password(
        &self,
        profile: &Path,
        password: &str,
    ) -> Result<(), KeychainError> {
        if let Some(error) = self.save_error.lock().unwrap().take() {
            return Err(error);
        }
        let value = Zeroizing::new(password.to_owned());
        self.items.lock().unwrap().insert(profile.to_owned(), value);
        Ok(())
    }

    fn delete_password(&self, profile: &Path) {
        self.items.lock().unwrap().remove(profile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_reads_and_deletes() {
        let fake = FakePlatform::new();
        let path = Path::new("/p");
        assert_eq!(fake.read_password(path), Err(KeychainError::NotFound));
        fake.save_password(path, "pw").unwrap();
        assert_eq!(&**fake.read_password(path).as_ref().unwrap(), "pw");
        fake.queue_read(Err(KeychainError::Cancelled));
        assert_eq!(
            fake.read_password(path),
            Err(KeychainError::Cancelled)
        );
        fake.delete_password(path);
        assert_eq!(fake.read_password(path), Err(KeychainError::NotFound));
    }
}
