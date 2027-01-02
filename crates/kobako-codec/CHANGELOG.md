# Changelog

## [0.28.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.27.0...kobako-codec-v0.28.0) (2027-01-02)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.26.0...kobako-codec-v0.27.0) (2026-12-28)


### ⚠ BREAKING CHANGES

* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* every crate needs Rust 1.100 or later.
* **guest:** in kobako-transport, `CallReply`, `Outcome` and `YieldReply` gain a type parameter for their ok value, `Vec<u8>` by default. `CallReply::decode` returns a Reply whose value borrows the bytes it was given. `Outcome::encode` and `YieldReply::encode` exist only on `Outcome<OkMessage>` and `YieldReply<OkMessage>` and consume the answer. In kobako-core, `Guest::eval`, `run` and `main` return `Outcome<OkMessage>`, `yield_to_block` returns `YieldReply<OkMessage>`, and `dispatch` returns a `ReplyValue` that dereferences to the value's bytes; kobako-mruby's `MrbGuest` and `dispatch` follow. In kobako-mruby, `PayloadCodec::encode_value` takes the message to write after and returns it. kobako-codec's `Encoder` gains `From<Vec<u8>>` to write after existing bytes.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Performance Improvements

* **guest:** carry a payload through the guest without copying it ([#172](https://github.com/elct9620/kobako/issues/172)) ([788ee67](https://github.com/elct9620/kobako/commit/788ee6717579fec0fc10d896c12e24134844a44b))

## [0.26.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.25.0...kobako-codec-v0.26.0) (2026-12-17)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.25.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.24.0...kobako-codec-v0.25.0) (2026-12-11)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.24.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.23.1...kobako-codec-v0.24.0) (2026-12-08)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.23.1](https://github.com/elct9620/kobako/compare/kobako-codec-v0.23.0...kobako-codec-v0.23.1) (2026-12-07)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.23.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.22.0...kobako-codec-v0.23.0) (2026-12-06)


### ⚠ BREAKING CHANGES

* **codec:** `Value` and `payload::Arguments` leave `kobako_codec::msgpack`: use `kobako::msgpack::Value` and `kobako::msgpack::Arguments`, or decode into a type of your own. `Encode::encode` now takes `&mut Encoder` and returns `()`, and `Decode::decode` takes `&mut Decoder`; `kobako_codec::msgpack::to_vec` and `from_slice` turn a value into bytes and back. `Encoder::encode` and `Encoder::write_value` are gone: use `to_vec`, or the `Encoder::write_*` methods. `Decoder::read_value` and `read_sole_value` are gone: `Decoder::read` takes a `Visitor`, whose `visit_seq` and `visit_map` read through `SeqAccess` and `MapAccess`, and `Decoder::end` refuses any bytes after the value. `Arguments::decode_with_value_budget` is gone: build a `Decoder` with `with_value_budget`, call `Arguments::decode`, then `Decoder::end`.

### Bug Fixes

* **codec:** bound what an overlay reserves for a list or a map by a mebibyte ([72364c1](https://github.com/elct9620/kobako/commit/72364c1c89d518e738460880986d4d7bcbfd8434))


### Performance Improvements

* **mruby:** build guest values straight from payload bytes ([f9e2ff8](https://github.com/elct9620/kobako/commit/f9e2ff8145a4ff9e29e315c17be5debc46120bcf))


### Code Refactoring

* **codec:** hand each decoded value to an overlay's Visitor ([c977a86](https://github.com/elct9620/kobako/commit/c977a8640c0758bba6332908d606f06aa6836478))
* **codec:** let each endpoint own the value tree it builds ([5e40425](https://github.com/elct9620/kobako/commit/5e40425da286dc2daadfc1201ea2d4520479ce5e))
* **codec:** let Encode and Decode work through the codec's Encoder and Decoder ([5a139bb](https://github.com/elct9620/kobako/commit/5a139bb59e807a33df740d75586fec8127238800))

## [0.22.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.21.0...kobako-codec-v0.22.0) (2026-11-27)


### ⚠ BREAKING CHANGES

* **codec:** kobako-runtime drops Limits::value_budget; read kobako_codec::msgpack::codec::MAX_PAYLOAD_VALUES instead. A Sandbox whose memory_limit is above 4 MiB or None, or one built with_runtime, no longer accepts a guest payload of more than 262144 values.

### Bug Fixes

* **codec:** hold every guest payload to the Codec's own 262144 values ([1eee6ec](https://github.com/elct9620/kobako/commit/1eee6ecaf578687e9785753afa475d269d3fa750))

## [0.21.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.20.0...kobako-codec-v0.21.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **guest:** call Kobako::handle_id_of, Kobako::backtrace_of, Kobako::from_mrb_unchecked, kobako_core::abi::cabi_realloc, and Arguments::decode_with_value_budget, and match InstallError::AlreadyDefined, in place of the earlier names.

### Bug Fixes

* **codec:** charge a map's NaN keys for the comparisons they cost a host ([62eead4](https://github.com/elct9620/kobako/commit/62eead43663705a16e78e00740ed73e79a3be76f))
* **codec:** refuse a String or binary too long for a MessagePack length ([d699d50](https://github.com/elct9620/kobako/commit/d699d50982f1c00398ee21e7bc647f8436a57267))


### Code Refactoring

* **guest:** name the guest seams a Guest author calls by Rust's and the ABI's words ([f36c91d](https://github.com/elct9620/kobako/commit/f36c91db8bda69b5812a7982b6260b3a7d66abd6))

## [0.20.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.19.0...kobako-codec-v0.20.0) (2026-11-07)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.19.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.18.0...kobako-codec-v0.19.0) (2026-10-26)


### ⚠ BREAKING CHANGES

* kobako-codec renames `Decoder::at_end` to `is_at_end`, `Decoder::read_only_value` to `read_sole_value`, and `Decoder::with_value_limit` to `with_value_budget`; the kobako crate renames `handles::Detached` to `handles::DetachedHandles`.

### Features

* **codec:** decode a payload within a limit on the values it holds ([68dc912](https://github.com/elct9620/kobako/commit/68dc912c29010f049890ef53ca6462591477d672))


### Code Refactoring

* name the value budget and decoder queries by the conventions ([918f748](https://github.com/elct9620/kobako/commit/918f7488dea13d27def92dca9e31128d90856f1c))

## [0.18.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.17.0...kobako-codec-v0.18.0) (2026-10-13)


### Bug Fixes

* **codec:** name the payload, not the envelope, in a trailing-bytes fault ([9eaff87](https://github.com/elct9620/kobako/commit/9eaff870a9ecc4cf36ea0385a4e0ea8f3636a6a5))

## [0.17.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.16.0...kobako-codec-v0.17.0) (2026-09-20)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.16.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.15.0...kobako-codec-v0.16.0) (2026-09-15)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.15.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.14.0...kobako-codec-v0.15.0) (2026-09-13)


### Features

* **spec:** let both payload implementations answer for one table ([5368ee7](https://github.com/elct9620/kobako/commit/5368ee790d0e8fc0c8e7d6b6222d55da11a7f05c))


### Bug Fixes

* **spec:** claim the scenario each test actually witnesses ([ab92e8b](https://github.com/elct9620/kobako/commit/ab92e8b9f5948f16fb86e517b9501598d76e4b89))

## [0.14.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.13.1...kobako-codec-v0.14.0) (2026-08-06)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.13.1](https://github.com/elct9620/kobako/compare/kobako-codec-v0.13.0...kobako-codec-v0.13.1) (2026-07-30)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.13.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.12.0...kobako-codec-v0.13.0) (2026-07-29)


### ⚠ BREAKING CHANGES

* **runtime:** mark the sets that grow, and say why the closed ones do not
* **wire:** carry a Reply's fault arm on the envelope
* **wire:** route every tier through the one envelope
* **wire:** keep a Fault to what its author can bound
* **wire:** give the fault concept one name on both sides of the boundary
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been
* **wire:** carry the Outcome over the core envelope
* **wire:** carry the Yield Reply over the core envelope
* **wire:** carry the Run envelope over the core envelope
* **codec:** make the MessagePack adapter an optional feature
* **wire:** carry dispatch over the core envelope with an opaque payload

### Features

* **codec:** make the MessagePack adapter an optional feature ([effff27](https://github.com/elct9620/kobako/commit/effff278fd220a4d3c8d4e857828d610fe01f48e))
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been ([05b4125](https://github.com/elct9620/kobako/commit/05b41257ca8d4bcb90d6759c6cc7b20582af0661))
* **runtime:** mark the sets that grow, and say why the closed ones do not ([1be2449](https://github.com/elct9620/kobako/commit/1be24492961e2c2a3a317f784cc2f20ae584dcbf))
* **wire:** add the core envelope, implemented independently on both peers ([e6c41d1](https://github.com/elct9620/kobako/commit/e6c41d179e5bf619d43d94160dd597c8ae3bc9bf))
* **wire:** add the MessagePack payload adapter's invocation arguments ([1fb00f3](https://github.com/elct9620/kobako/commit/1fb00f357353b5705018507eaac5231960deaf0a))
* **wire:** carry a Reply's fault arm on the envelope ([0bce850](https://github.com/elct9620/kobako/commit/0bce850b3416696e92ae6ee12c353c4c21c8e583))
* **wire:** carry dispatch over the core envelope with an opaque payload ([556104b](https://github.com/elct9620/kobako/commit/556104bf86fdf481b5368b70af83eb0add4b2708))
* **wire:** carry the Outcome over the core envelope ([3fa338e](https://github.com/elct9620/kobako/commit/3fa338e4e03b16c4f25f903f1d45f672ab1d015d))
* **wire:** carry the Run envelope over the core envelope ([d7c46ab](https://github.com/elct9620/kobako/commit/d7c46ab64e382f5226c780b39c8bb66ee12213ac))
* **wire:** carry the Yield Reply over the core envelope ([0db7261](https://github.com/elct9620/kobako/commit/0db726189adbc369e32b569cd191861dbba17302))


### Code Refactoring

* **wire:** give the fault concept one name on both sides of the boundary ([564798a](https://github.com/elct9620/kobako/commit/564798a9662f547f665530a75d99c73051a79d86))
* **wire:** keep a Fault to what its author can bound ([141209d](https://github.com/elct9620/kobako/commit/141209df0f5525853462fddcfaf3584ea530038b))
* **wire:** route every tier through the one envelope ([c5cd33a](https://github.com/elct9620/kobako/commit/c5cd33a5346f49857fa6e1f45c9cf9b9bea0ff77))

## [0.12.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.11.0...kobako-codec-v0.12.0) (2026-07-24)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.11.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.10.2...kobako-codec-v0.11.0) (2026-07-19)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.10.2](https://github.com/elct9620/kobako/compare/kobako-codec-v0.10.1...kobako-codec-v0.10.2) (2026-07-18)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.10.1](https://github.com/elct9620/kobako/compare/kobako-codec-v0.10.0...kobako-codec-v0.10.1) (2026-07-17)


### Bug Fixes

* **codec:** tighten map-decode pre-allocation to the true pair bound ([7094f91](https://github.com/elct9620/kobako/commit/7094f91898dae4c91c4e6863b09d25a6f34d096e))

## [0.10.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.9.0...kobako-codec-v0.10.0) (2026-07-12)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions

## [0.9.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.8.0...kobako-codec-v0.9.0) (2026-07-11)


### Bug Fixes

* **codec:** reject ext 0x02 anywhere in the Panic frame, not only details ([062e29d](https://github.com/elct9620/kobako/commit/062e29d6ee15264e1bd942502b751cfe7610acad))
* **codec:** reject the Fault envelope in Rust host payload positions ([bdf2ed7](https://github.com/elct9620/kobako/commit/bdf2ed78fde2798bdc15f4e969bda228cf482f4b))
* **codec:** reject the reserved Handle id 0 on the Rust wire tier ([5f7e482](https://github.com/elct9620/kobako/commit/5f7e4821680e553da355d5257b0619e4a1cdce72))

## [0.8.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.7.0...kobako-codec-v0.8.0) (2026-07-08)


### Features

* **codec:** add the Run invocation envelope to the wire tier ([dbdd760](https://github.com/elct9620/kobako/commit/dbdd760ddc258681669f7f620f63b75f36322687))


### Bug Fixes

* **crates:** reject trailing bytes on Request and Run decode ([8e4929b](https://github.com/elct9620/kobako/commit/8e4929b64f3ea690f38211888070c2511da84754))

## [0.7.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.6.1...kobako-codec-v0.7.0) (2026-07-03)


### Miscellaneous Chores

* **kobako-codec:** Synchronize kobako crates versions
