#![windows_subsystem = "windows"]

#[cfg(not(target_os = "windows"))]
compile_error!("taskbarinfo requires Windows.");

mod cli;
mod startup;

use std::{
    cell::Cell, ffi::OsStr, io, mem::size_of, os::windows::ffi::OsStrExt, process::ExitCode, ptr,
};
use windows::Win32::{
    Foundation::HWND as ComHwnd,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::Shell::{ITaskbarList3, TBPF_NORMAL, TaskbarList},
};
use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{COLOR_WINDOW, HBRUSH},
        System::{
            LibraryLoader::GetModuleHandleW,
            SystemInformation::{ComputerNameNetBIOS, GetComputerNameExW},
        },
        UI::WindowsAndMessaging::*,
    },
    w,
};

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        if unsafe { IsWindow(self.0) } != 0 {
            unsafe { DestroyWindow(self.0) };
        }
    }
}

struct WindowState {
    taskbar_created: u32,
    tooltip: Vec<u16>,
    error: Cell<Option<io::Error>>,
}

fn thumbnail_tooltip(machine_name: &[u16]) -> Vec<u16> {
    "you are connected to the desktop of ["
        .encode_utf16()
        .chain(machine_name.iter().copied())
        .chain("]\0".encode_utf16())
        .collect()
}

fn configure_taskbar(window: HWND, tooltip: &[u16]) -> windows::core::Result<()> {
    unsafe {
        let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        taskbar.SetProgressState(ComHwnd(window), TBPF_NORMAL)?;
        taskbar.SetProgressValue(ComHwnd(window), 100, 100)?;
        taskbar.SetThumbnailTooltip(ComHwnd(window), windows::core::PCWSTR(tooltip.as_ptr()))
    }
}

fn load_app_icon(instance: HINSTANCE, width: i32, height: i32) -> io::Result<HICON> {
    let icon = unsafe {
        LoadImageW(
            instance,
            ptr::without_provenance(1),
            IMAGE_ICON,
            width,
            height,
            LR_SHARED,
        )
    } as HICON;
    if icon.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(icon)
    }
}

fn main() -> ExitCode {
    let cli::Options { command, name } = match cli::command(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            if let Err(output_error) = cli::print(&format!("{error}\n\n{}", cli::USAGE), true) {
                let _ = cli::show_message(&format!("{error}\n\n{output_error}"), true);
            }
            return ExitCode::from(2);
        }
    };
    let is_gui = matches!(command, cli::Command::Run);
    let result = match command {
        cli::Command::Run => run(name.as_deref()),
        cli::Command::Install => startup::install(name.as_deref()).and_then(|()| {
            cli::print(
                "Registered Taskbarinfo for login startup for the current user. Keep this executable in place.",
                false,
            )
        }),
        cli::Command::Uninstall => startup::uninstall().and_then(|()| {
            cli::print("Taskbarinfo login startup is removed for the current user.", false)
        }),
        cli::Command::Help => cli::print(cli::USAGE, false),
    };
    if let Err(error) = result {
        let message = format!("Taskbarinfo failed:\n{error}");
        let output = if is_gui {
            cli::show_message(&message, true)
        } else {
            cli::print(&message, true)
        };
        if let Err(output_error) = output {
            let _ = cli::show_message(&format!("{message}\n\n{output_error}"), true);
        }
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run(name_override: Option<&OsStr>) -> io::Result<()> {
    // The COM apartment and window state outlive the window and its callbacks.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(io::Error::other)?;
        let _apartment = ComApartment;
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        if taskbar_created == 0 {
            return Err(io::Error::last_os_error());
        }
        let name: Vec<u16> = if let Some(name) = name_override {
            name.encode_wide().collect()
        } else {
            let mut name = [0_u16; 256];
            let mut length = name.len() as u32;
            if GetComputerNameExW(ComputerNameNetBIOS, name.as_mut_ptr(), &mut length) == 0 {
                return Err(io::Error::last_os_error());
            }
            name[..length as usize].to_vec()
        };
        let title: Vec<u16> = "On: ["
            .encode_utf16()
            .chain(name.iter().copied())
            .chain("]\0".encode_utf16())
            .collect();
        let state = WindowState {
            taskbar_created,
            tooltip: thumbnail_tooltip(&name),
            error: Cell::new(None),
        };

        let instance = GetModuleHandleW(ptr::null());
        if instance.is_null() {
            return Err(io::Error::last_os_error());
        }

        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: load_app_icon(
                instance,
                GetSystemMetrics(SM_CXICON),
                GetSystemMetrics(SM_CYICON),
            )?,
            hIconSm: load_app_icon(
                instance,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
            )?,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
            lpszClassName: w!("TaskbarinfoWindow"),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }

        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.lpszClassName,
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX & !WS_THICKFRAME,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            400,
            130,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            (&state as *const WindowState).cast(),
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _window = Window(window);

        ShowWindow(window, SW_SHOWMINIMIZED);

        let mut message = MSG::default();
        loop {
            match GetMessageW(&mut message, ptr::null_mut(), 0, 0) {
                -1 => return Err(io::Error::last_os_error()),
                0 => return state.error.take().map_or(Ok(()), Err),
                _ => {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam as *const CREATESTRUCTW) };
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize) };
    }
    let state = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const WindowState;
    if let Some(state) = unsafe { state.as_ref() }
        && message == state.taskbar_created
    {
        if let Err(error) = configure_taskbar(window, &state.tooltip) {
            state.error.set(Some(io::Error::other(error)));
            unsafe { DestroyWindow(window) };
        }

        return 0;
    }

    match message {
        WM_NCDESTROY => {
            unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, 0) };
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        WM_SYSCOMMAND if matches!((wparam as u32) & 0xfff0, SC_RESTORE | SC_MAXIMIZE) => 0,
        // ShowWindow can bypass WM_SYSCOMMAND, so enforce the state here too.
        WM_SIZE if wparam != SIZE_MINIMIZED as usize => {
            if unsafe { IsWindowVisible(window) } != 0 {
                unsafe { ShowWindow(window, SW_MINIMIZE) };
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::thumbnail_tooltip;

    #[test]
    fn hover_tooltip_contains_machine_name_and_a_null_terminator() {
        for machine in ["BUILD-01", "B\u{00dc}RO"] {
            let name: Vec<u16> = machine.encode_utf16().collect();
            let expected: Vec<u16> = format!("you are connected to the desktop of [{machine}]\0")
                .encode_utf16()
                .collect();
            assert_eq!(thumbnail_tooltip(&name), expected);
        }
    }
}
