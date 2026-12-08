use std::{ffi::OsStr, io, mem::size_of_val, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
            RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
        },
    },
    w,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: windows_sys::core::PCWSTR = w!("Taskbarinfo");

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn check(status: WIN32_ERROR) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn quote_argument(argument: &[u16]) -> Vec<u16> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let mut quoted = vec![QUOTE];
    let mut backslashes = 0;
    for &unit in argument {
        if unit == BACKSLASH {
            backslashes += 1;
            continue;
        }
        // Windows doubles backslashes before quotes and the closing delimiter.
        let count = if unit == QUOTE {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        quoted.extend(std::iter::repeat_n(BACKSLASH, count));
        quoted.push(unit);
        backslashes = 0;
    }
    quoted.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2));
    quoted.push(QUOTE);
    quoted
}

fn startup_command(executable: &Path, name: Option<&OsStr>) -> io::Result<Vec<u16>> {
    let path: Vec<u16> = executable.as_os_str().encode_wide().collect();
    if !executable.is_absolute()
        || path
            .iter()
            .any(|&unit| unit == 0 || unit == u16::from(b'"'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Login startup requires an absolute executable path without quotes or NULs.",
        ));
    }
    let mut command = quote_argument(&path);
    if let Some(name) = name {
        let name: Vec<u16> = name.encode_wide().collect();
        if name.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The display name cannot contain NULs.",
            ));
        }
        command.extend(" -name ".encode_utf16());
        command.extend(quote_argument(&name));
    }
    // The limit applies to the complete Run command, not just the executable path.
    if command.len() > 260 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The quoted login startup command, including -name, exceeds 260 UTF-16 code units.",
        ));
    }
    command.push(0);
    Ok(command)
}

fn install_at(key_path: &str, executable: &Path, name: Option<&OsStr>) -> io::Result<()> {
    let command = startup_command(executable, name)?;
    let key_path: Vec<u16> = key_path.encode_utf16().chain([0]).collect();
    let mut handle = ptr::null_mut();
    check(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key_path.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            ptr::null(),
            &mut handle,
            ptr::null_mut(),
        )
    })?;
    let key = RegistryKey(handle);
    check(unsafe {
        RegSetValueExW(
            key.0,
            VALUE_NAME,
            0,
            REG_SZ,
            command.as_ptr().cast(),
            size_of_val(command.as_slice()) as u32,
        )
    })
}

fn uninstall_at(key_path: &str) -> io::Result<()> {
    let key_path: Vec<u16> = key_path.encode_utf16().chain([0]).collect();
    let mut handle = ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key_path.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status)?;
    let key = RegistryKey(handle);
    let status = unsafe { RegDeleteValueW(key.0, VALUE_NAME) };
    if status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        check(status)
    }
}

pub fn install(name: Option<&OsStr>) -> io::Result<()> {
    install_at(RUN_KEY, &std::env::current_exe()?, name)
}

