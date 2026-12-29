//! Read only the download marker. Windows and the user control file trust.
use std::{fs::File, io::Read, path::Path};

fn is_internet_download(exe: &Path) -> bool {
    let mut stream = exe.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let Ok(file) = File::open(stream) else { return false };
    let mut data = Vec::new();
    if file.take(4096).read_to_end(&mut data).is_err() {
        return false;
    }
    internet_zone(&String::from_utf8_lossy(&data))
}

fn internet_zone(data: &str) -> bool {
    let mut in_zone = false;
    for line in data.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            in_zone = line.eq_ignore_ascii_case("[ZoneTransfer]");
        } else if in_zone
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("ZoneId")
        {
            return value.trim() == "3";
        }
    }
    false
}

/// Only called after a successful, user-initiated enable. Keep modal UI off the pointer loop.
#[cfg(windows)]
pub(super) fn offer_properties(exe: std::path::PathBuf) {
    use super::wide;
    use std::{
        os::windows::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::UI::{
        Shell::{SHOP_FILEPATH, SHObjectProperties},
        WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO, MessageBoxW},
    };

    let _ = std::thread::Builder::new().spawn(move || {
        if !is_internet_download(&exe) {
            return;
        }
        let title = wide("PawCursor · 开机自启动");
        let message = wide(&format!(
            "已添加启动项。Windows 将此文件标记为来自 Internet，登录时可能仍会询问是否运行。\n\n{}\n\n\
             确认来源可信并核对 SHA-256 后，可在「属性 → 常规」中勾选「解除锁定」，再点「应用」。\n\n\
             现在打开文件属性吗？",
            exe.display()
        ));
        let flags = MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND;
        // SAFETY: all strings are NUL-terminated and live through each call. The shell
        // runs on this worker's STA, with each successful initialization balanced.
        unsafe {
            if MessageBoxW(null_mut(), message.as_ptr(), title.as_ptr(), flags) != IDYES {
                return;
            }
            let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
            let opened = if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                let ok = SHObjectProperties(null_mut(), SHOP_FILEPATH as u32, path.as_ptr(), null());
                CoUninitialize();
                ok != 0
            } else {
                false
            };
            if !opened {
                let manual = wide(&format!("请在文件资源管理器中右键点击此文件，选择「属性」。\n\n{}", exe.display()));
                MessageBoxW(null_mut(), manual.as_ptr(), title.as_ptr(), MB_ICONWARNING);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_internet_zone_only_in_zone_transfer() {
        assert!(internet_zone("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.org"));
        assert!(internet_zone("\u{feff}[zonetransfer]\n ZoneID = 3 "));
        for data in [
            "",
            "[ZoneTransfer]\nZoneId=2",
            "[ZoneTransfer]\nZoneId=4",
            "[ZoneTransfer]\nZoneId=30",
            "[ZoneTransfer]\nHostUrl=https://example.org/?ZoneId=3",
            "[ZoneTransfer]\n[Other]\nZoneId=3",
        ] {
            assert!(!internet_zone(data), "{data:?}");
        }
    }

    #[test]
    fn reads_marker_without_changing_it_or_the_file() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("pawcursor-download-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("爪爪 PawCursor.exe");
        let stream = dir.join("爪爪 PawCursor.exe:Zone.Identifier");
        fs::write(&exe, b"test").unwrap();
        assert!(!is_internet_download(&exe));
        let marker = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        fs::write(&stream, marker).unwrap();
        assert!(is_internet_download(&exe));
        assert_eq!(fs::read(&stream).unwrap(), marker);
        assert_eq!(fs::read(&exe).unwrap(), b"test");
        fs::remove_file(stream).unwrap();
        fs::remove_file(exe).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
