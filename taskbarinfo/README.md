# Taskbarinfo

A Windows-only Rust application that creates a normal taskbar window titled
`On: [<machinename>]`, using the current computer's Windows (NetBIOS) name
unless overridden with `-name NAME`. The override also replaces the name in
the preview tooltip; it does not rename the computer.
It stays minimized, including when Windows requests a restore or maximize.
Normal operation does not open a console window or change system settings.
Its taskbar progress indicator stays at 100%, using
Windows' normal progress appearance, and is reapplied if Explorer recreates the
taskbar button. The name is read at startup;
restart the app after renaming the computer.

The app requests the taskbar preview thumbnail's tooltip text
`you are connected to the desktop of [<machinename>]`. This is not a custom
tooltip on the taskbar button itself: Windows controls the normal button tooltip
and uses its title, `On: [<machinename>]`. The longer text is only available when
Windows displays the thumbnail and its tooltip. Cloud/RDP desktop settings or
policies may suppress previews, so the longer text is not guaranteed to appear.
The short label is deliberately retained rather than changing the window title
to the longer sentence. By default the message identifies the computer running
the app, whether viewed locally or through RDP; `-name` replaces that name with
the supplied display label. It does not detect or identify a remote client.

The executable and taskbar button use a computer-and-name-tag icon, embedded at
multiple resolutions for Windows display scaling. The icon can be regenerated
on Windows with `.\assets\generate-icon.ps1`.

## Build and run

Install Rust with the MSVC toolchain and the Visual Studio C++ Build Tools, then
run from this directory:

```powershell
cargo build --release
.\target\release\taskbarinfo.exe
```

Clicking the taskbar button does not restore the window; only its taskbar presence
is used. Use the taskbar button's **Close window** command to exit.

## Login startup and command-line usage

```powershell
.\target\release\taskbarinfo.exe -install
.\target\release\taskbarinfo.exe -name zivcdevbox
.\target\release\taskbarinfo.exe -install -name zivcdevbox
.\target\release\taskbarinfo.exe -uninstall
.\target\release\taskbarinfo.exe -help | Out-String
```

`-name NAME` replaces the machine name in the taskbar label and preview tooltip
for this run, for example `On: [zivcdevbox]`. Supply exactly one nonempty argument;
quote names containing spaces, and do not start a name with `-`. The option may
appear before or after `-install` and cannot be combined with `-uninstall` or
`-help`. With no override, the app continues to use the actual computer name.

`-install` adds or updates the `Taskbarinfo` value under
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`, containing
the quoted absolute path to the executable being run and, if supplied, a
properly quoted `-name NAME` argument. For example, `-install -name zivcdevbox`
registers the app to display `On: [zivcdevbox]` at login. Running `-install`
without `-name` restores use of the actual computer name at subsequent logins.
This enables startup
at future logins for the current user without requiring administrator privileges.
It does not copy the executable or start the taskbar app immediately. Put the
executable in a permanent location before installing; rerun `-install` after
moving it. Windows limits the full quoted Run command, including the name
argument, to 260 UTF-16 code units; installation reports an error before
changing the registration if this limit is exceeded. Startup can still be
disabled by the user in Windows startup settings or by organizational policy.

`-uninstall` removes only that startup value. It is safe to repeat and does not
delete the executable, remove other startup entries, or stop a running instance.

`-help` prints usage. Command modes exit without creating the taskbar window.
Output goes to an inherited/redirected stream or the parent console; if the
parent has no console, it appears in a message box. The `Out-String` pipeline
above also makes PowerShell wait for the GUI-subsystem executable's help output.
Unknown, missing, duplicate, or incompatible arguments produce an error and
usage with exit code 2; other failures use exit code 1.

## Show the name in the taskbar

Windows controls whether taskbar buttons show text. With combined/icon-only
buttons, the name appears in the button's tooltip rather than as an always-visible
label. To display the name directly:

- **Windows 11:** Open **Settings > Personalization > Taskbar > Taskbar behaviors**.
  Set **Combine taskbar buttons and hide labels** to **Never**. If using multiple
  displays, adjust the corresponding setting for other taskbars too.
- **Windows 10:** Open **Settings > Personalization > Taskbar** and set
  **Combine taskbar buttons** to **Never**.

The label option requires a Windows version that supports taskbar labels, and
Windows may truncate the name when taskbar space is limited. Taskbarinfo does not
embed a widget in the taskbar, modify Explorer, or override these settings.