pub fn uninstall() -> io::Result<()> {
    uninstall_at(RUN_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::System::Registry::{
        KEY_QUERY_VALUE, REG_DWORD, RegDeleteTreeW, RegQueryValueExW,
    };

    struct TestKey(String);

    impl TestKey {
        fn remove(&self) -> io::Result<()> {
            let path: Vec<u16> = self.0.encode_utf16().chain([0]).collect();
            let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
            if status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                check(status)
            }
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            if let Err(error) = self.remove() {
                eprintln!("Could not clean up isolated registry test key: {error}");
            }
        }
    }

    fn read_value(key: HKEY, name: windows_sys::core::PCWSTR) -> io::Result<(u32, Vec<u8>)> {
        let mut kind = 0;
        let mut size = 0;
        check(unsafe {
            RegQueryValueExW(
                key,
                name,
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut size,
            )
        })?;
        let mut bytes = vec![0_u8; size as usize];
        check(unsafe {
            RegQueryValueExW(
                key,
                name,
                ptr::null(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut size,
            )
        })?;
        bytes.truncate(size as usize);
        Ok((kind, bytes))
    }

    #[test]
    fn quotes_paths_with_spaces_and_preserves_unicode() {
        let path = Path::new("C:\\Tools & Utilities\\B\u{00dc}RO\\taskbarinfo.exe");
        let expected: Vec<u16> = format!("\"{}\"\0", path.display()).encode_utf16().collect();
        assert_eq!(startup_command(path, None).unwrap(), expected);
    }

    #[test]
    fn startup_name_round_trips_through_windows_argument_parsing() {
        let executable = Path::new("C:\\My Tools\\taskbarinfo.exe");
        for name in [
            "zivcdevbox",
            "Dev Box \u{00dc}",
            "box \"quoted\"",
            "C:\\name with space\\",
            "backslash\\\"quote",
        ] {
            let command = startup_command(executable, Some(OsStr::new(name))).unwrap();
            let mut count = 0;
            let args = unsafe {
                windows::Win32::UI::Shell::CommandLineToArgvW(
                    windows::core::PCWSTR(command.as_ptr()),
                    &mut count,
                )
            };
            assert!(!args.is_null());
            let parsed: Vec<Vec<u16>> = unsafe { std::slice::from_raw_parts(args, count as usize) }
                .iter()
                .map(|arg| unsafe { arg.as_wide().to_vec() })
                .collect();
            unsafe { windows_sys::Win32::Foundation::LocalFree(args.cast()) };
            assert_eq!(
                parsed,
                vec![
                    executable.as_os_str().encode_wide().collect::<Vec<_>>(),
                    "-name".encode_utf16().collect(),
                    name.encode_utf16().collect(),
                ]
            );
        }
    }

    #[test]
    fn startup_command_limit_includes_the_name_argument() {
        let executable = Path::new("C:\\taskbarinfo.exe");
        let fixed_length = "\"C:\\taskbarinfo.exe\" -name \"\"".encode_utf16().count();
        let name = "a".repeat(260 - fixed_length);
        assert_eq!(
            startup_command(executable, Some(OsStr::new(&name)))
                .unwrap()
                .len(),
            261
        );
        let too_long = format!("{name}a");
        assert_eq!(
            startup_command(executable, Some(OsStr::new(&too_long)))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn validates_startup_command_limits_before_writing() {
        assert!(startup_command(Path::new(&format!("C:\\{}", "a".repeat(255))), None).is_ok());
        for path in [
            "taskbarinfo.exe".to_owned(),
            "C:\\invalid\"name.exe".to_owned(),
            "C:\\invalid\0name.exe".to_owned(),
            format!("C:\\{}", "a".repeat(256)),
        ] {
            assert_eq!(
                startup_command(Path::new(&path), None).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn startup_install_updates_and_uninstall_preserves_other_values() -> io::Result<()> {
        // Never point this test at the real login startup key.
        let test_key = TestKey(format!(
            "Software\\Taskbarinfo.StartupTest.{}.{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        uninstall_at(&test_key.0)?;
        let first = Path::new("C:\\First location\\taskbarinfo.exe");
        install_at(&test_key.0, first, None)?;
        let path: Vec<u16> = test_key.0.encode_utf16().chain([0]).collect();
        let mut handle = ptr::null_mut();
        check(unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                &mut handle,
            )
        })?;
        let key = RegistryKey(handle);
        let marker = 42_u32.to_le_bytes();
        check(unsafe {
            RegSetValueExW(
                key.0,
                w!("Unrelated"),
                0,
                REG_DWORD,
                marker.as_ptr(),
                marker.len() as u32,
            )
        })?;
        let moved = Path::new("C:\\Moved location\\taskbarinfo.exe");
        for (executable, name) in [
            (first, None),
            (moved, Some(OsStr::new("zivcdevbox"))),
            (moved, None),
        ] {
            install_at(&test_key.0, executable, name)?;
            let expected: Vec<u8> = startup_command(executable, name)?
                .iter()
                .flat_map(|unit| unit.to_le_bytes())
                .collect();
            assert_eq!(read_value(key.0, VALUE_NAME)?, (REG_SZ, expected));
        }
        let previous = read_value(key.0, VALUE_NAME)?;
        assert!(install_at(&test_key.0, moved, Some(OsStr::new(&"a".repeat(300)))).is_err());
        assert_eq!(read_value(key.0, VALUE_NAME)?, previous);
        uninstall_at(&test_key.0)?;
        uninstall_at(&test_key.0)?;
        assert_eq!(
            read_value(key.0, VALUE_NAME).unwrap_err().raw_os_error(),
            Some(ERROR_FILE_NOT_FOUND as i32)
        );
        assert_eq!(
            read_value(key.0, w!("Unrelated"))?,
            (REG_DWORD, marker.to_vec())
        );
        drop(key);
        test_key.remove()
    }
}
