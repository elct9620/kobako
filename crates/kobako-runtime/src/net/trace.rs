//! The network's own tracepoint, as Linux keeps `net/`'s in `trace/events/`.

use crate::egress::{DenyReason, Protocol};
use crate::trace::{Key, SpanId, Value, write_instant};

/// Record that the guest's access to `host` was refused for `reason`, as
/// `trace_landlock_deny_access_net` fires only on a denial and once for each.
/// `service` is the port and protocol it asked for, which a lookup has none
/// of. The guest reads the same error whatever the reason, so only the trace
/// tells one from another.
pub(crate) fn trace_deny_access(reason: DenyReason, host: &str, service: Option<(u16, Protocol)>) {
    trace_deny_access_under(None, reason, host, service);
}

/// Record the refusal as `trace_deny_access` does, under the span `parent`,
/// for one found once that span is detached.
pub(crate) fn trace_deny_access_under(
    parent: Option<SpanId>,
    reason: DenyReason,
    host: &str,
    service: Option<(u16, Protocol)>,
) {
    let mut payload = vec![(Key::Borrowed("host"), Value::text(host))];
    if let Some((port, protocol)) = service {
        payload.push((Key::Borrowed("port"), Value::Integer(port.into())));
        payload.push((Key::Borrowed("protocol"), Value::text(protocol.as_str())));
    }
    payload.push((Key::Borrowed("reason"), Value::text(reason.as_str())));
    write_instant("net:deny_access", parent, &payload);
}
