//! Raises how many files the process may have open (GEL-1034).
//!
//! Every connection is one, and Docker starts a container with a soft limit
//! of 1,024 under a hard limit far above it. The soft limit is that low for
//! programs that use `select`; others are meant to raise it themselves, as
//! Go programs (Caddy, MinIO) do at their start. At the limit neither a new
//! client nor a new connection to the object store gets through.

/// Four times Docker's soft limit, and no more: a request under way costs
/// the API about 170 kB, so this is also what bounds its memory under a flood
/// of connections. An operator who sets a higher limit keeps it.
#[cfg(unix)]
const WANTED: libc::rlim_t = 4_096;

/// Raises the soft limit to 4,096, or to the hard limit where that is
/// lower; never lowers it. Returns the soft limit now in force.
#[cfg(unix)]
pub fn raise_limit() -> std::io::Result<u64> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes one rlimit into the struct it is given.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let wanted = WANTED.min(limit.rlim_max);
    if limit.rlim_cur < wanted {
        limit.rlim_cur = wanted;
        // SAFETY: setrlimit only reads the struct.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(limit.rlim_cur)
}

#[cfg(not(unix))]
pub fn raise_limit() -> std::io::Result<u64> {
    Ok(u64::MAX)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Started with a soft limit of 256, as Docker starts it with 1,024.
    #[test]
    fn more_files_open_than_the_soft_limit_at_the_start() {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: both calls get a valid rlimit; lowering the soft limit
        // needs no privilege.
        unsafe {
            assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit), 0);
            limit.rlim_cur = 256;
            assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit), 0);
        }
        let open = |count: usize| -> std::io::Result<Vec<std::fs::File>> {
            (0..count)
                .map(|_| std::fs::File::open("/dev/null"))
                .collect()
        };
        assert!(open(400).is_err());
        assert!(raise_limit().unwrap() > 400);
        open(400).unwrap();
    }
}
