//! kobako's own answers to the 37 preview1 imports that read the
//! descriptor table, `fd_*`, `path_*`, `sock_*`, and `poll_oneoff`, and to
//! `random_get`.
//!
//! wasmtime-wasi keeps its table private, so a descriptor kobako places
//! there would stay invisible to its calls. Answering every call that reads
//! a descriptor keeps the guest on one table, `descriptors`, where
//! each outermost Mount is a preopen. wasmtime-wasi draws all the entropy
//! `random_get` asks for before it checks the buffer, so kobako answers it a
//! page at a time. The other nine imports — arguments, environment, clocks,
//! process, and scheduling — stay wasmtime-wasi's, so `witx/` declares only
//! these 37. wiggle generates their glue as it generates wasmtime-wasi's, so a
//! value outside what the witx defines traps there before a call starts.

pub(crate) mod descriptors;
mod errno;
pub(crate) mod fd;
mod memory;
mod path;
mod poll;
mod random;
mod sock;

#[cfg(test)]
mod differential;
#[cfg(test)]
pub(crate) mod mount_view;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod testsuite;

use wasmtime::Linker;
use wiggle::GuestPtr;

use crate::invocation::Invocation;
use crate::preview2::RestartCall;
use errno::Answer;
use memory::GuestMemory;

// wiggle gives each generated call one parameter per witx argument, and no
// generated signature can be shrunk to fit the lint.
#[allow(clippy::too_many_arguments)]
mod witx {
    wiggle::from_witx!({
        witx: ["witx/wasi_snapshot_preview1.witx"],
        tracing: false,
        errors: { errno => trappable Error },
    });

    pub(super) mod glue {
        wiggle::wasmtime_integration!({
            witx: ["witx/wasi_snapshot_preview1.witx"],
            target: super,
            tracing: false,
            errors: { errno => trappable Error },
        });
    }
}

use witx::{types, wasi_snapshot_preview1};

impl wiggle::GuestErrorType for types::Errno {
    fn success() -> Self {
        Self::Success
    }
}

/// Define kobako's answers over wasmtime-wasi's for the same names.
pub(crate) fn shadow(linker: &mut Linker<Invocation>) -> wasmtime::Result<()> {
    linker.allow_shadowing(true);
    witx::glue::add_wasi_snapshot_preview1_to_linker(linker, |invocation: &mut Invocation| {
        invocation
    })?;
    linker.allow_shadowing(false);
    Ok(())
}

impl Invocation {
    /// Run one call against the calling instance's memory, answering what it
    /// answers unless its host has given the invocation up by then, or the
    /// run is to stop as the call returns: that ends the run there, as Linux's
    /// `syscall_exit_to_user_mode` ends a task before it reads what the call
    /// answered. A call a signal that is not fatal ended is made again once
    /// its return took the signal, as Linux restarts it.
    fn answer<T>(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        mut call: impl FnMut(&mut GuestMemory<'_, '_>, &mut Invocation) -> Answer<T>,
    ) -> Answer<T> {
        loop {
            let fuel = self.hostcall_fuel();
            let answer = call(&mut GuestMemory::new(memory, fuel), self);
            if let Some(trap) = self.syscall_exit_to_user_mode() {
                return Err(types::Error::trap(trap));
            }
            match answer {
                Err(error) => match error.downcast() {
                    Ok(errno) => return Err(errno.into()),
                    Err(trap) if trap.downcast_ref::<RestartCall>().is_some() => {}
                    Err(trap) => return Err(types::Error::trap(trap)),
                },
                answer => return answer,
            }
        }
    }
}

impl wasi_snapshot_preview1::WasiSnapshotPreview1 for Invocation {
    fn set_hostcall_fuel(&mut self, fuel: usize) {
        Invocation::set_hostcall_fuel(self, fuel);
    }

