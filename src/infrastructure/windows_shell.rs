use crate::domain::error::SorterError;
use std::path::Path;
use std::process::Command;

const REG_BASE: &str = r"HKCU\Software\Classes\Directory\shell\FileSorter2";
const REG_CMD: &str = r"HKCU\Software\Classes\Directory\shell\FileSorter2\command";

/// Checks whether the Explorer context menu entry `"Разобрать в Steampunk File Sorter 2"` is registered for the current user.
#[must_use]
pub fn is_context_menu_installed() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("reg.exe")
            .args(["query", REG_BASE])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Registers `"Разобрать в Steampunk File Sorter 2"` in the Windows Explorer folder context menu under `HKCU` (no admin required).
pub fn install_context_menu(exe_path: &Path) -> Result<(), SorterError> {
    #[cfg(windows)]
    {
        let exe_str = exe_path.to_string_lossy();
        run_reg(&[
            "add",
            REG_BASE,
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            "Разобрать в Steampunk File Sorter 2",
            "/f",
        ])?;
        run_reg(&[
            "add",
            REG_BASE,
            "/v",
            "Icon",
            "/t",
            "REG_SZ",
            "/d",
            &format!("{exe_str},0"),
            "/f",
        ])?;
        run_reg(&[
            "add",
            REG_CMD,
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{exe_str}\" \"%1\""),
            "/f",
        ])?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = exe_path;
        Err(SorterError::InvalidPath(
            "windows context menu is only supported on windows".to_owned(),
        ))
    }
}

/// Removes `"Разобрать в 2 Rast"` from the Windows Explorer folder context menu (`HKCU`).
pub fn uninstall_context_menu() -> Result<(), SorterError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = Command::new("reg.exe")
            .args(["delete", REG_BASE, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| SorterError::InvalidPath(format!("reg.exe failed: {e}")))?;
        if !out.status.success() && is_context_menu_installed() {
            return Err(SorterError::InvalidPath(
                "failed to remove context menu key".to_owned(),
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(windows)]
fn run_reg(args: &[&str]) -> Result<(), SorterError> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new("reg.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| SorterError::InvalidPath(format!("reg.exe failed: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(SorterError::InvalidPath(format!("reg.exe error: {stderr}")));
    }
    Ok(())
}
