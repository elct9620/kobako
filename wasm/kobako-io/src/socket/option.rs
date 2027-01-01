//! `BasicSocket#setsockopt`, `#getsockopt`, and `Socket::Option`, as CRuby's
//! `ext/socket` reads a level, a name, and a value. An option the guest
//! names reaches wasi-libc's; one it does not answers `Errno::ENOPROTOOPT`,
//! as Linux answers an option it does not know.

use std::os::fd::RawFd;

use beni::prelude::*;
use beni::{
    Error, IntoValue, Mrb, Qfalse, Qtrue, RClass, RTypedData, TryConvert, TypedData, Value,
};

use super::basic::open_socket_of;
use super::{AF_INET, AF_INET6, Constants, Family, family_of, name_of, socket_error, sys};
use crate::convert::string_bytes_of;
use crate::errno;

// Linux's numbers for the levels and options the guest names.
const IPPROTO_IP: i32 = 0;
const IP_TTL: i32 = 2;
const SOL_SOCKET: i32 = 1;
const SO_SNDBUF: i32 = 7;
const SO_RCVBUF: i32 = 8;
const SO_KEEPALIVE: i32 = 9;
const IPPROTO_TCP: i32 = super::addrinfo::IPPROTO_TCP;
const TCP_NODELAY: i32 = 1;
const TCP_KEEPIDLE: i32 = 4;
const TCP_KEEPINTVL: i32 = 5;
const TCP_KEEPCNT: i32 = 6;

/// Linux's ceilings on the keepalive options, `MAX_TCP_KEEPIDLE`,
/// `MAX_TCP_KEEPINTVL`, and `MAX_TCP_KEEPCNT`, past which it answers EINVAL.
const MAX_TCP_KEEPIDLE: i32 = 32767;
const MAX_TCP_KEEPINTVL: i32 = 32767;
const MAX_TCP_KEEPCNT: i32 = 127;

/// One protocol level and the options CRuby names at it, each also spelled
/// with the level's option prefix before it.
struct Level {
    number: i32,
    name: &'static str,
    /// The prefix CRuby also accepts before the level's name.
    prefix: &'static str,
    /// The prefix each of the level's options also takes.
    option_prefix: &'static str,
    /// The words CRuby's `SocketError` names the level by.
    kind: &'static str,
    options: &'static [(&'static str, i32)],
}

/// The levels and options the guest names, at Linux's numbers.
const LEVELS: [Level; 3] = [
    Level {
        number: IPPROTO_IP,
        name: "IP",
        prefix: "IPPROTO_",
        option_prefix: "IP_",
        kind: "IP",
        options: &[("TTL", IP_TTL)],
    },
    Level {
        number: SOL_SOCKET,
        name: "SOCKET",
        prefix: "SOL_",
        option_prefix: "SO_",
        kind: "socket",
        options: &[
            ("SNDBUF", SO_SNDBUF),
            ("RCVBUF", SO_RCVBUF),
            ("KEEPALIVE", SO_KEEPALIVE),
        ],
    },
    Level {
        number: IPPROTO_TCP,
        name: "TCP",
        prefix: "IPPROTO_",
        option_prefix: "TCP_",
        kind: "TCP",
        options: &[
            ("NODELAY", TCP_NODELAY),
            ("KEEPIDLE", TCP_KEEPIDLE),
            ("KEEPINTVL", TCP_KEEPINTVL),
            ("KEEPCNT", TCP_KEEPCNT),
        ],
    },
];

/// The options whose `inspect` reads the value as an Integer, as CRuby's
/// `sockopt_inspect` knows each to hold one.
const INTEGER_OPTIONS: [(i32, i32); 4] = [
    (SOL_SOCKET, SO_KEEPALIVE),
    (SOL_SOCKET, SO_RCVBUF),
    (SOL_SOCKET, SO_SNDBUF),
    (IPPROTO_TCP, TCP_NODELAY),
];

/// One socket option: the family, level, and name it is for, and its value
/// as the bytes `setsockopt(2)` takes, kept in the payload so a script's
/// instance variables cannot rewrite it.
#[derive(Clone)]
#[beni::wrap(class = "Socket::Option", name = "Kobako::Socket::Option")]
struct SockOption {
    family: i32,
    level: i32,
    optname: i32,
    data: Vec<u8>,
}

impl SockOption {
    fn of<'a>(mrb: &Mrb, value: Value) -> Result<&'a SockOption, Error> {
        <&SockOption>::try_convert(value, mrb)
    }

