//! Serial Snail setup: a per-user installer (no admin needed) with the game built in.
//!
//!   SerialSnailSetup.exe               install (or reinstall / update)
//!   SerialSnailSetup.exe /S            install silently, no dialogs
//!   uninstall.exe /uninstall [/S]      remove (this same program, copied into the install folder)
#![windows_subsystem = "windows"]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::System::Registry::{RegDeleteTreeW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDRETRY, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK,
    MB_RETRYCANCEL, MB_YESNO, MB_YESNOCANCEL, IDCANCEL,
};

/// The game itself, baked into this exe (copied here by packaging/build_setup.ps1).
static GAME: &[u8] = include_bytes!("../payload/SerialSnail.exe");

const APP: &str = "Serial Snail";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SerialSnail";
const NO_WINDOW: u32 = 0x0800_0000;

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn ask(text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(&format!("{} Setup", APP)).as_ptr(), flags) }
}

fn env_dir(var: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default())
}

fn install_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join(APP)
}

fn start_menu_lnk() -> PathBuf {
    env_dir("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{}.lnk", APP))
}

fn saves_dir() -> PathBuf {
    env_dir("APPDATA").join(APP)
}

/// Shortcuts go through Windows' own WScript.Shell, run hidden. Paths travel in
/// environment variables so nothing needs quoting.
fn powershell(script: &str, vars: &[(&str, &Path)]) -> bool {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    for (k, v) in vars {
        cmd.env(k, v);
    }
    cmd.creation_flags(NO_WINDOW).status().map(|s| s.success()).unwrap_or(false)
}

fn make_shortcuts(exe: &Path, dir: &Path, desktop: bool) {
    let script = r#"
        $sh = New-Object -ComObject WScript.Shell
        $targets = @($env:SNAIL_START)
        if ($env:SNAIL_DESKTOP -eq '1') { $targets += (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Serial Snail.lnk') }
        foreach ($t in $targets) {
            $l = $sh.CreateShortcut($t)
            $l.TargetPath = $env:SNAIL_EXE
            $l.WorkingDirectory = $env:SNAIL_DIR
            $l.IconLocation = "$($env:SNAIL_EXE),0"
            $l.Description = 'Serial Snail - they are slow. they are patient. they will find you.'
            $l.Save()
        }
    "#;
    let flag = PathBuf::from(if desktop { "1" } else { "0" });
    powershell(
        script,
        &[("SNAIL_START", &start_menu_lnk()), ("SNAIL_EXE", exe), ("SNAIL_DIR", dir), ("SNAIL_DESKTOP", &flag)],
    );
}

fn remove_shortcuts() {
    let _ = std::fs::remove_file(start_menu_lnk());
    powershell(
        r#"Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Serial Snail.lnk') -ErrorAction SilentlyContinue"#,
        &[],
    );
}

fn reg_sz(name: &str, value: &str) {
    let key = wide(UNINSTALL_KEY);
    let v = wide(value);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            v.as_ptr() as *const _,
            (v.len() * 2) as u32,
        );
    }
}

fn reg_dword(name: &str, value: u32) {
    let key = wide(UNINSTALL_KEY);
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(name).as_ptr(), REG_DWORD, &value as *const u32 as *const _, 4);
    }
}

/// Registers the game in Settings > Apps > Installed apps.
fn register(dir: &Path, exe: &Path, uninstaller: &Path) {
    reg_sz("DisplayName", APP);
    reg_sz("DisplayVersion", VERSION);
    reg_sz("Publisher", APP);
    reg_sz("DisplayIcon", &format!("{},0", exe.display()));
    reg_sz("InstallLocation", &dir.display().to_string());
    reg_sz("UninstallString", &format!("\"{}\" /uninstall", uninstaller.display()));
    reg_sz("QuietUninstallString", &format!("\"{}\" /uninstall /S", uninstaller.display()));
    reg_dword("NoModify", 1);
    reg_dword("NoRepair", 1);
    reg_dword("EstimatedSize", (GAME.len() / 1024) as u32 + 1024);
}

