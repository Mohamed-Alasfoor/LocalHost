#![cfg(unix)]

use libc::{
    epoll_create1, epoll_ctl, epoll_event, epoll_wait, EPOLLIN, EPOLLOUT, EPOLLET, EPOLLHUP,
    EPOLLERR, EPOLL_CTL_ADD, EPOLL_CTL_DEL, EPOLL_CTL_MOD,
};
use std::io::{Error, Result};
use std::os::unix::io::RawFd;

pub struct Event {
    pub fd: RawFd,
    pub readable: bool,
    pub writable: bool,
}

pub struct Epoll {
    epoll_fd: RawFd,
}

impl Epoll {
    pub fn new() -> Result<Epoll> {
        let fd = unsafe { epoll_create1(0) };
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        Ok(Epoll { epoll_fd: fd })
    }


    pub fn add(&self, fd: RawFd, write: bool) -> Result<()> {
        let mut ev = epoll_event {
            events: (EPOLLIN | EPOLLET | EPOLLHUP | EPOLLERR | if write { EPOLLOUT } else { 0 }) as u32,
            u64: fd as u64,
        };
        let res = unsafe { epoll_ctl(self.epoll_fd, EPOLL_CTL_ADD, fd, &mut ev) };
        if res < 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    pub fn r#mod(&self, fd: RawFd, write: bool) -> Result<()> {
        let mut ev = epoll_event {
            events: (EPOLLIN | EPOLLET | EPOLLHUP | EPOLLERR | if write { EPOLLOUT } else { 0 }) as u32,
            u64: fd as u64,
        };
        let res = unsafe { epoll_ctl(self.epoll_fd, EPOLL_CTL_MOD, fd, &mut ev) };
        if res < 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    pub fn del(&self, fd: RawFd) -> Result<()> {
        let res = unsafe { epoll_ctl(self.epoll_fd, EPOLL_CTL_DEL, fd, std::ptr::null_mut()) };
        if res < 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    pub fn wait(&self, timeout_ms: i32) -> Result<Vec<Event>> {
        let mut events: [epoll_event; 256] = [epoll_event { events: 0, u64: 0 }; 256];
        let nfds =
            unsafe { epoll_wait(self.epoll_fd, events.as_mut_ptr(), events.len() as i32, timeout_ms) };
        if nfds < 0 {
            return Err(Error::last_os_error());
        }
        Ok((0..nfds as usize)
            .map(|i| {
                let e = events[i];
                Event {
                    fd: e.u64 as RawFd,
                    readable: (e.events & (EPOLLIN as u32 | EPOLLHUP as u32 | EPOLLERR as u32)) != 0,
                    writable: (e.events & EPOLLOUT as u32) != 0,
                }
            })
            .collect())
    }
}