    /// The value as a C `int`, as `Socket::Option#int` reads it.
    fn int(&self, mrb: &Mrb) -> Result<i32, Error> {
        let bytes: [u8; 4] = self
            .data
            .as_slice()
            .try_into()
            .map_err(|_| size_error(mrb, self.data.len()))?;
        Ok(i32::from_le_bytes(bytes))
    }
}

/// The `TypeError` CRuby raises for a value that is not one `int`.
fn size_error(mrb: &Mrb, len: usize) -> Error {
    errno::to_error(
        mrb,
        mrb.exception_type_error(),
        &format!("size differ.  expected as sizeof(int)=4 but {len}"),
    )
}

/// Define the level and option constants on `Socket`, `Socket::Option`, and
/// the two `BasicSocket` methods.
pub(super) fn init(mrb: &Mrb, constants: &Constants, basic: RClass) -> Result<(), Error> {
    for level in &LEVELS {
        constants.set(
            mrb,
            &format!("{}{}", level.prefix, level.name),
            level.number,
        )?;
        for (name, number) in level.options {
            constants.set(mrb, &format!("{}{name}", level.option_prefix), *number)?;
        }
    }
    let socket = mrb.class_get(c"Socket")?;
    let option = socket.define_class(mrb, c"Option", mrb.class_object())?;
    SockOption::register_classes(mrb)?;
    option.define_singleton_method(mrb, c"new", beni::method!(option_s_new, 4))?;
    option.define_singleton_method(mrb, c"int", beni::method!(option_s_int, 4))?;
    option.define_singleton_method(mrb, c"bool", beni::method!(option_s_bool, 4))?;
    option.define_method(
        mrb,
        c"initialize_copy",
        beni::method!(option_initialize_copy, 1),
    )?;
    option.define_method(mrb, c"family", beni::method!(option_family, 0))?;
    option.define_method(mrb, c"level", beni::method!(option_level, 0))?;
    option.define_method(mrb, c"optname", beni::method!(option_optname, 0))?;
    option.define_method(mrb, c"data", beni::method!(option_data, 0))?;
    option.define_method(mrb, c"to_s", beni::method!(option_data, 0))?;
    option.define_method(mrb, c"int", beni::method!(option_int, 0))?;
    option.define_method(mrb, c"bool", beni::method!(option_bool, 0))?;
    option.define_method(mrb, c"inspect", beni::method!(option_inspect, 0))?;
    basic.define_method(mrb, c"setsockopt", beni::method!(socket_setsockopt, -1))?;
    basic.define_method(mrb, c"getsockopt", beni::method!(socket_getsockopt, 2))?;
    Ok(())
}

/// The level `value` names, as CRuby's `rsock_level_arg` reads a Symbol, a
/// String, or an Integer.
fn level_of(mrb: &Mrb, value: Value) -> Result<i32, Error> {
    let Some(name) = name_of(mrb, value)? else {
        return crate::convert::num2int(mrb, value);
    };
    LEVELS
        .iter()
        .find(|level| name == level.name || name.strip_prefix(level.prefix) == Some(level.name))
        .map(|level| level.number)
        .ok_or_else(|| socket_error(mrb, &format!("unknown protocol level: {name}")))
}

/// The option `value` names at `level`, as CRuby's `rsock_optname_arg` reads
/// a name only at a level it knows.
fn optname_of(mrb: &Mrb, level: i32, value: Value) -> Result<i32, Error> {
    let entry = LEVELS.iter().find(|entry| entry.number == level);
    let (Some(level), Some(name)) = (entry, name_of(mrb, value)?) else {
        return crate::convert::num2int(mrb, value);
    };
    let bare = name.strip_prefix(level.option_prefix).unwrap_or(&name);
    level
        .options
        .iter()
        .find(|(option, _)| *option == bare)
        .map(|(_, number)| *number)
        .ok_or_else(|| {
            socket_error(
                mrb,
                &format!("unknown {} level option name: {name}", level.kind),
            )
        })
}

/// The number of the family `value` names. The guest numbers only IPv4 and
/// IPv6, so another family CRuby knows raises `NotImplementedError`.
fn family_number_of(mrb: &Mrb, value: Value) -> Result<i32, Error> {
    let family = family_of(mrb, value)?;
    match (family.ip_number(), family) {
        (Some(number), _) | (None, Family::Number(number)) => Ok(number),
        (None, Family::Named(name)) => Err(errno::not_implemented(
            mrb,
            &format!(
                "address family {name} is unimplemented: the guest numbers only INET and INET6"
            ),
        )),
    }
}

