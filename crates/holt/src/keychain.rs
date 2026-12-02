//! macOS Keychain storage for owner-defined model credentials.
#[cfg(not(target_os = "macos"))]
pub fn get(_: &str, _: &str) -> anyhow::Result<String> {
    anyhow::bail!("custom model Keychain storage requires macOS")
}
#[cfg(not(target_os = "macos"))]
pub fn set(_: &str, _: &str, _: &str) -> anyhow::Result<()> {
    anyhow::bail!("custom model Keychain storage requires macOS")
}
#[cfg(not(target_os = "macos"))]
pub fn has(_: &str, _: &str) -> bool {
    false
}
#[cfg(not(target_os = "macos"))]
pub fn delete(_: &str, _: &str) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(target_os = "macos")]
mod imp {
    use anyhow::{ensure, Result};
    use std::{ffi::c_void, ptr};
    type Status = i32;
    type Item = *mut c_void;
    const SUCCESS: Status = 0;
    const NOT_FOUND: Status = -25300;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainAddGenericPassword(
            keychain: *mut c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            password_len: u32,
            password: *const c_void,
            item: *mut Item,
        ) -> Status;
        fn SecKeychainFindGenericPassword(
            keychain: *mut c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            password_len: *mut u32,
            password: *mut *mut c_void,
            item: *mut Item,
        ) -> Status;
        fn SecKeychainItemModifyAttributesAndData(
            item: Item,
            attributes: *const c_void,
            length: u32,
            data: *const c_void,
        ) -> Status;
        fn SecKeychainItemDelete(item: Item) -> Status;
        fn SecKeychainItemFreeContent(attributes: *const c_void, data: *mut c_void) -> Status;
    }

    fn find(service: &str, account: &str) -> Result<Option<Item>> {
        let mut item = ptr::null_mut();
        let status = unsafe {
            SecKeychainFindGenericPassword(
                ptr::null_mut(),
                service.len() as u32,
                service.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut item,
            )
        };
        if status == NOT_FOUND {
            return Ok(None);
        }
        ensure!(status == SUCCESS, "Keychain lookup failed ({status})");
        Ok(Some(item))
    }

    pub fn set(service: &str, account: &str, secret: &str) -> Result<()> {
        if let Some(item) = find(service, account)? {
            let status = unsafe {
                SecKeychainItemModifyAttributesAndData(
                    item,
                    ptr::null(),
                    secret.len() as u32,
                    secret.as_ptr().cast(),
                )
            };
            if status == SUCCESS {
                return Ok(());
            }
            unsafe {
                SecKeychainItemDelete(item);
            }
        }
        let mut item = ptr::null_mut();
        let status = unsafe {
            SecKeychainAddGenericPassword(
                ptr::null_mut(),
                service.len() as u32,
                service.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                secret.len() as u32,
                secret.as_ptr().cast(),
                &mut item,
            )
        };
        ensure!(status == SUCCESS, "Keychain save failed ({status})");
        Ok(())
    }

    pub fn has(service: &str, account: &str) -> bool {
        get(service, account).is_ok_and(|secret| !secret.is_empty())
    }

    pub fn get(service: &str, account: &str) -> Result<String> {
        let mut length = 0;
        let mut data = ptr::null_mut();
        let status = unsafe {
            SecKeychainFindGenericPassword(
                ptr::null_mut(),
                service.len() as u32,
                service.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                &mut length,
                &mut data,
                ptr::null_mut(),
            )
        };
        if status == SUCCESS {
            let secret = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length as usize) };
            let secret = String::from_utf8(secret.to_vec())?;
            unsafe {
                SecKeychainItemFreeContent(ptr::null(), data);
            }
            Ok(secret)
        } else {
            anyhow::bail!("Keychain lookup failed ({status})")
        }
    }

    pub fn delete(service: &str, account: &str) -> Result<()> {
        if let Some(item) = find(service, account)? {
            let status = unsafe { SecKeychainItemDelete(item) };
            ensure!(status == SUCCESS, "Keychain delete failed ({status})");
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub use imp::{delete, get, has, set};

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "requires interactive Keychain approval; validated locally once"]
    fn dummy_keychain_secret_is_stored_read_and_deleted() {
        let service = "dev.holt.custom.keychain-test";
        let account = "owner-test";
        let _ = std::process::Command::new("security")
            .args(["delete-generic-password", "-s", service, "-a", account])
            .output();
        super::set(service, account, "dummy-keychain-secret-123").unwrap();
        assert!(super::has(service, account));
        let output = std::process::Command::new("security")
            .args(["find-generic-password", "-s", service, "-a", account, "-w"])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "dummy-keychain-secret-123"
        );
        super::set(service, account, "updated-keychain-secret-456").unwrap();
        let updated = std::process::Command::new("security")
            .args(["find-generic-password", "-s", service, "-a", account, "-w"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&updated.stdout).trim(),
            "updated-keychain-secret-456"
        );
        let cleanup = std::process::Command::new("security")
            .args(["delete-generic-password", "-s", service, "-a", account])
            .output()
            .unwrap();
        assert!(cleanup.status.success());
        assert!(!super::has(service, account));
    }
}
