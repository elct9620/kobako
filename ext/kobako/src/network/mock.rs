//! `Kobako::Network::Mock`, standing for the runtime's `Mock`: the table a
//! Host App's test writes in Ruby, answered in Rust. Nothing in it calls
//! back into Ruby, so its lookups and dials answer on any thread.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Arc;

use magnus::scan_args::{get_kwargs, scan_args};
use magnus::{
    Error as MagnusError, ExceptionClass, RArray, RClass, RHash, RModule, Ruby, Value, function,
    method, prelude::*,
};

use kobako_runtime::egress::Protocol;
use kobako_runtime::net::{IpProtocol, Mock};

use crate::egress::PROTOCOL_NAMES;
use crate::errors::errno_of;
use crate::{symbol_name_of, value_by_name};

#[magnus::wrap(class = "Kobako::Network::Mock", free_immediately, size)]
pub(crate) struct MockNet(Arc<Mock>);

impl MockNet {
    /// The Mock a Sandbox built with it dials and resolves through, standing
    /// as both its network stack and its resolver.
    pub(crate) fn mock(&self) -> &Arc<Mock> {
        &self.0
    }
}

pub(super) fn register(network: RModule) -> Result<(), MagnusError> {
    let ruby = Ruby::get().expect("Ruby thread");
    let mock = crate::define_wrapped::<MockNet>(&ruby, network, "Mock")?;
    mock.define_singleton_method("new", function!(mock_new, -1))?;
    mock.define_method("resolve", method!(resolve, -1))?;
    mock.define_method("route", method!(route, -1))?;
    mock.define_method("refuse", method!(refuse, -1))?;
    mock.define_method("hold", method!(hold, 1))?;
    mock.define_method("pair", method!(pair, 2))?;
    mock.define_method("lookups", method!(lookups, 0))?;
    mock.define_method("dialed_addresses", method!(dialed_addresses, 0))?;
    Ok(())
}

/// `Mock.new(interface_addrs: [], trusted_ca: nil)`: the host's own
/// addresses, or `nil` for a host that cannot say them, and the PEM of the
/// CAs HTTPS trusts in place of the OS's store.
fn mock_new(args: &[Value]) -> Result<MockNet, MagnusError> {
    let args = scan_args::<(), (), (), (), RHash, ()>(args)?;
    let kwargs = get_kwargs::<_, (), (Option<Option<RArray>>, Option<Option<String>>), ()>(
        args.keywords,
        &[],
        &["interface_addrs", "trusted_ca"],
    )?;
    let (interface_addrs, trusted_ca) = kwargs.optional;
    let mut mock = match interface_addrs {
        None => Mock::default(),
        Some(addresses) => Mock::default().with_interface_addrs(addresses.map(to_ips).transpose()?),
    };
    if let Some(pem) = trusted_ca.flatten() {
        mock = mock.with_trusted_ca(pem.as_bytes()).map_err(|err| {
            let ruby = Ruby::get().expect("Ruby thread");
            MagnusError::new(ruby.exception_arg_error(), err.to_string())
        })?;
    }
    Ok(MockNet(Arc::new(mock)))
}

/// `resolve(name, to: address)`, or `to: [address, ...]`.
fn resolve(rb_self: &MockNet, args: &[Value]) -> Result<(), MagnusError> {
    let args = scan_args::<(String,), (), (), (), RHash, ()>(args)?;
    let (name,) = args.required;
    let kwargs = get_kwargs::<_, (Value,), (), ()>(args.keywords, &["to"], &[])?;
    let to = kwargs.required.0;
    let addresses = match RArray::from_value(to) {
        Some(addresses) => to_ips(addresses)?,
        None => vec![to_ip(&String::try_convert(to)?)?],
    };
    rb_self
        .0
        .resolve_to_addrs(&name, addresses)
        .map_err(|_| to_name_error(&name))
}

/// `route(address, port, to: [address, port], protocol: :tcp)`.
fn route(rb_self: &MockNet, args: &[Value]) -> Result<(), MagnusError> {
    let args = scan_args::<(String, u16), (), (), (), RHash, ()>(args)?;
    let (address, port) = args.required;
    let kwargs = get_kwargs::<_, ((String, u16),), (Option<Value>,), ()>(
        args.keywords,
        &["to"],
        &["protocol"],
    )?;
    let (to_address, to_port) = kwargs.required.0;
    rb_self.0.route(
        to_protocol(kwargs.optional.0)?,
        SocketAddr::new(to_ip(&address)?, port),
        SocketAddr::new(to_ip(&to_address)?, to_port),
    );
    Ok(())
}

/// `refuse(address, port, errno, protocol: :tcp)`, the errno an `Errno`
/// class read by its POSIX name, since the number behind one differs between
/// hosts.
fn refuse(rb_self: &MockNet, args: &[Value]) -> Result<(), MagnusError> {
    let args = scan_args::<(String, u16, RClass), (), (), (), RHash, ()>(args)?;
    let (address, port, errno) = args.required;
    let kwargs = get_kwargs::<_, (), (Option<Value>,), ()>(args.keywords, &[], &["protocol"])?;
    let err = errno_of(errno)?.ok_or_else(|| {
        let ruby = Ruby::get().expect("Ruby thread");
        MagnusError::new(
            ruby.exception_arg_error(),
            format!("kobako answers no errno {}", errno.inspect()),
        )
    })?;
    rb_self.0.refuse(
        to_protocol(kwargs.optional.0)?,
        SocketAddr::new(to_ip(&address)?, port),
        err,
    );
    Ok(())
}