/// The bytes a value stands for, as CRuby's `setsockopt` reads `true`,
/// `false`, and an Integer as an `int`, and anything else as a String.
fn data_of(mrb: &Mrb, value: Value) -> Result<Vec<u8>, Error> {
    if Qtrue::from_value(value).is_some() || Qfalse::from_value(value).is_some() {
        return Ok(i32::from(value.to_bool()).to_le_bytes().to_vec());
    }
    if beni::Integer::from_value(value).is_some() {
        return Ok(i32::try_convert(value, mrb)?.to_le_bytes().to_vec());
    }
    string_bytes_of(mrb, value)
}

/// The `int` a value of `bytes` carries for `setsockopt(2)` at `level` on
/// a socket of `protocol`, which reads the first four bytes. Linux judges
/// the level before the length: one the socket does not take raises
/// `ENOPROTOOPT`, as `ip_setsockopt` refuses a level that is not `SOL_IP`.
/// An IP option shorter than four bytes reads its first byte, as
/// `do_ip_setsockopt` takes an `unsigned char`; any other short value raises
/// `EINVAL`.
fn int_of(mrb: &Mrb, (level, protocol): (i32, i32), bytes: &[u8]) -> Result<i32, Error> {
    let is_supported = [SOL_SOCKET, IPPROTO_IP, protocol].contains(&level);
    match (bytes.get(..4), bytes.first()) {
        (Some(first), _) => Ok(i32::from_le_bytes(first.try_into().expect("four bytes"))),
        _ if !is_supported => Err(errno::error_by_name(mrb, c"ENOPROTOOPT", "setsockopt(2)")),
        (None, Some(byte)) if level == IPPROTO_IP => Ok(i32::from(*byte)),
        _ => Err(errno::error_by_name(mrb, c"EINVAL", "setsockopt(2)")),
    }
}

/// `setsockopt(level, optname, optval)`, or `setsockopt(option)`, answering
/// 0 as CRuby's does; a closed socket raises `IOError` first, as CRuby's
/// takes the open IO before reading its arguments.
fn socket_setsockopt(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let socket = open_socket_of(mrb, self_)?;
    let (level, optname, data) = if let [option] = args {
        let option = SockOption::of(mrb, *option)?;
        (option.level, option.optname, option.data.clone())
    } else {
        mrb.check_arity(args.len(), 3..=3)?;
        let level = level_of(mrb, args[0])?;
        let optname = optname_of(mrb, level, args[1])?;
        (level, optname, data_of(mrb, args[2])?)
    };
    let protocol = socket.kind().1;
    let int = int_of(mrb, (level, protocol), &data)?;
    set_option(socket.fd(mrb)?, protocol, (level, optname), int)
        .map(|()| 0.into_value(mrb))
        .map_err(|err| err.into_error(mrb, level, Call::Set))
}

/// Why a socket answered no option: the `errno` wasi-libc set, a value
/// Linux refuses, an option the socket's protocol does not take, or a level
/// it does not take.
enum SockOptionError {
    Os(std::io::Error),
    Invalid,
    Unknown,
    Unsupported,
}

impl SockOptionError {
    /// The `Errno` Linux answers for `call`: a set raises ENOPROTOOPT for any
    /// option it does not take, as `ip_setsockopt` refuses a level it does
    /// not know; a read raises ENOPROTOOPT for an unknown option at a level
    /// it knows, and ENOTSUP for a level it does not.
    fn into_error(self, mrb: &Mrb, level: i32, call: Call) -> Error {
        let known = LEVELS.iter().any(|entry| entry.number == level);
        let name = call.name();
        match (self, call) {
            (Self::Os(err), _) => errno::from_io(mrb, &err, name),
            (Self::Invalid, _) => errno::error_by_name(mrb, c"EINVAL", name),
            (_, Call::Set) => errno::error_by_name(mrb, c"ENOPROTOOPT", name),
            (Self::Unknown, Call::Get) if known => errno::error_by_name(mrb, c"ENOPROTOOPT", name),
            (Self::Unknown | Self::Unsupported, Call::Get) => {
                errno::error_by_name(mrb, c"ENOTSUP", name)
            }
        }
    }
}

/// Which option call an error answers.
#[derive(Clone, Copy)]
enum Call {
    Get,
    Set,
}

