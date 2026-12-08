#![cfg(target_os = "windows")]

use std::{
    process::{Child, Command},
    ptr,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::SystemInformation::{ComputerNameNetBIOS, GetComputerNameExW},
    UI::WindowsAndMessaging::*,
};

struct App {
    process: Child,
    window: HWND,
}

impl App {
    fn start(args: &[&str]) -> Self {
        let mut app = Self {
            process: Command::new(env!("CARGO_BIN_EXE_taskbarinfo"))
                .args(args)
                .spawn()
                .expect("start taskbarinfo"),
            window: ptr::null_mut(),
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.window.is_null() || unsafe { IsIconic(app.window) } == 0 {
            assert!(
                app.process.try_wait().expect("query process").is_none(),
                "application exited during startup"
            );
            assert!(Instant::now() < deadline, "minimized window did not appear");
            unsafe { EnumWindows(Some(find_window), &mut app as *mut App as LPARAM) };
            sleep(Duration::from_millis(10));
        }
        app
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Best-effort cleanup also runs if a window-state assertion fails.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

unsafe extern "system" fn find_window(window: HWND, parameter: LPARAM) -> i32 {
    let app = unsafe { &mut *(parameter as *mut App) };
    let mut process_id = 0;
    unsafe { GetWindowThreadProcessId(window, &mut process_id) };
    if process_id == app.process.id() && unsafe { IsWindowVisible(window) } != 0 {
        app.window = window;
        return 0;
    }
    1
}

fn send(window: HWND, message: u32, parameter: usize) {
    assert_ne!(
        unsafe {
            SendMessageTimeoutW(
                window,
                message,
                parameter,
                0,
                SMTO_ABORTIFHUNG,
                2_000,
                ptr::null_mut(),
            )
        },
        0,
        "window did not respond to message {message:#x}"
    );
}

fn window_title(window: HWND) -> String {
    let mut title = vec![0_u16; unsafe { GetWindowTextLengthW(window) } as usize + 1];
    let title_length = unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) };
    String::from_utf16(&title[..title_length as usize]).expect("valid window title")
}

#[test]
fn name_override_is_used_in_the_window_title() {
    for name in ["zivcdevbox", "Dev Box \u{00dc} \"quoted\"\\"] {
        let app = App::start(&["-name", name]);
        assert_eq!(window_title(app.window), format!("On: [{name}]"));
    }
}

#[test]
fn window_stays_minimized_and_can_still_close() {
    let mut app = App::start(&[]);

    let mut name = [0_u16; 256];
    let mut name_length = name.len() as u32;
    assert_ne!(
        unsafe { GetComputerNameExW(ComputerNameNetBIOS, name.as_mut_ptr(), &mut name_length) },
        0
    );
    let expected_title = format!(
        "On: [{}]",
        String::from_utf16(&name[..name_length as usize]).expect("valid machine name")
    );
    assert_eq!(window_title(app.window), expected_title);

    let taskbar_created =
        unsafe { RegisterWindowMessageW(windows_sys::w!("TaskbarButtonCreated")) };
    assert_ne!(taskbar_created, 0);
    for _ in 0..2 {
        send(app.window, taskbar_created, 0);
        assert_ne!(
            unsafe { IsIconic(app.window) },
            0,
            "app failed while applying or reapplying taskbar progress"
        );
    }

    for command in [SC_RESTORE, SC_MAXIMIZE, SC_RESTORE | 2, SC_MAXIMIZE | 2] {
        send(app.window, WM_SYSCOMMAND, command as usize);
        assert_ne!(
            unsafe { IsIconic(app.window) },
            0,
            "system command {command:#x} unminimized the window"
        );
    }

    for command in [SW_RESTORE, SW_MAXIMIZE, SW_SHOWNORMAL, SW_SHOWDEFAULT] {
        unsafe { ShowWindow(app.window, command) };
        send(app.window, WM_NULL, 0);
        assert_ne!(
            unsafe { IsIconic(app.window) },
            0,
            "ShowWindow({command}) unminimized the window"
        );
        assert_ne!(unsafe { IsWindowVisible(app.window) }, 0);
        assert_ne!(
            unsafe { GetWindowLongW(app.window, GWL_EXSTYLE) } as u32 & WS_EX_APPWINDOW,
            0
        );
    }

    send(app.window, WM_SYSCOMMAND, SC_CLOSE as usize);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = app.process.try_wait().expect("query exit status") {
            assert!(status.success(), "application exited with {status}");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "window close did not exit the app"
        );
        sleep(Duration::from_millis(10));
    }
}