    fn fd_advise(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        offset: types::Filesize,
        len: types::Filesize,
        _advice: types::Advice,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::advise(inv.wasi_mut(), fd.into(), offset, len)
        })
    }

    fn fd_allocate(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        offset: types::Filesize,
        len: types::Filesize,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::allocate(inv.wasi_mut(), fd.into(), offset, len)
        })
    }

    fn fd_close(&mut self, memory: &mut wiggle::GuestMemory<'_>, fd: types::Fd) -> Answer {
        self.answer(memory, |_, inv| fd::close(inv.wasi_mut(), fd.into()))
    }

    fn fd_datasync(&mut self, memory: &mut wiggle::GuestMemory<'_>, fd: types::Fd) -> Answer {
        self.answer(memory, |_, inv| fd::sync(inv.wasi_mut(), fd.into(), true))
    }

    fn fd_fdstat_get(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
    ) -> Answer<types::Fdstat> {
        self.answer(memory, |_, inv| fd::fdstat_get(inv.wasi_mut(), fd.into()))
    }

    fn fd_fdstat_set_flags(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        flags: types::Fdflags,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::fdstat_set_flags(inv.wasi_mut(), fd.into(), flags)
        })
    }

    fn fd_fdstat_set_rights(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        _fs_rights_base: types::Rights,
        _fs_rights_inheriting: types::Rights,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::fdstat_set_rights(inv.wasi_mut(), fd.into())
        })
    }

    fn fd_filestat_get(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
    ) -> Answer<types::Filestat> {
        self.answer(memory, |_, inv| fd::filestat_get(inv.wasi(), fd.into()))
    }

    fn fd_filestat_set_size(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        size: types::Filesize,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::filestat_set_size(inv.wasi_mut(), fd.into(), size)
        })
    }

    fn fd_filestat_set_times(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        atim: types::Timestamp,
        mtim: types::Timestamp,
        fst_flags: types::Fstflags,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::utimensat(atim, mtim, fst_flags, |times| {
                fd::filestat_set_times(inv.wasi(), fd.into(), times)
            })
        })
    }

    fn fd_pread(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        iovs: types::IovecArray,
        offset: types::Filesize,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            fd::pread(inv.wasi_mut(), mem, fd.into(), iovs, offset)
        })
    }

    fn fd_prestat_get(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
    ) -> Answer<types::Prestat> {
        self.answer(memory, |_, inv| fd::prestat_get(inv.wasi_mut(), fd.into()))
    }

    fn fd_prestat_dir_name(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        path: GuestPtr<u8>,
        path_max_len: types::Size,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            fd::prestat_dir_name(inv.wasi_mut(), mem, fd.into(), path, path_max_len)
        })
    }

    fn fd_pwrite(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        ciovs: types::CiovecArray,
        offset: types::Filesize,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            fd::pwrite(inv.wasi_mut(), mem, fd.into(), ciovs, offset)
        })
    }

    fn fd_read(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        iovs: types::IovecArray,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            fd::read(inv.wasi_mut(), mem, fd.into(), iovs)
        })
    }

    fn fd_readdir(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        buf: GuestPtr<u8>,
        buf_len: types::Size,
        cookie: types::Dircookie,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            fd::readdir(inv.wasi_mut(), mem, fd.into(), buf, buf_len, cookie)
        })
    }

    fn fd_renumber(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        from: types::Fd,
        to: types::Fd,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            fd::renumber(inv.wasi_mut(), from.into(), to.into())
        })
    }

    fn fd_seek(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        offset: types::Filedelta,
        whence: types::Whence,
    ) -> Answer<types::Filesize> {
        self.answer(memory, |_, inv| {
            fd::seek(inv.wasi_mut(), fd.into(), offset, whence)
        })
    }

    fn fd_sync(&mut self, memory: &mut wiggle::GuestMemory<'_>, fd: types::Fd) -> Answer {
        self.answer(memory, |_, inv| fd::sync(inv.wasi_mut(), fd.into(), false))
    }

    fn fd_tell(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
    ) -> Answer<types::Filesize> {
        self.answer(memory, |_, inv| fd::tell(inv.wasi_mut(), fd.into()))
    }

    fn fd_write(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        ciovs: types::CiovecArray,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            fd::write(inv.wasi_mut(), mem, fd.into(), ciovs)
        })
    }

    fn path_create_directory(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        path: GuestPtr<str>,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            path::create_directory(inv.wasi(), mem, fd.into(), path)
        })
    }

    fn path_filestat_get(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        flags: types::Lookupflags,
        path: GuestPtr<str>,
    ) -> Answer<types::Filestat> {
        self.answer(memory, |mem, inv| {
            path::filestat_get(inv.wasi(), mem, fd.into(), flags, path)
        })
    }

    fn path_filestat_set_times(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        flags: types::Lookupflags,
        path: GuestPtr<str>,
        atim: types::Timestamp,
        mtim: types::Timestamp,
        fst_flags: types::Fstflags,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            fd::utimensat(atim, mtim, fst_flags, |times| {
                path::filestat_set_times(inv.wasi(), mem, fd.into(), flags, path, times)
            })
        })
    }

    fn path_link(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        old_fd: types::Fd,
        old_flags: types::Lookupflags,
        old_path: GuestPtr<str>,
        new_fd: types::Fd,
        new_path: GuestPtr<str>,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            path::link(
                inv.wasi_mut(),
                mem,
                (old_fd.into(), old_path),
                (new_fd.into(), new_path),
                old_flags,
            )
        })
    }

    fn path_open(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        dirflags: types::Lookupflags,
        path: GuestPtr<str>,
        oflags: types::Oflags,
        fs_rights_base: types::Rights,
        _fs_rights_inheriting: types::Rights,
        fdflags: types::Fdflags,
    ) -> Answer<types::Fd> {
        self.answer(memory, |mem, inv| {
            path::open(
                inv.wasi_mut(),
                mem,
                fd.into(),
                path,
                &path::PathOpen {
                    dirflags,
                    oflags,
                    rights_base: fs_rights_base,
                    fdflags,
                },
            )
        })
    }

    fn path_readlink(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        path: GuestPtr<str>,
        buf: GuestPtr<u8>,
        buf_len: types::Size,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            path::readlink(inv.wasi(), mem, fd.into(), path, buf, buf_len)
        })
    }

    fn path_remove_directory(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        path: GuestPtr<str>,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            path::remove_directory(inv.wasi(), mem, fd.into(), path)
        })
    }

    fn path_rename(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        old_fd: types::Fd,
        old_path: GuestPtr<str>,
        new_fd: types::Fd,
        new_path: GuestPtr<str>,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            path::rename(
                inv.wasi_mut(),
                mem,
                (old_fd.into(), old_path),
                (new_fd.into(), new_path),
            )
        })
    }

    fn path_symlink(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        old_path: GuestPtr<str>,
        fd: types::Fd,
        new_path: GuestPtr<str>,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            path::symlink(inv.wasi(), mem, old_path, fd.into(), new_path)
        })
    }

    fn path_unlink_file(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        path: GuestPtr<str>,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            path::unlink_file(inv.wasi(), mem, fd.into(), path)
        })
    }

    fn poll_oneoff(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        subs: GuestPtr<types::Subscription>,
        events: GuestPtr<types::Event>,
        count: types::Size,
    ) -> Answer<types::Size> {
        self.answer(memory, |mem, inv| {
            poll::poll_oneoff(inv, mem, subs, events, count)
        })
    }

    fn random_get(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        buf: GuestPtr<u8>,
        len: types::Size,
    ) -> Answer {
        self.answer(memory, |mem, inv| {
            random::get(mem, inv.wasi_mut(), buf, len)
        })
    }

    fn sock_accept(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        _flags: types::Fdflags,
    ) -> Answer<types::Fd> {
        self.answer(memory, |_, inv| {
            sock::refuse_socket_call(inv.wasi_mut(), fd.into())
        })
    }

    fn sock_recv(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        _ri_data: types::IovecArray,
        _ri_flags: types::Riflags,
    ) -> Answer<(types::Size, types::Roflags)> {
        self.answer(memory, |_, inv| {
            sock::refuse_socket_call(inv.wasi_mut(), fd.into())
        })
    }

    fn sock_send(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        _si_data: types::CiovecArray,
        _si_flags: types::Siflags,
    ) -> Answer<types::Size> {
        self.answer(memory, |_, inv| {
            sock::refuse_socket_call(inv.wasi_mut(), fd.into())
        })
    }

    fn sock_shutdown(
        &mut self,
        memory: &mut wiggle::GuestMemory<'_>,
        fd: types::Fd,
        _how: types::Sdflags,
    ) -> Answer {
        self.answer(memory, |_, inv| {
            sock::refuse_socket_call(inv.wasi_mut(), fd.into())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use wasmtime::{Module, Store};

    use crate::cache::load_engine;
    use crate::config::Config;
    use crate::imports;
    use crate::invocation::Invocation;
    use crate::run_task;
    use crate::trap::NO_TIMEOUT_EPOCH_DELTA;
    use crate::wasi::Wasi;
    use kobako_runtime::profile::Profile;
    use kobako_runtime::sched::FatalSignal;

    /// Ask for no entropy, then answer 7 once the guest reads what the call
    /// answered.
    const CALL_WAT: &str = r#"
        (module
          (import "wasi_snapshot_preview1" "random_get"
            (func $random (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (func (export "read_nothing") (result i32)
            (drop (call $random (i32.const 0) (i32.const 0)))
            (i32.const 7)))
    "#;

    // @behavior RT-426
    #[test]
    fn a_host_call_returning_past_its_runs_deadline_ends_the_run_there() {
        let engine = load_engine().expect("shared engine must be constructible");
        let config = Config::for_profile(Profile::Hermetic);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut store = Store::new(engine, Invocation::new(wasi));
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        let module = Module::new(engine, CALL_WAT).expect("call module must compile");
        let instance = imports::linker()
            .expect("host imports must link")
            .instantiate(&mut store, &module)
            .expect("call module must instantiate");
        let read = instance
            .get_typed_func::<(), i32>(&mut store, "read_nothing")
            .expect("call export must resolve");
        let deadline = Some(Instant::now());
        let ended = run_task(deadline, || read.call(&mut store, ()));
        assert!(
            ended
                .as_ref()
                .err()
                .is_some_and(|trap| crate::trap::signal_of(trap) == Some(FatalSignal::Deadline)),
            "a random_get returning once its run's deadline passed must end the run as timed \
             out before the guest reads what it answered; got {:?}",
            ended.map_err(|trap| trap.to_string())
        );
    }

    /// What a call answering ERESTARTSYS once, then `5`, answers through
    /// `answer` on a run signalled before it, and how often it was made.
    fn answer_after_one_restart(signal: impl FnOnce()) -> (Result<u32, String>, usize) {
        let config = Config::for_profile(Profile::Hermetic);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut invocation = Invocation::new(wasi);
        let mut bytes = [0u8; 8];
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mut made = 0;
        let answer = run_task(None, || {
            signal();
            invocation.answer(&mut memory, |_, _| {
                made += 1;
                match made {
                    1 => Err(kobako_runtime::Errno::Restart.into()),
                    _ => Ok(5),
                }
            })
        });
        (answer.map_err(|error| format!("{error:?}")), made)
    }

    // @behavior RT-441
    #[test]
    fn a_call_a_signal_that_is_not_fatal_ended_is_made_again() {
        let (answer, made) =
            answer_after_one_restart(|| kobako_runtime::sched::Task::current().signal());
        assert_eq!(
            (answer, made),
            (Ok(5), 2),
            "a preview1 call answering ERESTARTSYS on a run a signal that is not fatal reached \
             must be made again once its return took the signal, answering what the second \
             call answers"
        );
    }

    // @behavior RT-441
    #[test]
    fn a_call_a_fatal_signal_ended_is_not_made_again() {
        let (answer, made) =
            answer_after_one_restart(|| kobako_runtime::sched::Task::current().interrupt());
        assert!(
            answer.is_err() && made == 1,
            "a preview1 call answering ERESTARTSYS on a run an interrupt reached must end the run \
             at its return, not be made again; got {answer:?} after {made} calls"
        );
    }
}
