# Changelog

## [0.28.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.27.0...kobako-json-v0.28.0) (2027-01-02)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.26.0...kobako-json-v0.27.0) (2026-12-28)


### ⚠ BREAKING CHANGES

* A request no single endpoint both allows and leads to is refused. Log.send(:warn, 1) calls the service bound as Log, and a method a script adds to Object, Kernel, Module, or Class no longer answers on it. An Array or a Hash defining respond_to_guest? reaches #run as a reference. A read or write through an IO.new whose mode lacks it raises IOError. A UDP read shorter than its datagram drops the rest.
* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* every crate needs Rust 1.100 or later.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* keep a request to its endpoint, and a guest call to what it names ([#203](https://github.com/elct9620/kobako/issues/203)) ([3b505ce](https://github.com/elct9620/kobako/commit/3b505ce0dbd6627b9154da1373a35fb8d5f83c2f))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))

## [0.26.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.25.0...kobako-json-v0.26.0) (2026-12-17)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.25.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.24.0...kobako-json-v0.25.0) (2026-12-11)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.24.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.23.1...kobako-json-v0.24.0) (2026-12-08)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.23.1](https://github.com/elct9620/kobako/compare/kobako-json-v0.23.0...kobako-json-v0.23.1) (2026-12-07)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.23.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.22.0...kobako-json-v0.23.0) (2026-12-06)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.22.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.21.0...kobako-json-v0.22.0) (2026-11-27)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.21.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.20.0...kobako-json-v0.21.0) (2026-11-18)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.20.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.19.0...kobako-json-v0.20.0) (2026-11-07)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.19.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.18.0...kobako-json-v0.19.0) (2026-10-26)


### ⚠ BREAKING CHANGES

* **guest:** the kobako guest crates name beni 0.25's types, so a shell or codec built on them moves to beni 0.25 with them.
* **guest:** the default memory_limit is now 4 MiB. JSON.parse in the guest answers an Integer of any width exactly, where it used to answer a Float past 32 bits.

### Features

* **guest:** carry mruby-bigint so an Integer has no width of its own ([a74266d](https://github.com/elct9620/kobako/commit/a74266d3e7b1295b75770b62894b232195f9b3bb))
* **guest:** widen the guest Integer to 64 bits ([7236a26](https://github.com/elct9620/kobako/commit/7236a26285dfdef175048f659c1094dd3bbb5b4d))
* **json:** read and write an Integer of any width exactly ([c839ad0](https://github.com/elct9620/kobako/commit/c839ad0401b1e2f6a6f8c0689d6cd7ed7c4885b3))


### Build System

* **guest:** rebuild the guest crates on beni 0.24 ([4599337](https://github.com/elct9620/kobako/commit/4599337261d1d28ff8c36435062d34cbccf09abb))
* **guest:** rebuild the guest crates on beni 0.25 ([a06dfd2](https://github.com/elct9620/kobako/commit/a06dfd25958ded9c82072149d73e56372343ba31))

## [0.18.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.17.0...kobako-json-v0.18.0) (2026-10-13)


### ⚠ BREAKING CHANGES

* **json:** JSON.generate raises RuntimeError for a Hash whose member's as_json removes one key and adds another, where it returned the remaining pairs.
* **guest:** the kobako guest crates name beni 0.23's types, so a shell or codec built on them moves to beni 0.23 with them.
* **guest:** the kobako guest crates name beni 0.22's types, so a shell or codec built on them moves to beni 0.22 with them.
* **guest:** the kobako-mruby harness names beni 0.21's types — the keyword Hash in `Arguments` and `PayloadCodec::encode_call_arguments` is `beni::RHash` — so a shell or codec built on these crates moves to beni 0.21 with them.

### Features

* **guest:** rebuild the guest crates on beni 0.21 ([8ec00ff](https://github.com/elct9620/kobako/commit/8ec00ff94ec21b6bbfe8b88e0a4e75f4489dd692))


### Bug Fixes

* **json:** refuse a key a hook adds while removing another ([9b2f35d](https://github.com/elct9620/kobako/commit/9b2f35d875f29dfbc2469e868bb0908ae4a9f565))
* **json:** skip a removed key and refuse an added one while generating ([dad3d6b](https://github.com/elct9620/kobako/commit/dad3d6b1d360d6b5cc11bd7f743652ad582c150a))
* **json:** word a source that is not a String the way mruby does ([83c266d](https://github.com/elct9620/kobako/commit/83c266d249c43192f034c97dcc3bafe8aadd3d67))


### Build System

* **guest:** rebuild the guest crates on beni 0.22 ([fd6aeb9](https://github.com/elct9620/kobako/commit/fd6aeb92705fa53c52e2cd75b4918a58baa6637e))
* **guest:** rebuild the guest crates on beni 0.23 ([a6782da](https://github.com/elct9620/kobako/commit/a6782dad4c2c68a25573f82a8a16588c09856d23))

## [0.17.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.16.0...kobako-json-v0.17.0) (2026-09-20)


### ⚠ BREAKING CHANGES

* **guest:** a pattern's allocator is undefined from the moment the capability installs rather than from its first wrap, so allocating one is refused for the missing allocator throughout an invocation, where before the first statement could still reach an uninitialized carrier.
* **json:** a JSON failure whose error class the guest replaced reaches the Host App as a guest exception rather than as a trap.
* **json:** JSON.parse refuses a second positional argument. Options passed as a positional Hash, the shape MRI also refuses, must be written as keywords.
* **guest:** `Kobako::raise_transport_error`, `raise_service_error` and `reraise` are gone. A flow of its own builds `Kobako::transport_error` or `service_error` and hands the result back as `Err`, which beni raises at the guest call site.

### Features

* **guest:** rebuild the guest crates on beni 0.17 ([b397701](https://github.com/elct9620/kobako/commit/b397701231c7d8718503d24f73b175676d0d1be3))
* **guest:** rebuild the guest crates on beni 0.18 ([ae232eb](https://github.com/elct9620/kobako/commit/ae232ebbf708419ff0672172fbf8627363fb02da))


### Bug Fixes

* **json:** read a parse's options from the keywords it declares ([6f0c83c](https://github.com/elct9620/kobako/commit/6f0c83cc0b6ae0fe0f327ad0b514d46a6f3432c0))
* **json:** report a replaced error class instead of ending the invocation ([5a75e42](https://github.com/elct9620/kobako/commit/5a75e42ba7990eb31d8487dd3979cca3c4a3d29b))

## [0.16.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.15.0...kobako-json-v0.16.0) (2026-09-15)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.15.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.14.0...kobako-json-v0.15.0) (2026-09-13)


### Features

* **mruby:** upgrade beni to 0.14 and locate a parse failure ([586c910](https://github.com/elct9620/kobako/commit/586c910873710169c0dfce1fe7edb21f9e91cdea))

## [0.14.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.13.1...kobako-json-v0.14.0) (2026-08-06)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.13.1](https://github.com/elct9620/kobako/compare/kobako-json-v0.13.0...kobako-json-v0.13.1) (2026-07-30)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.13.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.12.0...kobako-json-v0.13.0) (2026-07-29)


### Bug Fixes

* **guest:** refuse text the capability gems cannot read as text ([539045a](https://github.com/elct9620/kobako/commit/539045a80192cc28c23a4bcbebc311c55eb138fb))

## [0.12.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.11.0...kobako-json-v0.12.0) (2026-07-24)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.11.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.10.2...kobako-json-v0.11.0) (2026-07-19)


### Miscellaneous Chores

* release the guest crates at 0.11.0 ([83391c1](https://github.com/elct9620/kobako/commit/83391c15a2bd7b162495e851ad1603a047b0cf0e))

## [0.10.2](https://github.com/elct9620/kobako/compare/kobako-json-v0.10.1...kobako-json-v0.10.2) (2026-07-18)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.10.1](https://github.com/elct9620/kobako/compare/kobako-json-v0.10.0...kobako-json-v0.10.1) (2026-07-17)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.10.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.9.0...kobako-json-v0.10.0) (2026-07-12)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.9.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.8.0...kobako-json-v0.9.0) (2026-07-11)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.8.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.7.0...kobako-json-v0.8.0) (2026-07-08)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.7.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.6.1...kobako-json-v0.7.0) (2026-07-03)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.6.1](https://github.com/elct9620/kobako/compare/kobako-json-v0.6.0...kobako-json-v0.6.1) (2026-07-02)


### Miscellaneous Chores

* **kobako-json:** Synchronize kobako crates versions

## [0.6.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.5.2...kobako-json-v0.6.0) (2026-06-26)


### Features

* **kobako-json:** add the sandbox JSON capability gem ([74e6f79](https://github.com/elct9620/kobako/commit/74e6f79a2e1e68dadf817f8eb402f56a2f5d16ff))
* **kobako-json:** classify generate values by native mruby type ([f8e5de3](https://github.com/elct9620/kobako/commit/f8e5de3a2bdc0234290101734f2cceff88058cd6))


### Bug Fixes

* **kobako-json:** bound untrusted literal in parser error and correct hash comment ([9a88a43](https://github.com/elct9620/kobako/commit/9a88a43c8d91d5e235898e29d50b3ed472aa5388))
