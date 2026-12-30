//! Redirections (XCU 2.7).
//!
//! Only input redirection (`[n]<word`, XCU 2.7.1) is supported so far.
//! Files are opened first and kept above every target descriptor; they are
//! then moved onto their targets in the shell, and moved back afterwards.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use super::simple::ExecError;
use crate::expand::expand_word_status;
use crate::parser::ast::{Redirect, RedirectKind};
use crate::vars::Variables;

/// Lowest descriptor used to hold opened files until they are moved, so that
/// they do not collide with common targets (dash uses 10 as well).
const MIN_SAVE_FD: RawFd = 10;

/// Files opened for a command, each paired with the descriptor it must
/// occupy in the child. Later entries override earlier ones.
#[derive(Debug, Default)]
pub struct Redirections {
    fds: Vec<(RawFd, OwnedFd)>,
    /// Lowest number for opened and saved descriptors; above every target.
    min: RawFd,
    /// Exit status of the last command substitution in a target word.
    subst_status: Option<i32>,
}

impl Redirections {
    /// Opens every redirection of a command in order.
    ///
    /// `last_status` is the value of `$?` while expanding target words.
    pub fn open(
        redirects: &[Redirect],
        last_status: i32,
        vars: &Variables,
    ) -> Result<Self, ExecError> {
        let min = redirects
            .iter()
            .filter_map(|r| r.fd)
            .filter_map(|fd| RawFd::try_from(fd).ok())
            .map(|fd| fd.saturating_add(1))
            .fold(MIN_SAVE_FD, RawFd::max);
        let mut fds = Vec::with_capacity(redirects.len());
        let mut subst_status = None;
        for r in redirects {
            let (default_fd, source) = match r.kind {
                RedirectKind::Input => {
                    let (path, s) = expand_word_status(&r.target, last_status, vars, None);
                    subst_status = s.or(subst_status);
                    let source = File::open(&path)
                        .and_then(|file| move_above(OwnedFd::from(file), min))
                        .map_err(|err| ExecError::Open { path, err })?;
                    (0, source)
                }
                _ => return Err(ExecError::Unsupported("this redirection operator")),
            };
            let target = match r.fd {
                Some(fd) => RawFd::try_from(fd).map_err(|_| ExecError::BadFd {
                    fd: fd.into(),
                    err: io::Error::from_raw_os_error(libc::EBADF),
                })?,
                None => default_fd,
            };
            fds.push((target, source));
        }
        Ok(Redirections {
            fds,
            min,
            subst_status,
        })
    }

    /// Exit status of the last command substitution performed while
    /// expanding the target words, if any.
    pub fn subst_status(&self) -> Option<i32> {
        self.subst_status
    }

    /// Returns a close-on-exec duplicate of `fd` numbered above every
    /// target, so that [`Redirections::apply`] cannot close it.
    pub fn dup_above(&self, fd: &OwnedFd) -> io::Result<OwnedFd> {
        // SAFETY: `fd` is a valid open descriptor borrowed for the call.
        let new = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, self.min) };
        if new < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fcntl returned a new descriptor that nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(new) })
    }

    /// Whether some redirection targets descriptor `fd`.
    pub fn redirects(&self, fd: RawFd) -> bool {
        self.fds.iter().any(|(target, _)| *target == fd)
    }

    /// Moves each file onto its target descriptor in the shell itself, so
    /// that commands started while the returned guard lives inherit them.
    /// Dropping the guard restores the previous descriptors.
    pub fn apply(self) -> Result<Applied, ExecError> {
        let mut applied = Applied {
            saved: Vec::new(),
            _sources: Vec::new(),
        };
        for (target, source) in self.fds {
            if !applied.saved.iter().any(|(fd, _)| *fd == target) {
                let saved = save(target, self.min).map_err(|err| ExecError::BadFd {
                    fd: target.into(),
                    err,
                })?;
                applied.saved.push((target, saved));
            }
            // SAFETY: both descriptors are plain integers; dup2 has no memory
            // effects. It clears FD_CLOEXEC on `target` so children inherit it.
            if unsafe { libc::dup2(source.as_raw_fd(), target) } < 0 {
                let err = io::Error::last_os_error();
                return Err(ExecError::BadFd {
                    fd: target.into(),
                    err,
                });
            }
            applied._sources.push(source);
        }
        Ok(applied)
    }
}