/// The protocol a route or a refusal keys on, `:tcp` unless written, by the
/// name an endpoint's protocol has; HTTP is no protocol a dial keys on.
fn to_protocol(protocol: Option<Value>) -> Result<IpProtocol, MagnusError> {
    let Some(protocol) = protocol else {
        return Ok(IpProtocol::Tcp);
    };
    symbol_name_of(protocol)?
        .and_then(|name| value_by_name(&PROTOCOL_NAMES, &name))
        .and_then(|protocol| match protocol {
            Protocol::Tcp => Some(IpProtocol::Tcp),
            Protocol::Udp => Some(IpProtocol::Udp),
            _ => None,
        })
        .ok_or_else(|| {
            let ruby = Ruby::get().expect("Ruby thread");
            MagnusError::new(ruby.exception_arg_error(), "protocol must be :tcp or :udp")
        })
}

/// `hold(name) { ... }`: the name answers no lookup until the block
/// returns or raises.
#[expect(
    clippy::needless_pass_by_value,
    reason = "magnus converts a Ruby argument to an owned value, having no borrowed str to give"
)]
fn hold(ruby: &Ruby, rb_self: &MockNet, name: String) -> Result<Value, MagnusError> {
    if !ruby.block_given() {
        return Err(MagnusError::new(
            ruby.exception_arg_error(),
            "hold needs a block, which the hold lasts for",
        ));
    }
    let _hold = rb_self.0.hold(&name).map_err(|_| to_name_error(&name))?;
    ruby.yield_values(())
}

/// `pair(address, port)`: the Host App's end of a pair as a TCPSocket, whose
/// other end the next TCP dial to the address takes.
#[expect(
    clippy::needless_pass_by_value,
    reason = "magnus converts a Ruby argument to an owned value, having no borrowed str to give"
)]
fn pair(ruby: &Ruby, rb_self: &MockNet, address: String, port: u16) -> Result<Value, MagnusError> {
    let host = rb_self
        .0
        .pair(SocketAddr::new(to_ip(&address)?, port))
        .map_err(|err| to_system_call_error(ruby, &err))?;
    ruby.require("socket")?;
    let tcp_socket: RClass = ruby.class_object().const_get("TCPSocket")?;
    tcp_socket.funcall("for_fd", (ruby_fd(host)?,))
}

/// The descriptor Ruby's IO takes for `stream`, which it owns from now on.
#[cfg(unix)]
fn ruby_fd(stream: TcpStream) -> Result<i32, MagnusError> {
    use std::os::fd::IntoRawFd;
    Ok(stream.into_raw_fd())
}

/// The descriptor Ruby's IO takes for `stream`, which it owns from now on:
/// Windows Ruby numbers a socket's handle as a C runtime descriptor.
#[cfg(windows)]
fn ruby_fd(stream: TcpStream) -> Result<i32, MagnusError> {
    use std::os::windows::io::{FromRawSocket, IntoRawSocket};
    let socket = stream.into_raw_socket();
    // SAFETY: `socket` is an open socket this function owns, handed to
    // Ruby whole, or taken back to close when Ruby refuses it.
    let fd = unsafe { rb_sys::rb_w32_wrap_io_handle(socket as _, 0) };
    if fd < 0 {
        drop(unsafe { TcpStream::from_raw_socket(socket) });
        let ruby = Ruby::get().expect("Ruby thread");
        return Err(MagnusError::new(
            ruby.exception_io_error(),
            "Ruby took no descriptor for the pair's socket",
        ));
    }
    Ok(fd)
}

/// The host's failure as Ruby's `SystemCallError` for its errno, or
/// `Errno::ECONNABORTED` for a pair a stranger reached, as Ruby names a
/// connection the host abandoned.
fn to_system_call_error(ruby: &Ruby, err: &io::Error) -> MagnusError {
    let exception = match err.raw_os_error() {
        Some(code) => ruby
            .exception_system_call_error()
            .new_instance((err.to_string(), code)),
        None => ruby
            .class_object()
            .const_get::<_, RModule>("Errno")
            .and_then(|errno| errno.const_get::<_, ExceptionClass>("ECONNABORTED"))
            .and_then(|class| class.new_instance((err.to_string(),))),
    };
    exception.map_or_else(|raised| raised, MagnusError::from)
}

/// The `ArgumentError` for `name`, which no guest's lookup asks.
fn to_name_error(name: &str) -> MagnusError {
    let ruby = Ruby::get().expect("Ruby thread");
    MagnusError::new(
        ruby.exception_arg_error(),
        format!("not a name a lookup asks: {name:?}"),
    )
}

/// Each name the guest's lookups asked, in order.
fn lookups(rb_self: &MockNet) -> Vec<String> {
    rb_self.0.lookups()
}

/// Each address dialed, in order, as `[address, port]`.
fn dialed_addresses(rb_self: &MockNet) -> Vec<(String, u16)> {
    rb_self
        .0
        .dialed_addresses()
        .into_iter()
        .map(|addr| (addr.ip().to_string(), addr.port()))
        .collect()
}

fn to_ips(addresses: RArray) -> Result<Vec<IpAddr>, MagnusError> {
    addresses
        .into_iter()
        .map(|address| to_ip(&String::try_convert(address)?))
        .collect()
}

/// An address the Host App wrote, or an `ArgumentError` naming it.
fn to_ip(address: &str) -> Result<IpAddr, MagnusError> {
    address.parse().map_err(|_| {
        let ruby = Ruby::get().expect("Ruby thread");
        MagnusError::new(
            ruby.exception_arg_error(),
            format!("not an IP address: {address:?}"),
        )
    })
}
