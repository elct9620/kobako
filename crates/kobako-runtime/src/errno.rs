//! Why a call failed, under the POSIX name each failure stands for, as Linux's
//! calls answer an errno, whether a Filesystem, a socket, or a wait refused it.

use std::io;

/// Why a call failed, for the ABI above to encode as its error code.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Errno {
    NotFound,
    AlreadyExists,
    NotADirectory,
    IsADirectory,
    DirectoryNotEmpty,
    PermissionDenied,
    ReadOnlyFilesystem,
    InvalidInput,
    Unsupported,
    /// A change past what the Filesystem can hold.
    StorageFull,
    /// A change past the space the host lets its user hold.
    QuotaExceeded,
    /// A file grown past the largest the Filesystem keeps.
    FileTooLarge,
    /// A link past the most a file may have.
    TooManyLinks,
    /// A write to a program the host is running.
    ExecutableFileBusy,
    /// A move that cannot happen in one step, as between two devices.
    CrossesDevices,
    /// A path that is absolute, climbs above the directory it is resolved
    /// beneath, or holds a link that does either, as `openat2`'s
    /// `RESOLVE_BENEATH` refuses one. Linux names it EXDEV as well, and an ABI
    /// may have a code of its own for it.
    Escape,
    /// A call that would wait on a lock its own thread holds.
    Deadlock,
    /// A symbolic link where the call asked to follow none.
    FilesystemLoop,
    /// A call only a privileged caller may make, as apart from one the
    /// file's permissions deny.
    NotPermitted,
    BadDescriptor,
    ResourceBusy,
    /// Bytes that are no valid character where the call needs one.
    IllegalSequence,
    Interrupted,
    /// A call whose interruptible wait a signal ended, to make again once its
    /// caller took the signal, as Linux's ERESTARTSYS. It has no POSIX name,
    /// as no program is to see it.
    Restart,
    /// A call to make again, as a walk a move landed in answers.
    WouldBlock,
    TooManyOpenFiles,
    /// A host whose own table of open files is full.
    TooManyOpenFilesInSystem,
    /// A name too long for the Filesystem.
    InvalidFilename,
    OutOfMemory,
    NotASocket,
    /// A value too large for the type the call answers in.
    ValueTooLarge,
    NotSeekable,
    /// A call the kind of file it reached cannot take, as a device that
    /// allocates nothing.
    NoSuchDevice,
    /// A seek for data where a file holds none from there to its end.
    NoSuchDeviceOrAddress,
    /// A directory a lookup found standing elsewhere, which could not be moved
    /// to the name it was found under.
    StaleNetworkFileHandle,
    /// A peer that refused the connection.
    ConnectionRefused,
    /// A peer that reset the connection.
    ConnectionReset,
    /// A connection the host gave up on.
    ConnectionAborted,
    /// A connect or a read past its time.
    TimedOut,
    HostUnreachable,
    NetworkUnreachable,
    /// A network the host holds no working link to.
    NetworkDown,
    /// A peer host the network reports down.
    HostDown,
    /// A host that is on no network, an errno only Linux gives.
    MachineNotOnNetwork,
    /// Buffer room the host ran out of for a socket.
    NoBufferSpace,
    /// A local address the host cannot hand out.
    AddressNotAvailable,
    /// A local address another socket holds.
    AddressInUse,
    /// A write to a connection whose writing side is shut down.
    BrokenPipe,
    /// A call that needs a connection on a socket that has none.
    NotConnected,
    /// A send on a datagram socket naming no peer.
    DestinationAddressRequired,
    /// A datagram past what one can carry.
    MessageTooLong,
    /// A connect on a socket already connected.
    AlreadyConnected,
    /// A connect still under way.
    InProgress,
    /// A connect asked again while one is under way.
    AlreadyInProgress,
    AddressFamilyNotSupported,
    /// A socket option its protocol does not have.
    ProtocolNotAvailable,
    /// A stream that ended short of what its protocol said it holds.
    ProtocolError,
    /// A part of a stream its protection does not hold for, as Linux's TLS
    /// answers a record that fails its check.
    BadMessage,
    /// Any other failure, with what the Filesystem knows of it.
    Other(String),
}

/// A failure riding inside an I/O error through a library that carries only
/// `io::Error`, so `Errno::from_io_error` reads back the very one it was.
#[derive(Debug)]
pub(crate) struct CarriedErrno(pub(crate) Errno);

