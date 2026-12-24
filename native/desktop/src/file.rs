//! Same-directory publication for exports and account-protected backups.
use crate::{Failure, Result};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub(crate) fn validate_destination(dest: &Path) -> Result<()> {
    let leaf = dest.file_name().ok_or(Failure::Invalid)?.to_string_lossy();
    let stem = leaf
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if leaf.contains([':', '\0'])
        || leaf.ends_with([' ', '.'])
        || matches!(
            stem.as_str(),
            "NUL" | "AUX" | "CON" | "PRN" | "CONIN$" | "CONOUT$"
        )
        || stem
            .strip_prefix("LPT")
            .or_else(|| stem.strip_prefix("COM"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
    {
        return Err(Failure::Invalid);
    }
    Ok(())
}

pub(crate) struct Part {
    pub(crate) path: PathBuf,
    moved: bool,
    handle: Option<BufWriter<File>>,
}
impl Part {
    pub(crate) fn create(parent: &Path) -> Result<Self> {
        let path = parent.join(format!(".searchdbpad-{}.partial", uuid::Uuid::new_v4()));
        let file = File::options().create_new(true).write(true).open(&path)?;
        Ok(Self {
            path,
            moved: false,
            handle: Some(BufWriter::with_capacity(64 * 1024, file)),
        })
    }
    // The temporary file lives next to the selected destination. A same-volume
    // move works on removable media as well as NTFS. Never request replacement.
    #[cfg(windows)]
    #[allow(unsafe_code)]
    fn publish_to(&mut self, dest: &Path) -> std::io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
        fn wide(path: &Path) -> std::io::Result<Vec<u16>> {
            let mut value: Vec<u16> = path.as_os_str().encode_wide().collect();
            if value.contains(&0) {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            value.push(0);
            Ok(value)
        }
        let from = wide(&self.path)?;
        let to = wide(dest)?;
        // SAFETY: Both buffers are NUL-terminated and live throughout the call.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        self.moved = true;
        Ok(())
    }

    #[cfg(not(windows))]
    fn publish_to(&mut self, dest: &Path) -> std::io::Result<()> {
        fs::hard_link(&self.path, dest)
    }

    pub(crate) fn writer(&mut self) -> &mut BufWriter<File> {
        self.handle.as_mut().expect("open output")
    }
    pub(crate) fn finish(&mut self) -> Result<u64> {
        let mut f = self.handle.take().ok_or(Failure::Io)?;
        f.flush()?;
        f.get_ref().sync_all()?;
        Ok(f.get_ref().metadata()?.len())
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        self.handle.take();
        if !self.moved {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Part {
    pub(crate) fn publish(&mut self, dest: &Path) -> Result<()> {
        self.publish_to(dest).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists || dest.try_exists().unwrap_or(false) {
                Failure::Destination
            } else {
                Failure::Io
            }
        })
    }
}