/// Restores the descriptors replaced by [`Redirections::apply`] on drop.
#[derive(Debug)]
pub struct Applied {
    /// Each replaced target and what it held (`None` if closed).
    saved: Vec<(RawFd, Option<Saved>)>,
    /// Kept open until restore so their numbers are not reused meanwhile.
    _sources: Vec<OwnedFd>,
}

impl Drop for Applied {
    fn drop(&mut self) {
        for (target, saved) in self.saved.drain(..).rev() {
            // SAFETY: plain descriptor operations on integers we manage.
            unsafe {
                match saved {
                    // dup2 clears FD_CLOEXEC; put the original flags back so
                    // the shell's own close-on-exec descriptors stay so.
                    Some(s) => {
                        if libc::dup2(s.fd.as_raw_fd(), target) >= 0 {
                            libc::fcntl(target, libc::F_SETFD, s.flags);
                        }
                    }
                    None => {
                        libc::close(target);
                    }
                }
            }
        }
    }
}

/// A descriptor replaced by a redirection: a close-on-exec copy of what it
/// held and its original descriptor flags (`FD_CLOEXEC`).
#[derive(Debug)]
struct Saved {
    fd: OwnedFd,
    flags: libc::c_int,
}

/// Saves a copy of `fd` and its flags, or `None` if `fd` is not open.
fn save(fd: RawFd, min: RawFd) -> io::Result<Option<Saved>> {
    // SAFETY: F_GETFD on an integer descriptor; no memory effects.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        let err = io::Error::last_os_error();
        return if err.raw_os_error() == Some(libc::EBADF) {
            Ok(None)
        } else {
            Err(err)
        };
    }
    // SAFETY: F_DUPFD_CLOEXEC on an integer descriptor; no memory effects.
    let new = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, min) };
    if new >= 0 {
        // SAFETY: fcntl returned a new descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(new) };
        return Ok(Some(Saved { fd, flags }));
    }
    Err(io::Error::last_os_error())
}

/// Returns a close-on-exec duplicate of `fd` numbered at least `min`.
fn move_above(fd: OwnedFd, min: RawFd) -> io::Result<OwnedFd> {
    if fd.as_raw_fd() >= min {
        return Ok(fd);
    }
    // SAFETY: `fd` is a valid open descriptor owned by us for the call.
    let new = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, min) };
    if new < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fcntl returned a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(new) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(fd: Option<u32>, target: &str) -> Redirect {
        Redirect {
            fd,
            kind: RedirectKind::Input,
            target: target.to_string(),
        }
    }

    #[test]
    fn issue_16_open_keeps_sources_above_targets() {
        let r = Redirections::open(
            &[input(Some(12), "/dev/null"), input(None, "/dev/null")],
            0,
            &Variables::new(),
        )
        .unwrap();
        let targets: Vec<_> = r.fds.iter().map(|(t, _)| *t).collect();
        assert_eq!(targets, vec![12, 0]);
        assert!(r.fds.iter().all(|(_, s)| s.as_raw_fd() > 12));
    }

    #[test]
    fn issue_16_open_missing_file_is_error() {
        let err = Redirections::open(&[input(None, "/nonexistent/oxsh")], 0, &Variables::new())
            .unwrap_err();
        assert_eq!(err.status(), 2);
        assert_eq!(
            err.to_string(),
            "cannot open /nonexistent/oxsh: No such file or directory"
        );
    }

    fn is_open(fd: RawFd) -> bool {
        // SAFETY: F_GETFD only queries the descriptor flags.
        unsafe { libc::fcntl(fd, libc::F_GETFD) >= 0 }
    }

    #[test]
    fn issue_16_apply_restores_closed_target() {
        assert!(!is_open(57));
        let applied = Redirections::open(&[input(Some(57), "/dev/null")], 0, &Variables::new())
            .unwrap()
            .apply()
            .unwrap();
        assert!(is_open(57));
        drop(applied);
        assert!(!is_open(57));
    }
}