impl Call {
    fn name(self) -> &'static str {
        match self {
            Self::Get => "getsockopt(2)",
            Self::Set => "setsockopt(2)",
        }
    }
}

/// A buffer size as Linux reads one, unsigned, and as WASI takes it, never
/// zero: Linux keeps its least for zero, which one byte also asks for. A size
/// past an `int` asks for the most, as the host bounds every size.
fn to_buffer_size(int: i32) -> i32 {
    i32::try_from(int.cast_unsigned().max(1)).unwrap_or(i32::MAX)
}

/// A hop limit as `do_ip_setsockopt` takes `IP_TTL`: -1 for Linux's default,
/// or 1 to 255.
fn to_hop_limit(int: i32) -> Result<i32, SockOptionError> {
    match int {
        -1 => Ok(64),
        1..=255 => Ok(int),
        _ => Err(SockOptionError::Invalid),
    }
}

/// `int` within 1 to `max`, as Linux takes a TCP keepalive time or count.
fn within(int: i32, max: i32) -> Result<i32, SockOptionError> {
    match int {
        1.. if int <= max => Ok(int),
        _ => Err(SockOptionError::Invalid),
    }
}

/// A buffer size as Linux reads it back, twice what WASI answers.
fn to_read_back_size(size: i32) -> i32 {
    size.saturating_mul(2)
}

/// Whether a socket of `protocol` takes the option `(level, optname)`: the
/// socket- and IP-level options every inet socket takes, as Linux's
/// `sk_setsockopt` and `ip_setsockopt` answer them beneath each protocol,
/// and TCP's own on a TCP socket.
fn takes(protocol: i32, option: (i32, i32)) -> bool {
    match option {
        (SOL_SOCKET, SO_RCVBUF | SO_SNDBUF) | (IPPROTO_IP, IP_TTL) => true,
        (SOL_SOCKET, SO_KEEPALIVE)
        | (IPPROTO_TCP, TCP_NODELAY | TCP_KEEPIDLE | TCP_KEEPINTVL | TCP_KEEPCNT) => {
            protocol == IPPROTO_TCP
        }
        _ => false,
    }
}

/// Set the option `(level, optname)` of the socket `fd` numbers to `int`, as
/// Linux's `setsockopt(2)` reads it, through wasi-libc's. An option the
/// socket's protocol does not take raises ENOPROTOOPT, as `udp_setsockopt`
/// hands a TCP one to `ip_setsockopt`.
fn set_option(
    fd: RawFd,
    protocol: i32,
    option: (i32, i32),
    int: i32,
) -> Result<(), SockOptionError> {
    if !takes(protocol, option) {
        return Err(SockOptionError::Unknown);
    }
    let int = match option {
        (SOL_SOCKET, SO_RCVBUF | SO_SNDBUF) => to_buffer_size(int),
        (IPPROTO_IP, IP_TTL) => to_hop_limit(int)?,
        (IPPROTO_TCP, TCP_KEEPIDLE) => within(int, MAX_TCP_KEEPIDLE)?,
        (IPPROTO_TCP, TCP_KEEPINTVL) => within(int, MAX_TCP_KEEPINTVL)?,
        (IPPROTO_TCP, TCP_KEEPCNT) => within(int, MAX_TCP_KEEPCNT)?,
        _ => int,
    };
    sys::set_option(fd, option, int).map_err(SockOptionError::Os)
}

/// What the option `(level, optname)` of the socket `fd` numbers reads, as
/// Linux's `getsockopt(2)` answers it, through wasi-libc's. A TCP option on a
/// UDP socket raises ENOTSUP, as Linux answers `getsockopt` at a level UDP
/// does not take.
fn option_of(fd: RawFd, protocol: i32, option: (i32, i32)) -> Result<i32, SockOptionError> {
    match option {
        _ if takes(protocol, option) => {}
        (IPPROTO_TCP, _) if protocol != IPPROTO_TCP => return Err(SockOptionError::Unsupported),
        _ => return Err(SockOptionError::Unknown),
    }
    let value = sys::option(fd, option).map_err(SockOptionError::Os)?;
    Ok(match option {
        // WASI reads back the size asked for; Linux reads the doubled one.
        (SOL_SOCKET, SO_RCVBUF | SO_SNDBUF) => to_read_back_size(value),
        _ => value,
    })
}

