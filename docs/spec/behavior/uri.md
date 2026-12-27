# Guest URI

What the guest's `URI` module parses, resolves, and encodes, as CRuby's uri library does.

### Purpose

A script that calls an API builds its addresses and its query strings. CRuby's scripts reach for `URI` to do both. The guest gives it every guest the IO capability reaches, next to `Net::HTTP`.

`URI` is compute the guest does on its own. It adds no wire type, no host code, and no Grant.

### CRuby fidelity

The surface is CRuby's uri library, kept to the schemes a guest client speaks. Within it, behavior is CRuby's unless a scenario states otherwise. Parsing follows RFC 3986, as CRuby's default parser does.

```
URI module      parse, split, join, for, register_scheme, scheme_list, Kernel#URI
codecs          encode_www_form, decode_www_form, the _component pairs
classes         Generic, HTTP, HTTPS, WS, WSS, File
parser          RFC3986_PARSER, DEFAULT_PARSER
errors          Error, InvalidURIError, InvalidComponentError, BadURIError
```

The rest stays out, as no guest client speaks it or the guest cannot carry it:

```
FTP, MailTo, LDAP, LDAPS             no guest client speaks the scheme
regexp, extract, RFC2396_PARSER      the guest has no Regexp
find_proxy                           a request reaches only its own endpoint
```

A guest string carries no encoding. So a non-ASCII character shows as its bytes in a message, and `decode_uri_component(nil)` raises `TypeError` where CRuby's raises `NoMethodError`.

## Includes

- `test/e2e/uri/*.rb`

## `UR-001` A script parses a URI into CRuby's components

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script parses absolute, network-path, and relative references of each registered scheme |
| Then | each answers CRuby's class, components, default port, and string |

## `UR-002` A script's text that is not a URI raises InvalidURIError

| Attribute | Value |
| --- | --- |
| refines | `UR-001` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script parses a space, a bad port, a bad scheme, two fragments, a non-ASCII byte, and an Integer |
| Then | each raises `URI::InvalidURIError`, as CRuby's does |

## `UR-003` A script resolves a reference against a base URI, as CRuby's

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script merges RFC 3986's reference examples onto its base, then joins several and merges two relatives |
| Then | each answers CRuby's resolved URI. Two relatives raise `URI::BadURIError` |

## `UR-004` A script routes one URI to another, as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `UR-003` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script calls `route_from`, `route_to`, and `-` between URIs differing in path, query, host, and scheme |
| Then | each answers CRuby's relative reference |

## `UR-005` A script's URI setters check what they are given, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `UR-001` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script sets each component, some invalid, and calls a protected setter |
| Then | a valid one rewrites the URI, an invalid one raises CRuby's error, and the protected one raises `NoMethodError` |

## `UR-006` A script compares and normalizes URIs, as CRuby's

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script normalizes, compares, hashes, inspects, selects components, and decodes userinfo |
| Then | each answers CRuby's value |

## `UR-007` A script builds a URI from its components, as CRuby's

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script builds `Generic` and `HTTP` URIs from an Array and a Hash, escaping through `build2` |
| Then | each answers CRuby's URI. An unescaped path or a non-component argument raises CRuby's error |

## `UR-008` A script's HTTP and WS URIs name a request, as CRuby's

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script reads `request_uri`, `authority`, `origin`, and the port of each secure scheme |
| Then | each answers CRuby's value |

## `UR-009` A script's File URI drops localhost and refuses userinfo, as CRuby's

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script parses a `localhost` file URI, builds one, sets its userinfo, then its port |
| Then | the host is empty, userinfo raises `URI::InvalidURIError`, and the port stays `nil` |

## `UR-010` A script registers a scheme of its own, as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `UR-001` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary, and a script's `URI::Generic` subclass |
| When | the script registers it, parses its scheme, lists the schemes, and calls `URI.for` with a default |
| Then | its scheme parses to its class, an unknown one to the default. A scheme holding `.`, `+`, or `-` registers and parses too, as CRuby escapes those into a constant name. One outside ASCII raises `ArgumentError` on registering. Registering, or `URI.for`, of a name no constant takes even so raises `NameError` |

## `UR-011` A script encodes and decodes a form, as CRuby's

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script encodes pairs with `nil` and Array values, then decodes with a separator, `isindex`, and non-ASCII text |
| Then | each answers CRuby's form. Non-ASCII input raises `ArgumentError` |

## `UR-012` A script escapes a URI component, as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `UR-011` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script encodes and decodes the same text as a form component and as a URI component |
| Then | a space is `+` in one and `%20` in the other, as CRuby's. A bad escape raises `ArgumentError` |

## `UR-013` A script's `URI()` takes a URI or a String, as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `UR-001` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script passes `URI()` a URI, a String, and an Integer, then splits through the default parser |
| Then | a URI answers itself, a String its parse, and an Integer raises `ArgumentError` |

## `UR-014` A script's URI leaves out the schemes no guest client speaks

| Attribute | Value |
| --- | --- |
| refines | `UR-001` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script looks for `FTP`, `MailTo`, `LDAP`, the RFC 2396 parser, and `regexp`, then parses a `mailto` URI |
| Then | none is defined, and the `mailto` URI parses as `URI::Generic` |

## `UR-015` A script's reference with nobody before its host keeps no empty host

| Attribute | Value |
| --- | --- |
| refines | `UR-001` |
| relates | `UR-003` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the default Guest Binary |
| When | the script parses `///x`, joins it to a base, and parses a host after a bare `@` |
| Then | the first is the path `/x` on the base's host, and the last names no user, as CRuby's |
