use std::{ffi::OsString, io, io::Write, os::windows::ffi::OsStrExt, ptr};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_INVALID_HANDLE, INVALID_HANDLE_VALUE},
        System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        },
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW},
    },
    w,
};

pub const USAGE: &str = "\
Taskbarinfo - display the current machine name in the Windows taskbar.

Usage: taskbarinfo.exe [-install] [-name NAME]
       taskbarinfo.exe -uninstall
       taskbarinfo.exe -help

  (no arguments)  Run the minimized taskbar application.
  -name NAME     Display NAME instead of the machine name; also saved by -install.
  -install       Enable login startup for the current user, using this executable.
  -uninstall     Remove Taskbarinfo from the current user's login startup.
  -help          Print this usage and exit.

NAME must be nonempty and cannot start with '-'. Quote names containing spaces.
Keep the executable at its installed location. Run -install again after moving it.
No administrator privileges are required. Command modes do not start the app.";

pub enum Command {
    Run,
    Install,
    Uninstall,
    Help,
}

pub struct Options {
    pub command: Command,
    pub name: Option<OsString>,
}

pub fn command(mut args: impl Iterator<Item = OsString>) -> Result<Options, String> {
    let mut command = None;
    let mut name = None;
    while let Some(arg) = args.next() {
        if arg == "-name" {
            if name.is_some() {
                return Err("-name may only be specified once.".into());
            }
            let value = args.next().ok_or("-name requires one name argument.")?;
            if value.is_empty()
                || value.as_encoded_bytes().starts_with(b"-")
                || value.encode_wide().any(|unit| unit == 0)
            {
                return Err(
                    "-name requires a nonempty name that does not start with '-' or contain NULs."
                        .into(),
                );
            }
            name = Some(value);
            continue;
        }
        let next_command = if arg == "-install" {
            Command::Install
        } else if arg == "-uninstall" {
            Command::Uninstall
        } else if arg == "-help" {
            Command::Help
        } else {
            return Err(format!("Unknown argument: {}", arg.to_string_lossy()));
        };
        if command.replace(next_command).is_some() {
            return Err("Specify only one of -install, -uninstall, or -help.".into());
        }
    }
    let command = command.unwrap_or(Command::Run);
    if name.is_some() && matches!(command, Command::Uninstall | Command::Help) {
        return Err("-name can only be used when running the app or with -install.".into());
    }
    Ok(Options { command, name })
}

pub fn show_message(text: &str, error: bool) -> io::Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let icon = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    if unsafe {
        MessageBoxW(
            ptr::null_mut(),
            text.as_ptr(),
            w!("Taskbarinfo"),
            MB_OK | icon,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn print(text: &str, error: bool) -> io::Result<()> {
    let stream = if error {
        STD_ERROR_HANDLE
    } else {
        STD_OUTPUT_HANDLE
    };
    let handle = unsafe { GetStdHandle(stream) };
    // Keep inherited redirection intact; only attach when no stream was supplied.
    if (handle.is_null() || handle == INVALID_HANDLE_VALUE)
        && unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0
    {
        let error_code = io::Error::last_os_error();
        if error_code.raw_os_error() == Some(ERROR_INVALID_HANDLE as i32) {
            return show_message(text, error);
        }
        return Err(error_code);
    }
    let handle = unsafe { GetStdHandle(stream) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "The console did not provide an output stream.",
        ));
    }
    if error {
        writeln!(io::stderr().lock(), "{text}")
    } else {
        writeln!(io::stdout().lock(), "{text}")
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Options, command};

    fn parse(args: &[&str]) -> Result<Options, String> {
        command(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn accepts_the_supported_command_modes() {
        assert!(matches!(parse(&[]).unwrap().command, Command::Run));
        assert!(matches!(
            parse(&["-install"]).unwrap().command,
            Command::Install
        ));
        assert!(matches!(
            parse(&["-uninstall"]).unwrap().command,
            Command::Uninstall
        ));
        assert!(matches!(parse(&["-help"]).unwrap().command, Command::Help));
    }

    #[test]
    fn accepts_one_name_for_running_or_installing_in_either_order() {
        for args in [
            vec!["-name", "zivcdevbox"],
            vec!["-install", "-name", "zivcdevbox"],
            vec!["-name", "zivcdevbox", "-install"],
        ] {
            let options = parse(&args).unwrap();
            assert_eq!(
                options.name.as_deref(),
                Some(std::ffi::OsStr::new("zivcdevbox"))
            );
            assert!(
                matches!(
                    options.command,
                    Command::Install if args.contains(&"-install")
                ) || matches!(options.command, Command::Run if !args.contains(&"-install"))
            );
        }
        let options = parse(&["-name", "Dev Box \u{00dc}"]).unwrap();
        assert_eq!(
            options.name.as_deref(),
            Some(std::ffi::OsStr::new("Dev Box \u{00dc}"))
        );
    }

    #[test]
    fn rejects_unknown_or_combined_arguments_before_running_a_command() {
        for args in [
            vec!["-unknown"],
            vec!["-install", "-uninstall"],
            vec!["-install", "extra"],
            vec!["-help", "-install"],
            vec!["-name"],
            vec!["-name", ""],
            vec!["-name", "-install"],
            vec!["-name", "one", "two"],
            vec!["-name", "one", "-name", "two"],
            vec!["-uninstall", "-name", "one"],
            vec!["-name", "one", "-help"],
            vec!["-install", "-install"],
            vec!["-name", "invalid\0name"],
        ] {
            assert!(parse(&args).is_err(), "accepted {args:?}");
        }
    }
}