/// `getsockopt(level, optname)`, answering a `Socket::Option` holding the
/// socket's own setting.
fn socket_getsockopt(
    mrb: &Mrb,
    self_: Value,
    level: Value,
    optname: Value,
) -> Result<Value, Error> {
    let socket = open_socket_of(mrb, self_)?;
    let level = level_of(mrb, level)?;
    let optname = optname_of(mrb, level, optname)?;
    let read = option_of(socket.fd(mrb)?, socket.kind().1, (level, optname));
    let value = read.map_err(|err| err.into_error(mrb, level, Call::Get))?;
    let option = SockOption {
        family: AF_INET,
        level,
        optname,
        data: value.to_le_bytes().to_vec(),
    };
    Ok(mrb.wrap(option).as_value())
}

fn option(
    mrb: &Mrb,
    class: RClass,
    (family, level, optname): (Value, Value, Value),
    data: Vec<u8>,
) -> Result<Value, Error> {
    let level_number = level_of(mrb, level)?;
    let option = SockOption {
        family: family_number_of(mrb, family)?,
        level: level_number,
        optname: optname_of(mrb, level_number, optname)?,
        data,
    };
    Ok(mrb.wrap_as(option, class).as_value())
}

fn option_s_new(
    mrb: &Mrb,
    class: RClass,
    family: Value,
    level: Value,
    optname: Value,
    data: Value,
) -> Result<Value, Error> {
    let data = string_bytes_of(mrb, data)?;
    option(mrb, class, (family, level, optname), data)
}

fn option_s_int(
    mrb: &Mrb,
    class: RClass,
    family: Value,
    level: Value,
    optname: Value,
    int: Value,
) -> Result<Value, Error> {
    let data = crate::convert::num2int(mrb, int)?.to_le_bytes().to_vec();
    option(mrb, class, (family, level, optname), data)
}

fn option_s_bool(
    mrb: &Mrb,
    class: RClass,
    family: Value,
    level: Value,
    optname: Value,
    bool: Value,
) -> Result<Value, Error> {
    let data = i32::from(bool.to_bool()).to_le_bytes().to_vec();
    option(mrb, class, (family, level, optname), data)
}

/// `dup` and `clone` copy the payload, which nothing changes afterward.
fn option_initialize_copy(mrb: &Mrb, self_: RTypedData, orig: Value) -> Result<Value, Error> {
    // A receiver already holding an option keeps it, as an option never changes.
    let _ = self_.init(mrb, SockOption::of(mrb, orig)?.clone());
    Ok(self_.as_value())
}

fn option_family(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(SockOption::of(mrb, self_)?.family.into_value(mrb))
}

fn option_level(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(SockOption::of(mrb, self_)?.level.into_value(mrb))
}

fn option_optname(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(SockOption::of(mrb, self_)?.optname.into_value(mrb))
}

fn option_data(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(mrb.str_new(&SockOption::of(mrb, self_)?.data)?.as_value())
}

fn option_int(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(SockOption::of(mrb, self_)?.int(mrb)?.into_value(mrb))
}

/// The value as a boolean, read from one byte or one `int`, as
/// `Socket::Option#bool` reads either.
fn option_bool(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let option = SockOption::of(mrb, self_)?;
    let on = match option.data.as_slice() {
        [byte] => *byte != 0,
        _ => option.int(mrb)? != 0,
    };
    Ok(on.into_value(mrb))
}

/// `#<Socket::Option: INET SOCKET KEEPALIVE 1>`, naming what CRuby's
/// `sockopt_inspect` names and showing the bytes of a value it does not read.
fn option_inspect(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let option = SockOption::of(mrb, self_)?;
    let family = match option.family {
        AF_INET => "INET".to_string(),
        AF_INET6 => "INET6".to_string(),
        other => format!("family:{other}"),
    };
    let level = LEVELS.iter().find(|level| level.number == option.level);
    let names = match level {
        Some(level) => {
            let optname = level
                .options
                .iter()
                .find(|(_, number)| *number == option.optname)
                .map_or(format!("optname:{}", option.optname), |(name, _)| {
                    (*name).to_string()
                });
            format!("{} {optname}", level.name)
        }
        None => format!("level:{} optname:{}", option.level, option.optname),
    };
    let value = match (
        INTEGER_OPTIONS.contains(&(option.level, option.optname)),
        option.int(mrb),
    ) {
        (true, Ok(int)) => int.to_string(),
        _ => mrb.str_new(&option.data)?.as_value().inspect(mrb),
    };
    Ok(mrb
        .str_new(format!("#<Socket::Option: {family} {names} {value}>").as_bytes())?
        .as_value())
}
