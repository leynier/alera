#[cfg(not(target_os = "linux"))]
pub(crate) use keyring::{Entry, Error, Result};
#[cfg(target_os = "linux")]
use keyring_core::api::CredentialStoreApi;
#[cfg(target_os = "linux")]
pub(crate) use keyring_core::{Entry, Error, Result};

pub(crate) fn native_credential_entry(service: &str, user: &str) -> Result<Entry> {
    // Tests, and the hosts they start, must never touch the developer's wallet.
    #[cfg(debug_assertions)]
    if alera_core::cargo_test_process::owns_current_process() {
        return test_credential_entry(service, user);
    }
    platform_credential_entry(service, user)
}

/// Every caller on Linux falls back to a private file in its runtime directory
/// when there is no Secret Service, which for a test is a temporary directory.
#[cfg(all(debug_assertions, target_os = "linux"))]
fn test_credential_entry(_service: &str, _user: &str) -> Result<Entry> {
    Err(Error::NoStorageAccess(
        "tests do not use the system credential store".into(),
    ))
}

/// The other platforms have no file fallback, so the process keeps the values.
#[cfg(all(debug_assertions, not(target_os = "linux")))]
fn test_credential_entry(service: &str, user: &str) -> Result<Entry> {
    Ok(Entry::new_with_credential(Box::new(
        in_process_credential::InProcessCredential::new(service, user),
    )))
}

fn platform_credential_entry(service: &str, user: &str) -> Result<Entry> {
    // Keep the v3 native stores and service/user mapping. Construct on each
    // attempt so an unavailable keyring can recover without restarting Alera.
    #[cfg(target_os = "linux")]
    {
        // V3 scoped matching to this target, even when searching all collections.
        let modifiers = std::collections::HashMap::from([("target", "default")]);
        dbus_secret_service_keyring_store::Store::new()?.build(service, user, Some(&modifiers))
    }
    // Retain the existing backends until migration can be certified in an
    // interactive Keychain / Credential Manager session on those platforms.
    #[cfg(not(target_os = "linux"))]
    Entry::new(service, user)
}

#[cfg(all(debug_assertions, not(target_os = "linux")))]
mod in_process_credential {
    use std::any::Any;
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    use keyring::credential::CredentialApi;
    use keyring::{Error, Result};

    type Key = (String, String);
    static SECRETS: LazyLock<Mutex<HashMap<Key, Vec<u8>>>> = LazyLock::new(Default::default);

    #[derive(Debug)]
    pub(super) struct InProcessCredential(Key);

    impl InProcessCredential {
        pub(super) fn new(service: &str, user: &str) -> Self {
            Self((service.to_owned(), user.to_owned()))
        }
    }

    impl CredentialApi for InProcessCredential {
        fn set_secret(&self, secret: &[u8]) -> Result<()> {
            let mut secrets = SECRETS.lock().unwrap();
            secrets.insert(self.0.clone(), secret.to_vec());
            Ok(())
        }

        fn get_secret(&self) -> Result<Vec<u8>> {
            let secrets = SECRETS.lock().unwrap();
            secrets.get(&self.0).cloned().ok_or(Error::NoEntry)
        }

        fn delete_credential(&self) -> Result<()> {
            let mut secrets = SECRETS.lock().unwrap();
            secrets.remove(&self.0).map(drop).ok_or(Error::NoEntry)
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }
}

#[cfg(test)]
mod isolation_tests {
    use super::*;

    #[test]
    fn a_test_never_gets_a_system_credential() {
        let entry = native_credential_entry("dev.leynier.alera.isolation-test", "user");
        #[cfg(target_os = "linux")]
        assert!(matches!(entry, Err(Error::NoStorageAccess(_))));
        #[cfg(not(target_os = "linux"))]
        {
            let entry = entry.unwrap();
            assert!(entry
                .get_credential()
                .is::<in_process_credential::InProcessCredential>());
            entry.set_password("synthetic").unwrap();
            let same = native_credential_entry("dev.leynier.alera.isolation-test", "user").unwrap();
            assert_eq!(same.get_password().unwrap(), "synthetic");
            same.delete_credential().unwrap();
            assert!(matches!(entry.get_password(), Err(Error::NoEntry)));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    #[ignore = "requires an isolated, unlocked Secret Service session"]
    fn default_target_ignores_unrelated_credentials() {
        assert_eq!(
            std::env::var("ALERA_KEYRING_TEST_DISPOSABLE").as_deref(),
            Ok("1"),
            "Run only with a private D-Bus session and disposable keyring data"
        );
        let user = format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let service = "dev.leynier.alera.keyring-compatibility-test";
        let store = dbus_secret_service_keyring_store::Store::new().unwrap();
        let modifiers = HashMap::from([("target", "default")]);
        let original = store.build(service, &user, Some(&modifiers)).unwrap();
        original.set_password("synthetic-original").unwrap();
        let other = store
            .build(service, &format!("{user}-other"), Some(&modifiers))
            .unwrap();
        other.set_password("synthetic-unrelated").unwrap();
        // Change only this synthetic item, without creating another collection.
        let other = other.get_credential().unwrap();
        other
            .update_attributes(&HashMap::from([
                ("username", user.as_str()),
                ("target", "unrelated"),
            ]))
            .unwrap();

        let result = (|| -> Result<()> {
            let entry = platform_credential_entry(service, &user)?;
            assert_eq!(entry.get_password()?, "synthetic-original");
            entry.set_password("synthetic-updated")?;
            assert_eq!(original.get_password()?, "synthetic-updated");
            assert_eq!(other.get_password()?, "synthetic-unrelated");
            entry.delete_credential()?;
            assert!(matches!(original.get_password(), Err(Error::NoEntry)));
            assert_eq!(other.get_password()?, "synthetic-unrelated");
            Ok(())
        })();
        let _ = original.delete_credential();
        other.delete_credential().unwrap();
        result.unwrap();
    }
}