/// Writes a file, offering Retry if the game is still running and has it locked.
fn write_with_retry(path: &Path, bytes: &[u8], silent: bool) -> bool {
    loop {
        match std::fs::write(path, bytes) {
            Ok(()) => return true,
            Err(e) => {
                if silent {
                    return false;
                }
                let r = ask(
                    &format!("Couldn't write {}:\n{}\n\nIf Serial Snail is running, close it and press Retry.", path.display(), e),
                    MB_RETRYCANCEL | MB_ICONWARNING,
                );
                if r != IDRETRY {
                    return false;
                }
            }
        }
    }
}

fn install(silent: bool) {
    let dir = install_dir();
    let exe = dir.join("SerialSnail.exe");
    let uninstaller = dir.join("uninstall.exe");
    let updating = exe.exists();

    let mut desktop = true;
    if !silent {
        let intro = format!(
            "Welcome to {} {}!\n\n\
             Snails chase your cursor. If one touches it, you die\nand that game is deleted forever.\n\n\
             {} to:\n{}\n\n\
             No admin rights needed - it's installed just for you.\n\n\
             Continue?",
            APP,
            VERSION,
            if updating { "This will update the game in" } else { "The game will be installed" },
            dir.display()
        );
        if ask(&intro, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        desktop = ask("Add a shortcut to your desktop too?", MB_YESNO | MB_ICONQUESTION) == IDYES;
    }

    if let Err(e) = std::fs::create_dir_all(&dir) {
        if !silent {
            ask(&format!("Couldn't create {}:\n{}", dir.display(), e), MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }
    if !write_with_retry(&exe, GAME, silent) {
        std::process::exit(1);
    }
    // keep a copy of this program as the uninstaller (skip if we *are* it)
    if let Ok(me) = std::env::current_exe() {
        if me != uninstaller {
            if let Ok(bytes) = std::fs::read(&me) {
                let _ = std::fs::write(&uninstaller, bytes);
            }
        }
    }
    make_shortcuts(&exe, &dir, desktop);
    register(&dir, &exe, &uninstaller);

    if !silent {
        let done = format!(
            "{} is installed!\n\nFind it in the Start menu{}.\nYour saves (crowns, coins, cursors) are kept in:\n{}\n\nPlay now?",
            APP,
            if desktop { " and on your desktop" } else { "" },
            saves_dir().display()
        );
        if ask(&done, MB_YESNO | MB_ICONINFORMATION) == IDYES {
            let _ = Command::new(&exe).current_dir(&dir).spawn();
        }
    }
}

fn uninstall(silent: bool) {
    let dir = install_dir();
    let mut delete_saves = false;
    if !silent {
        if ask(&format!("Remove {} from this computer?", APP), MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        let r = ask(
            &format!(
                "Also delete your saves?\n\nThat's your games, crowns, clown hats, coins and unlocked cursors, in:\n{}\n\n\
                 Yes = delete them for good\nNo = keep them (they come back if you reinstall)",
                saves_dir().display()
            ),
            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
        );
        if r == IDCANCEL {
            return;
        }
        delete_saves = r == IDYES;
    }

    let exe = dir.join("SerialSnail.exe");
    loop {
        match std::fs::remove_file(&exe) {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) if !silent => {
                if ask("Serial Snail seems to be running. Close it and press Retry.", MB_RETRYCANCEL | MB_ICONWARNING) != IDRETRY {
                    return;
                }
            }
            Err(_) => std::process::exit(1),
        }
    }
    remove_shortcuts();
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr());
    }
    if delete_saves {
        let _ = std::fs::remove_dir_all(saves_dir());
    }

    // a running exe can't delete itself: a hidden cmd removes the folder once we've exited
    // (raw_arg: cmd /C has its own quoting rules that Rust's normal quoting breaks)
    let _ = Command::new("cmd.exe")
        .raw_arg(format!("/C ping -n 3 127.0.0.1 >NUL & rmdir /S /Q \"{}\"", dir.display()))
        .creation_flags(NO_WINDOW)
        .spawn();

    if !silent {
        ask(&format!("{} has been removed.", APP), MB_OK | MB_ICONINFORMATION);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_ascii_lowercase()).collect();
    let silent = args.iter().any(|a| a == "/s" || a == "/silent");
    if args.iter().any(|a| a == "/uninstall") {
        uninstall(silent);
    } else {
        install(silent);
    }
}
