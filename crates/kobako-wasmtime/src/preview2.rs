//! The WASI 0.2 imports a Guest Binary links, encoded onto `kobako-runtime`.
//! `bindgen!` generates each import's glue from the vendored WIT; the Wasm
//! Driver answers one host trait per WIT interface and resource.

mod cli;
mod clocks;
mod error;
pub(crate) mod filesystem;
#[cfg(test)]
mod guest;
mod http;
pub(crate) mod io;
#[cfg(test)]
mod mount_view;
mod random;
mod sockets;
pub(crate) mod table;

#[cfg(test)]
pub(crate) use error::IntoAnswer;
pub(crate) use table::Table;

/// The most bytes one read hands the guest, one `check-write` offers a file,
/// and about the most one datagram `receive` answers, as wasmtime-wasi's
/// one read allocation limit bounds each.
const MAX_READ_SIZE_ALLOC: usize = 64 * 1024;

/// `duration` as the nanoseconds a WASI `duration` or `instant` counts,
/// refused for a time past what it holds.
pub(crate) fn try_to_nanos(
    duration: std::time::Duration,
) -> Result<u64, std::num::TryFromIntError> {
    u64::try_from(duration.as_nanos())
}

/// `duration` as `try_to_nanos` counts it, the largest one for a time past
/// what it holds, as a clock reads or a wait lasts.
pub(crate) fn to_nanos(duration: std::time::Duration) -> u64 {
    try_to_nanos(duration).unwrap_or(u64::MAX)
}

/// The trap a function the Wasm Driver does not offer answers: an HTTP
/// server's, or an `@unstable` one the linker leaves out.
fn unoffered(function: &str) -> wasmtime::Error {
    wasmtime::Error::msg(format!("the Wasm Driver does not offer {function}"))
}

pub(crate) mod bindings {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "kobako:wasm-driver/wasi-imports",
        imports: { default: trappable },
        trappable_error_type: {
            "wasi:io/streams.stream-error" => crate::preview2::error::StreamError,
            "wasi:filesystem/types.error-code" => crate::preview2::error::FsError,
            "wasi:sockets/network.error-code" => crate::preview2::error::SocketError,
            "wasi:http/types.error-code" => crate::preview2::error::HttpError,
            "wasi:http/types.header-error" => crate::preview2::error::HeaderError,
        },
        with: {
            "wasi:io/error.error": crate::preview2::io::Error,
            "wasi:io/poll.pollable": crate::preview2::io::Pollable,
            "wasi:io/streams.input-stream": crate::preview2::io::InputStream,
            "wasi:io/streams.output-stream": crate::preview2::io::OutputStream,
            "wasi:filesystem/types.descriptor": crate::preview2::io::SharedFile,
            "wasi:filesystem/types.directory-entry-stream": crate::preview2::filesystem::DirectoryEntryStream,
            "wasi:cli/terminal-input.terminal-input": crate::preview2::cli::Terminal,
            "wasi:cli/terminal-output.terminal-output": crate::preview2::cli::Terminal,
            "wasi:sockets/network.network": crate::preview2::sockets::Network,
            "wasi:sockets/tcp.tcp-socket": crate::preview2::sockets::TcpSocket,
            "wasi:sockets/ip-name-lookup.resolve-address-stream": crate::preview2::sockets::ResolveAddressStream,
            "wasi:sockets/udp.udp-socket": crate::preview2::sockets::UdpSocket,
            "wasi:sockets/udp.incoming-datagram-stream": crate::preview2::sockets::IncomingDatagramStream,
            "wasi:sockets/udp.outgoing-datagram-stream": crate::preview2::sockets::OutgoingDatagramStream,
            "wasi:http/types.fields": crate::preview2::http::Fields,
            "wasi:http/types.outgoing-request": crate::preview2::http::OutgoingRequest,
            "wasi:http/types.outgoing-body": crate::preview2::http::OutgoingBody,
            "wasi:http/types.future-incoming-response": crate::preview2::http::FutureIncomingResponse,
            "wasi:http/types.incoming-response": crate::preview2::http::IncomingResponse,
            "wasi:http/types.incoming-body": crate::preview2::http::IncomingBody,
            "wasi:http/types.future-trailers": crate::preview2::http::FutureTrailers,
            "wasi:http/types.request-options": crate::preview2::http::RequestOptions,
        },
    });
}

/// Link every WASI 0.2 function the vendored WIT holds into `linker`, with
/// the `@unstable` ones it names left out but `network-error-code`, which
/// the Wasm Driver answers.
pub(crate) fn add_to_component_linker(
    linker: &mut wasmtime::component::Linker<crate::invocation::Invocation>,
) -> wasmtime::Result<()> {
    let mut options = bindings::LinkOptions::default();
    options.network_error_code(true);
    bindings::WasiImports::add_to_linker::<_, wasmtime::component::HasSelf<_>>(
        linker,
        &options,
        |invocation| invocation.syscall_enter_from_user_mode(),
    )
}
