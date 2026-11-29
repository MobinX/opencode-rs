//! Port of `packages/util/src/effect-flock.ts` (compatible advisory file lock).

use fs2::FileExt;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// An advisory exclusive lock on a file, compatible with the TypeScript `Flock`.
pub struct FileLock {
    file: File,
    locked: bool,
}

impl FileLock {
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).read(true).write(true).open(path)?;
        Ok(Self { file, locked: false })
    }

    pub fn try_lock(&mut self) -> io::Result<bool> {
        match self.file.try_lock_exclusive() {
            Ok(()) => {
                self.locked = true;
                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub fn lock(&mut self) -> io::Result<()> {
        self.file.lock_exclusive()?;
        self.locked = true;
        Ok(())
    }

    pub fn unlock(&mut self) -> io::Result<()> {
        if self.locked {
            self.file.unlock()?;
            self.locked = false;
        }
        Ok(())
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::FileLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn locks_are_exclusive() {
        // Must not mint through identifier::create(): the fixture test in
        // identifier.rs asserts exact counter values while this runs in
        // parallel inside the same test binary.
        static N: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "opencode-lock-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let mut first = FileLock::open(&path).unwrap();
        assert!(first.try_lock().unwrap());
        let mut second = FileLock::open(&path).unwrap();
        assert!(!second.try_lock().unwrap());
        first.unlock().unwrap();
        assert!(second.try_lock().unwrap());
        std::fs::remove_file(path).unwrap();
    }
}
