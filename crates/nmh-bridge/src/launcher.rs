use std::io;
use std::process::Command;

/// Launches `downloadman.exe --minimized` located alongside `downloadman-host.exe`.
pub fn launch_main_app() -> io::Result<()> {
    let exe_path = std::env::current_exe()?;
    let dir = exe_path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "cannot determine bridge directory")
    })?;

    // Check both sibling layout (NSIS install) and parent directory (resource layout).
    let candidates = [
        dir.join("downloadman.exe"),
        dir.join("DownloadMan.exe"),
        dir.parent()
            .map(|p| p.join("downloadman.exe"))
            .unwrap_or_default(),
        dir.parent()
            .map(|p| p.join("DownloadMan.exe"))
            .unwrap_or_default(),
    ];

    let app_exe = candidates
        .iter()
        .find(|p| !p.as_os_str().is_empty() && p.exists())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "DownloadMan executable not found alongside host bridge",
            )
        })?;

    let mut cmd = Command::new(app_exe);
    cmd.arg("--minimized");

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
    }

    cmd.spawn()?;
    Ok(())
}
