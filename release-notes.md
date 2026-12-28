:robot: I have created a release *beep* *boop*
---


<details><summary>0.37.0</summary>

## [0.37.0](https://github.com/elct9620/kobako/compare/v0.36.0...v0.37.0) (2026-12-28)


###   BREAKING CHANGES

* A request no single endpoint both allows and leads to is refused. Log.send(:warn, 1) calls the service bound as Log, and a method a script adds to Object, Kernel, Module, or Class no longer answers on it. An Array or a Hash defining respond_to_guest? reaches #run as a reference. A read or write through an IO.new whose mode lacks it raises IOError. A UDP read shorter than its datagram drops the rest.
* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* **guest:** in kobako-transport, `CallReply`, `Outcome` and `YieldReply` gain a type parameter for their ok value, `Vec<u8>` by default. `CallReply::decode` returns a Reply whose value borrows the bytes it was given. `Outcome::encode` and `YieldReply::encode` exist only on `Outcome<OkMessage>` and `YieldReply<OkMessage>` and consume the answer. In kobako-core, `Guest::eval`, `run` and `main` return `Outcome<OkMessage>`, `yield_to_block` returns `YieldReply<OkMessage>`, and `dispatch` returns a `ReplyValue` that dereferences to the value's bytes; kobako-mruby's `MrbGuest` and `dispatch` follow. In kobako-mruby, `PayloadCodec::encode_value` takes the message to write after and returns it. kobako-codec's `Encoder` gains `From<Vec<u8>>` to write after existing bytes.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* a #run argument the guest could write, and a write that outlasted its timeout, before v0.37.0 ([#204](https://github.com/elct9620/kobako/issues/204)) ([4a5081d](https://github.com/elct9620/kobako/commit/4a5081d8c2daa17fcdb2e8932f12556689716c0e))
* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* **deps:** take wasmtime 51.0.2 ([#181](https://github.com/elct9620/kobako/issues/181)) ([dac8a76](https://github.com/elct9620/kobako/commit/dac8a766d24b565d40a1162dfd37dc2bfe036ffe))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end hung request bodies, forks and piped outputs, and keep each yield's exit ([#185](https://github.com/elct9620/kobako/issues/185)) ([0a1aaf3](https://github.com/elct9620/kobako/commit/0a1aaf364c320f38f05325d585efeeb038d98cd8))
* end runs whose Fiber never comes back, and never read a failure as the end ([#191](https://github.com/elct9620/kobako/issues/191)) ([5dcaed6](https://github.com/elct9620/kobako/commit/5dcaed6510942fab7d3ba2e58d4bba96e3722b26))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* end waits that never did, and read files and TLS as Linux and CRuby do ([#190](https://github.com/elct9620/kobako/issues/190)) ([ae800f1](https://github.com/elct9620/kobako/commit/ae800f18e7d155f092bbd47a33bc799da68cc290))
* **ext:** build the gem on Ruby 4.1 ([#193](https://github.com/elct9620/kobako/issues/193)) ([26d62eb](https://github.com/elct9620/kobako/commit/26d62eb028539f8a5762f983b13e8c5bea0a016e))
* **ext:** refuse a run whose Fiber has no descriptor to wait on ([#177](https://github.com/elct9620/kobako/issues/177)) ([3adfe63](https://github.com/elct9620/kobako/commit/3adfe63111eeb79ce63c2c267f3a8c6b4fadc7aa))
* give back what a run or a script let go of ([#195](https://github.com/elct9620/kobako/issues/195)) ([c570f70](https://github.com/elct9620/kobako/commit/c570f7012478c3b47b7a24ba31ab40a979afbc2b))
* glob answers that repeated a path, and a Regexp promise too wide, before v0.37.0 ([#202](https://github.com/elct9620/kobako/issues/202)) ([2e481aa](https://github.com/elct9620/kobako/commit/2e481aa40dd78b4bb480499c9d4c0b2d5c6893ea))
* keep a request to its endpoint, and a guest call to what it names ([#203](https://github.com/elct9620/kobako/issues/203)) ([3b505ce](https://github.com/elct9620/kobako/commit/3b505ce0dbd6627b9154da1373a35fb8d5f83c2f))
* let a listing go on past an entry removed while it is read ([#189](https://github.com/elct9620/kobako/issues/189)) ([6aa5870](https://github.com/elct9620/kobako/commit/6aa587065f62c58e872df9613979339ac91e995c))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* **net:** end a lookup on time while its name server sends stray replies ([#194](https://github.com/elct9620/kobako/issues/194)) ([ba0aea0](https://github.com/elct9620/kobako/commit/ba0aea0e1edb95b5a9d9d5c1fcaa5cf96b44e224))
* **otel:** keep a recorded key's name in proportion to the key ([#205](https://github.com/elct9620/kobako/issues/205)) ([1beff88](https://github.com/elct9620/kobako/commit/1beff88298b821efd13ae87eb6e4c9a51f5904a7))
* read a response whose server closed on the request's body ([#187](https://github.com/elct9620/kobako/issues/187)) ([15af44a](https://github.com/elct9620/kobako/commit/15af44ae0fbc7dea2538a687b3943e41a1dd25de))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* send what a run's sockets still hold once it ends, or reset them ([#192](https://github.com/elct9620/kobako/issues/192)) ([3b5a070](https://github.com/elct9620/kobako/commit/3b5a070f487ae79d757c1d72deb4528ac891e659))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* **test:** keep bundle exec's RUBYOPT in the suite's processes ([0311407](https://github.com/elct9620/kobako/commit/0311407f2febd14b1652b8fe8fdf4f9a25f42df8))
* **vfs:** count a walk's links afresh when it is made again for ESTALE ([c0a2304](https://github.com/elct9620/kobako/commit/c0a2304a18d3391f338cb8e292feb6ecca14b537))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))
* **guest:** carry a payload through the guest without copying it ([#172](https://github.com/elct9620/kobako/issues/172)) ([788ee67](https://github.com/elct9620/kobako/commit/788ee6717579fec0fc10d896c12e24134844a44b))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-core: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-core-v0.26.0...kobako-core-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* **guest:** in kobako-transport, `CallReply`, `Outcome` and `YieldReply` gain a type parameter for their ok value, `Vec<u8>` by default. `CallReply::decode` returns a Reply whose value borrows the bytes it was given. `Outcome::encode` and `YieldReply::encode` exist only on `Outcome<OkMessage>` and `YieldReply<OkMessage>` and consume the answer. In kobako-core, `Guest::eval`, `run` and `main` return `Outcome<OkMessage>`, `yield_to_block` returns `YieldReply<OkMessage>`, and `dispatch` returns a `ReplyValue` that dereferences to the value's bytes; kobako-mruby's `MrbGuest` and `dispatch` follow. In kobako-mruby, `PayloadCodec::encode_value` takes the message to write after and returns it. kobako-codec's `Encoder` gains `From<Vec<u8>>` to write after existing bytes.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))
* **guest:** carry a payload through the guest without copying it ([#172](https://github.com/elct9620/kobako/issues/172)) ([788ee67](https://github.com/elct9620/kobako/commit/788ee6717579fec0fc10d896c12e24134844a44b))
</details>

<details><summary>kobako-mruby: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-mruby-v0.26.0...kobako-mruby-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* A request no single endpoint both allows and leads to is refused. Log.send(:warn, 1) calls the service bound as Log, and a method a script adds to Object, Kernel, Module, or Class no longer answers on it. An Array or a Hash defining respond_to_guest? reaches #run as a reference. A read or write through an IO.new whose mode lacks it raises IOError. A UDP read shorter than its datagram drops the rest.
* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* **guest:** in kobako-transport, `CallReply`, `Outcome` and `YieldReply` gain a type parameter for their ok value, `Vec<u8>` by default. `CallReply::decode` returns a Reply whose value borrows the bytes it was given. `Outcome::encode` and `YieldReply::encode` exist only on `Outcome<OkMessage>` and `YieldReply<OkMessage>` and consume the answer. In kobako-core, `Guest::eval`, `run` and `main` return `Outcome<OkMessage>`, `yield_to_block` returns `YieldReply<OkMessage>`, and `dispatch` returns a `ReplyValue` that dereferences to the value's bytes; kobako-mruby's `MrbGuest` and `dispatch` follow. In kobako-mruby, `PayloadCodec::encode_value` takes the message to write after and returns it. kobako-codec's `Encoder` gains `From<Vec<u8>>` to write after existing bytes.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* end waits that never did, and read files and TLS as Linux and CRuby do ([#190](https://github.com/elct9620/kobako/issues/190)) ([ae800f1](https://github.com/elct9620/kobako/commit/ae800f18e7d155f092bbd47a33bc799da68cc290))
* keep a request to its endpoint, and a guest call to what it names ([#203](https://github.com/elct9620/kobako/issues/203)) ([3b505ce](https://github.com/elct9620/kobako/commit/3b505ce0dbd6627b9154da1373a35fb8d5f83c2f))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))
* **guest:** carry a payload through the guest without copying it ([#172](https://github.com/elct9620/kobako/issues/172)) ([788ee67](https://github.com/elct9620/kobako/commit/788ee6717579fec0fc10d896c12e24134844a44b))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-io: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-io-v0.26.0...kobako-io-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* A request no single endpoint both allows and leads to is refused. Log.send(:warn, 1) calls the service bound as Log, and a method a script adds to Object, Kernel, Module, or Class no longer answers on it. An Array or a Hash defining respond_to_guest? reaches #run as a reference. A read or write through an IO.new whose mode lacks it raises IOError. A UDP read shorter than its datagram drops the rest.
* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* a #run argument the guest could write, and a write that outlasted its timeout, before v0.37.0 ([#204](https://github.com/elct9620/kobako/issues/204)) ([4a5081d](https://github.com/elct9620/kobako/commit/4a5081d8c2daa17fcdb2e8932f12556689716c0e))
* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end hung request bodies, forks and piped outputs, and keep each yield's exit ([#185](https://github.com/elct9620/kobako/issues/185)) ([0a1aaf3](https://github.com/elct9620/kobako/commit/0a1aaf364c320f38f05325d585efeeb038d98cd8))
* end runs whose Fiber never comes back, and never read a failure as the end ([#191](https://github.com/elct9620/kobako/issues/191)) ([5dcaed6](https://github.com/elct9620/kobako/commit/5dcaed6510942fab7d3ba2e58d4bba96e3722b26))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* end waits that never did, and read files and TLS as Linux and CRuby do ([#190](https://github.com/elct9620/kobako/issues/190)) ([ae800f1](https://github.com/elct9620/kobako/commit/ae800f18e7d155f092bbd47a33bc799da68cc290))
* give back what a run or a script let go of ([#195](https://github.com/elct9620/kobako/issues/195)) ([c570f70](https://github.com/elct9620/kobako/commit/c570f7012478c3b47b7a24ba31ab40a979afbc2b))
* glob answers that repeated a path, and a Regexp promise too wide, before v0.37.0 ([#202](https://github.com/elct9620/kobako/issues/202)) ([2e481aa](https://github.com/elct9620/kobako/commit/2e481aa40dd78b4bb480499c9d4c0b2d5c6893ea))
* keep a request to its endpoint, and a guest call to what it names ([#203](https://github.com/elct9620/kobako/issues/203)) ([3b505ce](https://github.com/elct9620/kobako/commit/3b505ce0dbd6627b9154da1373a35fb8d5f83c2f))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-regexp: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-regexp-v0.26.0...kobako-regexp-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-json: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-json-v0.26.0...kobako-json-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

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
</details>

<details><summary>kobako-baker: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.26.0...kobako-baker-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* every crate needs Rust 1.100 or later.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* **deps:** take wasmtime 51.0.2 ([#181](https://github.com/elct9620/kobako/issues/181)) ([dac8a76](https://github.com/elct9620/kobako/commit/dac8a766d24b565d40a1162dfd37dc2bfe036ffe))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
</details>

<details><summary>kobako-transport: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.26.0...kobako-transport-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* **guest:** in kobako-transport, `CallReply`, `Outcome` and `YieldReply` gain a type parameter for their ok value, `Vec<u8>` by default. `CallReply::decode` returns a Reply whose value borrows the bytes it was given. `Outcome::encode` and `YieldReply::encode` exist only on `Outcome<OkMessage>` and `YieldReply<OkMessage>` and consume the answer. In kobako-core, `Guest::eval`, `run` and `main` return `Outcome<OkMessage>`, `yield_to_block` returns `YieldReply<OkMessage>`, and `dispatch` returns a `ReplyValue` that dereferences to the value's bytes; kobako-mruby's `MrbGuest` and `dispatch` follow. In kobako-mruby, `PayloadCodec::encode_value` takes the message to write after and returns it. kobako-codec's `Encoder` gains `From<Vec<u8>>` to write after existing bytes.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))
* **guest:** carry a payload through the guest without copying it ([#172](https://github.com/elct9620/kobako/issues/172)) ([788ee67](https://github.com/elct9620/kobako/commit/788ee6717579fec0fc10d896c12e24134844a44b))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-codec: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-codec-v0.26.0...kobako-codec-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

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
</details>

<details><summary>kobako-runtime: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.26.0...kobako-runtime-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* A request no single endpoint both allows and leads to is refused. Log.send(:warn, 1) calls the service bound as Log, and a method a script adds to Object, Kernel, Module, or Class no longer answers on it. An Array or a Hash defining respond_to_guest? reaches #run as a reference. A read or write through an IO.new whose mode lacks it raises IOError. A UDP read shorter than its datagram drops the rest.
* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end hung request bodies, forks and piped outputs, and keep each yield's exit ([#185](https://github.com/elct9620/kobako/issues/185)) ([0a1aaf3](https://github.com/elct9620/kobako/commit/0a1aaf364c320f38f05325d585efeeb038d98cd8))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* end waits that never did, and read files and TLS as Linux and CRuby do ([#190](https://github.com/elct9620/kobako/issues/190)) ([ae800f1](https://github.com/elct9620/kobako/commit/ae800f18e7d155f092bbd47a33bc799da68cc290))
* **ext:** build the gem on Ruby 4.1 ([#193](https://github.com/elct9620/kobako/issues/193)) ([26d62eb](https://github.com/elct9620/kobako/commit/26d62eb028539f8a5762f983b13e8c5bea0a016e))
* keep a request to its endpoint, and a guest call to what it names ([#203](https://github.com/elct9620/kobako/issues/203)) ([3b505ce](https://github.com/elct9620/kobako/commit/3b505ce0dbd6627b9154da1373a35fb8d5f83c2f))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* **net:** end a lookup on time while its name server sends stray replies ([#194](https://github.com/elct9620/kobako/issues/194)) ([ba0aea0](https://github.com/elct9620/kobako/commit/ba0aea0e1edb95b5a9d9d5c1fcaa5cf96b44e224))
* read a response whose server closed on the request's body ([#187](https://github.com/elct9620/kobako/issues/187)) ([15af44a](https://github.com/elct9620/kobako/commit/15af44ae0fbc7dea2538a687b3943e41a1dd25de))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* send what a run's sockets still hold once it ends, or reset them ([#192](https://github.com/elct9620/kobako/issues/192)) ([3b5a070](https://github.com/elct9620/kobako/commit/3b5a070f487ae79d757c1d72deb4528ac891e659))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* **vfs:** count a walk's links afresh when it is made again for ESTALE ([c0a2304](https://github.com/elct9620/kobako/commit/c0a2304a18d3391f338cb8e292feb6ecca14b537))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-wasmtime: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-wasmtime-v0.26.0...kobako-wasmtime-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* **guest:** in kobako-transport, `CallReply`, `Outcome` and `YieldReply` gain a type parameter for their ok value, `Vec<u8>` by default. `CallReply::decode` returns a Reply whose value borrows the bytes it was given. `Outcome::encode` and `YieldReply::encode` exist only on `Outcome<OkMessage>` and `YieldReply<OkMessage>` and consume the answer. In kobako-core, `Guest::eval`, `run` and `main` return `Outcome<OkMessage>`, `yield_to_block` returns `YieldReply<OkMessage>`, and `dispatch` returns a `ReplyValue` that dereferences to the value's bytes; kobako-mruby's `MrbGuest` and `dispatch` follow. In kobako-mruby, `PayloadCodec::encode_value` takes the message to write after and returns it. kobako-codec's `Encoder` gains `From<Vec<u8>>` to write after existing bytes.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* a #run argument the guest could write, and a write that outlasted its timeout, before v0.37.0 ([#204](https://github.com/elct9620/kobako/issues/204)) ([4a5081d](https://github.com/elct9620/kobako/commit/4a5081d8c2daa17fcdb2e8932f12556689716c0e))
* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end hung request bodies, forks and piped outputs, and keep each yield's exit ([#185](https://github.com/elct9620/kobako/issues/185)) ([0a1aaf3](https://github.com/elct9620/kobako/commit/0a1aaf364c320f38f05325d585efeeb038d98cd8))
* end runs whose Fiber never comes back, and never read a failure as the end ([#191](https://github.com/elct9620/kobako/issues/191)) ([5dcaed6](https://github.com/elct9620/kobako/commit/5dcaed6510942fab7d3ba2e58d4bba96e3722b26))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* end waits that never did, and read files and TLS as Linux and CRuby do ([#190](https://github.com/elct9620/kobako/issues/190)) ([ae800f1](https://github.com/elct9620/kobako/commit/ae800f18e7d155f092bbd47a33bc799da68cc290))
* give back what a run or a script let go of ([#195](https://github.com/elct9620/kobako/issues/195)) ([c570f70](https://github.com/elct9620/kobako/commit/c570f7012478c3b47b7a24ba31ab40a979afbc2b))
* let a listing go on past an entry removed while it is read ([#189](https://github.com/elct9620/kobako/issues/189)) ([6aa5870](https://github.com/elct9620/kobako/commit/6aa587065f62c58e872df9613979339ac91e995c))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* lost wakeups, freed values, and other faults found before v0.37.0 ([#196](https://github.com/elct9620/kobako/issues/196)) ([a5d3001](https://github.com/elct9620/kobako/commit/a5d3001b1d0faa2d8a00f0f73675569a04606931))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))
* **guest:** carry a payload through the guest without copying it ([#172](https://github.com/elct9620/kobako/issues/172)) ([788ee67](https://github.com/elct9620/kobako/commit/788ee6717579fec0fc10d896c12e24134844a44b))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

<details><summary>kobako-sdk: 0.27.0</summary>

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.26.0...kobako-sdk-v0.27.0) (2026-12-28)


###   BREAKING CHANGES

* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end hung request bodies, forks and piped outputs, and keep each yield's exit ([#185](https://github.com/elct9620/kobako/issues/185)) ([0a1aaf3](https://github.com/elct9620/kobako/commit/0a1aaf364c320f38f05325d585efeeb038d98cd8))
* end runs whose Fiber never comes back, and never read a failure as the end ([#191](https://github.com/elct9620/kobako/issues/191)) ([5dcaed6](https://github.com/elct9620/kobako/commit/5dcaed6510942fab7d3ba2e58d4bba96e3722b26))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))
</details>

---
This PR was generated with [Release Please](https://github.com/googleapis/release-please). See [documentation](https://github.com/googleapis/release-please#release-please).