impl std::fmt::Display for CarriedErrno {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl std::error::Error for CarriedErrno {}

/// Each failure a Filesystem can name under the POSIX error name it stands for.
/// `ENOTSUP` comes before `EOPNOTSUPP`, a name some hosts give the same error,
/// so `Unsupported` answers to the first.
const POSIX_NAMES: [(&str, Errno); 57] = [
    ("EAGAIN", Errno::WouldBlock),
    ("ENOENT", Errno::NotFound),
    ("EEXIST", Errno::AlreadyExists),
    ("ENOTDIR", Errno::NotADirectory),
    ("EISDIR", Errno::IsADirectory),
    ("ENOTEMPTY", Errno::DirectoryNotEmpty),
    ("EACCES", Errno::PermissionDenied),
    ("EROFS", Errno::ReadOnlyFilesystem),
    ("EINVAL", Errno::InvalidInput),
    ("ENOTSUP", Errno::Unsupported),
    ("EOPNOTSUPP", Errno::Unsupported),
    ("ENOSPC", Errno::StorageFull),
    ("EDQUOT", Errno::QuotaExceeded),
    ("EFBIG", Errno::FileTooLarge),
    ("EMLINK", Errno::TooManyLinks),
    ("ETXTBSY", Errno::ExecutableFileBusy),
    ("EXDEV", Errno::CrossesDevices),
    ("EDEADLK", Errno::Deadlock),
    ("ELOOP", Errno::FilesystemLoop),
    ("EPERM", Errno::NotPermitted),
    ("EBADF", Errno::BadDescriptor),
    ("EBUSY", Errno::ResourceBusy),
    ("EILSEQ", Errno::IllegalSequence),
    ("EINTR", Errno::Interrupted),
    ("EMFILE", Errno::TooManyOpenFiles),
    ("ENFILE", Errno::TooManyOpenFilesInSystem),
    ("ENAMETOOLONG", Errno::InvalidFilename),
    ("ENOMEM", Errno::OutOfMemory),
    ("ENOTSOCK", Errno::NotASocket),
    ("EOVERFLOW", Errno::ValueTooLarge),
    ("ESPIPE", Errno::NotSeekable),
    ("ENODEV", Errno::NoSuchDevice),
    ("ENXIO", Errno::NoSuchDeviceOrAddress),
    ("ESTALE", Errno::StaleNetworkFileHandle),
    ("ECONNREFUSED", Errno::ConnectionRefused),
    ("ECONNRESET", Errno::ConnectionReset),
    ("ECONNABORTED", Errno::ConnectionAborted),
    ("ETIMEDOUT", Errno::TimedOut),
    ("EHOSTUNREACH", Errno::HostUnreachable),
    ("ENETUNREACH", Errno::NetworkUnreachable),
    ("ENETDOWN", Errno::NetworkDown),
    ("EHOSTDOWN", Errno::HostDown),
    ("ENONET", Errno::MachineNotOnNetwork),
    ("ENOBUFS", Errno::NoBufferSpace),
    ("EADDRNOTAVAIL", Errno::AddressNotAvailable),
    ("EADDRINUSE", Errno::AddressInUse),
    ("EPIPE", Errno::BrokenPipe),
    ("ENOTCONN", Errno::NotConnected),
    ("EDESTADDRREQ", Errno::DestinationAddressRequired),
    ("EMSGSIZE", Errno::MessageTooLong),
    ("EISCONN", Errno::AlreadyConnected),
    ("EINPROGRESS", Errno::InProgress),
    ("EALREADY", Errno::AlreadyInProgress),
    ("EAFNOSUPPORT", Errno::AddressFamilyNotSupported),
    ("ENOPROTOOPT", Errno::ProtocolNotAvailable),
    ("EPROTO", Errno::ProtocolError),
    ("EBADMSG", Errno::BadMessage),
];

impl Errno {
    /// The failure a host call's `err` stands for: the one it carries through
    /// a library, else the host's errno where std names no kind for it or
    /// folds it into another's, as wasmtime-wasi reads a host errno first,
    /// else its kind. One with none carries only its kind, so no host text reaches
    /// the guest. A layer knowing what a failure means within it, as a Bind
    /// names cap-std's refusal, answers that before asking this.
    pub(crate) fn from_io_error(err: &io::Error) -> Self {
        if let Some(CarriedErrno(errno)) = err
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<CarriedErrno>())
        {
            return errno.clone();
        }
        use rustix::io::Errno as HostErrno;
        match HostErrno::from_io_error(err) {
            Some(HostErrno::NOBUFS) => return Self::NoBufferSpace,
            Some(HostErrno::DESTADDRREQ) => return Self::DestinationAddressRequired,
            Some(HostErrno::NOPROTOOPT) => return Self::ProtocolNotAvailable,
            Some(HostErrno::MFILE) => return Self::TooManyOpenFiles,
            #[cfg(not(windows))]
            Some(HostErrno::NFILE) => return Self::TooManyOpenFilesInSystem,
            Some(HostErrno::MSGSIZE) => return Self::MessageTooLong,
            Some(HostErrno::AFNOSUPPORT) => return Self::AddressFamilyNotSupported,
            Some(HostErrno::HOSTDOWN) => return Self::HostDown,
            #[cfg(target_os = "linux")]
            Some(HostErrno::NONET) => return Self::MachineNotOnNetwork,
            #[cfg(not(windows))]
            Some(HostErrno::PERM) => return Self::NotPermitted,
            #[cfg(not(windows))]
            Some(HostErrno::LOOP) => return Self::FilesystemLoop,
            #[cfg(not(windows))]
            Some(HostErrno::BADF) => return Self::BadDescriptor,
            #[cfg(not(windows))]
            Some(HostErrno::OVERFLOW) => return Self::ValueTooLarge,
            #[cfg(not(windows))]
            Some(HostErrno::NODEV) => return Self::NoSuchDevice,
            #[cfg(not(windows))]
            Some(HostErrno::STALE) => return Self::StaleNetworkFileHandle,
            #[cfg(not(windows))]
            Some(HostErrno::ILSEQ) => return Self::IllegalSequence,
            #[cfg(not(windows))]
            #[allow(
                unreachable_patterns,
                reason = "Linux gives EOPNOTSUPP ENOTSUP's number"
            )]
            Some(HostErrno::NOTSUP | HostErrno::OPNOTSUPP) => return Self::Unsupported,
            _ => {}
        }
        // A file another process holds open without sharing it, which
        // wasmtime-wasi answers as access denied.
        #[cfg(windows)]
        if err.raw_os_error()
            == Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION.cast_signed())
        {
            return Self::PermissionDenied;
        }
        Self::from_io_kind(err.kind()).unwrap_or_else(|| Self::Other(format!("{:?}", err.kind())))
    }

    /// The failure a host call's `kind` stands for, as std names the errno it
    /// read; `None` for a kind std names no POSIX error for.
    pub(crate) fn from_io_kind(kind: io::ErrorKind) -> Option<Self> {
        use io::ErrorKind as Kind;
        Some(match kind {
            Kind::NotFound => Self::NotFound,
            Kind::AlreadyExists => Self::AlreadyExists,
            Kind::NotADirectory => Self::NotADirectory,
            Kind::IsADirectory => Self::IsADirectory,
            Kind::DirectoryNotEmpty => Self::DirectoryNotEmpty,
            Kind::PermissionDenied => Self::PermissionDenied,
            Kind::ReadOnlyFilesystem => Self::ReadOnlyFilesystem,
            Kind::InvalidInput => Self::InvalidInput,
            Kind::Unsupported => Self::Unsupported,
            Kind::StorageFull => Self::StorageFull,
            Kind::QuotaExceeded => Self::QuotaExceeded,
            Kind::FileTooLarge => Self::FileTooLarge,
            Kind::TooManyLinks => Self::TooManyLinks,
            Kind::ExecutableFileBusy => Self::ExecutableFileBusy,
            Kind::CrossesDevices => Self::CrossesDevices,
            Kind::Deadlock => Self::Deadlock,
            Kind::ResourceBusy => Self::ResourceBusy,
            Kind::InvalidFilename => Self::InvalidFilename,
            Kind::NotSeekable => Self::NotSeekable,
            Kind::Interrupted => Self::Interrupted,
            Kind::WouldBlock => Self::WouldBlock,
            Kind::OutOfMemory => Self::OutOfMemory,
            Kind::NetworkDown => Self::NetworkDown,
            Kind::ConnectionRefused => Self::ConnectionRefused,
            Kind::ConnectionReset => Self::ConnectionReset,
            Kind::ConnectionAborted => Self::ConnectionAborted,
            Kind::TimedOut => Self::TimedOut,
            Kind::HostUnreachable => Self::HostUnreachable,
            Kind::NetworkUnreachable => Self::NetworkUnreachable,
            Kind::AddrNotAvailable => Self::AddressNotAvailable,
            Kind::AddrInUse => Self::AddressInUse,
            Kind::BrokenPipe => Self::BrokenPipe,
            Kind::NotConnected => Self::NotConnected,
            _ => return None,
        })
    }

    /// The POSIX error name this failure stands for, as `ENOENT`. `Other`
    /// has none, and `Escape` shares `CrossesDevices`'s.
    pub fn posix_name(&self) -> Option<&'static str> {
        if *self == Self::Escape {
            return Some("EXDEV");
        }
        POSIX_NAMES
            .iter()
            .find(|(_, error)| error == self)
            .map(|(name, _)| *name)
    }

    /// The POSIX name this failure is answered as: its own, or `EIO` for
    /// `Other`, as Linux answers a driver's failure that names no errno.
    pub fn answered_posix_name(&self) -> &'static str {
        self.posix_name().unwrap_or("EIO")
    }

    /// The failure a POSIX error name stands for, if it is one of these.
    pub fn from_posix_name(name: &str) -> Option<Self> {
        POSIX_NAMES
            .iter()
            .find(|(posix, _)| *posix == name)
            .map(|(_, error)| error.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_posix_name_answers_back_to_its_failure() {
        for (name, error) in &POSIX_NAMES {
            assert_eq!(
                Errno::from_posix_name(name)
                    .as_ref()
                    .and_then(Errno::posix_name)
                    .and_then(Errno::from_posix_name),
                Some(error.clone()),
                "{name} through Errno::from_posix_name and posix_name must name {error:?} again"
            );
        }
        assert_eq!(
            (
                Errno::Unsupported.posix_name(),
                Errno::Other("x".into()).posix_name()
            ),
            (Some("ENOTSUP"), None),
            "Unsupported through Errno::posix_name must answer ENOTSUP, and Other none"
        );
    }

    // @behavior NW-074
    #[test]
    fn a_host_socket_failure_answers_the_posix_name_its_errno_holds() {
        use rustix::io::Errno as HostErrno;
        let answers = [
            HostErrno::NETDOWN,
            HostErrno::NOBUFS,
            HostErrno::HOSTDOWN,
            HostErrno::DESTADDRREQ,
            HostErrno::NOPROTOOPT,
            HostErrno::MFILE,
            HostErrno::MSGSIZE,
            HostErrno::AFNOSUPPORT,
            HostErrno::AGAIN,
            HostErrno::INVAL,
        ]
        .map(|errno| Errno::from_io_error(&io::Error::from_raw_os_error(errno.raw_os_error())));
        assert_eq!(
            answers,
            [
                Errno::NetworkDown,
                Errno::NoBufferSpace,
                Errno::HostDown,
                Errno::DestinationAddressRequired,
                Errno::ProtocolNotAvailable,
                Errno::TooManyOpenFiles,
                Errno::MessageTooLong,
                Errno::AddressFamilyNotSupported,
                Errno::WouldBlock,
                Errno::InvalidInput
            ],
            "a host socket failing with ENETDOWN, ENOBUFS, EHOSTDOWN, EDESTADDRREQ, ENOPROTOOPT, \
             EMFILE, EMSGSIZE, EAFNOSUPPORT, EAGAIN, or EINVAL must answer that same name on \
             every host, read from its errno where std names no kind"
        );
    }

    // @behavior NW-074
    #[cfg(unix)]
    #[test]
    fn a_host_out_of_open_files_answers_enfile() {
        let errno = rustix::io::Errno::NFILE.raw_os_error();
        assert_eq!(
            Errno::from_io_error(&io::Error::from_raw_os_error(errno)),
            Errno::TooManyOpenFilesInSystem,
            "a host socket failing with ENFILE must answer ENFILE, which Windows has no code for"
        );
    }

    // @behavior NW-074
    #[cfg(target_os = "linux")]
    #[test]
    fn a_host_off_the_network_answers_enonet() {
        let errno = rustix::io::Errno::NONET.raw_os_error();
        assert_eq!(
            Errno::from_io_error(&io::Error::from_raw_os_error(errno)),
            Errno::MachineNotOnNetwork,
            "a host socket failing with ENONET must answer ENONET, an errno only Linux gives"
        );
    }
}
