# Changelog

## [0.38.0](https://github.com/elct9620/kobako/compare/v0.37.0...v0.38.0) (2027-01-02)


### ⚠ BREAKING CHANGES

* `kobako_runtime::egress::Refused` is `RewriteError`, `kobako_runtime::snapshot::Snapshot::unstarted` is `from_outcome`, and `kobako_transport::envelope::preamble::Flag::unsupported` is `unsupported_panic`.
* **otel:** Kobako::OpenTelemetry::Subscriber no longer exports a span for an egress:policy, egress:headers, egress:credential, mount:policy, filesystem:call, or service:yield that succeeded within 50 ms. The span around it carries kobako.<name>.count and kobako.<name>.total in seconds instead, as kobako.filesystem.call.count. Read Execution#events for each one.
* **runtime:** on Windows, `ChildPipes`, `host_pipe_reader`, and `host_pipe_writer` refuse a guest's end opened for synchronous I/O alone, as `std::io::pipe` opens one. `filesystem::child_pipe` makes one they take. The gem and the Rust SDK make their own pipes and are unaffected.
* **runtime:** for the Rust SDK only, `kobako_runtime::vfs::Whence` gains `Data`, so a `match` over `Set`, `Cur`, and `End` needs an arm for it. A file without holes answers it through `generic_file_llseek`. Nothing changes in the Ruby API.

### Features

* **otel:** send a short callback as a count on the span around it ([#235](https://github.com/elct9620/kobako/issues/235)) ([859c0d5](https://github.com/elct9620/kobako/commit/859c0d520a1988a841bad9a6dda12394b44e974d))
* record why a guest's network access was refused ([#234](https://github.com/elct9620/kobako/issues/234)) ([5cd437f](https://github.com/elct9620/kobako/commit/5cd437f7db2d9389a2a480feafc0183d54d3b1bf))
* **runtime:** keep the holes of a Tmpfs file out of its size ([#214](https://github.com/elct9620/kobako/issues/214)) ([4e9b064](https://github.com/elct9620/kobako/commit/4e9b064908bbb9aef76c01f8495ee2201ddfacb6))


### Bug Fixes

* **deps-dev:** bump parallel_tests ([5d19baa](https://github.com/elct9620/kobako/commit/5d19baa63efc9d09478e08c9960683fa21d5bef5))
* **deps-dev:** bump parallel_tests from 5.9.0 to 5.10.0 in the ruby-deps group ([#224](https://github.com/elct9620/kobako/issues/224)) ([5d19baa](https://github.com/elct9620/kobako/commit/5d19baa63efc9d09478e08c9960683fa21d5bef5))
* **deps:** bump ruby/setup-ruby ([e73172c](https://github.com/elct9620/kobako/commit/e73172cb8835340ab1f74e3d48f6b1d1c5854a86))
* **deps:** bump ruby/setup-ruby from 1.349.0 to 1.353.0 in the gha-deps group ([#225](https://github.com/elct9620/kobako/issues/225)) ([e73172c](https://github.com/elct9620/kobako/commit/e73172cb8835340ab1f74e3d48f6b1d1c5854a86))
* **deps:** bump the rust-deps group across 2 directories with 3 updates ([#226](https://github.com/elct9620/kobako/issues/226)) ([e20fc88](https://github.com/elct9620/kobako/commit/e20fc8825827146a53a00545207cc421d91f1d7c))
* **ext:** have only Ruby's Threads report native memory to its GC ([#220](https://github.com/elct9620/kobako/issues/220)) ([f3e363d](https://github.com/elct9620/kobako/commit/f3e363db1119bd7b179649f797dcad8eb27d8292))
* **ext:** keep the main Thread's waits out of Ruby's list of them before 4.0 ([#219](https://github.com/elct9620/kobako/issues/219)) ([bd7046c](https://github.com/elct9620/kobako/commit/bd7046cd524b37d25c2a828e463694f433eb7e40))
* glob and read headers at any depth, and read malformed responses as CRuby does ([#212](https://github.com/elct9620/kobako/issues/212)) ([b8e076f](https://github.com/elct9620/kobako/commit/b8e076fc65d2b76bf7a358f6492c9070fd41f987))
* **observability:** record a failed Service call by its public class ([#232](https://github.com/elct9620/kobako/issues/232)) ([168fffc](https://github.com/elct9620/kobako/commit/168fffc672246fe7bef72ba1f13f6081a2eab5a5))
* **runtime:** wait on a host pipe through the reactor on Windows too ([#217](https://github.com/elct9620/kobako/issues/217)) ([1608689](https://github.com/elct9620/kobako/commit/16086899dd55b553f8491aa01b66edecc944f861))
* **trace:** keep a full span name from crowding out the others ([#236](https://github.com/elct9620/kobako/issues/236)) ([086ad00](https://github.com/elct9620/kobako/commit/086ad00c9c846e023af17bc1bcaba5de1bce0731))


### Performance Improvements

* **run:** encode the arguments before walking them ([#221](https://github.com/elct9620/kobako/issues/221)) ([182fc22](https://github.com/elct9620/kobako/commit/182fc224133441f21d6bfc2800e05f185b60beae))


### Code Refactoring

* name the host's values for what they are ([#254](https://github.com/elct9620/kobako/issues/254)) ([afadf88](https://github.com/elct9620/kobako/commit/afadf886bf7c239ca796c657419a8690ff70cd94))

## [0.37.0](https://github.com/elct9620/kobako/compare/v0.36.0...v0.37.0) (2026-12-28)


### ⚠ BREAKING CHANGES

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

## [0.36.0](https://github.com/elct9620/kobako/compare/v0.35.0...v0.36.0) (2026-12-17)


### ⚠ BREAKING CHANGES

* **egress:** `CredentialSource` and `Credential::new` are gone; `Credential` is a trait and `egress::replace` builds the placeholder credential. `Entry::credentials` answers `Vec<Arc<dyn Credential>>`. `Request::header_names` is replaced by `Request::headers`, which holds each value. In Ruby, `Kobako::Egress::Credential` is a template whose own `call` raises `NotImplementedError`; the placeholder credential is `Credential::Replace`, which `Builder#credential` builds, and the `placement`, `placeholder` and `value` readers are gone. A credential answers `call` with a Hash of headers or nil. `Request#header_names` is replaced by `Request#headers` as `[name, value]` pairs, and the
* Downcall and Run carry a lifetime and hold `&[u8]` and `&str` in place of `Vec<u8>` and `String`. Guest::eval and MrbGuest::eval take `source: &[u8]`, and Guest::run and MrbGuest::run take `run: Run<'_>`; a Guest of its own changes those signatures and reads the same fields.
* **transport:** Call::encode, Call::decode, Run::encode, and Run::decode are no longer public. Encode an `Upcall::Call(call)` or a
* **transport:** Call, Downcall, Upcall, CallReply, YieldReply, CompileReply, Outcome, Run, Unsupported, and Preamble `encode` now return `Result<Vec<u8>, EncodeError>` instead of `Vec<u8>`. A Frontend or Guest of its own propagates the error, or maps it to the failure it gives a message past the message cap.
* **otel:** the OpenTelemetry subscriber no longer names a Service call's span `service:call` with `kobako.target` and `kobako.method`. The span is now a CLIENT span named `<Service>/<method>` (for example `Host::Audit/call`) carrying `rpc.system.name` `kobako` and `rpc.method` `<Service>/<method>`; a call to a Handle is named `kobako` with `rpc.method` `_OTHER` and `rpc.method_original` `<method>`. Move queries, dashboards, and alerts from `kobako.target`/`kobako.method` to `rpc.method`, and select Service calls by `rpc.system.name = kobako` instead of the span name. Execution#events is unchanged: its

### Features

* **egress:** rewrite a bound request's headers and let a credential set them ([#167](https://github.com/elct9620/kobako/issues/167)) ([d93b6ac](https://github.com/elct9620/kobako/commit/d93b6ac468abb0d27617178a40f0fae90470f436))
* **otel:** keep a run under the span current where it started ([76a82ae](https://github.com/elct9620/kobako/commit/76a82aee0f22220f84d28dbc68923efaec6d23a1))
* **otel:** let a host app name the query keys url.full keeps back ([4f977e0](https://github.com/elct9620/kobako/commit/4f977e07fc6eb440058935ebfc9104a353a1eaaf))
* **otel:** show a recorded run's content as its spans' input and output ([62679ec](https://github.com/elct9620/kobako/commit/62679ecfdd4bcad94d5e7ae44699242395489729))
* **otel:** turn a Service call into an RPC client span ([f9f6523](https://github.com/elct9620/kobako/commit/f9f65234295d9c672e2026f6fefb2090429640e5))
* **trace:** keep a run's content when a sandbox asks for it ([be82a84](https://github.com/elct9620/kobako/commit/be82a84ff01b61c33f13f5edae67d132473ac14f))


### Bug Fixes

* **deps:** move the wasmtime runtime to 51.0.1 for its security fixes ([a8944c0](https://github.com/elct9620/kobako/commit/a8944c0c16881c53b3e8d7f74495c5d242e7960b))
* **io:** refuse an IO.select fileno no int holds ([dd33ea0](https://github.com/elct9620/kobako/commit/dd33ea0262091a3eb8e46884ba2d369a1b2c2827))
* **regexp:** answer a backreference into a nested repeat as MRI does ([bca622b](https://github.com/elct9620/kobako/commit/bca622bbc863a2927da2f075f561249bf95618c3))
* **regexp:** keep a lazy unit's preference between two runs of one unit ([858439a](https://github.com/elct9620/kobako/commit/858439a348d6845e5a503a76a838abd21f5c23cf))
* **transport:** refuse a length its u32 prefix cannot name, rather than cut it short ([a292517](https://github.com/elct9620/kobako/commit/a292517f79277ab39c6050d65afe25eb563c9bcb))


### Code Refactoring

* let a downcall borrow its body, as an upcall does ([beee380](https://github.com/elct9620/kobako/commit/beee38004f2a9f9de9a8a513e228219879645bca))
* **transport:** write a Call and a Run into the message that carries them ([7e6f9c0](https://github.com/elct9620/kobako/commit/7e6f9c0464844ad3d38d217e0ff293b7e775f83b))

## [0.35.0](https://github.com/elct9620/kobako/compare/v0.34.0...v0.35.0) (2026-12-11)


### ⚠ BREAKING CHANGES

* **sdk:** name a process stream's setting Stdio, as std does

### Features

* **guest:** end a process with the status its exit gives ([33f870a](https://github.com/elct9620/kobako/commit/33f870ab7ebdd71f662c18473f30c09f2a856fa2))
* **guest:** run the guest as a process through a main downcall ([832098b](https://github.com/elct9620/kobako/commit/832098bfbf668bef83064c3af8c4d4178ff592be))
* **io:** end a process with abort, as ruby does ([30cf14f](https://github.com/elct9620/kobako/commit/30cf14f314f5b9949b3c153309a9f198b4e0a88c))
* **io:** let the guest read its standard input ([1411e64](https://github.com/elct9620/kobako/commit/1411e64763ecaf8051e6a1ca0fd98c1dd3d5fd62))
* **observability:** carry a process's exit status on its root span ([c865891](https://github.com/elct9620/kobako/commit/c8658911b7010ca065f3d80565a3d4009058b43b))
* **runtime:** let a guest file stand on a host pipe ([37b616b](https://github.com/elct9620/kobako/commit/37b616bb028d0d9a1acb8bedab79d3b245998835))
* **sandbox:** answer a guest's own exit as its status ([ba4bfe4](https://github.com/elct9620/kobako/commit/ba4bfe4a2ee3645f8d8d99f54cefd0922ca81bf7))
* **sandbox:** name the verb that ran an invocation on its Execution ([93c90a1](https://github.com/elct9620/kobako/commit/93c90a1718ef7f321bbf8c6678e8f3ac7193d3b7))
* **sandbox:** run the guest as a process through Sandbox#open ([c48acb5](https://github.com/elct9620/kobako/commit/c48acb521bfa638f1d603906a1a427e4bb2c9c2c))
* **sdk:** run the guest as a process through Sandbox::open ([561941f](https://github.com/elct9620/kobako/commit/561941f726222823730d8bb5d813d293cb3697e6))


### Bug Fixes

* **ext:** raise the host's Errno when a process's pipe end cannot be copied ([18d0d9d](https://github.com/elct9620/kobako/commit/18d0d9d57b8114341c493a79f868fd623c21fb8d))
* **guest:** end a process raising NoMemoryError itself with status 1 ([8703c4b](https://github.com/elct9620/kobako/commit/8703c4b277cb7c25c9d51d4ea3545753b34ab085))
* **guest:** end a process with the status exit and exit! give, as ruby does ([b991dd4](https://github.com/elct9620/kobako/commit/b991dd4d0c88e66eec3ee18ec611b0d68fc76775))
* **guest:** end with the low byte of an [@status](https://github.com/status) past an int ([f782af7](https://github.com/elct9620/kobako/commit/f782af762b705621720d51ae6da5b31d54ece117))
* **guest:** end with the status SystemExit.new and exit give, as ruby does ([134811b](https://github.com/elct9620/kobako/commit/134811b7453d50631ac56c15869e26151d35ef22))
* **guest:** fail a process the memory budget stops as eval fails ([250b7ef](https://github.com/elct9620/kobako/commit/250b7ef2823f25ec043a1e8ae6db75f2bd9a71ca))
* **guest:** read a process's command line as ruby does ([107f6dd](https://github.com/elct9620/kobako/commit/107f6ddc2ce303e987d4ab0ea9b01c0af98b1999))
* **guest:** read an escaping exit's status without asking the script ([4fd320c](https://github.com/elct9620/kobako/commit/4fd320c83dbafb8dc067d25a7d80367787ef2ff1))
* **io:** keep a copy of an IO off a file later opened under its number ([6cf20a4](https://github.com/elct9620/kobako/commit/6cf20a4f687f14522eb253eccf20faa982d44e8b))
* **io:** keep a standard descriptor open once its stream closes, as ruby does ([bc7edcb](https://github.com/elct9620/kobako/commit/bc7edcb471bfae14437bc5fe870a4f1447e66720))
* **io:** let a script close its standard output, as ruby does ([a4343ed](https://github.com/elct9620/kobako/commit/a4343edb95a7e0aa64cd9dc82f64bb6d75eb178d))
* **io:** let the Kernel readers read the files ARGV names, as ARGF does ([26cfa32](https://github.com/elct9620/kobako/commit/26cfa32719f02ed82392ea125cb93bc115c84fea))
* **io:** raise EPIPE from a write to an output the host app stopped reading ([c4c111f](https://github.com/elct9620/kobako/commit/c4c111f4c6fab2f302ab4e2bbd39b68d2a327823))
* **io:** read an exit status through to_int, as CRuby does ([3c15777](https://github.com/elct9620/kobako/commit/3c157776cda987ffe40daa329cad67fad166b686))
* **io:** switch the Kernel readers to a file ARGV names after a stdin read ([9c81c05](https://github.com/elct9620/kobako/commit/9c81c0508ff6fe6a4ed6ffca4fc979d6cdd90d7f))
* **io:** write an error where ruby does, past a closed or rebound $stderr ([99bbb2c](https://github.com/elct9620/kobako/commit/99bbb2c7d4b004788fd4721461b6c4f1df0d028d))
* **observability:** reserve only the keys the host writes on a guest's span ([caab97c](https://github.com/elct9620/kobako/commit/caab97cfc6e8f70cd8d5f99c3c6854276e551773))
* **runtime:** answer a host pipe's writes and polls as a Linux pipe does ([0995e0f](https://github.com/elct9620/kobako/commit/0995e0f221d54e766dc302ff423817b1a6b11edb))
* **runtime:** close a guest's host pipes in a forked child ([bc6cf6f](https://github.com/elct9620/kobako/commit/bc6cf6fd86fc6a23d1b3dd37cd915461eade3530))
* **runtime:** leave a forked child no unmarked end of a process's pipes ([013c103](https://github.com/elct9620/kobako/commit/013c1032e1641665491b2e829b2ed6898edf207b))
* **runtime:** let a Windows host pipe go once the guest closes its read end ([078d28d](https://github.com/elct9620/kobako/commit/078d28de386c51b156778fdcff66316de17ce95b))
* **runtime:** report a host pipe writable only with room for a PIPE_BUF write ([eebb835](https://github.com/elct9620/kobako/commit/eebb835f9662f20ed2a24565623f7d20e4ace962))
* **runtime:** report a host pipe's write end failed once its reader closes ([8d33df2](https://github.com/elct9620/kobako/commit/8d33df2b08f38fd075c9db01c337bb9ae6b0901b))
* **sandbox:** leave a piped stream nil on an ended open's Execution ([a1eaa0a](https://github.com/elct9620/kobako/commit/a1eaa0a0c67447a427eb910a6ec6a8842036ad0b))
* **sandbox:** raise a process's failure from its waiter alone ([d4fc059](https://github.com/elct9620/kobako/commit/d4fc0592063f2c0553ec6c235dee2305e2b6af94))
* **sandbox:** refuse a process argument holding a NUL byte ([c79c87f](https://github.com/elct9620/kobako/commit/c79c87f9c0d03ccb34f820852c7de74dba29bfa8))
* **sandbox:** resolve an open's Extension providers on the caller's Thread ([ddd6f03](https://github.com/elct9620/kobako/commit/ddd6f0306b6dd1aaf56966e451232de601de9ae3))
* **sig:** type each stream of Sandbox#open by the modes it takes ([5b3ca26](https://github.com/elct9620/kobako/commit/5b3ca264ae37b8065e7799ceb64de89c6af2f537))
* **wasmtime:** offer a preview2 write to a pipe only what fits without waiting ([a44471b](https://github.com/elct9620/kobako/commit/a44471b1c978843248e6bac6ae97a37891df1e2d))
* **wasmtime:** read a preview2 stream without waiting on a host pipe ([076dd94](https://github.com/elct9620/kobako/commit/076dd940f54ed1e52937f6561771893b26f4a980))
* **wasmtime:** wait in poll_oneoff on a standard stream not ready yet ([c59fd85](https://github.com/elct9620/kobako/commit/c59fd857f7ef91ab2fab220f3008dec19d0536a4))


### Code Refactoring

* **sdk:** name a process stream's setting Stdio, as std does ([3e2584e](https://github.com/elct9620/kobako/commit/3e2584e6f9f8f65700b74e4048af4080f433e58a))

## [0.34.0](https://github.com/elct9620/kobako/compare/v0.33.1...v0.34.0) (2026-12-08)


### ⚠ BREAKING CHANGES

* **network:** the outbound grant is spelled egress, with no alias. Sandbox#network and Context#network become #egress; the Endpoint, Rules, HttpRule, Credential, Request, Builder, and Connection under Kobako::Network move to Kobako::Egress, and Kobako::Network keeps only Mock. The network:policy and network:credential spans become egress:policy and egress:credential.
* **network:** Mock::with_local_addresses is now Mock::with_interface_addrs, and Kobako::Network::Mock.new takes interface_addrs: in place of local_addresses:. Both take the same addresses, or none for a host that cannot say them.

### Features

* **io:** answer Net::HTTP's request_get, request_head, request_post, and request_put ([aa7c9f7](https://github.com/elct9620/kobako/commit/aa7c9f7fb02685c10f7966b3747e2900b9b23c96))
* **io:** answer Net::HTTP#send_request, as CRuby's net/http does ([9462f76](https://github.com/elct9620/kobako/commit/9462f76418eda885f2032873f0ad6a735730cd50))
* **io:** build a Net::HTTP request of any method, as CRuby's HTTPGenericRequest does ([59a0640](https://github.com/elct9620/kobako/commit/59a0640c9b100a640e4cd89dd6e631558ff753e1))
* **io:** give the guest CRuby's URI, kept to the schemes a guest client speaks ([b18450c](https://github.com/elct9620/kobako/commit/b18450c1d7c1bf36280366b9f74a17f7be2f4252))
* **io:** send TRACE and the WebDAV verbs through Net::HTTP, as CRuby's net/http does ([3637621](https://github.com/elct9620/kobako/commit/3637621c2cb22014ebcee774c6b900eafd82fb48))
* **io:** take a URI where CRuby's Net::HTTP takes one ([83f4ce1](https://github.com/elct9620/kobako/commit/83f4ce1a6ea12a35300ffd872700f0b35bff481b))
* **network:** let a Mock answer a dial with a pair the test holds ([7268c48](https://github.com/elct9620/kobako/commit/7268c484b1e3a6c83ac594263b826609e10b7b9e))
* **network:** let a Mock trust a test's own CA for HTTPS ([42d8e60](https://github.com/elct9620/kobako/commit/42d8e6000f22c22dbd8e7b6e04c177b8c510df10))


### Bug Fixes

* **fork:** let a killed run end as killed once macOS verified a certificate ([aacc67b](https://github.com/elct9620/kobako/commit/aacc67b833f2657ae1332580ad3a887bb192b237))
* **io:** register a scheme as CRuby's uri escapes it ([d07d0c8](https://github.com/elct9620/kobako/commit/d07d0c8d92cf28626b91a8f045dbf834218dff14))
* **io:** send every Net::HTTP verb through request, as CRuby's net/http does ([aeeb25e](https://github.com/elct9620/kobako/commit/aeeb25ef07891762d485564a1894a2dbde976560))
* **io:** start a Net::HTTP session as not started, as CRuby's ([1ada882](https://github.com/elct9620/kobako/commit/1ada88246b4314a0e314bd9febc1f916c24c158e))
* **network:** let a denial refuse what any entry's endpoint allows ([168a460](https://github.com/elct9620/kobako/commit/168a4608e46c4fe5057ef60092a9e8709ffeac60))


### Performance Improvements

* **ext:** name a fixed Symbol without building a String for it ([18295a4](https://github.com/elct9620/kobako/commit/18295a422057eb2cd4851e4c8da77224f4909ff4))


### Code Refactoring

* **network:** name a Mock's own addresses as the stack it stands for names them ([9a8be26](https://github.com/elct9620/kobako/commit/9a8be26dc06618138f07fab713eb16bb98eb52f0))
* **network:** name the guest's outbound grant egress ([1f45462](https://github.com/elct9620/kobako/commit/1f45462167b77adead7474fe62a07dea4126dba4))

## [0.33.1](https://github.com/elct9620/kobako/compare/v0.33.0...v0.33.1) (2026-12-07)


### Bug Fixes

* **filesystem:** find a name an exclusive Bind's folding host made by another spelling ([678a46b](https://github.com/elct9620/kobako/commit/678a46b022a214759bdb38f610a2b2ca2656ec19))
* **filesystem:** reach a directory made through an exclusive mount ([eada1f6](https://github.com/elct9620/kobako/commit/eada1f651b6eb55a303c90b1c5f8b554b0c48ab1))
* **io:** raise what a Filesystem refuses as File.read or File.write closes ([5e89851](https://github.com/elct9620/kobako/commit/5e89851a5b587a13dadb5007a2a483f511cad8a2))
* **runtime:** stand a wait for room in a request body on its queue before moving the request ([38ab633](https://github.com/elct9620/kobako/commit/38ab6330b3cbfeec9a67fe6fd69e64ae1e1f5f09))

## [0.33.0](https://github.com/elct9620/kobako/compare/v0.32.0...v0.33.0) (2026-12-06)


### ⚠ BREAKING CHANGES

* **sandbox:** `Sandbox#stat(:runs_waiting)` and the `:runs_waiting` key of `Sandbox#stat` are now `:waiting_runs`.
* **ext:** a process runs as many Sandboxes at once as it has CPUs, and at least two, where it ran as many as its Threads started; a run past that count waits for one to end, so Services that wait, as on a remote API, now bound how many run at once. A Sandbox#eval or #run made inside a Service or a mount's block, or on another Fiber of a Thread whose run is in progress with no Fiber scheduler, raises Kobako::TrapError saying no guest thread is free while every guest thread carries a run, where it ran. Rescue it, or keep such callers fewer than the guest threads.

### Features

* **bench:** give the micro rows a yielding tool, a string script, and a loopback server ([c8e66a2](https://github.com/elct9620/kobako/commit/c8e66a2227c27a595394db18ae41269dfc78e44d))
* **bench:** let a row report the quantities its step measures ([b572ce7](https://github.com/elct9620/kobako/commit/b572ce7b3ed9b64c4f895d827594d78837126a5f))
* **bench:** measure a new session cold and warm ([4741184](https://github.com/elct9620/kobako/commit/474118470921a7605b0189f1fa16eea309786375))
* **bench:** measure each part of a Code Mode step against plain Ruby ([6003803](https://github.com/elct9620/kobako/commit/600380342e0029985dcb2a7560b8fcbf62241a6f))
* **bench:** measure how soon a runaway script stops ([eda0a51](https://github.com/elct9620/kobako/commit/eda0a51f937a8f35e6d89308bde04d57f46e3bfd))
* **bench:** measure one Code Mode step against CRuby and a fork ([49612a5](https://github.com/elct9620/kobako/commit/49612a555de4a226edeb978aca5d87a2010c53c4))
* **bench:** measure sessions waiting together and running in parallel ([e55e91b](https://github.com/elct9620/kobako/commit/e55e91ba08b312d386d4c9960ccb6ed39994b34f))
* **bench:** measure what a step adds to another as a paired difference ([8415b20](https://github.com/elct9620/kobako/commit/8415b208859824d9c1a6b68ae9476caa57f880d8))
* **bench:** run the attribution tools on the new framework with rake bench:tool ([eace9f0](https://github.com/elct9620/kobako/commit/eace9f0d36bd41fbca85c1208d282bf2d18ef86b))
* **bench:** write the benchmark README from a session's result ([4dae37e](https://github.com/elct9620/kobako/commit/4dae37e363997d43c5355be1367ccfc3596a5e80))
* **ext:** let a Host App set how many guest threads carry a run at once ([cdeaeb3](https://github.com/elct9620/kobako/commit/cdeaeb3b9748a130dac9741dc3293e87bf44601e))
* **ext:** record each call into the Host App's Ruby as a span ([6cf6482](https://github.com/elct9620/kobako/commit/6cf648287e56119ac0a87c7112b7bfe316b25753))
* **kobako:** record sampled runs on the Rust SDK's Execution ([ed31f29](https://github.com/elct9620/kobako/commit/ed31f29dee425435897ca4f71c304ee362d6ec40))
* **mruby:** let a script mark its own spans with Kobako.instrument ([c1871dc](https://github.com/elct9620/kobako/commit/c1871dc86cec0991d2331ca1185a33d81d76d0c1))
* **observability:** let a Host App take back a subscriber it added ([03c579f](https://github.com/elct9620/kobako/commit/03c579fdc2981e78d49ad28d44f0c0ecc7b2d979))
* **observability:** let Kobako.unsubscribe take a subscriber's class ([233f3d4](https://github.com/elct9620/kobako/commit/233f3d40ae665fc29c1dcd81235ced7f77c5d4c5))
* **otel:** have the subscriber's spans read as the semantic conventions name them ([ecac3d2](https://github.com/elct9620/kobako/commit/ecac3d27f8788b1443ee787205cd3ce170512bf3))
* **otel:** let OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS set the known methods ([f03a8ba](https://github.com/elct9620/kobako/commit/f03a8ba1194afa9c7bd0e1cae813df7ac6e27794))
* **runtime:** give a guest's spans a room of their own in a run's record ([b7d3f9a](https://github.com/elct9620/kobako/commit/b7d3f9a217728acd6e324dfc8dd3c70e1499c571))
* **runtime:** give each run a Recorder its tracepoints write to ([5b3a73e](https://github.com/elct9620/kobako/commit/5b3a73ed2e8d78c69b619357116b15e09438d879))
* **runtime:** record a guest's name lookups and TCP connects as spans ([41bbbd3](https://github.com/elct9620/kobako/commit/41bbbd3b8b7cc824d94e511c3d4e11383761d726))
* **runtime:** record each HTTP request a guest sends as a span ([842836d](https://github.com/elct9620/kobako/commit/842836d2317497289927436c22718c912f862d1b))
* **runtime:** record each Service call and its yields as spans ([34f09b6](https://github.com/elct9620/kobako/commit/34f09b6d5bd2e3bab2341192a6844fc1df299324))
* **sandbox:** cap the time a guest runs apart from its whole run ([311c453](https://github.com/elct9620/kobako/commit/311c4538918b7fa1282f9ddfb94525ea7775f367))
* **sandbox:** name a guest span by its label in OpenTelemetry ([3a47519](https://github.com/elct9620/kobako/commit/3a47519ab4a2bf0b6cc96b93568b43ce820f90d3))
* **sandbox:** record sampled runs and hand them to subscribers ([b02d2b3](https://github.com/elct9620/kobako/commit/b02d2b3277d11e2c94a8b0bf7049e8103137de6d))
* **sandbox:** report a run's cpu time and the delays it waited on ([e5a3625](https://github.com/elct9620/kobako/commit/e5a3625083491d3d222dd9378794d56cb458690c))
* **sandbox:** ship an OpenTelemetry subscriber for sampled runs ([5f4d048](https://github.com/elct9620/kobako/commit/5f4d048123725a1a2837e009c1bf4c2399639c29))
* **sdk:** re-export the key an event's payload is carried under ([b30c0a9](https://github.com/elct9620/kobako/commit/b30c0a934b5f0393a5a19714eccde372e95c7b74))
* **tasks:** soak the tests a change touched, here and on Linux ([e57236f](https://github.com/elct9620/kobako/commit/e57236f8440aaa897497ea754ff880ff6136a93b))
* **wasmtime:** record a run's setup and its guest as two spans ([56d3ff5](https://github.com/elct9620/kobako/commit/56d3ff500853aac2d7d61c2b0200418cc381b1ee))


### Bug Fixes

* **bench:** honour a timed-only row and refuse a row no one registered ([c046f1b](https://github.com/elct9620/kobako/commit/c046f1b6422173ffa108b31805270731440a2816))
* **bench:** keep no machine path in a session's result ([45326db](https://github.com/elct9620/kobako/commit/45326dbd145a70889d9d1d5f3b8561cd0876b658))
* **bench:** name each reference and row as a reader writes it ([25f7792](https://github.com/elct9620/kobako/commit/25f7792748403213a462e9c5bc3f053e94d43629))
* **bench:** read a quantity a platform cannot give as unread ([d91751d](https://github.com/elct9620/kobako/commit/d91751d5174971f10a70fa62b48d6b2c40f28462))
* **bench:** read a zero instruction count as no count ([ff628dd](https://github.com/elct9620/kobako/commit/ff628dd8f178fffa6af293e7e8956c01bc74c253))
* **bench:** run the benchmark only where it is meant to run ([6c00c9a](https://github.com/elct9620/kobako/commit/6c00c9a38a25a5fa6feede05951d40584c7037e5))
* **bench:** show a value rounding to the next unit in that unit ([e272901](https://github.com/elct9620/kobako/commit/e272901cb781fdf17b2b9480afca14061f5c8657))
* **bench:** stop the loopback server on Windows too ([a8ab303](https://github.com/elct9620/kobako/commit/a8ab30329a4a7339114ffa184a1386fe7adddb07))
* **codec:** bound what an overlay reserves for a list or a map by a mebibyte ([72364c1](https://github.com/elct9620/kobako/commit/72364c1c89d518e738460880986d4d7bcbfd8434))
* **ext:** build what keeps a wait's exception off Windows alone ([5230657](https://github.com/elct9620/kobako/commit/523065755994d742d2b2af6cb15a99f9275784ea))
* **ext:** count a guest's wait among the runs waiting until it ends ([8c0ea77](https://github.com/elct9620/kobako/commit/8c0ea77c41b814ef17d0318dc9e193823924315b))
* **ext:** end an idle guest thread a run took and gave back unstarted ([c1987a9](https://github.com/elct9620/kobako/commit/c1987a9c8a88cd3db5ed9aebfd57c4bddba8e810))
* **ext:** give a run nested in a callback a task of its own ([077f03c](https://github.com/elct9620/kobako/commit/077f03c4ade4b072f65eabf8db3c61f4e2eb0ced))
* **ext:** give each run on a Fiber its own held exception ([9502eeb](https://github.com/elct9620/kobako/commit/9502eeb0474201f5732ed3d4369bf0ca4a15b9ae))
* **ext:** hand the body of a masked call to its block itself ([ae32056](https://github.com/elct9620/kobako/commit/ae3205610e96e715a188b17041aba67996f447f2))
* **ext:** have a Fiber under a scheduler wait for a guest thread with either gvl ([9d550b6](https://github.com/elct9620/kobako/commit/9d550b6804262ab85a0be2a16f033a9c753c4f40))
* **ext:** have a Ruby Thread wait as Ruby has a Thread wait ([b9cefb3](https://github.com/elct9620/kobako/commit/b9cefb378a48e4fb07a4ce93ec45a897ed85ebae))
* **ext:** have a wait's spin give its CPU to other work on Linux ([e968bdd](https://github.com/elct9620/kobako/commit/e968bdd46d887923269328d1f88c8cf9d19736a1))
* **ext:** hold an interrupt in the run whose guest block it stops ([8214caa](https://github.com/elct9620/kobako/commit/8214caa4a1c00365f0fe80ba16cc759103f6a72e))
* **ext:** hold an interrupt that arrives as a run ends ([e54889a](https://github.com/elct9620/kobako/commit/e54889a058769b3c5f47e146a9decb247ecb09ef))
* **ext:** keep a fixed count of guest threads, a run past them waiting ([eeb9e3d](https://github.com/elct9620/kobako/commit/eeb9e3d3a029a707da5676d0a207883af1ec636f))
* **ext:** keep a Thread running a Sandbox on one native thread ([11393bb](https://github.com/elct9620/kobako/commit/11393bbc6b9755911ac322c9d142d6d05ab76640))
* **ext:** keep which task a Thread carries out on the Thread itself ([896056a](https://github.com/elct9620/kobako/commit/896056a52a16da7ec4b32c9f9a212508aeba7711))
* **ext:** leave a Thread on Ruby 4.0's M:N scheduler as on any other ([35cf8d8](https://github.com/elct9620/kobako/commit/35cf8d887d926c030e0672c99c1439c8b3a98f65))
* **ext:** look up Trace and Network::Mock as the extension loads ([9350b32](https://github.com/elct9620/kobako/commit/9350b32c3e3b9e1259839fe21755983797d864ed))
* **ext:** make a nested run's task before taking the run's task list ([f00eafb](https://github.com/elct9620/kobako/commit/f00eafb4e8b3caa050c46c3c5a0070223a024ddd))
* **ext:** offer a run's sleep to a Fiber scheduler on Windows again ([213c35d](https://github.com/elct9620/kobako/commit/213c35dc8aad6cf26aea71d3d651d94dde51a6d1))
* **ext:** pass a held throw through the Service a guest block returns into ([868f2bb](https://github.com/elct9620/kobako/commit/868f2bb6b07aa4cbb6c955aa53794bfa5e5ab3b3))
* **ext:** pin the Fiber a run is kept under ([af8bc1d](https://github.com/elct9620/kobako/commit/af8bc1d723e71dab547c8b9026be16a9d3011fa3))
* **ext:** read a run's held exception with none of the run's state taken ([466121d](https://github.com/elct9620/kobako/commit/466121d1890c10ce2f9eb2b72232ce88f1ae7ea7))
* **ext:** refuse a run started while its Fiber's run is running its guest ([35878ef](https://github.com/elct9620/kobako/commit/35878efc6ca39ea998a644d734b0c675d5cd8dcf))
* **ext:** take what a real File::Stat and Dir.children answer on each host ([91f9696](https://github.com/elct9620/kobako/commit/91f969681970b7c62b6e4332475358b7d0bbfba7))
* **ext:** take what Ruby woke a Thread for as it waits for a guest thread ([22d9329](https://github.com/elct9620/kobako/commit/22d932900c26baf530adba0c8499f5ec4416a119))
* **ext:** wait for a lock as a Ruby Mutex does when Ruby wakes the Thread ([8c0f815](https://github.com/elct9620/kobako/commit/8c0f8157bd62baab072e8a53ada69d0380596c5f))
* **ext:** wait on outside a run when what Ruby holds raises nothing ([3013946](https://github.com/elct9620/kobako/commit/301394696a75af6f9fed97e56fd926fcf226be9d))
* **guest:** run an instrument block whose payload holds a key it cannot read ([97cd7e4](https://github.com/elct9620/kobako/commit/97cd7e4c300fad632ae273594e2c78585c8e1b9f))
* **io:** define IO::EINPROGRESSWaitReadable and IO::EINPROGRESSWaitWritable ([d1aaa6d](https://github.com/elct9620/kobako/commit/d1aaa6d2442e79dfec2c58bdb6fba806fef46baf))
* **io:** raise EINPROGRESS and EISCONN under their own Errno classes ([f2daa56](https://github.com/elct9620/kobako/commit/f2daa566f66fabe7dbdc3cde8f905c904033f27f))
* **mruby:** keep an instrument block's value when its payload cannot be read ([7bc9663](https://github.com/elct9620/kobako/commit/7bc966334c58071d065ec47bb13c18989e1337c4))
* **net:** answer a refused connect as ECONNREFUSED on macOS too ([04d1f28](https://github.com/elct9620/kobako/commit/04d1f287bb8a06a416383854f9bef0bb6ce37266))
* **net:** end a request body once its request ends ([e76b7da](https://github.com/elct9620/kobako/commit/e76b7dabe31e35d8b79ad3b31da5c9fddb38af66))
* **observability:** close a policy that raises with what it raised ([81615b0](https://github.com/elct9620/kobako/commit/81615b00c12453ce66015effc3083e8b13144812))
* **observability:** close a Ruby callback that ends the run with what ended it ([c176a3f](https://github.com/elct9620/kobako/commit/c176a3f03a82e13283bdd06159f0b7a6084430d0))
* **observability:** close a Service call that ends the run with what ended it ([e8b51b9](https://github.com/elct9620/kobako/commit/e8b51b976e9543835a9842c9de501a4886132195))
* **observability:** close a Service's call with the failure an oversized answer meets ([8e3eaee](https://github.com/elct9620/kobako/commit/8e3eaee1965dd62486fb2a0d035dbc13ecac28f4))
* **observability:** close a Service's yield with how the guest's block ended ([244d9c4](https://github.com/elct9620/kobako/commit/244d9c442ac40e00802b666fd39bb3b7cee4406a))
* **observability:** close a yield with the failure its block's oversized answer meets ([81177fa](https://github.com/elct9620/kobako/commit/81177fa66086595b20b057ef86aef6cde4cdd751))
* **observability:** close a yielding Service's call with the trap its block ended the run with ([bba6aef](https://github.com/elct9620/kobako/commit/bba6aef0a7d4310e94fe32148012dc5ebfbb5e5a))
* **observability:** close an unsupported run's root with the error it raises ([297ca31](https://github.com/elct9620/kobako/commit/297ca317ded7f3d4a740f3240776fe137252d9de))
* **observability:** close the guest's span with how its run ended ([4324fcd](https://github.com/elct9620/kobako/commit/4324fcdeb7d99fff0d70dfea52d428061919079d))
* **observability:** count a guest exit kept only in part as dropped ([fcd1e8f](https://github.com/elct9620/kobako/commit/fcd1e8f152ade6ab284f36ab7fff39d89fce7fa1))
* **observability:** count a guest exit's left-out fields on its span ([c853c67](https://github.com/elct9620/kobako/commit/c853c67faa8e72e76dc5959c533e893f5bcce9fe))
* **observability:** count a guest field with no value that a span leaves out ([6a04b48](https://github.com/elct9620/kobako/commit/6a04b481bf63e5dd07f9a813fafdae087966c5ca))
* **observability:** count a guest span's exception within its exit's 4096 bytes ([22dc620](https://github.com/elct9620/kobako/commit/22dc6202153f51b81e1afa8f0c257a60e8a81143))
* **observability:** have a subscriber's failure be a failed run's cause ([f195106](https://github.com/elct9620/kobako/commit/f195106a9956a78e83b3a010245fe0ddc1e81157))
* **observability:** keep a guest span's label UTF-8 cannot spell, as its fields are kept ([4357390](https://github.com/elct9620/kobako/commit/4357390f243d56d9aa8c79c7e9dd5fc2932cbadc))
* **observability:** keep each guest span field apart, counting the ones the guest cannot read ([a63cf8e](https://github.com/elct9620/kobako/commit/a63cf8e30cf6352d1fa632847fc59af9cb296632))
* **observability:** leave a guest field with an empty key out of its OpenTelemetry span ([e57a68e](https://github.com/elct9620/kobako/commit/e57a68e048950d55c030392e26f41811b044d06d))
* **observability:** name a connect's peer by the address it dialed ([ccdf37c](https://github.com/elct9620/kobako/commit/ccdf37c6e930c6aa5eba5d8efec584f6ec880631))
* **observability:** name every exception in the record one way, keeping a message UTF-8 cannot spell ([41e7fa3](https://github.com/elct9620/kobako/commit/41e7fa35996fe8673958a7f546bf0a5f5130a0be))
* **observability:** raise the run's error where a subscriber's failure names it as its cause ([cdd4690](https://github.com/elct9620/kobako/commit/cdd4690aa315f9baa6ea22b3b197c6ae73f031af))
* **observability:** record a Filesystem failure with no errno as the EIO the guest rescues ([253f6c9](https://github.com/elct9620/kobako/commit/253f6c9ab4fe2d5229978aef029f9be820ca4efb))
* **observability:** record a yield's trap on a Rust Service's call only when the Service fails with it ([07ac252](https://github.com/elct9620/kobako/commit/07ac252c1ade2dbdd738b637f3d38b6ffb195151))
* **observability:** record a yield's trap on a Rust Service's call only when the Service propagates it ([8a9b2bb](https://github.com/elct9620/kobako/commit/8a9b2bb9d6ceb72f29e8f0ae54ad4c8a0c8c81d5))
* **observability:** refuse the aborted key a guest's span would carry ([4b8cc33](https://github.com/elct9620/kobako/commit/4b8cc33e824a34b8626582c9027fd112dceaf559))
* **observability:** warn of a failing subscriber without naming a throw for a kill ([a1ace23](https://github.com/elct9620/kobako/commit/a1ace238d8e968b2be28b67bbe071ec4632788ae))
* **observability:** warn of each subscriber failure the caller cannot see ([ff8c93a](https://github.com/elct9620/kobako/commit/ff8c93a0bd82e398f45002530394638f0fbb9c8b))
* **otel:** keep a signature back where its key is written in percent escapes ([062039c](https://github.com/elct9620/kobako/commit/062039c4c938bbb959c9b5ccf40607fb20d57103))
* **runtime:** ask what ends a wait for a name in lookup inside the wait ([608fa7e](https://github.com/elct9620/kobako/commit/608fa7e640369cb47a648160317f435b73e89ecb))
* **runtime:** close a span where the guest gives its call up ([9018c20](https://github.com/elct9620/kobako/commit/9018c20b7e3f4be6b7661834cc6d8a942824de95))
* **runtime:** count what a wait computes once it wakes as cpu time ([9b1d04b](https://github.com/elct9620/kobako/commit/9b1d04b7c565db9e41251dee26a3b58f3ed636c3))
* **runtime:** end the signals a run within another took as it ends ([2846ad4](https://github.com/elct9620/kobako/commit/2846ad4122ddf992d8aea0dceab0588c8385ded7))
* **runtime:** have a Bind answer for what a Windows volume holds and names ([8ac04ef](https://github.com/elct9620/kobako/commit/8ac04ef24154ba9d7f52695d22e9b820938bca40))
* **runtime:** have a cpu timeout end a long call between its steps ([f61abe7](https://github.com/elct9620/kobako/commit/f61abe7958797061a9cd9a5ce8cc96ddfeaac3ad))
* **runtime:** have a span that outlives its call stand beside what follows it ([e0d1970](https://github.com/elct9620/kobako/commit/e0d1970333bb3ac9d6f511d62ac64aa8a9e6ffd5))
* **runtime:** have each field of a guest's span exit take room in its record ([1a71bc1](https://github.com/elct9620/kobako/commit/1a71bc1468d7b2b5843af0dee816e9aeb1f325cb))
* **runtime:** have every open of a Bind's directory hold one host directory ([2713f84](https://github.com/elct9620/kobako/commit/2713f84af69bec05bb38d5233a087a7351bf91cc))
* **runtime:** keep the host's reason for a run it ends ([2fc391c](https://github.com/elct9620/kobako/commit/2fc391c4fe49b0d318a837aece084ccda432f26a))
* **runtime:** keep the status a request received when the run closes it ([be3a02e](https://github.com/elct9620/kobako/commit/be3a02e6cdeaa924889e42a61b25de4eae2a4017))
* **runtime:** leave a wait inside a pause paused through its looks ([99dd402](https://github.com/elct9620/kobako/commit/99dd40237a25724ade82ad52b593ed98d48bbee0))
* **runtime:** read who is running from the frontend before the thread ([bc5db1e](https://github.com/elct9620/kobako/commit/bc5db1ed43b1448652e5202ef83f9383f1872baf))
* **runtime:** record a failed system call under the class Ruby raises for it ([23d929c](https://github.com/elct9620/kobako/commit/23d929c6190c9beadea09e9d415a069c598f700d))
* **runtime:** stop a run at a host call's return in one order ([09dabce](https://github.com/elct9620/kobako/commit/09dabcebd09fd6b1db80c5d8297159fc4b43c8dd))
* **sandbox:** keep the Host App's own cause on an error that names its verb ([a8da15c](https://github.com/elct9620/kobako/commit/a8da15c4f2793206d7f2c9bf61c5d06341a30b90))
* **sandbox:** raise a trap reworded with its verb without itself as its cause ([c9de481](https://github.com/elct9620/kobako/commit/c9de48118785d08d0fee31eca346f0f3714edb6e))
* **tasks:** build the oracles for a push only when Ruby tests changed ([365a5fd](https://github.com/elct9620/kobako/commit/365a5fd5f55f612634c1a8598c419599a32396d6))
* **tasks:** build the test oracles before a soak starts ([79847ac](https://github.com/elct9620/kobako/commit/79847ac6dd3b48fc6629b91d0c1960ab5c977377))
* **tasks:** copy no build output into the soak's container ([55e7d83](https://github.com/elct9620/kobako/commit/55e7d839f15ce24098ac486bf2f6bad34b863bdc))
* **tasks:** keep what a run soaked on Linux wrote when it failed ([522a99d](https://github.com/elct9620/kobako/commit/522a99d8bcee6a998a6eedea87666124c1108d12))
* **tasks:** let a soak stop a run that ended as its time ran out ([760a3c2](https://github.com/elct9620/kobako/commit/760a3c2ff341a48b9ecf642d72bbcbfe3a46d665))
* **tasks:** let every soak copy find the oracles built before it starts ([9af5a4b](https://github.com/elct9620/kobako/commit/9af5a4be11d0a315f6a7ce18b680324a84148f36))
* **tasks:** run the ext's tests on Linux and macOS alone ([a1ffe1a](https://github.com/elct9620/kobako/commit/a1ffe1ae58667191f8670342e31974af645e7e17))
* **tasks:** soak nothing for a crate that builds only a binary ([8ac9f2d](https://github.com/elct9620/kobako/commit/8ac9f2d426453495cc9777b588daff63f9e3811f))
* **wasmtime:** end a run the host interrupted or gave up on with that reason alone ([2df2c5c](https://github.com/elct9620/kobako/commit/2df2c5cbc0b615ec659f2386bab765264739f97a))
* **wasmtime:** have a listing an error stops answer the error ([fac0cf2](https://github.com/elct9620/kobako/commit/fac0cf2744bfaddc97ce40d1d6f0fa00d88e5c46))
* **wasmtime:** make a preview1 call again once a signal that is not fatal ended its wait ([5c4846a](https://github.com/elct9620/kobako/commit/5c4846affb10e46cbf1c03bbaf55b4c098485a82))
* **wasmtime:** wait again when a preview2 poll's wait ends on a signal that is not fatal ([55a06d7](https://github.com/elct9620/kobako/commit/55a06d7894af3277399ab655e8ebeac0fb65aa51))


### Performance Improvements

* **codec:** check a decoded string's encoding without a call per leaf ([1a3ed89](https://github.com/elct9620/kobako/commit/1a3ed89bee5a41e80fcf37ad108929c495225aeb))
* **codec:** count a short payload's values before scanning its bytes ([d61559b](https://github.com/elct9620/kobako/commit/d61559be89b7f6523692e0ac356ef21c03709df7))
* **codec:** judge a payload of a few kilobytes by its size alone ([1743900](https://github.com/elct9620/kobako/commit/1743900dfb368ee0ed7bf9205e44279a0fc7df70))
* **codec:** judge a short payload by its size unless it can hold a NaN ([4040213](https://github.com/elct9620/kobako/commit/40402132c6620d80c360f2e6c20b41b87ce871cd))
* **codec:** let msgpack intern a decoded Symbol without a Ruby call ([a7653ac](https://github.com/elct9620/kobako/commit/a7653acb7f36ea7f1db41608c7c6525b00a71118))
* **ext:** have a wait spin for a window its thread's last waits size ([fefdf53](https://github.com/elct9620/kobako/commit/fefdf537e4007e3acdca2694d24b20e4c7b6f26d))
* **ext:** let at most half the CPUs spin waiting on a run's other side ([96d8beb](https://github.com/elct9620/kobako/commit/96d8beb450ab00d106ac61b3c41c83a52d1d33d2))
* **mruby:** build guest values straight from payload bytes ([f9e2ff8](https://github.com/elct9620/kobako/commit/f9e2ff8145a4ff9e29e315c17be5debc46120bcf))
* **sandbox:** build no held-run emitter for a run left out of the sample ([0b16e45](https://github.com/elct9620/kobako/commit/0b16e45fc550a77b670bc09f50137c4d136e1a70))


### Code Refactoring

* **codec:** hand each decoded value to an overlay's Visitor ([c977a86](https://github.com/elct9620/kobako/commit/c977a8640c0758bba6332908d606f06aa6836478))
* **codec:** let each endpoint own the value tree it builds ([5e40425](https://github.com/elct9620/kobako/commit/5e40425da286dc2daadfc1201ea2d4520479ce5e))
* **codec:** let Encode and Decode work through the codec's Encoder and Decoder ([5a139bb](https://github.com/elct9620/kobako/commit/5a139bb59e807a33df740d75586fec8127238800))
* **observability:** name the record's parts as their precedents do ([b64da7b](https://github.com/elct9620/kobako/commit/b64da7b0ebfc5f04c3388dc81a2fbd670a303942))
* **sandbox:** name the count of runs waiting `waiting_runs` ([58171be](https://github.com/elct9620/kobako/commit/58171be1044f0c6964dbb8c1e14705a3ef293dde))

## [0.32.0](https://github.com/elct9620/kobako/compare/v0.31.0...v0.32.0) (2026-11-27)


### ⚠ BREAKING CHANGES

* **spec:** Kobako::Filesystem::Tmpfs.new without size: holds 4 MiB and 1025 entries instead of 64 MiB and 16385. Pass `size: 64 << 20` to keep the old room.
* **wasmtime:** a guest no longer reads EINTR from a call its run's deadline or interrupt ended; the run ends there as a timeout or an interrupt.
* **runtime:** a listing, a walk, or a copy up in a run past its deadline or interrupted now answers EINTR mid-way instead of finishing.
* **runtime:** a reader may now take a free directory ahead of a writer already waiting for it, and a trylock fails while any thread waits, so calls on a contended directory land in another order.
* an invocation issuing its 1,000,001st Handle raises Kobako::HandleExhaustedError instead of going on to `2**31 - 1`.
* **runtime:** connection_limit now also counts name lookups, failed dials, and each further address an HTTP request dials, so a run reaches the default 50 sooner; a socket to a new name spends two. Raise connection_limit for a script that needs more.
* a Sandbox whose memory_limit is above 4 MiB, or nil, no longer accepts a guest payload of more than 262144 values; such a payload fails as it does under the default cap.
* **spec:** memory_limit measures the guest's own memory only. A Host App that relied on it to cap host-side buffers caps them through open_connection_limit and open_file_limit instead.
* **memcg:** a run whose start function, global initializers, table growth, or request grow past memory_limit now raises Kobako::MemoryLimitError, growth of several memories and the GC heap adds up, and Usage#memory_peak includes them. Raise memory_limit by that growth to keep the earlier headroom.
* **spec:** a run whose start function, global initializers, table growth, or request grow past memory_limit now raises Kobako::MemoryLimitError, and growth of several memories and the GC heap adds up. Raise memory_limit by that growth to keep the earlier headroom.
* **fork:** Kernel#fork, IO.popen("-") and Process.daemon raise RuntimeError while any Sandbox run is in progress on any Thread, where v0.31.0 forked. Fork before the runs start or once none is in progress, as a preforking server does before it serves, and retry a refused fork after the runs end.
* **spec:** on Windows, a lookup dropped before it answers keeps its place against `open_connection_limit` until the host's query finishes, so a script dropping lookups and asking again at the cap may see `EAI_AGAIN` a moment longer.
* **spec:** `open_file_limit` defaults to 16 instead of 1024. A script holding more files, sockets, or Overlay directories at once raises `Errno::EMFILE` sooner; pass `open_file_limit:` to `Sandbox.new` with the room the script needs.
* **spec:** a script that closes a TCP connection with bytes the peer has not read keeps that connection counted against `open_file_limit` until the peer reads them, so opening another file right away may raise `Errno::EMFILE`; with no open file left, the closed connection resets and its unsent bytes are lost.
* **filesystem:** `Kobako::Filesystem::Bind.new` raises `Errno::EMFILE` or `Errno::ENFILE` when the host is out of descriptors, where it raised `ArgumentError`; rescue `SystemCallError` for that case.
* **spec:** `Kobako::Filesystem::Bind.new` raises `Errno::EMFILE` or `Errno::ENFILE` when the host is out of descriptors, where it raised `ArgumentError`; rescue `SystemCallError` for that case. A path that cannot be opened for any other reason still raises `ArgumentError`.
* **spec:** An Overlay directory over N Bind Layers now takes N of `open_file_limit`, so a script holding such directories open meets the cap sooner; raise `open_file_limit` by the Layers each held directory spans. `Dir.glob` through a directory past the cap raises `Errno::EMFILE` where it answered nothing.
* **gvl:** gvl: :hold no longer serializes guests across Threads. A guest that outlasts one quantum may overlap another Thread's run and use more than one core. A Host App that relied on :hold to run guests one at a time, such as two guests reading and writing one Tmpfs, serializes those calls itself, for example with a Mutex around Sandbox#eval. RUBY_THREAD_TIMESLICE, set before Ruby starts, lengthens the quantum on Ruby 3.4 and later.
* **spec:** gvl: :hold no longer serializes guests across Threads. A guest that outlasts one quantum may overlap another Thread's run and use more than one core. A Host App that relied on :hold to run guests one at a time, such as two guests reading and writing one Tmpfs, serializes those calls itself, for example with a Mutex around Sandbox#eval. RUBY_THREAD_TIMESLICE, set before Ruby starts, lengthens the quantum on Ruby 3.4 and later.
* **spec:** Usage#memory_peak can pass memory_limit by a write's permitted room as well as a network read, at most 68 KiB more per open connection. A Host App that allows memory_peak one read past memory_limit allows that margin too.
* **spec:** a guest's TRACE no longer carries a bound credential's value, where it was swapped in over HTTPS, and its source is not asked. A TRACE with a body raises Errno::EACCES where it was sent; send the body with another method.
* **spec:** a guest's HTTP request whose method is CONNECT now raises Errno::EACCES where it was sent. A script that needs a tunnel or raw bytes opens a TCPSocket to an endpoint declared with protocol: :tcp.
* **spec:** Usage#memory_peak can pass memory_limit by at most one network read per open connection, where it never did before. A Host App that checks memory_peak <= memory_limit allows that margin. Making a socket no longer answers ENOMEM for want of room for its buffers.
* **gvl:** a Service of a Sandbox releasing the GVL no longer takes interrupts the Host App's own Thread.handle_interrupt mask defers; it takes them as that mask allows, as under gvl: :hold. The warning a run releasing the GVL gave on the main Thread is gone.
* **sandbox:** `Kobako::Pool` and `Kobako::PoolTimeoutError` are removed. Share one `Kobako::Sandbox` across Threads instead; a Host App that needs a bound on concurrent runs or a checkout timeout keeps one of its own, such as a `Thread::SizedQueue` or the `connection_pool` gem.
* **vfs:** a guest now holds one preopen, `/`, at descriptor 3, instead of one per outermost Mount named by its path. A Guest Binary built on wasi-libc is unaffected; one that reads a Mount through descriptor 3 directly walks from `/` now, or the Host App mounts its Filesystem at `/`.
* **security:** a Sandbox whose nested mount path passes a host link, at its last name or above it, now fails each run with "stands nowhere: ELOOP" instead of standing where the link leads. Mount the directory the link leads to by its own path instead.

### Features

* **gvl:** hand a run's wait on its guest to the Fiber scheduler ([cace4d4](https://github.com/elct9620/kobako/commit/cace4d4cfb2fb168b2e69ab26b0374e48975e6c2))
* **http:** stream a request body as the guest writes it ([ed2b571](https://github.com/elct9620/kobako/commit/ed2b571820d46b1fdfff577b3c8257fd7c63ce71))
* **sandbox:** count each Sandbox's runs waiting, read through Sandbox#stat ([5cce9fc](https://github.com/elct9620/kobako/commit/5cce9fcdd87907577845b9e5e196ea341858b272))
* **sandbox:** have a fork wait for the runs in progress, or raise where it cannot ([3c33928](https://github.com/elct9620/kobako/commit/3c3392818a0454cfd72fc720560afc32b0a04aa5))
* **sandbox:** remove Kobako::Pool, as Threads share one Sandbox ([f06ee29](https://github.com/elct9620/kobako/commit/f06ee2968231d1fb69334e46a878c42f161520ac))
* **vfs:** preopen the guest's root alone, beneath which every Mount stands ([2a6d18d](https://github.com/elct9620/kobako/commit/2a6d18d78814f0529b15e109bbcd50f8b372e51b))
* **wasmtime:** let a forked child on macOS run Sandboxes on any Thread ([a78375a](https://github.com/elct9620/kobako/commit/a78375a440614eb14dee722365702bb3bab5a23c))


### Bug Fixes

* **bench:** let go of the mount suite's Binds before removing their trees ([0bbf4d7](https://github.com/elct9620/kobako/commit/0bbf4d74fd7a95b19d2e2be117663a9302a0e9fc))
* **ext:** count a run waiting on a fork among a Sandbox's runs waiting ([332665a](https://github.com/elct9620/kobako/commit/332665a276014116232e668d5226706199dcf4e8))
* **ext:** let Ruby count the native memory its objects own ([f9099a8](https://github.com/elct9620/kobako/commit/f9099a89838179471f0e353eed03274575dc7495))
* **ext:** list a guest's thread idle before its caller hears the run ended ([d93f309](https://github.com/elct9620/kobako/commit/d93f309b4a5c60ffb1bb9b169ee91ca531441a05))
* **ext:** raise TrapError for a run the host has no thread for ([034e7ec](https://github.com/elct9620/kobako/commit/034e7ecd12e0aad46a2609f19702100b34c452ca))
* **filesystem:** collect garbage once before Bind.new gives up on descriptors ([effb018](https://github.com/elct9620/kobako/commit/effb018ca5205937d5f720ffb0abfb4a62afcbaa))
* **filesystem:** keep a Ruby Filesystem's directory listing as the VFS asks first ([5118802](https://github.com/elct9620/kobako/commit/5118802b71bbbe04f68d6f21dde91af13e877d0b))
* **fork:** drop the Binds' kept directories before a fork goes on ([c13dde5](https://github.com/elct9620/kobako/commit/c13dde5d3a38f85de8b0ad19b93c74012a884682))
* **fork:** raise for a fork while any run is in progress ([5dc6ee6](https://github.com/elct9620/kobako/commit/5dc6ee61837207681b0612ba9f63bd6cec1ae5cc))
* **guest:** free the lists the host hands the guest once they are read ([5830b96](https://github.com/elct9620/kobako/commit/5830b96ddd1c4cb31a73b6ba770f42eeabf4d09e))
* **gvl:** end a guest's thread left idle for ten seconds ([be70303](https://github.com/elct9620/kobako/commit/be70303952e19e994e00e9ab92c66e4a6b524a57))
* **gvl:** hand the GVL over each quantum while a run keeps it ([1e0d828](https://github.com/elct9620/kobako/commit/1e0d82802dbf1794744c2c724e013428bf4ca012))
* **gvl:** have a run on a Fiber a callback starts hold locks as that run ([723db42](https://github.com/elct9620/kobako/commit/723db4236131c95f140bef07e583e014e2ac8168))
* **gvl:** have the run's caller mark what the run pinned, rather than root it ([001c09f](https://github.com/elct9620/kobako/commit/001c09fc6c4272b92b843d138e4c39c9250fc614))
* **gvl:** hold what Ruby delivers while the guest runs, in either mode ([12b3067](https://github.com/elct9620/kobako/commit/12b306780be7bcbcce013d05d635c10b5cd47888))
* **gvl:** judge a run on another Fiber of the Thread as CRuby's Mutex does ([e63a23f](https://github.com/elct9620/kobako/commit/e63a23fcb5fbc2b6c28072c9e8122497f924eb06))
* **gvl:** keep a Service's throw on its target past Ruby the run calls ([a4cffb7](https://github.com/elct9620/kobako/commit/a4cffb72a1b118a69abf461946d0675864961300))
* **gvl:** run each guest on a thread of its own, served by its caller ([7710c21](https://github.com/elct9620/kobako/commit/7710c212552415eaa4dd683d54e20d5aad89de26))
* hold every guest payload to the Codec's own 262144 values ([f5ba51d](https://github.com/elct9620/kobako/commit/f5ba51dc682e4afefdee9023186ce85367c6c293))
* hold one invocation's Handle table to 1,000,000 entries ([7f37f5b](https://github.com/elct9620/kobako/commit/7f37f5b70b1c9befd45ea5913eac2efb8f290e09))
* **memcg:** charge every growth from the run's Store past what the binary declares ([44c7a8b](https://github.com/elct9620/kobako/commit/44c7a8bdc444b96a5d34a137a72b4e2f3c292d80))
* **net:** declare close on every request the proxy sends ([0ef6aa1](https://github.com/elct9620/kobako/commit/0ef6aa12eb1c5497e098570cdaf51c6b7cf7495e))
* **net:** move each request on the thread that waits for it ([425f82a](https://github.com/elct9620/kobako/commit/425f82abc5fc0b78774d0ae4e448a13a547bac29))
* **net:** shut a connection down as its exchange lets it go ([054e70a](https://github.com/elct9620/kobako/commit/054e70a2f467688297a9c640efb55cbd27e0553b))
* **runtime:** answer a name no DNS query carries before the lookup holds it ([6b50f3a](https://github.com/elct9620/kobako/commit/6b50f3ad92fc0557f9485cc517b4931e2ea0a11a))
* **runtime:** append through a Windows Bind in one step ([bcc692b](https://github.com/elct9620/kobako/commit/bcc692b788ea86e79af5416344c991c1ccc992f9))
* **runtime:** count only the guest's descriptors against the open-file cap ([b0deca2](https://github.com/elct9620/kobako/commit/b0deca26519684729f37bf288a6a40f28968f9d0))
* **runtime:** let a TCP socket hear a reset that follows its peer's FIN ([dac6ecb](https://github.com/elct9620/kobako/commit/dac6ecba588867e734e7797f4153e54a659edbe2))
* **runtime:** let the process's open connections start unbounded ([55c03c5](https://github.com/elct9620/kobako/commit/55c03c51e10ebab0415ace38640c8595f86a321f))
* **runtime:** promise a reset past the peer's FIN no sooner than a write ([5de137c](https://github.com/elct9620/kobako/commit/5de137c94efad7aa69f5486af099d2da5f72f699))
* **runtime:** reach a Windows Bind entry by any spelling its host folds ([0a38543](https://github.com/elct9620/kobako/commit/0a38543c42c73a8b0e9557f205ef663f925bf670))
* **runtime:** read a Windows Bind's link as a guest path ([f1f04f6](https://github.com/elct9620/kobako/commit/f1f04f689d2da83f148b741a2a4abdf232d161f1))
* **runtime:** remove a Windows Bind's link to a directory as itself ([f200e1e](https://github.com/elct9620/kobako/commit/f200e1ef157d1b12cc71c0f5efba42745a8e0738))
* **runtime:** serve a directory lock's waiters in turn, as Linux's rwsem ([4ab9bd0](https://github.com/elct9620/kobako/commit/4ab9bd0e2e134ce10a1bd87f3d4924e2acc4c8e5))
* **runtime:** spend connection_limit before each lookup and dial leaves the host ([f958a44](https://github.com/elct9620/kobako/commit/f958a44ad39b9b3870685fbe23d911f4c4c3fe33))
* **runtime:** stop a listing and a copy up between steps once the run is to stop ([b2aebca](https://github.com/elct9620/kobako/commit/b2aebca6a83499b4659c95be17a2f68202932d74))
* **runtime:** watch a socket for room only while a writer found none ([b7e1c4d](https://github.com/elct9620/kobako/commit/b7e1c4d9bcf53e8050dee44d7e68f726055a56ed))
* **sandbox:** refuse a run another Fiber starts while one on its Thread waits ([582795b](https://github.com/elct9620/kobako/commit/582795b80995fe94839e23462a5806ba6fd4f1f9))
* **sched:** let a wait go on through a wakeup that raises nothing ([cf7f484](https://github.com/elct9620/kobako/commit/cf7f484ca645be1a0c64b0f9530b6e39034d3db3))
* **sdk:** compile a Sandbox's snippets outside its registry lock ([023f647](https://github.com/elct9620/kobako/commit/023f6470b8036f89b444e461128d6dfc84b0e9f1))
* **security:** refuse a nested mount whose path passes a link ([71abead](https://github.com/elct9620/kobako/commit/71abead05818696ef9a2e2b9082bb871087cfa34))
* **test:** build the Rust oracles once before parallel_tests starts its processes ([5fe2bab](https://github.com/elct9620/kobako/commit/5fe2babf0586207e3dfbc20f52d1fc98b460d6bb))
* **test:** fail the Ruby suite when parallel_test selects no file ([11120e1](https://github.com/elct9620/kobako/commit/11120e16a42af051118c61edfee181ae5febcac3))
* **test:** let parallel_tests find the suite's files on Windows' command line ([12063ec](https://github.com/elct9620/kobako/commit/12063ec145342d1b0625c1d033c377e26d85937f))
* **test:** let Windows find the Ruby suite's files again ([0066ac9](https://github.com/elct9620/kobako/commit/0066ac91274aac6b3677ff98f2359576bf9504af))
* **test:** measure the GVL quantum once the guest's write returned ([98c3f3c](https://github.com/elct9620/kobako/commit/98c3f3cde94c89c6d85f5745ca01ba9d65a930cf))
* **vfs:** climb out of the walk's own Filesystem mounted again ([1cf46c2](https://github.com/elct9620/kobako/commit/1cf46c2ba61af87631208ae2aed0471b419bb531))
* **vfs:** keep each Filesystem's moves to the walks on it ([42062b9](https://github.com/elct9620/kobako/commit/42062b9c2f22e00f6317fa92ebd6abe2b3fd76b0))
* **vfs:** wake a name's waiters and a move's readers when a panic unwinds ([515343c](https://github.com/elct9620/kobako/commit/515343c71075517c7c4b9a05624df2ef733b62bc))
* **wasmtime:** answer random_get a page at a time into the guest's buffer ([d55aa1d](https://github.com/elct9620/kobako/commit/d55aa1da4082902e3b3f6b664b64ac50ee25d9b0))
* **wasmtime:** ask the OS for a permissive guest's entropy on each draw ([fcfaca4](https://github.com/elct9620/kobako/commit/fcfaca49d0067d1d372e24e680004d04cd0f41ee))
* **wasmtime:** end a run as a host call returns once the run is to stop ([f5840c6](https://github.com/elct9620/kobako/commit/f5840c687f91d18fb01bb426d577f9c4e208b277))
* **wasmtime:** fail a refused growth as memory.grow does, not by ending the run ([8cd50be](https://github.com/elct9620/kobako/commit/8cd50bed12c18ea0b906b3e2fe1d6310194e34f2))
* **wasmtime:** stop a guest that only computes once its run takes a fatal signal ([32990b6](https://github.com/elct9620/kobako/commit/32990b63cd6ae16c5d8a0e473a218d46d29c8919))


### Performance Improvements

* **gvl:** spin before a guest's thread sleeps waiting for the next run ([5719de5](https://github.com/elct9620/kobako/commit/5719de5110e03563dbca6df4e7bf487b58de8c20))
* **test:** build the Rust oracles into the ext's target directory ([002e594](https://github.com/elct9620/kobako/commit/002e594eb5deea86fa5380e21a1c9433cb98a291))
* **wasmtime:** cache compiled Guest Binaries on disk on Windows too ([76ca86e](https://github.com/elct9620/kobako/commit/76ca86e3aab83d239e1d0b4ebbcd21e2aec14bf3))


### Documentation

* **spec:** bound what the host holds for a run by counts, not its memory ([7d13f7e](https://github.com/elct9620/kobako/commit/7d13f7e710468ee2c41f8f2d9a34995088584c14))
* **spec:** charge a socket's buffers as they fill, past the limit by one read ([066bbb7](https://github.com/elct9620/kobako/commit/066bbb73073da88e557f73067c1e1629fdee92b6))
* **spec:** count a connection still closing as an open file of its invocation ([6c0a1c2](https://github.com/elct9620/kobako/commit/6c0a1c2bd261e79a7681b8f603d27b4240490f05))
* **spec:** count a run's memory from its Store, past what the binary declares ([c85722d](https://github.com/elct9620/kobako/commit/c85722d6c630d5bf5dce0a3702f575e5016c6667))
* **spec:** count each host directory an Overlay holds against the cap ([c38a813](https://github.com/elct9620/kobako/commit/c38a8131fae81c643d69ab04d84d9ed36520e198))
* **spec:** default the open-file cap to what leaves the Host App room ([82561d8](https://github.com/elct9620/kobako/commit/82561d8336a0b4d02ad488430a49a73f2517694b))
* **spec:** hand the GVL over each quantum while a run keeps it ([412cec6](https://github.com/elct9620/kobako/commit/412cec6e0f5502acb19a8c9b1f8fb858667caf19))
* **spec:** hold 4 MiB in a Tmpfs given no size of its own ([3d94256](https://github.com/elct9620/kobako/commit/3d94256ecedee7de6592ba6d1a47fea9cc8b2e6c))
* **spec:** hold a cancelled lookup's place until the host's query ends ([3c21b80](https://github.com/elct9620/kobako/commit/3c21b80790663bb6bdd430a62c38fd9f00cb4404))
* **spec:** keep a credential and content out of a TRACE ([6a3ea2b](https://github.com/elct9620/kobako/commit/6a3ea2b0a70ecfc7b4a292c77d0fe847932826b6))
* **spec:** keep the room an output stream permits, its memory counted ([d2c2254](https://github.com/elct9620/kobako/commit/d2c2254fa4905685ae35063cc47e0caaa2c51e70))
* **spec:** make a Bind while the host is out of descriptors as Dir.new does ([4d2d11b](https://github.com/elct9620/kobako/commit/4d2d11bcd5e365085ce9b551025f7b0d7d998b03))
* **spec:** refuse a CONNECT request unsent ([7852298](https://github.com/elct9620/kobako/commit/785229802adf81a7c3264b79e9eee88a5bdcb02d))

## [0.31.0](https://github.com/elct9620/kobako/compare/v0.30.0...v0.31.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **errors:** rescue Kobako::GuestBinaryNotFoundError in place of Kobako::ModuleNotBuiltError.
* **errors:** read SandboxError#class_name, ServiceError#class_name, and BlockError#class_name in place of #klass.
* **pool:** Kobako::Pool.new takes size: in place of slots:.
* **network:** open_connection_limit bounds what one invocation holds open at once, not what all of a Sandbox's invocations hold together.
* **network:** Kobako::Network::Endpoint, HttpRule, Credential, and an entry's endpoints raise TypeError for text neither a Symbol nor a String, and Sandbox#install raises TypeError for a depends_on that is not an Array of them, where each was accepted through to_s or failed later.
* **sandbox:** Sandbox#run raises TypeError for a Hash key or a reflective object it cannot carry, and ArgumentError for an argument nested past the wire's depth, where it raised Kobako::SandboxError; a rescue of Kobako::SandboxError around #run no longer catches them.
* **sandbox:** Sandbox#bind and Context#bind given a path that is no Symbol or String raise TypeError instead of ArgumentError, and Sandbox#network and Context#network given such a name raise TypeError instead of registering it under its to_s. Pass the name as a Symbol or String.
* **sandbox:** a bind, mount, network, preload, flag, or install after the first invocation raises FrozenError instead of ArgumentError; an argument of the wrong class to preload, flag, install, a run's keyword keys, Sandbox.new's caps, or Pool.new raises TypeError instead of ArgumentError; a cap Integer past what the host counts, or a deadline past what it times, raises RangeError; Sandbox#eval raises TypeError or ArgumentError instead of Kobako::SandboxError for source it refuses. Rescue the new class, or StandardError to cover both versions.
* **transport:** a Guest Binary built against ABI 5 is refused at construction. Rebuild it against kobako-core, whose export_guest! emits the new names.
* **options:** SandboxOptions no longer defines PROFILES or GVL_MODES, and no longer refuses an unknown profile or mode itself; Sandbox.new still refuses both with ArgumentError.
* **options:** SandboxOptions no longer defines the DEFAULT_* constants, and SandboxOptions.new requires every option; a Sandbox's defaults are unchanged and readable through Sandbox#options.
* **runtime:** `memory_limit` now bounds the guest's `memory.grow` and what the host holds for the run together, where a Filesystem written in Ruby had its directory listings counted against a limit of their own. A run that grew close to `memory_limit` and listed a large directory may now raise `Errno::ENOMEM` in the guest or `Kobako::MemoryLimitError`, and `Usage#memory_peak` includes the listings. Raise `memory_limit` by what those listings hold to keep the earlier headroom.

### Features

* bound a guest's connections per Sandbox, per run, and per process ([7a4f869](https://github.com/elct9620/kobako/commit/7a4f8692cbc788a23c582b90112cd0275739d496))
* **filesystem:** let a Host App mark a Filesystem only the guest changes ([b7e0c81](https://github.com/elct9620/kobako/commit/b7e0c81b7338bd16243a9157de5c8194227b95c8))
* **io:** give a script Addrinfo and its lookups ([e7b9b3c](https://github.com/elct9620/kobako/commit/e7b9b3c2773d4917b11a3c38084317ad1929049b))
* **io:** give a script's TCPSocket setsockopt and getsockopt for SO_KEEPALIVE ([34948a5](https://github.com/elct9620/kobako/commit/34948a529ad8bf141ed5a6862851fc61ea2e53f8))
* **io:** let a script connect with Socket.tcp ([417d63a](https://github.com/elct9620/kobako/commit/417d63ac33e4ba6fe7f43df690d947a5a73714ba))
* **io:** let a script pack socket addresses and read a socket's ends ([89037f9](https://github.com/elct9620/kobako/commit/89037f9ae7f7507bab62f6dc56ecc528fb9d3295))
* **io:** let a script read a socket by byte, by character, and past its buffer ([a0b613a](https://github.com/elct9620/kobako/commit/a0b613acaee61132d4cf109edf28efb414216abc))
* **io:** let a script read and write a socket without waiting ([92145bc](https://github.com/elct9620/kobako/commit/92145bcd51b42d0da1383b9bf436f6eb7b2617f5))
* **io:** let a script set IP_TTL and a UDPSocket's options ([e049750](https://github.com/elct9620/kobako/commit/e0497503dd91e9460fc97f6aaf56cf97b7d89a0f))
* **io:** let a script shut a socket's sides, as CRuby's ([26de1bf](https://github.com/elct9620/kobako/commit/26de1bf311e82958312cf2b43021578e9e20c837))
* **io:** let a script tune TCP keepalive timing and buffer sizes ([662e5cd](https://github.com/elct9620/kobako/commit/662e5cdcd39dd597c99f5752d958f92c15a60eb6))
* **io:** let a script wait on one IO to read or write ([ce0d39c](https://github.com/elct9620/kobako/commit/ce0d39c452f7b2a1fea5bec3d7622094fca1c818))
* **io:** let a script's TCPSocket send through BasicSocket#send ([208a572](https://github.com/elct9620/kobako/commit/208a572b8cdca0270838dca98879aa2261d19f05))
* **io:** make TCPSocket an IO and wait on any IO with IO.select ([d21375b](https://github.com/elct9620/kobako/commit/d21375bbf73a5745e7d5fff57c40dbde5aacd0ad))
* **io:** match patterns and change the working directory through Dir ([72cca2c](https://github.com/elct9620/kobako/commit/72cca2c400c20f6cb52d7fb0e4589fd366bf0878))
* **io:** name the socket constants CRuby does, and wait as IO#wait does ([fb758d7](https://github.com/elct9620/kobako/commit/fb758d7d3cf950f2cb69c6daa1b3a235e6352e6e))
* **io:** read a file's lines by its name through File.readlines and File.foreach ([84db4d8](https://github.com/elct9620/kobako/commit/84db4d81064a1f8d03dd1cbca45ba4abf3566bb4))
* **io:** stream a Net::HTTP body and answer CRuby's request helpers ([60bad53](https://github.com/elct9620/kobako/commit/60bad537c7ffe8327de3e3a4d75e198dc183ca85))
* **kobako:** name which mistake an Error::Argument refused ([43dfd57](https://github.com/elct9620/kobako/commit/43dfd5711a8250075524fa9f1fc003102e928c76))
* let an http endpoint's rules and policy(:request) judge a script's HTTP requests ([9c28d96](https://github.com/elct9620/kobako/commit/9c28d969acdf1b811e4abbf4ba31f845b9013c3f))
* **network:** hand a Sandbox a Mock network from Ruby ([f49ab1d](https://github.com/elct9620/kobako/commit/f49ab1d402dd09fafa189e3c5effa6e88f3966d1))
* **network:** route and refuse a Mock's dials by protocol, UDP included ([9e8b44d](https://github.com/elct9620/kobako/commit/9e8b44d425db205fe0bb2faccca0782acf1e1b4e))
* open TLS for a script's Net::HTTP with use_ssl, ended on the host ([681f6b8](https://github.com/elct9620/kobako/commit/681f6b8145751a94345c61ed241d143928034406))
* **pool:** deprecate Kobako::Pool ahead of its removal ([947b8e8](https://github.com/elct9620/kobako/commit/947b8e8a80c4eca19696513672c7171c5ba21069))
* reach a loopback server an http endpoint names through Net::HTTP ([a88d0a3](https://github.com/elct9620/kobako/commit/a88d0a395bdd8c34c99189fc4e6508f465e10b3b))
* **runtime:** answer the guest's network from a table a test writes ([b3aba65](https://github.com/elct9620/kobako/commit/b3aba650760b8cff3113341500fa414b17f4dd76))
* **runtime:** end a guest's HTTPS on the host, trusting the OS's own store ([5809be2](https://github.com/elct9620/kobako/commit/5809be20fb1127f29811e97062e68cfb11972b82))
* **runtime:** hold a socket's hop limit, and a UDP socket's buffer sizes ([8cf7385](https://github.com/elct9620/kobako/commit/8cf7385474c9ef569a4fee7d025cc5887fe8bb8a))
* **runtime:** hold a TCP socket's keepalive probes and buffer sizes ([a435964](https://github.com/elct9620/kobako/commit/a435964d9d61fcfec7435061b230367008a25fc9))
* **runtime:** hold a TCP socket's keepalive setting for its host socket ([4562f51](https://github.com/elct9620/kobako/commit/4562f510685a92ae02050674968679e15171b637))
* **runtime:** make a Filesystem from its kind without wrapping it first ([e7eb8a0](https://github.com/elct9620/kobako/commit/e7eb8a00a37794226edce2aa7f1bdcab2ef6790b))
* **runtime:** swap an entry's credential into a request bound to its own endpoints ([4b64ccb](https://github.com/elct9620/kobako/commit/4b64ccb61bcae18907bf424d2539052e9588875e))
* **sandbox:** warn once when a run releasing the GVL runs on the main Thread ([9be6583](https://github.com/elct9620/kobako/commit/9be658368a72812017bd3f883eec94f0b14a3cd0))
* **sdk:** let a Rust mount with a policy keep the access it is given ([3d10278](https://github.com/elct9620/kobako/commit/3d102786f481d1e832c262b05e62616da4f8be28))
* swap a #network block's credential into a script's bound HTTPS requests ([370402b](https://github.com/elct9620/kobako/commit/370402b609501837dfd702a8c05182a4a2903bad))
* **transport:** carry the Guest ABI in the Canonical ABI's core shape ([34b9560](https://github.com/elct9620/kobako/commit/34b956001a05e15fe29febd7098b2ceb054e1bab))
* **transport:** spell once the names a Panic carries that a Frontend reads ([d1fb291](https://github.com/elct9620/kobako/commit/d1fb291082abcc376fc17d2f53b2e7d69dbf5da2))
* **wasmtime:** stand the standard streams over preview2 streams ([768ba2b](https://github.com/elct9620/kobako/commit/768ba2b608e09915b3399108ffcca0d163004177))


### Bug Fixes

* **codec:** charge a map's NaN keys for the comparisons they cost a host ([62eead4](https://github.com/elct9620/kobako/commit/62eead43663705a16e78e00740ed73e79a3be76f))
* **core:** take no room for an empty list the host lowers ([f2fac23](https://github.com/elct9620/kobako/commit/f2fac236de645f69e479fa5bff97979005e344eb))
* **deps:** require a msgpack that sizes a container by its bytes ([a7d6a00](https://github.com/elct9620/kobako/commit/a7d6a008086412d4a30f14d41ab8c92bf6c1b02b))
* **ext:** fail a read whose Ruby Filesystem answers more than it asked ([5cfa780](https://github.com/elct9620/kobako/commit/5cfa780f47433370b5e9951a112153617d8a150d))
* **ext:** keep a host interrupt with the call it reached, on every exit ([886b6cf](https://github.com/elct9620/kobako/commit/886b6cf3f2eda2a589ee0cc40b6e19430a068706))
* **ext:** raise what a Ruby Filesystem's exclusive? raises from its mount ([6833e56](https://github.com/elct9620/kobako/commit/6833e56b2a9cb039c4893c0733a3976960754c50))
* **ext:** read an Errno class the one way for a Filesystem and a Mock ([b7d2a41](https://github.com/elct9620/kobako/commit/b7d2a4117ac2f7451589227fca92ba17c6ef89bb))
* **ext:** refuse a block called past its frame as a local jump, in one place ([04e4095](https://github.com/elct9620/kobako/commit/04e40953a9fe5fe8bcc5a94b2d6c4a0989a4b0c6))
* **ext:** refuse an endpoint object's port out of range as an argument error ([85e7c1d](https://github.com/elct9620/kobako/commit/85e7c1d9d98c0d9876111f823667964c0454be28))
* **ext:** take a duck-typed endpoint's defaults and an IPAddr address ([09a6830](https://github.com/elct9620/kobako/commit/09a6830c43beafc68287e2c9977053468d941126))
* **guest:** say a guest supports no block, as the glossary words an Unsupported ([3aa9a78](https://github.com/elct9620/kobako/commit/3aa9a7844780ba095fa2d197c3ab1a163a33dce6))
* **http:** answer a request whose name has no address with DNS-error ([295fe03](https://github.com/elct9620/kobako/commit/295fe036232e9256b2b3ce49f46168a51ce3f7e2))
* **http:** refuse an outgoing body finished with trailers ([c3c8f1b](https://github.com/elct9620/kobako/commit/c3c8f1b3b6277865f119c04065109a8cb4e1ab76))
* **http:** send the trailers an outgoing body finishes with ([7792bcc](https://github.com/elct9620/kobako/commit/7792bccbedff4758b2ec85bae344c45769997518))
* **io:** answer a directory as its own dot only where CRuby's glob does ([cc79d28](https://github.com/elct9620/kobako/commit/cc79d282c8b45fc0cd2c08a1eb74d5fb81a164b2))
* **io:** answer a script's Net::HTTP edges as CRuby's does ([9818770](https://github.com/elct9620/kobako/commit/98187708a1a003a9b3b32487f6a8a55f1ef171c2))
* **io:** answer a script's socket addr at the guest's own virtual address ([6e8891a](https://github.com/elct9620/kobako/commit/6e8891a9b242849f1d1d9cea825ab47480b69b0e))
* **io:** answer a script's socket edges as CRuby's IO does ([13bc15a](https://github.com/elct9620/kobako/commit/13bc15a324a58afaa139537b7739ead676f718f0))
* **io:** answer a socket's read and write edges as CRuby's ([05521aa](https://github.com/elct9620/kobako/commit/05521aaa5dda7d5f652328768ec2543546285701))
* **io:** answer a UDPSocket send with no peer EDESTADDRREQ before a shut side's EPIPE ([c6cb8c8](https://github.com/elct9620/kobako/commit/c6cb8c8cca6820e2ecdd846ae1981578152f37dc))
* **io:** answer each status with the class CRuby's net/http names ([26e8a52](https://github.com/elct9620/kobako/commit/26e8a529e94057516f035c330573ab3f9eab89c3))
* **io:** answer each stream call with its own error, as CRuby's ([9f54696](https://github.com/elct9620/kobako/commit/9f54696635a4a0026c2555fcc6d0b6ab64b266e4))
* **io:** ask a socket for its options as every other socket call does ([dbdd99a](https://github.com/elct9620/kobako/commit/dbdd99aee80f0f0a7fec7079e65dfec7a83ee2fe))
* **io:** call into the script before any selected socket waits ([7bf9c24](https://github.com/elct9620/kobako/commit/7bf9c24a15c3009197c6820b1bd63fb04b8422cb))
* **io:** check a socket call in the order CRuby's does ([6309c26](https://github.com/elct9620/kobako/commit/6309c261a322dbc19fe6e2c09849a27a5969cd4d))
* **io:** collect every address a name leads to and quote the host as written ([354b276](https://github.com/elct9620/kobako/commit/354b276126c870b9c17a8195ec47566b61db8cef))
* **io:** convert a number a file or socket call takes through to_int ([3da8767](https://github.com/elct9620/kobako/commit/3da8767e53b6c5d759b5a891357c6a3fe50ba01b))
* **io:** convert a send's message, destination, and flags as CRuby's send does ([e0546d6](https://github.com/elct9620/kobako/commit/e0546d6701106eb6950ba3f3609d2e9fb242d96f))
* **io:** convert a socket call's arguments as CRuby's does ([583e84b](https://github.com/elct9620/kobako/commit/583e84bd02f62ff8fdc92843d8576279b4d049c5))
* **io:** drop the carriage return before a chomped newline ([382696f](https://github.com/elct9620/kobako/commit/382696f2227b14169e3b22bca6875e6960e42b3a))
* **io:** hand a Net::HTTP body to a destination as net-http does ([5a6a14b](https://github.com/elct9620/kobako/commit/5a6a14b181d38850f33cf0a836538c529c8f1f01))
* **io:** hold the guest's IO writers to CRuby's ([584781c](https://github.com/elct9620/kobako/commit/584781c75c9608b1448a56f078f5b563fe78d599))
* **io:** judge a lookup's family and flags in glibc's turn, and name IO's events ([fe19590](https://github.com/elct9620/kobako/commit/fe195909dfd348bf84e42464b0e9daad90872173))
* **io:** judge a UDP send's named peer by its spelling, and advice first ([17aa7c3](https://github.com/elct9620/kobako/commit/17aa7c3c1cac7f53cd04fa25750b75cbb22bce59))
* **io:** keep a socket's number and shut sides in the guest ([0e117f2](https://github.com/elct9620/kobako/commit/0e117f2956dfbc62535e1af8341d36078407e5db))
* **io:** leave File::Stat#&lt;=&gt; undefined, as a report it cannot order ([92dfbe0](https://github.com/elct9620/kobako/commit/92dfbe08d519ebc10cdaaadaac32478d287203e0))
* **io:** leave File::Stat#== undefined, as a report it cannot equate ([b517765](https://github.com/elct9620/kobako/commit/b517765f593dd84e5038e0a20eb8f16673ad83fa))
* **io:** let a UDP socket with no peer wait and keep its shut sides, as Linux's ([04f24de](https://github.com/elct9620/kobako/commit/04f24deed23192982bc271efccf36590bd2abc94))
* **io:** let the host judge a script's bind, as CRuby names it ([0ec0f80](https://github.com/elct9620/kobako/commit/0ec0f805b8a0c6caed0e4c7c25dd99c5cdaffd07))
* **io:** make UDPSocket an IO that IO.select waits on ([1cba17b](https://github.com/elct9620/kobako/commit/1cba17b7f2f7d7da626534bb9a1beed710741503))
* **io:** match a glob pattern by whole characters and its own spelling ([d1699c6](https://github.com/elct9620/kobako/commit/d1699c6d6f5584eb0873baebea358fe4f5cfd326))
* **io:** open a socket with a block as CRuby's IO.open does ([e6938fe](https://github.com/elct9620/kobako/commit/e6938fee87118570aa3027ac8f1257eb14b4d841))
* **io:** raise a Net::HTTP request body's failure as the Errno its code names ([3c3f7c7](https://github.com/elct9620/kobako/commit/3c3f7c7dce629efecb903b8a1b1bfc6f68adf053))
* **io:** raise EOPNOTSUPP for a socket failure WASI names no code for ([f019fdc](https://github.com/elct9620/kobako/commit/f019fdcc34d7e36f5dc57007f776201140475b9a))
* **io:** raise Errno::ENFILE for a host out of open files in system ([894f8b2](https://github.com/elct9620/kobako/commit/894f8b253d29db6bddad205be45a94327e35f2e5))
* **io:** raise IOError for a closed UDPSocket's connect and bind before any lookup ([b733892](https://github.com/elct9620/kobako/commit/b73389265149c5a3c87c63eb46e9d3c735b77651))
* **io:** raise IOError for a closed UDPSocket's send before any lookup ([114af24](https://github.com/elct9620/kobako/commit/114af24a67a968befb93314dc8535a3adf455d29))
* **io:** read a Float count or length the one way CRuby's NUM2LONG does ([794a529](https://github.com/elct9620/kobako/commit/794a529f3f9664f444d9c15e25964979daed429b))
* **io:** read a host as CRuby's host_str reads it ([ec86710](https://github.com/elct9620/kobako/commit/ec867108bdd872dfcb1d31e23fc93302157c52b7))
* **io:** read a lookup's family, kind, protocol, and flags in CRuby's order ([85422c4](https://github.com/elct9620/kobako/commit/85422c4b5f4232dd0e9058ff5183391f7473794b))
* **io:** read a Net::HTTP body into a destination once ([968278f](https://github.com/elct9620/kobako/commit/968278f8c1345e2bed9563835987eaf7482d584d))
* **io:** read a path from what answers to_path or to_str, as CRuby does ([2f9e094](https://github.com/elct9620/kobako/commit/2f9e094a74400fc4b373f22e46d9cf0f433f2c13))
* **io:** read a script's port as glibc keeps it in an int ([1d107b4](https://github.com/elct9620/kobako/commit/1d107b40510c8c5042840fea2e968f53e01fa340))
* **io:** read a script's socket and Net::HTTP arguments as CRuby's does ([8b4e3a3](https://github.com/elct9620/kobako/commit/8b4e3a30df09cf8b66930dbbcbf992e903b3777f))
* **io:** read a script's socket through what it holds, as CRuby's IO does ([0d38748](https://github.com/elct9620/kobako/commit/0d387489209580b0d7b33b003e72955141c8da66))
* **io:** read a socket stream's failure through network-error-code ([01761e1](https://github.com/elct9620/kobako/commit/01761e12d1e12484253611bb5ac2136ebff070f2))
* **io:** read a socket's characters one byte at a time, as CRuby's ([4cdc5cb](https://github.com/elct9620/kobako/commit/4cdc5cb412608798d9dd06bac0d05908ab0d454a))
* **io:** read a socket's port and keywords as CRuby on Linux does ([1df516e](https://github.com/elct9620/kobako/commit/1df516eb94e86a306c450fb5e08700eeae8a2272))
* **io:** read a timeout and exception: only where and as CRuby's does ([480720b](https://github.com/elct9620/kobako/commit/480720b97fc100dd93d7d54bf0333048fa8ab4f9))
* **io:** read a UDPSocket send's flags as CRuby's, refusing one WASI cannot carry ([ac229c4](https://github.com/elct9620/kobako/commit/ac229c48afa104562daefa068ce5a4278123725e))
* **io:** read an address family one way for every socket call ([a2d3c05](https://github.com/elct9620/kobako/commit/a2d3c058cf94348b2d5a8071b66815fdb10e443d))
* **io:** read an empty datagram, a nameless bind, and short options as Linux ([d7351f7](https://github.com/elct9620/kobako/commit/d7351f7e5ec8bcf057f56852769dac510b31496b))
* **io:** read an empty host and CRuby's bracketed names as literals in a lookup ([0a28696](https://github.com/elct9620/kobako/commit/0a286968ac9567148d35ce6bc04b521f61c8c9ba))
* **io:** read every C int argument as CRuby's NUM2INT bounds it ([0319f82](https://github.com/elct9620/kobako/commit/0319f828c0002b25728e23eb43ecafc20a4679c0))
* **io:** read every timeout as CRuby's rb_time_interval does, in one place ([4cd8158](https://github.com/elct9620/kobako/commit/4cd8158a590d272f89b973ca282cdb0a875c774d))
* **io:** read IO.select's timeout first, and connect_timeout only when a connect waits ([8fe66fa](https://github.com/elct9620/kobako/commit/8fe66fa29d2aeac61c11b964c7327f2737c8e434))
* **io:** read IO#wait, a lookup's order, and an Addrinfo array as CRuby ([983c268](https://github.com/elct9620/kobako/commit/983c268f09f57a325cb8bee04c910dfb1826be99))
* **io:** read socket and Net::HTTP arguments in CRuby's order ([34bc0c4](https://github.com/elct9620/kobako/commit/34bc0c4887c02410e3e4739ade38b823a7b3646e))
* **io:** read Socket.tcp's resolv_timeout: as the deadline CRuby's takes ([867492a](https://github.com/elct9620/kobako/commit/867492a9c8906a6b641326780da553e50229ec11))
* **io:** read what a script hands a lookup as CRuby and glibc read it ([ada8fbc](https://github.com/elct9620/kobako/commit/ada8fbcf8992ec2829a6e39d09716676bde5a1d2))
* **io:** receive from a TCPSocket's sender as CRuby's IPSocket does ([ad0b04a](https://github.com/elct9620/kobako/commit/ad0b04aae890a6b3abfce2d5c660e78ea1498b89))
* **io:** refuse a lookup's kind or protocol glibc has no entry for ([3cd1842](https://github.com/elct9620/kobako/commit/3cd18424abb2d63d966588682192440b55a02472))
* **io:** refuse a seek whence past C's int as CRuby's NUM2INT does ([972e3c8](https://github.com/elct9620/kobako/commit/972e3c8481eb6436b64da121dc21ad4555db933f))
* **io:** refuse an empty path instead of reading the working directory ([1970be2](https://github.com/elct9620/kobako/commit/1970be214fa8d956912fed505d9def61864b7d16))
* **io:** refuse NaN and infinite send flags, and read a UDP destination after its message ([724753f](https://github.com/elct9620/kobako/commit/724753f4faee8d054e00c4eda7f3bc2f559036f8))
* **io:** render a written value by its own to_s, as CRuby's rb_obj_as_string ([3c452f1](https://github.com/elct9620/kobako/commit/3c452f1d0c7f971acf799e1220da57d0dd6ba072))
* **io:** seek, putc, warn, and an unknown errno answer as CRuby's do ([86f8bff](https://github.com/elct9620/kobako/commit/86f8bffe826a01785edbdf6df142ae9353f30bac))
* **io:** send a script's Net::HTTP request as CRuby's net/http does ([787432d](https://github.com/elct9620/kobako/commit/787432d8d3eebbe7dc02ab12f46571189d267e3d))
* **io:** show an Integer service its port does not spell in Addrinfo#inspect ([b862f5c](https://github.com/elct9620/kobako/commit/b862f5cd981ed6faf3f963ae31d093eef5c80ffb))
* **io:** show and convert an Addrinfo as CRuby's does ([35017c2](https://github.com/elct9620/kobako/commit/35017c2695c5efde3991056188db3d8e52052c2c))
* **io:** shut a script's UDP socket through the socket itself ([bf9b70d](https://github.com/elct9620/kobako/commit/bf9b70d5bf91d4522a543cb28e12fcf60c266d32))
* **io:** take CRuby's TCPSocket arguments and bound Net::HTTP's waits ([892c27f](https://github.com/elct9620/kobako/commit/892c27f9b0bdbebd400535728b90b9da653b6f24))
* **io:** wait on a zero-length receive and name Addrinfo parts as CRuby's ([7bc3ffc](https://github.com/elct9620/kobako/commit/7bc3ffc052fd9b75271b7357b1367fc3994464b4))
* judge a request's authority, path, and headers as wasmtime does ([903cc7b](https://github.com/elct9620/kobako/commit/903cc7b39217f3038de6bab5981ea37499f25e1c))
* **mruby:** refuse a keyword name that is neither a Symbol nor a String ([2cf08b6](https://github.com/elct9620/kobako/commit/2cf08b6b7e12c0afdca2c833069f1c446459e438))
* **net:** abort a socket still waited on when its Invocation ends ([a1e8fd1](https://github.com/elct9620/kobako/commit/a1e8fd1bf2368e386812db0d637064c4675792b1))
* **net:** answer a dial with no local address as a DNS error ([954c486](https://github.com/elct9620/kobako/commit/954c4868bfe548c459b718897c22a5d3c7a8b0c7))
* **net:** answer a host down by its own name until a WASI code groups it ([1ec6001](https://github.com/elct9620/kobako/commit/1ec60013934486bf54fe2fa2e6fb6785009d4af1))
* **net:** answer a host socket's errno as wasmtime-wasi does on every host ([293ea2c](https://github.com/elct9620/kobako/commit/293ea2cccabc6d63840e199e796af419e2687658))
* **net:** answer a lookup's failure by its kind, as getaddrinfo does ([c70ae48](https://github.com/elct9620/kobako/commit/c70ae48796eb85f8ef62f9648acd1cd605070a02))
* **net:** answer a TLS handshake the server ends as connection-terminated ([7fa36bf](https://github.com/elct9620/kobako/commit/7fa36bf0b6121a27471134c7688550af5a479905))
* **net:** answer an IPv4-mapped address's lookup with its IPv4 address ([99f67c5](https://github.com/elct9620/kobako/commit/99f67c5da05bcc5d08222c8e505353475b68a93d))
* **net:** answer an unreachable request and a TLS alert as wasmtime-wasi-http does ([06bb9f9](https://github.com/elct9620/kobako/commit/06bb9f91c98bdb897853fc9fe0571ee20a6ee60d))
* **net:** answer connection-terminated for a connection cut mid-request ([bc7550c](https://github.com/elct9620/kobako/commit/bc7550c62e6fc12cbea1acc0f53349fc54a3e190))
* **net:** answer EAGAIN on a shut UDP read, as non-blocking Linux does ([675376d](https://github.com/elct9620/kobako/commit/675376d971c721ca23a5bd581e7d83db59dc94aa))
* **net:** answer preview2 permits, options, and schemes as wasmtime-wasi ([3489166](https://github.com/elct9620/kobako/commit/3489166945852ca53626b82510f5c0a728cf0b26))
* **net:** cancel a name lookup nobody waits for ([bf8c668](https://github.com/elct9620/kobako/commit/bf8c6682055f8993060de7c79c2d4af51a0bd111))
* **net:** cancel a Windows name lookup through GetAddrInfoExW ([db42e04](https://github.com/elct9620/kobako/commit/db42e042859bbafc32fd929cc9c8b9ddb4226513))
* **net:** close a guest's TCP socket the way Linux closes one ([c0f95e0](https://github.com/elct9620/kobako/commit/c0f95e0410edd7498bb4a0cea0039cacef1253a4))
* **net:** deny a socket without a network as wasmtime-wasi does ([09b0e9a](https://github.com/elct9620/kobako/commit/09b0e9a2713bd76ab0aafeaa5d459566891154e6))
* **net:** give a repeated real address one virtual address on every resolver ([c0d4666](https://github.com/elct9620/kobako/commit/c0d46667beff26588fba72e6b872ef0ed73c06af))
* **net:** hold a request's parts against memory while it is sent ([d1b642b](https://github.com/elct9620/kobako/commit/d1b642b1171d54b4c0d4cbc1ae6e8ff313b3dc89))
* **net:** hold a request's parts and a response's head against memory ([fbc93c5](https://github.com/elct9620/kobako/commit/fbc93c5d763396cb5b928801380ef3989ec931af))
* **net:** hold an HTTP request's place until its connection closes ([d6b9a14](https://github.com/elct9620/kobako/commit/d6b9a1404954f768caea6708eed045803651feec))
* **net:** judge a request's method in the case the guest sends it ([d74784a](https://github.com/elct9620/kobako/commit/d74784a464aa60493e3b1718eb9fd5dd47468c8a))
* **net:** judge an unaskable name before asking, and move past a server that fails ([646d022](https://github.com/elct9620/kobako/commit/646d0222596ac1bbb352e87d9a1227e2bb271669))
* **net:** judge and reach a connected peer the way the outbound path promises ([8a2797b](https://github.com/elct9620/kobako/commit/8a2797b867c886cf03cd123b1efc3011d7819bac))
* **net:** keep a released response's head against the Invocation's memory ([c808ec2](https://github.com/elct9620/kobako/commit/c808ec2c9f7d2507e8e1ae381fc3e2e00f8ea747))
* **net:** keep one virtual address per name, and judge a UDP send's peer by it ([8cc7afe](https://github.com/elct9620/kobako/commit/8cc7afe97956a25489bccfa82bf7d1ec7e750818))
* **net:** let a Protocol Family say whether a UDP socket repoints ([d96b0dc](https://github.com/elct9620/kobako/commit/d96b0dcfa32b7f636a360f471d7e0bcb7bc9d453))
* **net:** poll a TCP socket writable once its room is half what it queued ([a1873ee](https://github.com/elct9620/kobako/commit/a1873eead26a9a69f24bfe2d4d17ed9806d758cc))
* **net:** read a host the guest names as wasmtime-wasi's lookup does ([2defe86](https://github.com/elct9620/kobako/commit/2defe8666e9046179dab4ff8b74057e69c9ab10a))
* **net:** read DNS replies and resolver files as glibc's stub does ([ca6ed41](https://github.com/elct9620/kobako/commit/ca6ed41d4bc5384f1b0a78eda49045971c5748d4))
* **net:** refuse a request whose target is not in origin form ([4d02252](https://github.com/elct9620/kobako/commit/4d02252ec6a5c4a714f99cc67f4f79bbab95558a))
* **net:** resolve names on Linux with a stub resolver that can be cancelled ([cd3e4eb](https://github.com/elct9620/kobako/commit/cd3e4eb0b6041c47ce01c29c844299cf0e90c745))
* **net:** start a request's name lookup on the thread that sends it ([20c0d8c](https://github.com/elct9620/kobako/commit/20c0d8c1df7752e79df1fc98132be9dd4a6373d1))
* **net:** take a UDP peer's datagrams in before repointing, and refuse an empty label ([a67fa20](https://github.com/elct9620/kobako/commit/a67fa200521fe16379c0db5afb556268a0f606a7))
* **net:** take a UDP socket's datagrams in bounded turns, counting what each holds ([3362df2](https://github.com/elct9620/kobako/commit/3362df24070231ecaa8aec4f556309a02e5b3949))
* **net:** take a UDP socket's turn again once it spends its bound ([2711e0d](https://github.com/elct9620/kobako/commit/2711e0dd45290758bea28031c1cde5c5797ff593))
* **net:** wait on a socket by its own flag, and reset a released one sent to ([9dbac06](https://github.com/elct9620/kobako/commit/9dbac065500e78c84a2ae000f06064f6f21b17f1))
* **net:** wait on a socket whose non-blocking flag was cleared ([ad36e6c](https://github.com/elct9620/kobako/commit/ad36e6c41011f3cebe4f3b653a2bef8c05dbbf21))
* **network:** answer an endpoint the ruleset refuses as the Host App's argument ([1c6d710](https://github.com/elct9620/kobako/commit/1c6d710855495f874761eef1933f51c93a7a62b0))
* **network:** close a TCP socket once both ends sent their FIN, as tcp_done does ([db99d3b](https://github.com/elct9620/kobako/commit/db99d3b7128343fb307ef8f95e9fa97f03c8c275))
* **network:** compose a Ruby entry's block through the runtime's Builder ([f62a94a](https://github.com/elct9620/kobako/commit/f62a94a9cc1e95df05fb11e41f51679e48707b11))
* **network:** count each invocation's open connections apart ([dc426f6](https://github.com/elct9620/kobako/commit/dc426f60595b2df4ff508e7534ae37b7afed502c))
* **network:** hand a request policy each header name in lower case ([fd8efae](https://github.com/elct9620/kobako/commit/fd8efaeb74340dcc9ba224020ffd596b21a7f4af))
* **network:** judge a path rule in work bounded by the path ([20f37fc](https://github.com/elct9620/kobako/commit/20f37fcece42d3aea0018c987948a0814448b38e))
* **network:** read a credential's header name back as the Host App wrote it ([ea75433](https://github.com/elct9620/kobako/commit/ea75433bbf634cbcb6a658b3bef137b700027126))
* **network:** read a Mock's names with the URL host parser ([a170e19](https://github.com/elct9620/kobako/commit/a170e197a85a1f7ca1dd6d00d62cb7dfa33b39b7))
* **network:** read a socket's own end at a virtual port, not the host's ([1ef8486](https://github.com/elct9620/kobako/commit/1ef84864b6f8106e25eaa5fd0abf7310d56835c6))
* **network:** refuse a denied path in another case or with a trailing slash ([ff727bc](https://github.com/elct9620/kobako/commit/ff727bc5307f9739a54878d45e2359868877e4e8))
* **network:** refuse a Mock's dial with an errno that reads alike on every host ([3a7b705](https://github.com/elct9620/kobako/commit/3a7b705d82b195b4de1c54bc56fd04464dadba11))
* **network:** refuse a request carrying a credential's placeholder more than once ([03caf31](https://github.com/elct9620/kobako/commit/03caf319a318bbdec14273822dfcd612256a6b84))
* **network:** refuse a request whose credential cannot answer ([5b1f0c2](https://github.com/elct9620/kobako/commit/5b1f0c2abe8e2738aa3263ff3027245e7b654fb7))
* **network:** refuse a request whose method is not a token before any policy ([23a8e75](https://github.com/elct9620/kobako/commit/23a8e75d573b14610bdb048a0a3600017be0d69a))
* **network:** refuse an endpoint's text or a dependency of another class as TypeError ([e01c0f7](https://github.com/elct9620/kobako/commit/e01c0f7ca2474890321eadd8d2f4d31b6f6e89d3))
* **options:** refuse a deadline too far to count instead of aborting ([5611464](https://github.com/elct9620/kobako/commit/561146484100fa67da8d30ce6942b14e87237ab2))
* **parity:** run a scenario naming no cap under each cap's default ([3e306d9](https://github.com/elct9620/kobako/commit/3e306d987f7ca6d56aae1ab5f1ec812664e52ef5))
* **pool:** keep every slot through an interrupt, and each set up alike ([43660b1](https://github.com/elct9620/kobako/commit/43660b1de7b9161b50e84a12f6836a2036165854))
* refuse a network entry by the native rules alone, where it is written ([49568a6](https://github.com/elct9620/kobako/commit/49568a6cf0f1c45eb08e92c2dfccbfc907634e62))
* **regexp:** match each quantified unit beside an optional one for its own count ([4a5915e](https://github.com/elct9620/kobako/commit/4a5915e6331fdf29cbd61fb50607396a165de28d))
* **regexp:** read a backreference name past its first character, not its first byte ([51ce34f](https://github.com/elct9620/kobako/commit/51ce34fcc755b235ecfcb5b510c0817f3e1f3379))
* **release:** move kobako-codec's kobako-transport pin with each release ([91510e8](https://github.com/elct9620/kobako/commit/91510e8000ecc86afe5518b04b976ca2d77f1508))
* **ruby:** end a wait at once when an interrupt came while the guest computed ([52d919a](https://github.com/elct9620/kobako/commit/52d919a7fe23b587b8844884e06dd348ce6ecf4c))
* **runtime:** answer a host refusal by the errno it holds, as Linux does ([637e02b](https://github.com/elct9620/kobako/commit/637e02b9a2a037b7d85e8216128c02c702d6c50a))
* **runtime:** charge empty datagrams and virtual addresses ([9a4d9ba](https://github.com/elct9620/kobako/commit/9a4d9ba92cbd3ba5f7570f1693282202db43b6d9))
* **runtime:** charge the guest's growth and host-held memory to one budget ([f19659e](https://github.com/elct9620/kobako/commit/f19659ed93d0f5b0c1472dbc3bdbbb6815efbb4f))
* **runtime:** check a socket's state before its connect is translated or judged ([044f471](https://github.com/elct9620/kobako/commit/044f471f82aa5ac9edae39fae6dfae31be4e3dbf))
* **runtime:** finish an Overlay's cut-short workdir cleanup before its next change ([5f04225](https://github.com/elct9620/kobako/commit/5f04225a4f584bff876d7ad059f61a67b376da86))
* **runtime:** follow Linux's inet socket through a connect that fails ([596febd](https://github.com/elct9620/kobako/commit/596febdbce08a45f5fc49b713977af5acc664702))
* **runtime:** give a socket its virtual port as Linux's inet layer does ([2c80c02](https://github.com/elct9620/kobako/commit/2c80c027801b5a00501fb8141e8ebde53879a855))
* **runtime:** give a Tmpfs whiteout an inode and times of its own ([34d8c31](https://github.com/elct9620/kobako/commit/34d8c312ba9864dd463af78a31589c93f5589cd0))
* **runtime:** give back a TCP socket's unnamed port once a connect fails ([03a5d7f](https://github.com/elct9620/kobako/commit/03a5d7fda454ba42a6a6798c1698b282be1c0f4e))
* **runtime:** give each real address its own virtual address and dial one destination ([71c1b8d](https://github.com/elct9620/kobako/commit/71c1b8d7c3ee5ee34f57e5f1a48b43619176d129))
* **runtime:** judge a connect in Linux's order inside the runtime ([f5ede3a](https://github.com/elct9620/kobako/commit/f5ede3af5e8329c21f7630066c1ec539863ef433))
* **runtime:** judge the request target the server reads ([9bc185e](https://github.com/elct9620/kobako/commit/9bc185e6f00375498f4d9119a34357e32d52279b))
* **runtime:** keep a deadline in a forked child with a ticker of its own ([030a3fa](https://github.com/elct9620/kobako/commit/030a3fa9360b93c0fcee4ba77c2f110ddf8d4b13))
* **runtime:** keep a UDP socket's port as it connects again ([070cf8a](https://github.com/elct9620/kobako/commit/070cf8a50c6b8cc93816b5a34711c3910d13333e))
* **runtime:** keep an interrupt to the run of the call it reached ([fa61002](https://github.com/elct9620/kobako/commit/fa610027b2d19fd746a4197340a1aa768964bc42))
* **runtime:** leave a parent watching a socket its forked child lets go ([25161bf](https://github.com/elct9620/kobako/commit/25161bfb079a3cee169bafbe11a5fafe7471adf5))
* **runtime:** name a host failure the same way through a Bind as through a socket ([8d30507](https://github.com/elct9620/kobako/commit/8d30507987771fb94892c2388e19dcfb52f30d04))
* **runtime:** name a host out of quota, links, or a busy program as Linux does ([6f5f816](https://github.com/elct9620/kobako/commit/6f5f816a6192dec2ea21c219a3a2f2497a6b2aac))
* **runtime:** read a UDP socket's own queue alone, leaving the rest to the reactor's next turn ([b1a9208](https://github.com/elct9620/kobako/commit/b1a92088e56c2f9f934aa4e7f6963f497d30c456))
* **runtime:** refuse a cap of zero in one place both frontends ask ([aef531e](https://github.com/elct9620/kobako/commit/aef531eda4f2b32bc4748b0d09b98058331af3b6))
* **runtime:** refuse a connect when the host's addresses are unread ([47b1cd0](https://github.com/elct9620/kobako/commit/47b1cd0d168a6baa8c94bc5da85513bd3dc7e878))
* **runtime:** refuse a path servers normalize differently ([ba45e4f](https://github.com/elct9620/kobako/commit/ba45e4f5a48bf8f28e4e812465ad122bcbd8f72d))
* **runtime:** stop an Overlay copy up between chunks once its run must end ([855dfcc](https://github.com/elct9620/kobako/commit/855dfcc0a91d02730527b3219bc209c0231738a4))
* **runtime:** take a datagram past the receive buffer into an empty queue ([8f2f670](https://github.com/elct9620/kobako/commit/8f2f670619c7997e0c75a7869e1d5592b4c0e50a))
* **runtime:** tell a Bind's entries apart by identity on Windows too ([7f42b5c](https://github.com/elct9620/kobako/commit/7f42b5c264ab095866beed471a433ed28e5830ea))
* **sandbox:** name a Ractor's require in the warning a released main-Thread run gives ([71905d5](https://github.com/elct9620/kobako/commit/71905d519a32ca8bc9a2a8360e6560498b6ffca9))
* **sandbox:** raise a #run argument that cannot cross as CRuby's core classes ([2a3e721](https://github.com/elct9620/kobako/commit/2a3e721e926fb533e0cf0515ae82802bd285de40))
* **sandbox:** raise a Host App's mistake under CRuby's core classes ([daac61d](https://github.com/elct9620/kobako/commit/daac61d4831ecc0fd33d3218713a9ccb134beac9))
* **sandbox:** refuse a Service path or network name of another class as TypeError ([a2da0fe](https://github.com/elct9620/kobako/commit/a2da0fec8243ae6cae84bcd4945c96eb1e018c78))
* **sandbox:** refuse evaluating source whose bytes are not UTF-8 ([83406b7](https://github.com/elct9620/kobako/commit/83406b7dfb9e7b4d09fb68c248469ac9a303a008))
* **sdk:** refuse a run argument carrying a Handle the Host App wrote ([c094a9b](https://github.com/elct9620/kobako/commit/c094a9b137d8090b137f4cd12210ee23d28cfc73))
* **security:** fail the run when a nested mount's last name is missing ([757b654](https://github.com/elct9620/kobako/commit/757b654aa56336f72496f6b4f23de3635429849c))
* **security:** hold every name a nested mount's path leads through ([ae77f10](https://github.com/elct9620/kobako/commit/ae77f10589678601a1cd18807eff9d077938c86c))
* **security:** hold every name the walk placing a mount stepped onto ([ef9970e](https://github.com/elct9620/kobako/commit/ef9970ec6fa3b0b291a1fbd8873c4267b3465218))
* **security:** make no Cred for a Mount that stands nowhere ([c2c6190](https://github.com/elct9620/kobako/commit/c2c619095eb452d19be1aab65941b7cb86b339dd))
* **security:** refuse to move a directory above a nested mount ([e81193e](https://github.com/elct9620/kobako/commit/e81193e5259a296f71842053258cd78bf62487bf))
* **sig:** let Mock#route and #refuse name their protocol ([1982f06](https://github.com/elct9620/kobako/commit/1982f06a53dcce6e5f4941b2684fac5bca265aff))
* **transport:** call a bound BasicObject through Kernel's own methods ([46476bd](https://github.com/elct9620/kobako/commit/46476bd26d3b673b81fd5d24b771e111e90f25f5))
* **transport:** route a Ruby dispatch before reading its arguments ([10c7635](https://github.com/elct9620/kobako/commit/10c76356d106ccd8f2da615075de93170b21a086))
* **vfs:** ask a mount moved onto its name again as later mounts land ([515e944](https://github.com/elct9620/kobako/commit/515e944addca4b173cdd60b00949764e9f44e91e))
* **vfs:** fail the run when a nested mount stands nowhere ([b6e44fa](https://github.com/elct9620/kobako/commit/b6e44fa43723831b2c7d37c64bbfea95f2086b83))
* **vfs:** find a directory's inode in use by its identity ([d817440](https://github.com/elct9620/kobako/commit/d817440b61ca50a192f0f8f1b3d1fd03fe80595d))
* **vfs:** find a mount point busy only once a removal or move may go ahead ([468e539](https://github.com/elct9620/kobako/commit/468e539513238a3235140f23b2b9a4f7703e1118))
* **vfs:** keep a mount on its name where its link leads nowhere it can stand ([5100c3d](https://github.com/elct9620/kobako/commit/5100c3de9bfff5e9a2a17f981f8ea90bc9037b93))
* **vfs:** keep every mount reached as later mounts are placed ([1e550e6](https://github.com/elct9620/kobako/commit/1e550e684e857d524a72ea56a3669cf94c310e5e))
* **vfs:** place each mount as Linux's mount does, and open its preopen there ([a750bc7](https://github.com/elct9620/kobako/commit/a750bc75b3f1e8bcaf62ecaca1227fc0c92914c4))
* **vfs:** preopen only the outermost mounts and place the rest as Linux does ([7d21f34](https://github.com/elct9620/kobako/commit/7d21f348ab237497f4a509e464563f6c472a8a17))
* **vfs:** reach a nested mount however the guest spells its path ([73fb96a](https://github.com/elct9620/kobako/commit/73fb96ab63eaf01c73aaef1c803424513b2b07fd))
* **vfs:** show the later of two mounts standing on one directory ([baa4f16](https://github.com/elct9620/kobako/commit/baa4f16fba855d5383376c30cd442c6953b6ca58))
* **vfs:** stand a mount on the directory a link at its path leads to ([6f7d8ef](https://github.com/elct9620/kobako/commit/6f7d8eff35269165014300ea36b1af9db4d24f21))
* **vfs:** stand a mount on the name its path spells again ([5ed6e51](https://github.com/elct9620/kobako/commit/5ed6e51ebc6b146d13c39fe1d7722a9c054b5712))
* **vfs:** stand a mount only where a walk of its own path reaches it ([f9138b0](https://github.com/elct9620/kobako/commit/f9138b0eee7eea5298b4dced99428ed0492a7319))
* **vfs:** stand a nested mount on its mount point's dentry ([9ae2dd8](https://github.com/elct9620/kobako/commit/9ae2dd8b2403bd62faa62208d05a704d00de709a))
* **wasmtime:** answer a connect, a short write, and a datagram's sender as wasmtime-wasi ([d1762d0](https://github.com/elct9620/kobako/commit/d1762d0a6f703c003cdb8bf00c81628f61ce2b6f))
* **wasmtime:** answer a lookup or request past the file limit ([82d9f34](https://github.com/elct9620/kobako/commit/82d9f344a1a322d3b3bb811a8bbf39b4f98ad21f))
* **wasmtime:** answer closed to a blocking flush of nothing once the send side shut ([284d5a0](https://github.com/elct9620/kobako/commit/284d5a0ba7d30ba022d27ba60ed6cc2d4fb0a3c9))
* **wasmtime:** answer OVERFLOW for a file time a preview1 timestamp cannot hold ([a716dbf](https://github.com/elct9620/kobako/commit/a716dbf2152dc83945cdeaafc638c6f504fd3491))
* **wasmtime:** answer three preview2 socket and stream steps as wasmtime-wasi ([702addd](https://github.com/elct9620/kobako/commit/702adddb0a2626117303bcfcc9d80eb4f0bf938e))
* **wasmtime:** answer three socket calls as wasmtime-wasi does ([e0b8c8b](https://github.com/elct9620/kobako/commit/e0b8c8b45d1b2e7b7152b6332c49b5248bd0253d))
* **wasmtime:** ask a stream for room before a blocking flush waits ([1dbf02b](https://github.com/elct9620/kobako/commit/1dbf02bdc8309344366f40245cad5a3198bcf74b))
* **wasmtime:** ask a UDP address only what wasmtime asks, and its size first ([934d2eb](https://github.com/elct9620/kobako/commit/934d2eb8b7034db263423b8ad925a56ea731b1f4))
* **wasmtime:** bound what one preview2 call lifts by its hostcall fuel ([99ebca7](https://github.com/elct9620/kobako/commit/99ebca726a803d2de0b12bfcbcf7382bf7ab1308))
* **wasmtime:** charge each preview2 handle to the Invocation's memory ([def575a](https://github.com/elct9620/kobako/commit/def575a581b777e1a4c7bcb3604d3036b01b6284))
* **wasmtime:** close a TCP input stream once its receive side shuts ([76d944a](https://github.com/elct9620/kobako/commit/76d944a966e152f9e16e9fc0d61b8765b65a7418))
* **wasmtime:** close an output stream once a call on it fails ([df6b96f](https://github.com/elct9620/kobako/commit/df6b96fc65e3fba8ad4bbf92edebbf35639547d2))
* **wasmtime:** derive preview1's errno from its name, and map two more to preview2 ([aabd599](https://github.com/elct9620/kobako/commit/aabd5997070291dbe5055ae6b075f85f890f674b))
* **wasmtime:** hand out only the datagrams of the peer a stream was made with ([88123ea](https://github.com/elct9620/kobako/commit/88123ea0f6f4d128ae7af8f43a9e0bf063c8c309))
* **wasmtime:** hold preview1's files in the preview2 resource table ([d447054](https://github.com/elct9620/kobako/commit/d447054dee66c3b234975ca6331dce3ed9a76d8e))
* **wasmtime:** judge a TCP socket's pollable by the connect under way as it is polled ([b89bccd](https://github.com/elct9620/kobako/commit/b89bccdba789d69dc7b69ad07a7176b0d310b963))
* **wasmtime:** lend a standard stream's handle to its descriptor ([74059ac](https://github.com/elct9620/kobako/commit/74059ac5a2651d2ffe8decc0b8feb528f49dad40))
* **wasmtime:** make every pollable a child of what it watches ([48a0d2c](https://github.com/elct9620/kobako/commit/48a0d2c1cab25232baf29a9632e9b8a76413d236))
* **wasmtime:** number preview2 handles apart and reach no socket from preview1 ([adb0341](https://github.com/elct9620/kobako/commit/adb03410fd12804ccdaccd94748c6d1415417407))
* **wasmtime:** ready a closed output stream's pollable at once ([4ebd41a](https://github.com/elct9620/kobako/commit/4ebd41a90c5ee96f9e3ca90eea2fcb6246eb6ef5))
* **wasmtime:** refuse a negative read or write offset before the descriptor ([9b99512](https://github.com/elct9620/kobako/commit/9b995124380f0571b08c0cb68585c2acacf3d91a))
* **wasmtime:** refuse a short socket write whole, before any byte leaves ([5be1ec0](https://github.com/elct9620/kobako/commit/5be1ec027474376ecfcadce6d280891efe1a0afa))
* **wasmtime:** round a keepalive time's part of a second up, as wasmtime's reaches the host ([31c5184](https://github.com/elct9620/kobako/commit/31c51843e4e6758179b05725334203915aa42611))
* **wasmtime:** trap a preview2 handle the guest does not hold as it is lifted ([f866c42](https://github.com/elct9620/kobako/commit/f866c4279ab54b581c0e827266c7b9ce75e4c371))
* **wasmtime:** trap on a misaligned preview2 return area ([6192d9e](https://github.com/elct9620/kobako/commit/6192d9e7db3d3f42ab2520b9a3a25d168bd341b6))
* **wasmtime:** wait once per handle a poll lists more than once ([682fb21](https://github.com/elct9620/kobako/commit/682fb21b0623d015ebd5de4b1c78628eba99fef2))
* **wasmtime:** wait through preview2's poll from poll_oneoff ([760a280](https://github.com/elct9620/kobako/commit/760a28052853cbdb2dc9aa49cda2d1883744b86b))


### Reverts

* **guest:** keep the ABI's realloc and the glossary's preloads as designed ([58fb5ce](https://github.com/elct9620/kobako/commit/58fb5ce76796f32dc70a48603af8115c8372bfa8))


### Code Refactoring

* **errors:** name the missing Guest Binary's error after what is missing ([ac51a5e](https://github.com/elct9620/kobako/commit/ac51a5e2e15fce77296f54b79d0cb879df560a3a))
* **errors:** read a failure's guest class as class_name ([43c4055](https://github.com/elct9620/kobako/commit/43c4055ba0840fba4dc718bec86391541a6cd142))
* **guest:** handle a downcall's request and return its Reply ([d1fea6d](https://github.com/elct9620/kobako/commit/d1fea6d07f6c060562877e46cc0809a8ce856633))
* **guest:** name the guest seams a Guest author calls by Rust's and the ABI's words ([f36c91d](https://github.com/elct9620/kobako/commit/f36c91db8bda69b5812a7982b6260b3a7d66abd6))
* **guest:** read an exception's backtrace by mruby's own name ([589f97e](https://github.com/elct9620/kobako/commit/589f97ef4297664b8407307b5c02b6cb3ef9cdbc))
* **network:** name each Policies setter after the policy it sets ([299bfe1](https://github.com/elct9620/kobako/commit/299bfe114dae25fe82de8d10a27db6b7de14f018))
* **options:** judge the profile, the scheduling mode, and the floor once, in the runtime ([4a0eed1](https://github.com/elct9620/kobako/commit/4a0eed18e8ef2e0002e0e61783667084c6fa2e62))
* **options:** take every option's default from the runtime ([1982afe](https://github.com/elct9620/kobako/commit/1982afe89a987a269e1d8c42f69207e05f64ee40))
* **pool:** size a Pool with size:, as connection_pool does ([11d4629](https://github.com/elct9620/kobako/commit/11d4629c3a2be79a4ae2143765ea00cf85dfb75e))
* **runtime:** name the errno type Errno at the crate root ([f608e31](https://github.com/elct9620/kobako/commit/f608e31e81d1be9ddc6bb2fc8f6a26e5acafced4))
* **runtime:** name the missing Guest Binary's setup failure after what is missing ([732b8be](https://github.com/elct9620/kobako/commit/732b8bece8e796bd36d5e350b623c5ab8db28349))
* **sdk:** ask a Receiver whether it responds to the guest in the third person ([f897fc2](https://github.com/elct9620/kobako/commit/f897fc2a537bf221672ee24d64cd670fda9759dd))
* **sdk:** name how long an Extension backend's object lives Lifetime ([110ba8a](https://github.com/elct9620/kobako/commit/110ba8ae08aa42054ff42abd9265e28144220224))
* **sdk:** name RunPayload's constructors with from_ ([6e95532](https://github.com/elct9620/kobako/commit/6e955327f6e9d7c29641f89ac2b1edb58ed24993))
* **security:** prepare an invocation's Cred as Linux's prepare_creds does ([e4f8f86](https://github.com/elct9620/kobako/commit/e4f8f86f3b25fd468f54dcc332e5767ac4ac9c32))
* **transport:** load a Driver from its file, and read an origin as a lookup that may miss ([4ec8d79](https://github.com/elct9620/kobako/commit/4ec8d792ddf14bb21cfd36437b64b2389ee6df89))
* **transport:** name a Call's reply CallReply beside YieldReply and CompileReply ([f34063e](https://github.com/elct9620/kobako/commit/f34063ee94edb723800b4a0670cf912aa1a445e0))
* **transport:** name the message cap by what it bounds ([133e1c1](https://github.com/elct9620/kobako/commit/133e1c151506a1f41d5f2d17ac2678648c6ed262))
* **vfs:** build a change, a call, and a device number by the names Rust and Linux use ([f5710f8](https://github.com/elct9620/kobako/commit/f5710f82f0452d8aeb7dd8ee7cc2b822ae7c14fe))
* **vfs:** read an inode's or a file's type as file_type ([48150f7](https://github.com/elct9620/kobako/commit/48150f75263e9c195a8751ba8a9654c029162aa6))
* **vfs:** spell a rename, a listing, and an open file's flags as Linux and Rust do ([5bc0175](https://github.com/elct9620/kobako/commit/5bc01757679c2b68c77e22dd86e3dac9f001f4b5))

## [0.30.0](https://github.com/elct9620/kobako/compare/v0.29.0...v0.30.0) (2026-11-07)


### ⚠ BREAKING CHANGES

* **regexp:** refuse a braced hex escape and the absence operator
* **regexp:** read \w, \d, \s, \b and POSIX brackets by the (?a), (?d) and (?u) options
* **ext:** a mount's block is asked :read_write before an open that may create finds what stands, so an open of an existing file asking to create is judged as :read_write and then as the access it opens for, where it was judged once.
* **runtime:** answer EAGAIN to a `..` a move landed before
* **runtime:** judge a path through a link where the link leads
* **runtime:** a mount's block or Policy no longer allows writing beneath a read-only Mount, and access defaults to read. Pass access: :read_write where the block should decide about changes. A change beneath a read-only Mount answers EROFS without asking it.
* A rename that changes only a name's case on a host folding case leaves it as it was, as a rename of an entry onto itself does.
* A Filesystem written in Ruby answers rename(from, to) instead of rename(from, to, directory:).
* **runtime:** a read through an Overlay from inside one of its own reads now answers instead of raising EDEADLK; only a change does.
* **runtime:** an Overlay's upper Tmpfs keeps its changes beneath upper/ and work/, whiteouts are devices rather than .wh. files, and names starting with .wh. are ordinary names.
* **runtime:** Overlay.new refuses an Overlay over an Overlay over an Overlay, and more than 500 lower Layers.
* Overlay.new.layer(fs, access:) is replaced by Overlay.new(lower: [...], upper: tmpfs), which refuses an upper that is no Tmpfs.
* Kobako::Filesystem::Memory is Kobako::Filesystem::Tmpfs with size: and nr_inodes: in place of limit: and inodes:, and Kobako::Filesystem::Directory is Kobako::Filesystem::Bind.
* Beneath a Policy, a directory opened on a Filesystem that reports no inode number now answers ENOENT.
* Kobako::Filesystem::Temporary is removed; mount a Tmpfs, and mount a new one through the Context where each run should start empty.

### Features

* answer every path call from the runtime's VFS ([39d0292](https://github.com/elct9620/kobako/commit/39d0292c3b5d3ec8ea563fe4720c8449e92ae86a))
* ask a Filesystem about a directory itself, never through a link ([5881b87](https://github.com/elct9620/kobako/commit/5881b87d8e06cdabd12fe958c65f5bc67b24375d))
* check what a rename moves in the VFS, as Linux does ([dd5e267](https://github.com/elct9620/kobako/commit/dd5e267b7d3f09591864575ce8b16aaf2f703a07))
* hand a Filesystem the dentry the VFS made for each name ([5a2f85a](https://github.com/elct9620/kobako/commit/5a2f85a030918f329b98874af843385ea5ba12a8))
* hand every invocation the Filesystem its Mount holds ([17bb576](https://github.com/elct9620/kobako/commit/17bb576803f8366a073993efa17df788949f8a69))
* **io:** add File::Stat and the calls built on one ([c7174e6](https://github.com/elct9620/kobako/commit/c7174e6d43ffc9aa6503d237d7e08a3e4e0df9ab))
* **io:** list, make, and remove directories through Dir ([1b862a4](https://github.com/elct9620/kobako/commit/1b862a4b9d0d7d16a287585bef8d2615d4457242))
* **io:** sync, truncate, and read or write a file at an offset ([7f61b7b](https://github.com/elct9620/kobako/commit/7f61b7b26fef46e1cb5996e04a5c1d1c6ae81536))
* key each dentry by the name its directory stores, as Linux's d_add_ci ([fc0267b](https://github.com/elct9620/kobako/commit/fc0267b9df310482842e0695d0350b7dc7f3a65f))
* layer an Overlay over the instance its Filesystem is mounted by ([c321548](https://github.com/elct9620/kobako/commit/c321548d294698d4b8f16336c0b035f0ee909511))
* let a mount sit inside another, as a Docker volume does ([39c843f](https://github.com/elct9620/kobako/commit/39c843f8c7b63c93433ebffd84ed46f8097e9f49))
* let no Filesystem follow a link to open a directory ([79a6a0b](https://github.com/elct9620/kobako/commit/79a6a0bbec78e273f218e863e2c22a3bb960b4de))
* mount a Filesystem instance whose Mounts share what moves ([bead3f8](https://github.com/elct9620/kobako/commit/bead3f84ebd9f4a8b240afc52aa7e0967a3a400a))
* name the Filesystems kobako ships after the Linux ones they mirror ([4fb367b](https://github.com/elct9620/kobako/commit/4fb367beefedf89ee424ff32b33837c000760f4b))
* name the instance a Mount places a Filesystem ([50ca78e](https://github.com/elct9620/kobako/commit/50ca78e405e3cd567095b49c77d3b26b2d104c57))
* reach an opened directory wherever it moves ([34522df](https://github.com/elct9620/kobako/commit/34522df97bd625f298d1a280fa73adf091879f59))
* report a file's link count and times to the guest ([5e95113](https://github.com/elct9620/kobako/commit/5e95113a056bd676bd5736f6ffa79f210a036647))
* **runtime:** answer every Filesystem call from a directory handle ([5a4376c](https://github.com/elct9620/kobako/commit/5a4376c6a8d3ede3272f8d6393ab27589f733eeb))
* **runtime:** ask a Filesystem whether a held dentry still names its entry ([13f56a4](https://github.com/elct9620/kobako/commit/13f56a40bd9622ba15ee6b34dc93393c92b3e270))
* **runtime:** ask a Filesystem's permission where Linux's VFS does ([2786574](https://github.com/elct9620/kobako/commit/2786574efe2401f98fa8650848ee09c4be0335aa))
* **runtime:** bound how many Layers an Overlay stacks, as Linux does ([1c88f06](https://github.com/elct9620/kobako/commit/1c88f063d7664c9a020083df863b33b66df737c8))
* **runtime:** follow an Overlay directory through its moves ([858d5d7](https://github.com/elct9620/kobako/commit/858d5d75dbb2246475a0f3938b527a0555cc3ab9))
* **runtime:** judge a path through a link where the link leads ([7407a71](https://github.com/elct9620/kobako/commit/7407a71cfbcb9c4f5faa3ef954c592d0687174cc))
* **runtime:** keep the times a caller sets on a Tmpfs, a Bind, and an Overlay ([d53d547](https://github.com/elct9620/kobako/commit/d53d5479c48e4d423addf02b7d373784409d1604))
* **runtime:** let a file answer its own seek ([fee742a](https://github.com/elct9620/kobako/commit/fee742addc2cbcd04e4cca387b399b419a2eab5d))
* **runtime:** let a Filesystem hand one inode for many names ([fc34fc6](https://github.com/elct9620/kobako/commit/fc34fc6ff7dfb33daa492cb5df390b9615ca4d04))
* **runtime:** let a Filesystem make a file through create ([58ab067](https://github.com/elct9620/kobako/commit/58ab06766daa6d173e730941efcd11acc21ed9d5))
* **runtime:** lock an Overlay as Linux locks overlayfs, so its calls run at once ([b547dcd](https://github.com/elct9620/kobako/commit/b547dcd1abb3c33b74b0359692443e812fcb06ec))
* **runtime:** lock each directory a call changes, as Linux does ([126694b](https://github.com/elct9620/kobako/commit/126694b826c430a4b62079ddc4872873e743ef12))
* **runtime:** mark and copy up an Overlay's changes as overlayfs does ([4ea3f5f](https://github.com/elct9620/kobako/commit/4ea3f5f319d79314e1e4a80df32e6ff094bad377))
* stack an Overlay as overlayfs does, under an upper Tmpfs ([2b59780](https://github.com/elct9620/kobako/commit/2b597806809d7a810d29265e9e377d7d648d77f9))
* walk a guest path one name at a time and follow links there ([2e57fdc](https://github.com/elct9620/kobako/commit/2e57fdc11c5cbeb00697e9b287f59c15f0c91e2d))


### Bug Fixes

* ask a Ruby Filesystem by the path its directory stands at now ([c5471c0](https://github.com/elct9620/kobako/commit/c5471c0989ea085751f5c888c4c79b8ac9958cd0))
* **ext:** leave an open making nothing to the runtime in a Ruby Filesystem ([4e05b5f](https://github.com/elct9620/kobako/commit/4e05b5fb64051ea545752c02eef193f572230b40))
* **ext:** let a Thread's interrupt stop a Sandbox's waits for a lock ([894ff5b](https://github.com/elct9620/kobako/commit/894ff5b1a5e95a95023b47ed7d53134e67e98baf))
* keep an opened directory's identity through the directory itself ([28ee9e0](https://github.com/elct9620/kobako/commit/28ee9e003a30fb9159ff3f6c47dce2da25586eb2))
* open a Ruby Filesystem's file on a host whose Ruby has no NOFOLLOW ([99943cf](https://github.com/elct9620/kobako/commit/99943cf0e8abd08ff92e5f38645ea6ab111c8510))
* **regexp:** answer a condition that names a group ([faedca6](https://github.com/elct9620/kobako/commit/faedca617db4c859cd8bc9fcab3a599c6a188b22))
* **regexp:** carry capture names into a substitution block's match ([e3230b7](https://github.com/elct9620/kobako/commit/e3230b7213c2a70e14396408526a85ffa487621b))
* **regexp:** fold a quantifier on a group holding one quantified unit ([09ff373](https://github.com/elct9620/kobako/commit/09ff37345d31d81fb27fc59c5db5213aea0bc00a))
* **regexp:** fold case-insensitive classes as CRuby folds them ([ad1b211](https://github.com/elct9620/kobako/commit/ad1b211afd8bad77247bd9428d0242abe6cbae03))
* **regexp:** fold stacked quantifiers and repeat a look-around as CRuby does ([0ea692d](https://github.com/elct9620/kobako/commit/0ea692d1dce5622b90dc54d55c4a64efb90ff38d))
* **regexp:** leave the match globals as MRI does after finding every match ([3d3a7f9](https://github.com/elct9620/kobako/commit/3d3a7f9673f15fd63cb810dc4bf564388fa8e24b))
* **regexp:** match case-insensitive text across a multi-character fold ([0cb10e1](https://github.com/elct9620/kobako/commit/0cb10e1a363ab51a31198af9363e9493d77991e2))
* **regexp:** read \p{Graph}, \p{Print} and the properties the engine lacks as CRuby does ([8784d73](https://github.com/elct9620/kobako/commit/8784d73184f090cc915a97d4dcef65ef0d98efe5))
* **regexp:** read \w, \d, \s, \b and POSIX brackets by the (?a), (?d) and (?u) options ([655b5e5](https://github.com/elct9620/kobako/commit/655b5e5a6125726b91ceaaf540394d429a38709d))
* **regexp:** read a backreference level when the pattern does not recurse ([7ac2b7b](https://github.com/elct9620/kobako/commit/7ac2b7b648576e5160141436b905bac29945479f))
* **regexp:** read a shared capture name as MRI does ([e855a5c](https://github.com/elct9620/kobako/commit/e855a5cc6588773e5852bc1b8d7230b569352dec))
* **regexp:** read inline options as MRI does ([191515b](https://github.com/elct9620/kobako/commit/191515b9cb49170156e4c78fac66c710a16e315b))
* **regexp:** read intervals as MRI does ([6eb853e](https://github.com/elct9620/kobako/commit/6eb853e6bfd69fd4a30f6f43f0df9c4f45965756))
* **regexp:** read octal, control and meaningless letter escapes as CRuby does ([e7b4355](https://github.com/elct9620/kobako/commit/e7b4355ad0bd597c7dce85ea7a5bd5270a1663e8))
* **regexp:** refuse a braced hex escape and the absence operator ([0c29dd8](https://github.com/elct9620/kobako/commit/0c29dd8358845f733a0de9ef5d816749655e857e))
* **regexp:** refuse a word boundary without the Unicode build ([d666e1f](https://github.com/elct9620/kobako/commit/d666e1fd54d890ffea61d9e78ae6723f7ceacd07))
* **regexp:** resolve a backreference by a shared name as MRI does ([90a7100](https://github.com/elct9620/kobako/commit/90a7100fcba1122c5f132658df68a709ecec1755))
* report the size a Ruby Filesystem's stat answers for a directory ([19211cf](https://github.com/elct9620/kobako/commit/19211cf4b2d621928be8bb098f172bec89cc759a))
* **ruby:** keep an interrupt from jumping over a run's native frames ([7d12d6a](https://github.com/elct9620/kobako/commit/7d12d6adae69d2e293226684aa827dac198b6852))
* **ruby:** list what a Ruby Filesystem still holds and show its links as links ([b1097e7](https://github.com/elct9620/kobako/commit/b1097e7ebec3905224135775f96c0cf8c134daa8))
* **runtime:** answer a dot path or a slash create through a link as Linux ([8aafe42](https://github.com/elct9620/kobako/commit/8aafe42cd517cdc9730ac41b092000570c065511))
* **runtime:** answer a link call by what stands, as filename_linkat does ([5a0ac25](https://github.com/elct9620/kobako/commit/5a0ac257a260f8638caf794df50d95ad11fb139d))
* **runtime:** answer each path call in Linux's order ([85d0407](https://github.com/elct9620/kobako/commit/85d040761699ca72d3a1e2ec5737d9f9ccfcbd47))
* **runtime:** answer EAGAIN to a `..` a move landed before ([1aa66dd](https://github.com/elct9620/kobako/commit/1aa66dda78bd63aff91a78bfe8d6bff6306a9c19))
* **runtime:** answer ENODEV to an allocation on a device ([0ba099b](https://github.com/elct9620/kobako/commit/0ba099b474890179e3c4c4e8a13837b9be5b5ead))
* **runtime:** ask a walk's start whether it still stands under its directory's lock ([4b14e4e](https://github.com/elct9620/kobako/commit/4b14e4e91aaf1a91d2815789ed41c2da9c50e97d))
* **runtime:** ask an entry about itself however a guest reached it, as fstat and ftruncate do ([1166426](https://github.com/elct9620/kobako/commit/1166426d3f4bc27d9c2d0d3a8f2b7f1a6a23f59e))
* **runtime:** ask atomic_open for an open's last name no walk looked up ([9860ae9](https://github.com/elct9620/kobako/commit/9860ae9391874cf27bf63345b4672458f696a8a8))
* **runtime:** ask only the dentries an Overlay's entry keeps, and name each helper for what it does ([bb5613c](https://github.com/elct9620/kobako/commit/bb5613c33d1d4e20640fba3c4a1a605fd82cade1))
* **runtime:** ask the readlink hook only of a link ([d584cbb](https://github.com/elct9620/kobako/commit/d584cbb66d34672f49cb44a0226071277a029275))
* **runtime:** bound the host directories a Bind keeps open ([531cf3a](https://github.com/elct9620/kobako/commit/531cf3a6f84bc706d00a9eb91bdafb4f76962f6e))
* **runtime:** build an open's flags once and hand them to do_file_open ([6672734](https://github.com/elct9620/kobako/commit/6672734fc42af8c2040402c8ed2b14d562c31328))
* **runtime:** climb an Overlay's directories in a loop ([70706f3](https://github.com/elct9620/kobako/commit/70706f34d121e335d64cc05fe255cd67f67af614))
* **runtime:** copy a file up before setting its times through an Overlay ([1a20b59](https://github.com/elct9620/kobako/commit/1a20b59c0db975ebe2bc36f7d5a051b64f325940))
* **runtime:** count a held listing by what it holds on the heap ([8425dab](https://github.com/elct9620/kobako/commit/8425dabd1cdf19450d3fff0510850972e3868633))
* **runtime:** count no name for a Tmpfs directory that was removed ([bccbd99](https://github.com/elct9620/kobako/commit/bccbd992f2de8e23496a2cf81a33e4653d18ce31))
* **runtime:** empty a file an open truncates through setattr ([0ee006f](https://github.com/elct9620/kobako/commit/0ee006f4683ed3059a9f3251d450bf3de0eb365d))
* **runtime:** find and create an O_CREAT open's file under one directory lock ([a3684d4](https://github.com/elct9620/kobako/commit/a3684d4ca79e7b8ae518118adf9ec965ba46ba9a))
* **runtime:** hand a listed entry where it stands, as dir_emit does ([804f8b2](https://github.com/elct9620/kobako/commit/804f8b2ce93a8d5b935d400d295ba5f2ce7c5a32))
* **runtime:** hide a name as an Overlay's upper holds it when the removal lands ([14a84c6](https://github.com/elct9620/kobako/commit/14a84c62fde74c7347cf16bc2002104022e64ad0))
* **runtime:** hold a Bind's directory descriptor to what its dentry recorded ([f9e7fc9](https://github.com/elct9620/kobako/commit/f9e7fc99ab37a7f41eb67661bbf7c8c1466ff090))
* **runtime:** hold an Overlay directory's Layers instead of reaching them again ([85d5539](https://github.com/elct9620/kobako/commit/85d5539ee0ad6c98e0b20e376f540fcaf704ac16))
* **runtime:** hold what a guest's listings keep within its memory limit ([e4d74a5](https://github.com/elct9620/kobako/commit/e4d74a5ad2d5554e1b509ee606c1911811f66be8))
* **runtime:** judge a time set through a descriptor where it stands ([e1e5147](https://github.com/elct9620/kobako/commit/e1e51475c63ea20593b28b86fdc59fce7e51e019))
* **runtime:** keep a Bind's walk and allocation answers true under a race ([cce1a2a](https://github.com/elct9620/kobako/commit/cce1a2a0e64bf44648e01caf14e901f1cb04fad3))
* **runtime:** keep a name nothing stands at, as each Filesystem decides ([8ecee7e](https://github.com/elct9620/kobako/commit/8ecee7ebbed65fa3c7415e98043d3b130af5971a))
* **runtime:** keep an Overlay's copy up to what it made itself ([d16f9e4](https://github.com/elct9620/kobako/commit/d16f9e4efae77289701d5976c947f7626674bf73))
* **runtime:** keep pipes among the Filesystems, reading nothing into no room ([79a2240](https://github.com/elct9620/kobako/commit/79a22401f9c8ab3c8fe777955a4b39e880418686))
* **runtime:** keep the flags a directory was opened with ([e328aa4](https://github.com/elct9620/kobako/commit/e328aa4d6ef59aaef970d3b9e162f5edeb9d6222))
* **runtime:** keep what preview1's rights mean out of the VFS open ([fd78dce](https://github.com/elct9620/kobako/commit/fd78dce168149cb439f65ab0db74f0b655b9e35f))
* **runtime:** key the inode number a permissive guest reads ([1d2b8b2](https://github.com/elct9620/kobako/commit/1d2b8b276c805aba557b336bae6cca31fd330570))
* **runtime:** leave a move between two names of one entry alone ([717d321](https://github.com/elct9620/kobako/commit/717d3214ffc7a0a11527898a1b0c067f6d53b42d))
* **runtime:** leave the descriptor table to the Driver, as FD_ADD reserves first ([12e6b65](https://github.com/elct9620/kobako/commit/12e6b65b4b47bdd4e73465f904c9cef92c27e1bd))
* **runtime:** let a descriptor's stat and listing ask no hook ([48d265a](https://github.com/elct9620/kobako/commit/48d265ab83773e1ee436f06d4f822bf57f372ba2))
* **runtime:** let a directory answer as one open to read does ([3919be4](https://github.com/elct9620/kobako/commit/3919be4a542fc0d63fcc18422c3465b06fd6c6d1))
* **runtime:** let a file open to read follow its copy up in an Overlay ([10b55f5](https://github.com/elct9620/kobako/commit/10b55f5ba95bfec2de62749917b9ab933836581c))
* **runtime:** let a link leading out escape as a `..` does ([47d7ec7](https://github.com/elct9620/kobako/commit/47d7ec7dfa97bd1d3d1a9bfee0c536372e42108d))
* **runtime:** let a listing hand its own dots and answer for a removed directory ([88a3fc7](https://github.com/elct9620/kobako/commit/88a3fc7e491206b23a3eab2b4c91bf9aa0f00786))
* **runtime:** let a permissive guest tell entries apart by inode number ([e651562](https://github.com/elct9620/kobako/commit/e651562d40fd55028415975f4305f6f3f512ca28))
* **runtime:** let a Policy only refuse more than a Mount's access allows ([f1502b5](https://github.com/elct9620/kobako/commit/f1502b522bcb9d8fc8fffd29a7714b5d777bb793))
* **runtime:** let a Ruby file open report the entry it stands for ([a7bc682](https://github.com/elct9620/kobako/commit/a7bc6821b7d2286079e7b6a1262bfa7a539f3771))
* **runtime:** let an entry's setattr decide whether it keeps a time the guest sets ([fdfa3fb](https://github.com/elct9620/kobako/commit/fdfa3fb197909c1f027db5e5c540bc5cbfd5f013))
* **runtime:** let an open file answer for its mode and the largest offset ([a737685](https://github.com/elct9620/kobako/commit/a7376851ba17aa5e9c84a5158424d2ce5d367eaf))
* **runtime:** let go of a deep Tmpfs or dentry in a loop ([13456e3](https://github.com/elct9620/kobako/commit/13456e368580f31a451bfc78be59b631c56569c2))
* **runtime:** let no Filesystem open follow a link ([09166ac](https://github.com/elct9620/kobako/commit/09166ac45f2b447f9c7e203794163ebed6c991e4))
* **runtime:** let only build_open_flags make an open's flags ([d1ba0ca](https://github.com/elct9620/kobako/commit/d1ba0ca306d59b533abced2eb8927de12afbb85d))
* **runtime:** list a directory as its Filesystem says, through dir_emit ([c7447a1](https://github.com/elct9620/kobako/commit/c7447a137a5237b2e071ba6500fddd736abe5092))
* **runtime:** merge only directory over directory in an Overlay ([6473956](https://github.com/elct9620/kobako/commit/6473956fd773a858ea34880b6a1d7b8e60018f3f))
* **runtime:** move seeking, flags, hints, allocation and readiness into File ([5d1cd6b](https://github.com/elct9620/kobako/commit/5d1cd6b1d1d626945b5f5c70a5342a8576a017f8))
* **runtime:** open a file made by create alone after the security modules ([5f8d30c](https://github.com/elct9620/kobako/commit/5f8d30c48e08450fa3b1065954fad8ea8e8e5a26))
* **runtime:** open a made file once its directory is unlocked ([1a61088](https://github.com/elct9620/kobako/commit/1a61088b4adbbeaef052e83ad6d8ac19b79d7523))
* **runtime:** open each Mount's root before its Policy applies ([4580697](https://github.com/elct9620/kobako/commit/45806973ab0b99f977b7d90253f8dafa9b1f8e8b))
* **runtime:** open only the entry a call judged on a Filesystem reached by path ([6a650e5](https://github.com/elct9620/kobako/commit/6a650e5f92a4ca06234e613b5dac8f3714de5e89))
* **runtime:** read `..` from where a directory stands, and end a walk beneath its start ([f43e34d](https://github.com/elct9620/kobako/commit/f43e34d7f4d80a0b24ced69e50058995148760a0))
* **runtime:** read a call's flags and path before where it starts ([70bce0f](https://github.com/elct9620/kobako/commit/70bce0f0d5b282e1324ab042d5c29b2e523cb0ae))
* **runtime:** read a dentry's parent and name together when asking if it was removed ([4548d8e](https://github.com/elct9620/kobako/commit/4548d8eac4ba5af76e0c5d29d092bf1cea29be0c))
* **runtime:** refuse a change at an Overlay's super block when it has no upper ([7f4c31e](https://github.com/elct9620/kobako/commit/7f4c31e8db91d09fc6a133708e14f28a26d60675))
* **runtime:** refuse a name no Layer holds before an Overlay changes anything ([f7ed6da](https://github.com/elct9620/kobako/commit/f7ed6da700c2f8b8c6f91b43421b7721ecd648e4))
* **runtime:** refuse one instance as two Layers of an Overlay ([b2c2206](https://github.com/elct9620/kobako/commit/b2c22060f9eceefb2e6a6048bde3960aa4d11dc9))
* **runtime:** refuse removing a path ending in .. as ENOTEMPTY, as Linux does ([a02bac9](https://github.com/elct9620/kobako/commit/a02bac9e9ea300013e90ab396226fe03fbf45f1d))
* **runtime:** refuse to open a directory the host lets no one read ([8dcf10b](https://github.com/elct9620/kobako/commit/8dcf10ba91fdbf196d80ab9dc587eb381091b283))
* **runtime:** refuse to open a link before its Filesystem is asked ([54b0349](https://github.com/elct9620/kobako/commit/54b03493790711056dd051e4492800e444a7d997))
* **runtime:** remove and move through an Overlay's upper as Linux's VFS helpers do ([7973488](https://github.com/elct9620/kobako/commit/79734884adc44c840376b10a0f3dcbec146f6830))
* **runtime:** report the kind a host gives a special file ([b421805](https://github.com/elct9620/kobako/commit/b421805dc4b76cc76f541d1b9e0579329e72a502))
* **runtime:** reserve the room a guest allocates in a Tmpfs and a Bind ([dd94317](https://github.com/elct9620/kobako/commit/dd94317257c3bbbbfd2a2a170a9d5a3783801f43))
* **runtime:** stop asking where a call starts once moves meet every pass ([6990a1c](https://github.com/elct9620/kobako/commit/6990a1c7a33dd9e9e30a7c83398ebf8ed89e8f5b))
* **runtime:** sync a Bind's root and a Ruby Filesystem's directory ([08be1b5](https://github.com/elct9620/kobako/commit/08be1b5975b50e20ca3872649775f92bf617794f))
* **runtime:** sync only as far as asked, cap one call, and let a writer through ([5e2902f](https://github.com/elct9620/kobako/commit/5e2902f95312c985f78053cacf6374db893e174f))
* **runtime:** take O_SYNC and O_DIRECTORY's other flags as Linux does ([ba6bc57](https://github.com/elct9620/kobako/commit/ba6bc57e1ad8264e9035d9808098efe5b846f32f))
* **runtime:** walk out of a link and create through one as Linux does ([c6e4054](https://github.com/elct9620/kobako/commit/c6e40547e52421bb7f8a1f86e549c40f365002ad))
* **wasmtime:** let a directory renamed onto its own path stay ([5fa99ab](https://github.com/elct9620/kobako/commit/5fa99ab7052cf4dbbd6be34bc2d79351d42e6311))
* **wasmtime:** refuse a link to an absolute path through preview1 ([3477e84](https://github.com/elct9620/kobako/commit/3477e840cd15ac4bd6f06105e4ee9842717a05bc))


### Performance Improvements

* **runtime:** ask an Overlay's Layers about each name once ([2528559](https://github.com/elct9620/kobako/commit/25285596d8f2a64bca18f16d6a5f7bfaea6e4d0d))
* **runtime:** ask an Overlay's lowest Layer for no markers ([e101335](https://github.com/elct9620/kobako/commit/e101335e53be004359c2851d7723a2bdd9155d5d))
* **runtime:** ask each Layer once for a name an Overlay looks up ([a17f601](https://github.com/elct9620/kobako/commit/a17f601300f52f7d8d6d4d928c9e3fcf682879e0))
* **runtime:** keep names found standing for the next walk ([51dfee4](https://github.com/elct9620/kobako/commit/51dfee488898f130cb0efdb7cb59d1b7a0a38957))
* **runtime:** open the directories a path walks through in one call ([453ad84](https://github.com/elct9620/kobako/commit/453ad84fed5f84b9f16fcf6148482e90c3280844))
* **runtime:** skip the whiteout lookups an Overlay already answered ([69aaefc](https://github.com/elct9620/kobako/commit/69aaefcc74bcf039a65abcbc6c6e113d29098eb1))
* **runtime:** walk a directory one Overlay Layer shows as that Layer does ([e93dd53](https://github.com/elct9620/kobako/commit/e93dd53a42404d304a94da9b6ea89a5b5f06f009))


### Code Refactoring

* **runtime:** answer a close through flush, as close(2) reads f_op-&gt;flush ([c34eb58](https://github.com/elct9620/kobako/commit/c34eb58b297e5be6ef249af03c6d7655cfd94729))
* **runtime:** answer every VFS call with an errno ([84a0a38](https://github.com/elct9620/kobako/commit/84a0a385149f5a9194fcab9598849cf7c92c46ae))
* **runtime:** hang each entry's operations on its inode, as Linux does ([e21470b](https://github.com/elct9620/kobako/commit/e21470b625255eb85b4b5ff868872f2db5a7967e))
* **runtime:** land each read and write through a Kiocb, as read_iter and write_iter ([bc35dfd](https://github.com/elct9620/kobako/commit/bc35dfd13085b6aee517748996647bd7083cdbc8))
* **runtime:** let the mount layer own what a Guest may do beneath a Mount ([0dcde21](https://github.com/elct9620/kobako/commit/0dcde2143d7935a8e4b205bb03d664974af7edfb))
* **runtime:** move how a thread waits for a lock beneath the VFS ([616f1c8](https://github.com/elct9620/kobako/commit/616f1c82bd946c3501727e6e5e17d842f5b20ae7))
* **runtime:** name a Filesystem's make-and-open atomic_open ([57a6e10](https://github.com/elct9620/kobako/commit/57a6e10cb14e7a7f6ff02d2a7a88b5e18e459165))
* **runtime:** name what a path reports Kstat, as Linux's struct kstat ([0f43bed](https://github.com/elct9620/kobako/commit/0f43bed4242c2236e02c88d00470d1d31180219e))
* **runtime:** name what an open file answers as Linux's file_operations ([ca835e9](https://github.com/elct9620/kobako/commit/ca835e99b821845bcfa56648ff7336c67242bbd7))
* **runtime:** spell a Kstat's fields as Linux's struct kstat does ([ec73cac](https://github.com/elct9620/kobako/commit/ec73cac38e9b7e8b9162ea59ebc35de7e9394c8d))
* **runtime:** spell each file type as Linux's FT_* names it ([796fac4](https://github.com/elct9620/kobako/commit/796fac412cae9c70b6f80e7f33946fe960ed520e))

## [0.29.0](https://github.com/elct9620/kobako/compare/v0.28.0...v0.29.0) (2026-10-26)


### ⚠ BREAKING CHANGES

* a class's alias or define_method copy of a method mixed into Object or Module is no longer reachable from the guest; define the method on the Service's own class to expose it.
* a narrowing predicate no longer reaches a method a library mixes into Object or Module; define the method on the Service's own class to expose it.
* **wasmtime:** a struct literal no longer builds the wasmtime driver's Config outside its crate; start from `Config::default()` and assign each field.
* **runtime:** a struct literal no longer builds OpenOptions, Metadata, DirEntry, Snapshot, Capture, or Usage outside kobako-runtime; use their `new` or `Default` and assign each field.
* a narrowing predicate no longer reaches a built-in method an object copies, aliases or rebinds, nor a private method it forwards; write the method in Ruby to expose it.
* kobako-codec renames `Decoder::at_end` to `is_at_end`, `Decoder::read_only_value` to `read_sole_value`, and `Decoder::with_value_limit` to `with_value_budget`; the kobako crate renames `handles::Detached` to `handles::DetachedHandles`.
* a guest block called from another Thread or Fiber, including through Enumerator#next, raises ThreadError instead of running.
* a guest payload holding more than memory_limit / 16 values is refused where it used to decode.
* the Guest ABI is version 5, so a Guest Binary built against version 4 is refused at Sandbox construction until rebuilt. In kobako-transport, Reply gains a Break arm and YieldReply::Break carries no payload. The Yielder trait of kobako-runtime gains frame and takes the frame in yield_to_block; the Guest trait of kobako-core and the MrbGuest trait of kobako-mruby take the frame in yield_to_block; Downcall::Yield carries frame and args.
* **io:** putc, IO#read and SystemCallError.new raise RangeError for those numbers instead of writing, refusing or ignoring them.
* **guest:** kobako-mruby drops the narrow_int method on Kobako, the IntegerOutOfRange type and the Interpreter variant of CodecError; a codec builds a guest Integer from a wire integer through beni's IntoValue.
* **guest:** the kobako guest crates name beni 0.25's types, so a shell or codec built on them moves to beni 0.25 with them.
* **guest:** the default memory_limit is now 4 MiB. JSON.parse in the guest answers an Integer of any width exactly, where it used to answer a Float past 32 bits.
* **io:** reading `IO#sync` after assigning a non-boolean now answers true or false. It used to answer the assigned value, and nil used to read back as true.
* **wasmtime:** a Service answer past 16 MiB now raises a Service failure in the guest where it used to raise the transport error, and an answer the host cannot write into guest memory now traps the invocation.
* **wasmtime:** a Guest Binary stalling while an invocation sets it up ends in Kobako::TimeoutError, and a cap tripped there raises its own error, where it used to hang or trap as a generic failure.
* **guest:** a Service or Extension backend bound at the path File fails its first invocation, naming the segment the Guest Binary now defines.
* **runtime:** the Runtime trait's invoke takes the invocation's Grants as a fourth argument, so every engine implementing it must accept them.
* Sandbox#bind and the Rust SDK's bind raise ArgumentError for a path whose first segment is Kobako, where a path such as Kobako::KV used to bind.

### Features

* build a Kobako::Filesystem::Overlay one Layer at a time ([f776824](https://github.com/elct9620/kobako/commit/f776824e3be77eeea0874fd94dd89d42ce92de26)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* cap the files a script holds open with open_file_limit ([e587abf](https://github.com/elct9620/kobako/commit/e587abf02dfbbc44792469dd0515780647849ac5))
* check what a rename moves as it moves, refusing a directory beneath a Policy ([23794bf](https://github.com/elct9620/kobako/commit/23794bfcb54e148126e29873fa9b52d9e3de8d8c))
* give a Memory or Temporary a count of inodes from Ruby ([8b390e3](https://github.com/elct9620/kobako/commit/8b390e3da88c59c7b0120c6f092a372da0c4ddee))
* give a Memory or Temporary a limit from Ruby ([14592af](https://github.com/elct9620/kobako/commit/14592af11b49c5e9e6e87aef514ad5061283a50f))
* **guest:** carry every integer msgpack encodes in both directions ([ec349f9](https://github.com/elct9620/kobako/commit/ec349f98fcb38443d9f9dfc45701e2ce87ff7710))
* **guest:** carry mruby-bigint so an Integer has no width of its own ([a74266d](https://github.com/elct9620/kobako/commit/a74266d3e7b1295b75770b62894b232195f9b3bb))
* **guest:** ship File in the default Guest Binary over the filesystem Grants ([535527b](https://github.com/elct9620/kobako/commit/535527b2c6beb82fe37758df62c3804ce5c7191a)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **guest:** widen the guest Integer to 64 bits ([7236a26](https://github.com/elct9620/kobako/commit/7236a26285dfdef175048f659c1094dd3bbb5b4d))
* **io:** answer File and IO beneath a Mount as CRuby does on Linux: an Integer mode of `File::Constants` at CRuby's Linux values, `wx` for an exclusive create, `IO.new` over a guest file with or without a mode, `IO#pos=`, and the Errno classes EFBIG, EDEADLK, EXDEV, ENAMETOOLONG, and EMFILE ([e1f484c](https://github.com/elct9620/kobako/commit/e1f484c713df4d894744833836cf9a29ba9677ee), [14cadd8](https://github.com/elct9620/kobako/commit/14cadd88ac5a5dcb8f73b252b68c493488b3e78a), [6d50ca4](https://github.com/elct9620/kobako/commit/6d50ca4d79b70956d113f0798255300aa8a7fe92), [56c5665](https://github.com/elct9620/kobako/commit/56c5665e4c87ac30b8035aaed207ce840efad25c), [db3402c](https://github.com/elct9620/kobako/commit/db3402cd5c9c67ae48fb0363e1153a76acc55c17), [df26095](https://github.com/elct9620/kobako/commit/df26095c681704cef0a8249c8b30797957fb8bd0), [77669cc](https://github.com/elct9620/kobako/commit/77669ccd958ea9518e69b50670f2804d66c9e1c5), [1802d5a](https://github.com/elct9620/kobako/commit/1802d5a32618f33cc189e24f0de4dbfda074e3db), [b8ea9cd](https://github.com/elct9620/kobako/commit/b8ea9cdb6ecab7adae7f5487cffdb57889bfbbb5), [8a090e6](https://github.com/elct9620/kobako/commit/8a090e6f6949ec8019743d903c712e122d7743f9), [dbed1ce](https://github.com/elct9620/kobako/commit/dbed1ce20eed6c6f1b6715f70431f0f6a7012e9e), [7679a6f](https://github.com/elct9620/kobako/commit/7679a6feb0fce0b00c89f36ed33bd5d872f86abe), [67876a7](https://github.com/elct9620/kobako/commit/67876a78764f8afe1b11167471d3d94e81c92af1))
* **json:** read and write an Integer of any width exactly ([c839ad0](https://github.com/elct9620/kobako/commit/c839ad0401b1e2f6a6f8c0689d6cd7ed7c4885b3))
* let a block's break or return unwind a Service as a plain method ([4e9eca0](https://github.com/elct9620/kobako/commit/4e9eca05f1647c8b6409fc00d08317b431c0c648))
* let a Host App bound how long a Guest Binary takes to be set up ([2addab0](https://github.com/elct9620/kobako/commit/2addab002550539e3ebb24bdd599dd424c2dc3d9))
* mount a Filesystem written in Ruby ([891106c](https://github.com/elct9620/kobako/commit/891106c5cd91f4bd59986a75965b2f79ba97495e)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* mount a Kobako::Filesystem on a Sandbox for the guest's File ([118e1ab](https://github.com/elct9620/kobako/commit/118e1ab99ddb22b205ef1580285cda04e55ebdf4)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* name what a Ruby Filesystem's path holds by the ino its stat answers ([adb2363](https://github.com/elct9620/kobako/commit/adb2363ae56c281d2d443e9f0c8386ed7788eea6))
* **runtime:** bound the files and directories a Memory or Temporary holds ([8d0be0a](https://github.com/elct9620/kobako/commit/8d0be0ab3dc8c11bcb96865b0bf1a0bbb8dd3b16))
* **runtime:** bound what a Memory or Temporary holds, 64 MiB by default ([2557d1b](https://github.com/elct9620/kobako/commit/2557d1ba7530aacfddf908aeddac561c4fbc5c8a))
* **runtime:** draw every device a host does not name from one source ([210d55b](https://github.com/elct9620/kobako/commit/210d55b1b4e0699dc5ef56b4b6930be01658a3c6))
* **runtime:** hand each invocation its Grants and let an engine declare the kinds it supports ([cba90ee](https://github.com/elct9620/kobako/commit/cba90eed09c8afcb23080cef1c9cbb3650648472)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** keep a directory descriptor's identity its own while open ([6267642](https://github.com/elct9620/kobako/commit/6267642ea831917be76a0101e8d206ccfa8834c1))
* **runtime:** let a dispatch handler abandon its invocation ([179da9e](https://github.com/elct9620/kobako/commit/179da9ee1f31fed9e6d0c149faee0ad55f8db487))
* **runtime:** let a Filesystem's file refuse its close ([af16007](https://github.com/elct9620/kobako/commit/af1600797b098796dd6f329672c7d04e2e1cd2fa)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** let a Mount decide its own access as the one kind of Grant ([5c9189e](https://github.com/elct9620/kobako/commit/5c9189eea8ac61cf165dca1b38e459c4f14acdd0)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** let a Mount's Policy judge the spelling the host stores ([5281057](https://github.com/elct9620/kobako/commit/52810573f22d2a3edfae9b34b7767a5f440fba15))
* **runtime:** let the records a Filesystem or an engine builds gain fields ([c0ef88d](https://github.com/elct9620/kobako/commit/c0ef88d0b6df16d651e4c49226e41667307d772f))
* **runtime:** refuse a Mount at a path that is no absolute guest path ([a525758](https://github.com/elct9620/kobako/commit/a5257589f9d831b9a3b6d1952df6e5c8469630e1))
* **runtime:** report a link a lookup does not follow as a link ([8c1e0b3](https://github.com/elct9620/kobako/commit/8c1e0b3e63fbc91b10f11cd91817ce94de24c7e6))
* **runtime:** report the identity of what a path holds ([392bc0e](https://github.com/elct9620/kobako/commit/392bc0e9f2fb935934a0031bf7d64dec0b27df6a))
* **runtime:** say whether a path beneath a Mount may pass a link ([7706a25](https://github.com/elct9620/kobako/commit/7706a2537bf8e5975b2b227bef0c05cb48c09f4b))
* **runtime:** seed a Memory from a list that may not hold, answering why ([8ac2dfd](https://github.com/elct9620/kobako/commit/8ac2dfdf73b84fe2e53405a653d861ddca9ea98c))
* **runtime:** ship the Memory, Temporary, Directory, and Overlay filesystems ([c60c453](https://github.com/elct9620/kobako/commit/c60c4535e966ffd501e03d7be7fef0a44d860b0b)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** stack an Overlay from Layers, each read-only or writable ([6c88188](https://github.com/elct9620/kobako/commit/6c88188cd7992c218f8c5a3be30981e685804078)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **sdk:** hand a Host App the whole filesystem vocabulary as kobako::filesystem ([3998574](https://github.com/elct9620/kobako/commit/3998574fcc3eb5c1b9a58d657c9d6ebda7aa4914))
* take a setup_timeout for building a Sandbox over a Guest Binary ([22d19a3](https://github.com/elct9620/kobako/commit/22d19a3ee61a7726ba9059ad2796e83e2ca2f98e))
* **wasmtime:** let Config gain a cap without breaking a frontend ([55d8093](https://github.com/elct9620/kobako/commit/55d80933b958bab67f1b94deb7633272dc56f972))


### Bug Fixes

* append through a Filesystem's file only in one step ([0509ca7](https://github.com/elct9620/kobako/commit/0509ca70d2d5a832303973ba0f7280be0731fd3d))
* ask a mount's block once for a read ([f89bd16](https://github.com/elct9620/kobako/commit/f89bd16c1a71ed1d385ab9d3ac5974ac3f0a9103))
* **deps:** require a msgpack without the Buffer#clear use-after-free ([46638db](https://github.com/elct9620/kobako/commit/46638db4ca5b893843558aa4430ff31f966258aa))
* **deps:** require an lru whose pop survives a panicking key ([ab837f3](https://github.com/elct9620/kobako/commit/ab837f3cdd0fc0356d3ae7ce2b7c1f595d4cd6f3))
* end the run when a host callback raises beyond StandardError ([bb96c87](https://github.com/elct9620/kobako/commit/bb96c87dbb1d7337d2478376e9b8366d5a298e1f))
* follow no link swapped in after a Policy judges a path ([ed93213](https://github.com/elct9620/kobako/commit/ed9321303dd45e113fc413e99e1240118cc4bbe4))
* **guest:** name the segment a bind path meets when the Guest Binary already defines it ([0dc1766](https://github.com/elct9620/kobako/commit/0dc1766ff60a1ef03a5b0c337dfd02041fb3fb8f))
* hold an Overlay's lock across each call, waiting without the GVL ([b8e7342](https://github.com/elct9620/kobako/commit/b8e734273fdc577a40be97c43c46d9548d66c625))
* **io:** build Errno and IOError as CRuby does ([da77c47](https://github.com/elct9620/kobako/commit/da77c4725d3701ba982f5425b1fcf2fb0038ac89))
* **io:** carry a stream's descriptor in its payload, not in hidden ivars ([76ca3c0](https://github.com/elct9620/kobako/commit/76ca3c03fdef537041a167bb58b1af2b176d772a))
* **io:** keep a stream's bookkeeping out of its instance variables ([5ecf833](https://github.com/elct9620/kobako/commit/5ecf8332c2ebff9a1d01c528fa3af31afdebdee3))
* **io:** keep the number a SystemCallError is built with ([5fd327a](https://github.com/elct9620/kobako/commit/5fd327add59173cd5756fecb41d97aebcba7b881))
* **io:** raise each code the engine answers as its own Errno ([eb6382e](https://github.com/elct9620/kobako/commit/eb6382e506a30e82576fa12ab9859e7d35be2b17))
* **io:** raise Errno::EIO for a file failure no other code names ([8a0447d](https://github.com/elct9620/kobako/commit/8a0447d2d09ea83e6f7771cf0411bfd6deec3d1a)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **io:** raise RangeError for a number past what putc, read and errno take ([6f87cc0](https://github.com/elct9620/kobako/commit/6f87cc08dff7146415f80ca25cd75ddbec4391c0))
* **io:** raise the error a failed file write names ([bcc8e00](https://github.com/elct9620/kobako/commit/bcc8e00662741fcac3b91f58c0b60f4a79d2ab9f))
* **io:** write a file to the end when its Filesystem takes it in parts ([029b439](https://github.com/elct9620/kobako/commit/029b43939a3a48bc2925057df69bfcb85b1a0548))
* keep a link within the directory a descriptor opened ([952dd05](https://github.com/elct9620/kobako/commit/952dd0556969683f44798da94f9fc7a17c1f6d55))
* keep a mount's block and Ruby Filesystem in place under GC compaction ([4a88c05](https://github.com/elct9620/kobako/commit/4a88c054ba22ea15cdf1ca5d691053a0f81d0661))
* pass an Errno a Ruby Filesystem raises through as itself ([b107a0f](https://github.com/elct9620/kobako/commit/b107a0f058da2a642317de4edd911fa7001e55bc))
* raise a signal during a process's first run as itself, not fatal ([7803e19](https://github.com/elct9620/kobako/commit/7803e19cb3812d9ff5184f50cc7d3836da7e3087))
* raise ArgumentError for files a Memory cannot be seeded with ([2b89c57](https://github.com/elct9620/kobako/commit/2b89c579519961529e3f3a618eda5d9b7d421d75))
* read a real File a Ruby Filesystem opens to its end ([019c523](https://github.com/elct9620/kobako/commit/019c523a365c4de9cee6b38b263b1ea621b8897f))
* refuse a copy of a method mixed into Object or Module ([4476af9](https://github.com/elct9620/kobako/commit/4476af9993da9e6dabc22ed8cc5dcd45b1ec6a3c))
* refuse a guest block run off the fiber driving its invocation ([3a5e144](https://github.com/elct9620/kobako/commit/3a5e144431ac316290b3136a7b22be05783b0d13))
* refuse a guest payload holding more values than the memory cap allows ([51999f2](https://github.com/elct9620/kobako/commit/51999f2833a9c37e8fe43004f6b6568665a4fa0b))
* refuse a keyword Memory.new does not know ([ecd4660](https://github.com/elct9620/kobako/commit/ecd4660a2d9d001286adb955c4aca4356685b5f4))
* refuse a Mount by the native rules alone, at mount time ([c371d6d](https://github.com/elct9620/kobako/commit/c371d6d9088cb6a9d924b847a30cec4f0348f8f6))
* refuse a mount of what is no Filesystem as the wrong type ([0f53e4b](https://github.com/elct9620/kobako/commit/0f53e4b3f2e497577019c5afbb4f430409e83f3f))
* refuse a Ruby Filesystem's write that claims more than it was handed ([3183b65](https://github.com/elct9620/kobako/commit/3183b65dad1a913c87b327a55c7c104fc2360adb))
* refuse a Service path under the Kobako namespace when it is bound ([5a83c14](https://github.com/elct9620/kobako/commit/5a83c145118abec8065d3846e2c73e51f9491757))
* refuse every method built into Ruby, whatever its owner ([963a316](https://github.com/elct9620/kobako/commit/963a3169a7607e83ab0bd2fa98296326efaacb02))
* refuse every method mixed into Object or Module ([70de6c1](https://github.com/elct9620/kobako/commit/70de6c19ddbcdb8038873d6e06a096c188169f8d))
* run a stored block as the block of the Call that carried it ([bf33dc1](https://github.com/elct9620/kobako/commit/bf33dc1fd40c83498c6c12b0be52b3a835a144cf))
* **runtime:** answer a host failure as the error naming it ([effd43a](https://github.com/elct9620/kobako/commit/effd43a85a3ba69aaa068d2c384c3b5cb466161c))
* **runtime:** append to a Directory file in one host write ([4a5450a](https://github.com/elct9620/kobako/commit/4a5450a67e202e45299175c4fe7528cf50489f0e))
* **runtime:** copy a file up whole when its Layer writes in parts ([89d87f7](https://github.com/elct9620/kobako/commit/89d87f7225611786467968ec34eba5a8223b5fc5))
* **runtime:** judge a link an Overlay's Layer holds as the link itself ([959c1f3](https://github.com/elct9620/kobako/commit/959c1f3dab6f6948baabbd914bbb86dfff090f7b))
* **runtime:** leave an Overlay unchanged when a removal or rename is refused ([a7bee4b](https://github.com/elct9620/kobako/commit/a7bee4b2a465a0ef0ad2e376c281dca82a0df0e1))
* **runtime:** let a file or link in a Layer hide what lies below it ([fd579f6](https://github.com/elct9620/kobako/commit/fd579f679cfa8a83ec7d139066bc1a4570af398b))
* **runtime:** make every Filesystem answer the methods that keep a guarantee ([00f5af6](https://github.com/elct9620/kobako/commit/00f5af63f34ac7722249746d0b0eb566da618803))
* **runtime:** move a directory made again as the writable Layer's own ([ac3e864](https://github.com/elct9620/kobako/commit/ac3e864bbb0ce5d61def45e0403239be405481d3))
* **runtime:** move a directory onto one that holds only markers ([934f0c3](https://github.com/elct9620/kobako/commit/934f0c39e0ad1189bdb1cb0461671245dea32f93))
* **runtime:** open a file already there without writing to create it ([7f76a1a](https://github.com/elct9620/kobako/commit/7f76a1af575739ae16c5daeb1df8268af44cea63))
* **runtime:** panic on files a Memory cannot be seeded with ([cf5c835](https://github.com/elct9620/kobako/commit/cf5c835d7df8bf82972487280c6a6c79be955a68))
* **runtime:** put an Overlay's markers back when the change fails ([78ddeed](https://github.com/elct9620/kobako/commit/78ddeeddda8b9f797a80ec3796b28e04cf99ffc9))
* **runtime:** refuse a backslash in a Directory path on Windows ([88b5719](https://github.com/elct9620/kobako/commit/88b57195325b168395248a82b94a5ebf7e5f4142))
* **runtime:** refuse a file moved beneath itself as no directory ([bfabb52](https://github.com/elct9620/kobako/commit/bfabb52b27080ee9e5000bd5524ea201a7e33d80))
* **runtime:** refuse a host name that is not UTF-8 as an illegal sequence ([c4ff030](https://github.com/elct9620/kobako/commit/c4ff030ffa8e29fa1b10df4aaf6af65162c76353))
* **runtime:** remove no directory as a file on any host ([c9c0820](https://github.com/elct9620/kobako/commit/c9c0820fd39c0744b9d9c367b977f6587d1f9589))
* **runtime:** rename and copy up through an Overlay as overlayfs does ([ada5a86](https://github.com/elct9620/kobako/commit/ada5a86a8647d89666e9de808eb13ba638882e51))
* **runtime:** reserve an Overlay's marker name in any case ([ef39923](https://github.com/elct9620/kobako/commit/ef399230eabe01ad6eed632b2753880ae1fc322c))
* stop a guest-chosen method name from becoming a permanent Symbol ([83b19dc](https://github.com/elct9620/kobako/commit/83b19dc9231a9e62e292eb71de295ba3cd5b3523))
* tell a Ruby Filesystem's refusal from a method it lacks ([670d0b6](https://github.com/elct9620/kobako/commit/670d0b659c8735a3b69169a7572a23d5f3623724))
* type a Ruby Filesystem's file as answering fsync and close apart ([bb1d6ff](https://github.com/elct9620/kobako/commit/bb1d6ff05bcbb2197d42e00ee1ed7c4dad3f231c))
* type a Ruby Filesystem's optional methods and a mount's access ([e64fdec](https://github.com/elct9620/kobako/commit/e64fdeca499d9d08fbc52d9daf31902aa77190fc))
* type a Ruby Filesystem's stat as answering ino ([54ead22](https://github.com/elct9620/kobako/commit/54ead222fc91761c51539a7985283cf54f436612))
* **wasmtime:** answer a path past Linux's limits as NAMETOOLONG ([af43917](https://github.com/elct9620/kobako/commit/af43917e30a634d6c1bd70813044967bd1057ba3))
* **wasmtime:** answer a stat that follows no link with the link itself ([ad0072e](https://github.com/elct9620/kobako/commit/ad0072e03ecc363487598a507de20a8f7aec2927))
* **wasmtime:** answer dot paths, creates, and far seeks as Linux does ([68c234e](https://github.com/elct9620/kobako/commit/68c234e06859b93fb986bdbab92cca944ce39700))
* **wasmtime:** answer every preview1 call that reads a descriptor from kobako's own table ([d0e39ae](https://github.com/elct9620/kobako/commit/d0e39aebd6d729d49111340af7f2af4e37aa7909)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **wasmtime:** answer fd_allocate beneath a Mount as unsupported ([e3d2071](https://github.com/elct9620/kobako/commit/e3d20713e4474cd637dacfece99e52b80d7ad2f6))
* **wasmtime:** answer a Call the host cannot serve with the reason ([cf60dcc](https://github.com/elct9620/kobako/commit/cf60dccc63a0d0cfc959f701b7212c78beafa528))
* **wasmtime:** bound what one preview1 call copies to wasmtime's hostcall fuel ([097c554](https://github.com/elct9620/kobako/commit/097c55426c1e71467bb1e372abc190331dd3e601))
* **wasmtime:** give each writer of a cached artifact its own temp file ([995a46e](https://github.com/elct9620/kobako/commit/995a46e99dc1c485a303bb7f023b4e668a2801a3))
* **wasmtime:** grant the compile instance no ambient authority ([c3edc71](https://github.com/elct9620/kobako/commit/c3edc71ab99dac57cbabfc685a7cc60a5a5c06ac))
* **wasmtime:** check path_open's flags as wasmtime-wasi does ([22eb494](https://github.com/elct9620/kobako/commit/22eb4944117260831e92fe616b02888078c02b0c))
* **wasmtime:** hold the whole invocation to its deadline ([231e325](https://github.com/elct9620/kobako/commit/231e32592699008adf3105050bee8b5528ea27a8))
* **wasmtime:** judge the cache directory itself, not where a link leads ([6baf6fd](https://github.com/elct9620/kobako/commit/6baf6fd2ad845cea83049c4b2bb51174aa205cd0))
* **wasmtime:** key the compiled-artifact cache by the engine that compiles it ([b43bad2](https://github.com/elct9620/kobako/commit/b43bad2fe176c153ed82a3a8825698414df78dfa))
* **wasmtime:** list a directory once for each listing a guest reads ([c333001](https://github.com/elct9620/kobako/commit/c3330011725c3dba01ea248ed7d1dfea31085af0))
* **wasmtime:** look up what stands before a dot path as Linux does ([0898eaf](https://github.com/elct9620/kobako/commit/0898eafb55397c84ca9007561ddb35dd007ed2b8))
* **wasmtime:** place an append at the end as the file stands when it lands ([d7291c4](https://github.com/elct9620/kobako/commit/d7291c4f32fb1f5f2494c69c76796476bbcf4d43))
* **wasmtime:** reach the artifact cache through the directory it checked ([462fe91](https://github.com/elct9620/kobako/commit/462fe918d516cd639e405b06a5e280a9e58624df))
* **wasmtime:** refuse a `..` that steps out of a host link ([4599386](https://github.com/elct9620/kobako/commit/45993868c7334376f5d1a455afbd15fe4a2146bc))
* **wasmtime:** refuse a directory made in an opened directory's place ([5e67d4c](https://github.com/elct9620/kobako/commit/5e67d4cd2a52e3aa37bdd615fe1ae101a618db88))
* **wasmtime:** refuse a link an open asks not to follow ([123a01b](https://github.com/elct9620/kobako/commit/123a01b01f59cc69c0e3a23f9aeb01aa89132c07))
* **wasmtime:** refuse a link to a directory an open asks not to follow ([eec218f](https://github.com/elct9620/kobako/commit/eec218fdd5584f641070032cf1110ef1683eaae5))
* **wasmtime:** refuse a path through a link beneath a Mount with a Policy ([3da1641](https://github.com/elct9620/kobako/commit/3da16416692ade01db2d9cf366d54d3ec5f50605))
* **wasmtime:** refuse a rename of a file onto a path ending in a slash ([486a0ab](https://github.com/elct9620/kobako/commit/486a0ab3584772b58e181d5de57ef505e610eb78))
* **wasmtime:** refuse to remove or move a Mount's root ([9f2e000](https://github.com/elct9620/kobako/commit/9f2e000115a4dd4aecfcc4b1cd39b23f6f20fe05))
* **wasmtime:** require wasmtime 49.0.4 for the aarch64 br_table fix ([390e30b](https://github.com/elct9620/kobako/commit/390e30ba51ed4175820f2bb230e3ad5b0ad1e9a5))
* **wasmtime:** resolve a `..` and a trailing slash as a host does ([d2d04c1](https://github.com/elct9620/kobako/commit/d2d04c1fff24d8829b2cf4fcbf628565f35eeadc))
* **wasmtime:** resolve a link a stat names with a trailing slash ([6da98fa](https://github.com/elct9620/kobako/commit/6da98facbccaa9bf6d8f8280a56841e19a7c879b))
* **wasmtime:** sync a cached artifact before renaming it into place ([097efc7](https://github.com/elct9620/kobako/commit/097efc77599545bb2a5e729c75d23082470ed8f4))
* **wasmtime:** take wasmtime 49.0.3 for its sandbox advisories ([7672592](https://github.com/elct9620/kobako/commit/76725923cac50473c7e3a21cc5121e3cbba0cba5))
* **wasmtime:** trap a guest field address past the address space ([de5d47e](https://github.com/elct9620/kobako/commit/de5d47e10aa5d978573e46a7cb3453ff248d006e))


### Documentation

* **spec:** register the decoder and detached-table names the conventions give ([469636b](https://github.com/elct9620/kobako/commit/469636b25fb9bd1768e6afe6604da3614ac18e95))


### Code Refactoring

* name the value budget and decoder queries by the conventions ([918f748](https://github.com/elct9620/kobako/commit/918f7488dea13d27def92dca9e31128d90856f1c))


### Build System

* **guest:** rebuild the guest crates on beni 0.24 ([4599337](https://github.com/elct9620/kobako/commit/4599337261d1d28ff8c36435062d34cbccf09abb))
* **guest:** rebuild the guest crates on beni 0.25 ([a06dfd2](https://github.com/elct9620/kobako/commit/a06dfd25958ded9c82072149d73e56372343ba31))

## [0.28.0](https://github.com/elct9620/kobako/compare/v0.27.0...v0.28.0) (2026-10-13)


### ⚠ BREAKING CHANGES

* Sandbox#preload(code:) and Sandbox#flag raise ArgumentError for text whose bytes are not UTF-8, where they accepted it and each invocation then raised EncodingError.
* **guest:** preloaded bytecode whose top level raises ScriptError itself now fails as a SandboxError carrying ScriptError, not as Kobako::BytecodeError.
* **transport:** the stdin layout a Guest Binary reads changed within ABI 4.
* **transport:** the ABI version is 4, so a Guest Binary built for ABI 3 is refused at Sandbox construction.
* a memory budget or deadline reached during a Service answer or a yielded block now raises Kobako::MemoryLimitError or Kobako::TimeoutError instead of Kobako::Transport::Error or a plain Kobako::TrapError, and guest code can no longer rescue it.
* **pool:** a Pool no longer replaces a Sandbox after its holder raises Kobako::TrapError; the next checkout receives the same Sandbox and the setup block does not run again.

### Features

* compile a Sandbox's preloaded source once and replay its bytecode ([4d6d438](https://github.com/elct9620/kobako/commit/4d6d43813a469a7e3bdd075aba29c9700459825c)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* compile the Rust SDK's preloaded source once at the seal ([cebe7a9](https://github.com/elct9620/kobako/commit/cebe7a918aebe6a6cf3ba4b57356a3a5db2ccf33)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* **guest:** compile a Preamble's source snippets without running them ([1c649b8](https://github.com/elct9620/kobako/commit/1c649b809c6d72c52f437cd19a89c1972201a5f0)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* **guest:** raise Kobako::UnsupportedError when a host does not serve a call ([db003af](https://github.com/elct9620/kobako/commit/db003af75cf2d11b5f644986aa77c0408f5f59ba)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **guest:** rebuild the guest crates on beni 0.21 ([8ec00ff](https://github.com/elct9620/kobako/commit/8ec00ff94ec21b6bbfe8b88e0a4e75f4489dd692))
* let a Host App set the flags a Guest Binary may switch on ([9bee4cc](https://github.com/elct9620/kobako/commit/9bee4cc899623c3b4112db5719adbae5df93b2f9))
* **runtime:** compile a Preamble's snippets on an instance of their own ([303432d](https://github.com/elct9620/kobako/commit/303432dd90ed62dc378391515e68e784e1b473a4)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* **transport:** carry a compile request and its answer ([f30958e](https://github.com/elct9620/kobako/commit/f30958e7d61c95667c32cfee7d9b2d2f74550a8e)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* **transport:** carry each operation as a tag on one channel per direction ([c7d574b](https://github.com/elct9620/kobako/commit/c7d574b59a42e58632f2bdc46cc9a8e4c7ac6121)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** keep an unknown request's body, and refuse tag 0x00 ([edb64df](https://github.com/elct9620/kobako/commit/edb64df8f87694d17c5b6fd71ac63329023306ec)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** name the Frames a Sandbox is set up with ([52b25aa](https://github.com/elct9620/kobako/commit/52b25aa48d321ce8ea7dc9532cfade062118c64f)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** set an invocation up from a Preamble of tagged records ([84d4498](https://github.com/elct9620/kobako/commit/84d4498464f94d7312f26931ddd4ec43894a6654))


### Bug Fixes

* end the invocation as the trap a host callback into the guest hits ([b8f47d3](https://github.com/elct9620/kobako/commit/b8f47d3699a19adcfd5596af93136401a286c761))
* **guest:** tell an unreadable bytecode snippet from one that raised ([fc5156d](https://github.com/elct9620/kobako/commit/fc5156d783d5ab21164df533bc97ec4afcf0ca09))
* keep a compile's bytecode only when the Preamble still fits it ([765db08](https://github.com/elct9620/kobako/commit/765db08ad31c8f5163794c7e144355f3237af93b))
* name the operation a Guest Binary answers as unsupported ([1027884](https://github.com/elct9620/kobako/commit/1027884ace67519dc37736bd4e87952c17222f5d)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **pool:** keep a Sandbox whose holder met a trap ([27730b9](https://github.com/elct9620/kobako/commit/27730b9e4f05985d07bc5c801501333735266d05))
* refuse a constant name longer than the guest can intern ([2a3237f](https://github.com/elct9620/kobako/commit/2a3237fa7bb7b7fdbbde05487ba0d5c4a8fdc33b))
* refuse snippet source and a flag that are not UTF-8 when registered ([b7d9653](https://github.com/elct9620/kobako/commit/b7d9653bb4e659708c2b996620fc3751d1918c29))
* **sdk:** give Options::default() the caps the Ruby frontend defaults to ([af36434](https://github.com/elct9620/kobako/commit/af364348345e8e6dfe9c383facea388f3e12f8c0))
* stop telling callers to discard a Sandbox over an unframeable outcome ([f7938e9](https://github.com/elct9620/kobako/commit/f7938e9887b9cdccf611b56be28dc3385a6cef00))
* **transport:** answer an unrescued UnsupportedError in kobako's own words ([13f3b45](https://github.com/elct9620/kobako/commit/13f3b45c180226175b948e20aaa740a17bc6fc77)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** read only an unassigned tag as an unknown request ([fcb81b5](https://github.com/elct9620/kobako/commit/fcb81b5c38d001b729a10287443c5012281b76b6)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **wasmtime:** keep a compile answer only when it covers every source snippet ([93e9ddd](https://github.com/elct9620/kobako/commit/93e9ddd79f714446ae713a3145c59d3d2f4145dc))
* **wasmtime:** tell every frontend how to recover, not only the gem ([cab805a](https://github.com/elct9620/kobako/commit/cab805ab62441a0ca2c78775b7a0d7ce9cc05c43))
* **wasmtime:** word a missing or mistyped export one way ([8ab0aee](https://github.com/elct9620/kobako/commit/8ab0aeec8bda2960b6cab0502ef51860ea9093b8))


### Code Refactoring

* **guest:** let export_guest! frame what a guest answers ([1ec566f](https://github.com/elct9620/kobako/commit/1ec566f9f5c6b29c07f9293df344ce7e13fb7182)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **mruby:** name a codec's refused position Unserved ([91979f9](https://github.com/elct9620/kobako/commit/91979f9546a3fa2d2dec8c136ed6affc521ba6fb)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** hand a frontend the decoded Outcome ([0da6aac](https://github.com/elct9620/kobako/commit/0da6aac0f7943d694a5a4ab9439b2d6c527ae1b0)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** hand a frontend the decoded Yield Reply ([e80ab54](https://github.com/elct9620/kobako/commit/e80ab54e36c2a80b0f746c675f85bd1238fd4331)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** let the ABI endpoints frame and read the Frames ([dea069a](https://github.com/elct9620/kobako/commit/dea069ac49a59c12a6f7102ed3cf2925f316cbff)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** let the engine frame a run's entrypoint and payload ([62f9c94](https://github.com/elct9620/kobako/commit/62f9c9407ff3ce690723625bea075fa49d2dda47)), closes [#73](https://github.com/elct9620/kobako/issues/73)


### Build System

* **guest:** rebuild the guest crates on beni 0.22 ([fd6aeb9](https://github.com/elct9620/kobako/commit/fd6aeb92705fa53c52e2cd75b4918a58baa6637e))
* **guest:** rebuild the guest crates on beni 0.23 ([a6782da](https://github.com/elct9620/kobako/commit/a6782dad4c2c68a25573f82a8a16588c09856d23))

## [0.27.0](https://github.com/elct9620/kobako/compare/v0.26.0...v0.27.0) (2026-09-20)


### ⚠ BREAKING CHANGES

* **guest:** a pattern's allocator is undefined from the moment the capability installs rather than from its first wrap, so allocating one is refused for the missing allocator throughout an invocation, where before the first statement could still reach an uninitialized carrier.
* **mruby:** `kobako_mruby::dispatch` takes `Option<Proc>` where it took a `Value` that could be nil. A gem passes the block its method read off its own frame; `None` says there is none.
* **json:** a JSON failure whose error class the guest replaced reaches the Host App as a guest exception rather than as a trap.
* **json:** JSON.parse refuses a second positional argument. Options passed as a positional Hash, the shape MRI also refuses, must be written as keywords.
* **mruby:** an object bearing a capability reference's class name without being one is refused as a value the wire cannot carry, where it previously crossed as a reference to whatever identifier it held.
* **mruby:** an object whose class carries a list's or a map's name without being one is refused rather than read as that container, both as the invocation's own answer and as a dispatch argument.
* **guest:** `Kobako::raise_transport_error`, `raise_service_error` and `reraise` are gone. A flow of its own builds `Kobako::transport_error` or `service_error` and hands the result back as `Err`, which beni raises at the guest call site.

### Features

* **gate:** hold a crate README's install snippet to its manifest ([31f6926](https://github.com/elct9620/kobako/commit/31f692602de6e1a2d9e5f84872164e83c4008e50))
* **guest:** rebuild the guest crates on beni 0.17 ([b397701](https://github.com/elct9620/kobako/commit/b397701231c7d8718503d24f73b175676d0d1be3))
* **guest:** rebuild the guest crates on beni 0.18 ([ae232eb](https://github.com/elct9620/kobako/commit/ae232ebbf708419ff0672172fbf8627363fb02da))


### Bug Fixes

* **json:** read a parse's options from the keywords it declares ([6f0c83c](https://github.com/elct9620/kobako/commit/6f0c83cc0b6ae0fe0f327ad0b514d46a6f3432c0))
* **json:** report a replaced error class instead of ending the invocation ([5a75e42](https://github.com/elct9620/kobako/commit/5a75e42ba7990eb31d8487dd3979cca3c4a3d29b))
* **mruby:** prove a container's layout by its tag, not its class name ([5ee8c59](https://github.com/elct9620/kobako/commit/5ee8c59db90cee27f356028ff466860afe89e06e))
* **mruby:** read a reference's identity from the class the bridge registered ([0f24102](https://github.com/elct9620/kobako/commit/0f24102b75f771548cbc39256690e59d6df1f9e4))


### Code Refactoring

* **mruby:** carry a dispatch's block as the block it is ([01d8831](https://github.com/elct9620/kobako/commit/01d8831dff173e80c10d965af8615acb4de2498b))

## [0.26.0](https://github.com/elct9620/kobako/compare/v0.25.0...v0.26.0) (2026-09-15)


### ⚠ BREAKING CHANGES

* **transport:** a #run argument or keyword value whose own nesting leaves the Run payload one level past the wire's 128-level bound used to reach the guest and fail there as Kobako::SandboxError "failed to decode the invocation arguments"; it is now refused by the host before the guest runs, still as Kobako::SandboxError, with a message naming the depth bound.
* **transport:** a Service answer nesting past 128 levels used to cross the host and fail in the guest's decoder, reaching the Host App as Kobako::Transport::Error; it is now refused at the host and reaches the Host App as Kobako::ServiceError, which guest code may rescue. A yield whose arguments nest past the bound — a single yielded value already at the bound does, since the arguments travel as one list — now raises Kobako::YieldValueError inside the Service at the yield instead of failing in the guest.

### Bug Fixes

* **transport:** measure an entrypoint argument from the Run payload that carries it ([8f76912](https://github.com/elct9620/kobako/commit/8f76912f2290ec0d8484e8ac9a64cbb48409bf1d))
* **transport:** refuse a Service's over-deep value before the host writes it ([5594542](https://github.com/elct9620/kobako/commit/5594542c7160ae2f052025545a20bafabd7e51df))


### Performance Improvements

* **codec:** walk into a value's members only where one could be a container ([a965136](https://github.com/elct9620/kobako/commit/a965136c989251b2ed991c2824214a017122430c))

## [0.25.0](https://github.com/elct9620/kobako/compare/v0.24.0...v0.25.0) (2026-09-14)


### ⚠ BREAKING CHANGES

* **gem:** a bound object or Capability Handle now exposes to the guest only the public methods its own class and the object itself define in source. Methods inherited from a superclass, mixed in from a module, or built into Ruby (a StringIO's #read, a Struct's member writers) are refused as undefined targets, as are names a method_missing Service answers dynamically, and a class, module, or forwarder bound directly exposes nothing. To keep a method reachable, define it on the bound object's own class, or give the object a private respond_to_guest?(name) that answers true for the names the guest may call — it replaces the default rather than narrowing it.

### Features

* **spec:** expose only what an object defines itself unless it narrows ([e199479](https://github.com/elct9620/kobako/commit/e1994798cbb06902a1073faa38acd60e15e28da7))
* **transport:** expose only what a bound object defines itself ([3086d5b](https://github.com/elct9620/kobako/commit/3086d5b88a7f3a984fb5e93571d1ff66a8e55c2d))


### Bug Fixes

* **release:** name the gem's version file so a release bumps it ([6df0467](https://github.com/elct9620/kobako/commit/6df0467e71332c24e30973c37a7e12e71929c07c))


### Documentation

* **gem:** state what a bound object exposes to the guest ([d9c5de8](https://github.com/elct9620/kobako/commit/d9c5de813ce9a970fb9b14e4401d3db752ea39f4))

## [0.24.0](https://github.com/elct9620/kobako/compare/v0.23.0...v0.24.0) (2026-09-13)


### Features

* **mruby:** upgrade beni to 0.14 and locate a parse failure ([586c910](https://github.com/elct9620/kobako/commit/586c910873710169c0dfce1fe7edb21f9e91cdea))
* **spec:** account for every boundary and isolation behavior ([226a563](https://github.com/elct9620/kobako/commit/226a5637350f3561e93b56d2acc5571c75447fb6))
* **spec:** account for every dispatch behavior the old anchors stated ([524b0ba](https://github.com/elct9620/kobako/commit/524b0ba7024e3a5a05d883fd0529c7abd53649a4))
* **spec:** account for every error scenario the old anchors stated ([179de50](https://github.com/elct9620/kobako/commit/179de5040c54bf3800d3d6ba02b56cf4eaed685b))
* **spec:** account for every lifecycle and invocation behavior ([75dc57f](https://github.com/elct9620/kobako/commit/75dc57f833a9933bd42ad55f48a6ed25f579826d))
* **spec:** account for every regexp and JSON behavior the old anchors stated ([9f93e59](https://github.com/elct9620/kobako/commit/9f93e599b5bf8dd2aefedcc856ec1d634a8179c7))
* **spec:** account for every registration and Extension behavior ([8750cba](https://github.com/elct9620/kobako/commit/8750cbae0901d8f1e4b6a22b90a70cc5bc6fff79))
* **spec:** account for every yield, runtime, and pool behavior ([29a7824](https://github.com/elct9620/kobako/commit/29a7824abcaa539b451d4b38a0bb6a2876c32f75))
* **spec:** bring the Rust frontend under the behaviors it answers ([b62243f](https://github.com/elct9620/kobako/commit/b62243f68b338fd219136d60c9cf760d0be03fc0))
* **spec:** declare every behavior the parity harness compares ([94f044a](https://github.com/elct9620/kobako/commit/94f044afa5ef84f05b868587101b15faa486b039))
* **spec:** declare how a dispatch binds its arguments and reports what will not ([d5af2d8](https://github.com/elct9620/kobako/commit/d5af2d8c863f91c7916d9c5ed4ee8ac415c849b1))
* **spec:** declare that both frontends refuse a late registration ([3aac1d0](https://github.com/elct9620/kobako/commit/3aac1d094ee4f3b3017760892c62d4fcee49f34b))
* **spec:** declare the boundary's value fidelity and its outbound refusals ([505845c](https://github.com/elct9620/kobako/commit/505845cb02e6d5dd94886cc2256708a9058b4c7f))
* **spec:** declare the bytes both sides must already agree on ([3875755](https://github.com/elct9620/kobako/commit/3875755999550511837808dcd24a25086bedc926))
* **spec:** declare the form each value takes on the payload wire ([2ceee24](https://github.com/elct9620/kobako/commit/2ceee24df27b0fbe07c29d33830e8be49593f260))
* **spec:** declare the options a runtime will not build with ([1bbd018](https://github.com/elct9620/kobako/commit/1bbd018c05099b0501334292dd03e17ffb040c46))
* **spec:** declare the three ways a yield ends badly ([c1b9024](https://github.com/elct9620/kobako/commit/c1b9024416d5c3a2f52c6137621a2656cf95fd1d))
* **spec:** declare the walks a Host App takes end to end ([f5012a1](https://github.com/elct9620/kobako/commit/f5012a1a8a5ea7abe1db28a9a4039648c4bc4041))
* **spec:** declare what a capture holds and what mints a reference ([7cf8afe](https://github.com/elct9620/kobako/commit/7cf8afe1b643ebd7225998bf101219a0ab8421fd))
* **spec:** declare what a decode says about the references it read ([4cff987](https://github.com/elct9620/kobako/commit/4cff98751eb75e9316048d8b0820c5bb423d86a8))
* **spec:** declare what a Pool refuses and what it raises ([b5cec2d](https://github.com/elct9620/kobako/commit/b5cec2d2d1083d49cdfd8ab5dc46ef164ea30aa7))
* **spec:** declare what a preload and an entrypoint refuse ([299c177](https://github.com/elct9620/kobako/commit/299c1771cfaef57023b277bfd01a347f23908354))
* **spec:** declare what a run refuses before the guest is reached ([073f801](https://github.com/elct9620/kobako/commit/073f801f1b37a82d4b6bfd9f574f2c2cce49889c))
* **spec:** declare what an invocation settles into and who it is attributed to ([02a5b38](https://github.com/elct9620/kobako/commit/02a5b38eb256027db53aaa0c8dc5a97d4e2ae927))
* **spec:** declare what bind refuses ([1b5dce3](https://github.com/elct9620/kobako/commit/1b5dce30eb418a1a2deb6e690d43ba3a4d04a675))
* **spec:** declare what install refuses and when the check fires ([1032921](https://github.com/elct9620/kobako/commit/1032921f7e5d1e1c53fbf2d1c6ec46240d1ff768))
* **spec:** declare what the driver holds a run to ([4539cc1](https://github.com/elct9620/kobako/commit/4539cc16a7ddb6c1706c36282e64182bb480b684))
* **spec:** declare what the guest answers when a value will not cross ([886a16f](https://github.com/elct9620/kobako/commit/886a16f173efe44766dd9884ac8bfed61113728a))
* **spec:** declare what the payload wire carries and what it will not ([341fd40](https://github.com/elct9620/kobako/commit/341fd40ce60373858002205ad5a77618e6cbb520))
* **spec:** declare what the runtime keeps on disk and hands back ([e2f71de](https://github.com/elct9620/kobako/commit/e2f71de89a31dc968950d2c32815193090156d73))
* **spec:** let both payload implementations answer for one table ([5368ee7](https://github.com/elct9620/kobako/commit/5368ee790d0e8fc0c8e7d6b6222d55da11a7f05c))
* **spec:** locate a parse failure and name the class a bytecode load answers ([b9a04b7](https://github.com/elct9620/kobako/commit/b9a04b7b72cfc4a207d4540839e24475bbaa0313))
* **spec:** make Markdown the specification's source ([8d4e56b](https://github.com/elct9620/kobako/commit/8d4e56b18ae8118a2251f60fdbd8b917e5f60ebe))
* **spec:** register the calls each frontend keeps ([dc2285e](https://github.com/elct9620/kobako/commit/dc2285edd275185be35700cd3aec67abd253b8c7))


### Bug Fixes

* **release:** let a gem-only release create its tag ([d65c451](https://github.com/elct9620/kobako/commit/d65c4513d30aacb11d0c008d28791355d8da13b7))
* **sdk:** refuse a Service path that is already a name ([8362f46](https://github.com/elct9620/kobako/commit/8362f46d80791baab23c86996d42bb80b9a2186a))
* **spec:** claim the scenario each test actually witnesses ([ab92e8b](https://github.com/elct9620/kobako/commit/ab92e8b9f5948f16fb86e517b9501598d76e4b89))
* **spec:** keep the two record-free arms cited on the anchor track ([9eec1b6](https://github.com/elct9620/kobako/commit/9eec1b6696c8ff0d5e1d63bb29c9637dd52bdb52))
* **transport:** keep a transparent forwarder off the guest boundary ([e789a4e](https://github.com/elct9620/kobako/commit/e789a4e618643209f289ee664d36f256970c4d62))

## [0.23.0](https://github.com/elct9620/kobako/compare/v0.22.0...v0.23.0) (2026-08-28)


### Features

* **spec:** declare the boot state two invocations share, and what a callback raise costs ([d94fffc](https://github.com/elct9620/kobako/commit/d94fffc59a3142cb28e0025a0dc8c792f7282074))
* **spec:** declare the dispatch boundary one observation at a time ([f11b280](https://github.com/elct9620/kobako/commit/f11b280ef503c20d5b75d7b1c4187d261f60ef27))
* **spec:** declare the guest's pattern surface one observation at a time ([a477818](https://github.com/elct9620/kobako/commit/a477818f8fa505fdcd8ea1fd1051a74c0ba08155))
* **spec:** declare the Pool's behavior where its tests can claim it ([5ec5e4b](https://github.com/elct9620/kobako/commit/5ec5e4b41f44db05520a251ff6979e71efd27866))
* **spec:** declare the two descriptors a guest may write to, and how ([c15d09a](https://github.com/elct9620/kobako/commit/c15d09ab563947ab02bbe31129e88686fcff5c24))
* **spec:** declare the value shapes and the generated concurrency programs ([a06ae5b](https://github.com/elct9620/kobako/commit/a06ae5b24b4615c22c2abaae08c7029218da08bd))
* **spec:** declare what a Sandbox is built with and what each run leaves behind ([8cc6ac8](https://github.com/elct9620/kobako/commit/8cc6ac81713da7fc6ba6c89bc24da75406579aec))
* **spec:** declare what installing an Extension composes and resolves ([3cce5a6](https://github.com/elct9620/kobako/commit/3cce5a6551ae8710df71d7520a689c13630ee111))
* **spec:** declare what the guest's JSON surface reads, writes and refuses ([7e9e3b3](https://github.com/elct9620/kobako/commit/7e9e3b3897ae5f5dc7d6caadeb650302841aa0a6))
* **spec:** declare what the host checks before a guest runs ([28d5d4b](https://github.com/elct9620/kobako/commit/28d5d4bac0efba2aced1b4449926bd868787bd75))
* **spec:** declare where a host object becomes a name the guest can reach ([5d88647](https://github.com/elct9620/kobako/commit/5d88647aa922e3a7bb6915864aec700423060358))


### Bug Fixes

* **gate:** keep the rendered specifications out of the anchor corpus ([1a24c7f](https://github.com/elct9620/kobako/commit/1a24c7ff1367228998b2f21beca885ab7096a893))
* **gate:** stop reading a sumi claim as an anchor citation ([b3c74d6](https://github.com/elct9620/kobako/commit/b3c74d6a296dfb7fa5e157ca9ba4678097bfab43))
* **spec:** let the dispatch feature reach the test that witnesses it ([430394f](https://github.com/elct9620/kobako/commit/430394fa906bf79b8d86d28de7b03e32748516a1))
* **transport:** keep a bound Class's class-level surface off the guest boundary ([dc00355](https://github.com/elct9620/kobako/commit/dc0035524f2a7b3eba3ec378f8f065c19a17660d))

## [0.22.0](https://github.com/elct9620/kobako/compare/v0.21.1...v0.22.0) (2026-08-06)


### Features

* **spec:** give the ubiquitous language a place N-6 can be checked from ([ab44dba](https://github.com/elct9620/kobako/commit/ab44dba0b08e558a5b96b95b3c4d1c70bf6bc7ad))
* **transport:** give a failed Service call a class that says why ([b39f176](https://github.com/elct9620/kobako/commit/b39f1761e9922b7ac761571393f9a6f4478ae522))
* **transport:** let a guest block's exception continue as itself ([c8b1de7](https://github.com/elct9620/kobako/commit/c8b1de7154336fab8fa20c0d7a5b3baaad11d551))
* **transport:** separate a failed exchange from a failed Service ([fb92515](https://github.com/elct9620/kobako/commit/fb92515fc76ffebbb8491b525d53b1725cf97dd0))


### Bug Fixes

* **codec:** keep a value the packer cannot walk inside the codec taxonomy ([ac99d58](https://github.com/elct9620/kobako/commit/ac99d58f0c9a274b230d645d7c37aba88516eab2))
* **regexp:** stop raising where MRI answers no match ([d229974](https://github.com/elct9620/kobako/commit/d2299740a2a0206c88e7c397cdb72dc730c4c1cf))
* **transport:** answer a held block failure only to the block that raised ([24dfd6e](https://github.com/elct9620/kobako/commit/24dfd6ec999e0ba1587b9c69da6d2b29563fc875))
* **transport:** report a yield the host cannot write as the Service's ([19459f8](https://github.com/elct9620/kobako/commit/19459f87555190043127290441bf6b95bcad93d6))
* **transport:** report an answer the host cannot write as the Service's ([bff4cdc](https://github.com/elct9620/kobako/commit/bff4cdccc076859d7da43f5dedb9a283ffed94ee))
* **transport:** spend a block's failure when its Service yields again ([3042a72](https://github.com/elct9620/kobako/commit/3042a72b9e3bb0d6a1d5cb5734d7eaee6a669e85))
* **wire:** let a Fault reader survive what it predates ([eeabfb7](https://github.com/elct9620/kobako/commit/eeabfb7aa4de3d08852ca1b41517b924d72a7312))

## [0.21.1](https://github.com/elct9620/kobako/compare/v0.21.0...v0.21.1) (2026-07-30)


### Bug Fixes

* **bench:** let a re-run stamp its own capture, not the round before it ([3a9793e](https://github.com/elct9620/kobako/commit/3a9793e16c21162ae89c61c4e709cd602fc7ab9f))
* **bench:** move the anchor onto the round the envelope's new tier produced ([ddcfcc1](https://github.com/elct9620/kobako/commit/ddcfcc162b786868807afdf80a284db5b40dc3cd))


### Performance Improvements

* **host:** ask an artifact its ABI version once, not once per Sandbox ([693b94f](https://github.com/elct9620/kobako/commit/693b94f878e56815fe3faeae94e5c4d0cd9c8bb6))
* **mruby:** record the boot constant set once, not on every #run ([a7f6bb9](https://github.com/elct9620/kobako/commit/a7f6bb91d20e29aa5cd91c5568274c367a04c8f7))
* **mruby:** resolve a bind path's namespace once per namespace ([55cd1f3](https://github.com/elct9620/kobako/commit/55cd1f30313b70993aae8c973361ef636ce5d454))

## [0.21.0](https://github.com/elct9620/kobako/compare/v0.20.0...v0.21.0) (2026-07-29)


### ⚠ BREAKING CHANGES

* **spec:** speak one word for the arm every envelope answers success on
* **transport:** let every envelope spell its success arm the same way
* **spec:** separate what a name promises from what the wire promises
* **sdk:** keep the root to what every build of this crate has
* **sdk:** make the wasm engine something a host can actually take out
* **mruby:** name each codec method after the position it serves
* **wasmtime:** put every cap in one struct, named the way the field is read
* **runtime:** give the engine contract names an implementer can write
* **transport:** name the core envelope's types after what they carry
* **guest:** make a parked block and its wire bit one statement
* **sdk:** reach a result's host object without a schema
* **guest:** let the shell ask for the codec instead of inheriting it
* **customization:** the harness carries no codec until a shell asks
* **sdk:** make the payload codec an optional dependency
* **wire:** carry a Reply's fault arm on the envelope
* **wire:** move the Reply's fault arm onto the envelope
* **transport:** split the invocation module along the line its doc draws
* **wire:** route every tier through the one envelope
* **gem:** follow Ruby's own convention for what an error is called
* **guest:** name the payload seam for what it is — a codec
* **wire:** keep a Fault to what its author can bound
* **wire:** give the fault concept one name on both sides of the boundary
* **guest:** let the shell name the schema its guest speaks
* **guest:** route a dispatch through kobako-core without reading its payload
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been
* **outcome:** keep a Panic's attribution when its diagnostics are unreadable
* **wire:** carry the Outcome over the core envelope
* **wire:** carry the Yield Reply over the core envelope
* **wire:** carry the Run envelope over the core envelope
* **wire:** carry the invocation frames over the core envelope
* **codec:** make the MessagePack adapter an optional feature
* **wire:** carry dispatch over the core envelope with an opaque payload

### Features

* **bench:** measure the host's per-invocation cost against a null guest ([c60abdf](https://github.com/elct9620/kobako/commit/c60abdfc98a38b03a4a598913df9a1120ed6302b))
* **bench:** move the two host-side benchmarks into the gated set ([31a6f7e](https://github.com/elct9620/kobako/commit/31a6f7ebb40c038b39c38ee2441216a412be48d0))
* **codec:** make the MessagePack adapter an optional feature ([effff27](https://github.com/elct9620/kobako/commit/effff278fd220a4d3c8d4e857828d610fe01f48e))
* **guest:** let the shell name the schema its guest speaks ([5ad2e0d](https://github.com/elct9620/kobako/commit/5ad2e0db4c645ab56153a81d1623e37e8cd8f5c6))
* **guest:** open the block seam to a capability gem ([c6d6e49](https://github.com/elct9620/kobako/commit/c6d6e49013bd0f850dd4f2c17273103f166294c2))
* **outcome:** keep a Panic's attribution when its diagnostics are unreadable ([8accd40](https://github.com/elct9620/kobako/commit/8accd404c9d9155f19fa0458d7e0650b5d587eb1))
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been ([05b4125](https://github.com/elct9620/kobako/commit/05b41257ca8d4bcb90d6759c6cc7b20582af0661))
* **sdk:** let a host bring its own wasm engine ([70c2475](https://github.com/elct9620/kobako/commit/70c24759ef4cd5785bd1418a6f8d199620f59e2b))
* **sdk:** make the payload codec an optional dependency ([0c7da71](https://github.com/elct9620/kobako/commit/0c7da71bfc0b138a316c9612b23b2944684d652e))
* **sdk:** make the wasm engine something a host can actually take out ([c9f8de6](https://github.com/elct9620/kobako/commit/c9f8de662e6dcd31c8444d9424b1a87ca144f1a6))
* **sdk:** reach a result's host object without a schema ([a0a2c56](https://github.com/elct9620/kobako/commit/a0a2c56ca5efe8daded876cdcfb8cf0ec8dd4e77))
* **spec:** anchor what a guest does at a position its codec does not serve ([3a084ea](https://github.com/elct9620/kobako/commit/3a084ea3c60c193038b6dd06d191b14d2ccde4f1))
* **tasks:** gate signatures against declarations the code dropped ([8b1b834](https://github.com/elct9620/kobako/commit/8b1b834664a51ed6330ba77e9cc3fb7cc4490faf))
* **tasks:** gate the benchmark probes on still running ([31c3455](https://github.com/elct9620/kobako/commit/31c345534c36f49670075fbfdecff645314d6d24))
* **wire:** carry a Reply's fault arm on the envelope ([0bce850](https://github.com/elct9620/kobako/commit/0bce850b3416696e92ae6ee12c353c4c21c8e583))
* **wire:** carry dispatch over the core envelope with an opaque payload ([556104b](https://github.com/elct9620/kobako/commit/556104bf86fdf481b5368b70af83eb0add4b2708))
* **wire:** carry the invocation frames over the core envelope ([b6f266a](https://github.com/elct9620/kobako/commit/b6f266a310ff723a1868cff745763d91c0603a5e))
* **wire:** carry the Outcome over the core envelope ([3fa338e](https://github.com/elct9620/kobako/commit/3fa338e4e03b16c4f25f903f1d45f672ab1d015d))
* **wire:** carry the Run envelope over the core envelope ([d7c46ab](https://github.com/elct9620/kobako/commit/d7c46ab64e382f5226c780b39c8bb66ee12213ac))
* **wire:** carry the Yield Reply over the core envelope ([0db7261](https://github.com/elct9620/kobako/commit/0db726189adbc369e32b569cd191861dbba17302))


### Bug Fixes

* **bench:** bound and surface the band the archive widens ([cc2ddd2](https://github.com/elct9620/kobako/commit/cc2ddd213d8f9382c9b7ff20581abd2b171fe486))
* **bench:** let probe discovery reach any depth ([2a164ca](https://github.com/elct9620/kobako/commit/2a164cab782a51e9d15b522f8a2c340b5f234b9a))
* **bench:** name only the rows the archive actually sets the bar for ([68e167f](https://github.com/elct9620/kobako/commit/68e167f56c801ad4b9caf7f290824d28f216aec9))
* **bench:** sample the cold-start row's guest budget instead of observing it once ([95bdadd](https://github.com/elct9620/kobako/commit/95bdadde1f81fb169293c89cbccd460fb0c6e502))
* **bench:** widen the gate's noise band by what the archive shows ([183407c](https://github.com/elct9620/kobako/commit/183407cfc3854c1179f7c5b7da338d2295526bfc))
* **build:** rebuild the guest when the fixed tier changes ([037cc2e](https://github.com/elct9620/kobako/commit/037cc2e9451fbf34bd2138abfbc8b9b59fd613cc))
* **ext:** name the Panic attribution tuple and drop two lint carries ([ab24625](https://github.com/elct9620/kobako/commit/ab24625233c3559c9b3c737182d6614a4e03926b))
* **guest:** make a parked block and its wire bit one statement ([dba5625](https://github.com/elct9620/kobako/commit/dba5625c541c9b54caa89f5937419ec416ec05a8))
* **guest:** read a String's bytes instead of rendering it ([de8c238](https://github.com/elct9620/kobako/commit/de8c238e900830f72d374f83d8c8e5b63cef4384))
* **guest:** refuse text the capability gems cannot read as text ([539045a](https://github.com/elct9620/kobako/commit/539045a80192cc28c23a4bcbebc311c55eb138fb))
* **payload:** stop claiming a zero-copy decode the args position cannot have ([c56cb9c](https://github.com/elct9620/kobako/commit/c56cb9c30dc727d9ad0510e3f1572c1ab53463d9))
* **release:** drop the version from a dev-dependency nothing rewrites ([524e536](https://github.com/elct9620/kobako/commit/524e5365448fedb101571a11de546dddebbfbcb6))
* **sig:** declare the dispatch seam the shape the ext actually calls ([f0de465](https://github.com/elct9620/kobako/commit/f0de46500eda366d3edd7869edcc39d843f4b687))
* **sig:** drop the Pool method the signature outlived ([35a5b4f](https://github.com/elct9620/kobako/commit/35a5b4ff3e834b157d695819272c2b445f0bb5bf))
* **tasks:** let a retired anchor hold the ceiling it was assigned ([a9cd51d](https://github.com/elct9620/kobako/commit/a9cd51d2bd454698833024c89c3693b0d73ef505))
* **wire:** keep the ABI at 3, which no release has shipped ([2b301b7](https://github.com/elct9620/kobako/commit/2b301b777384c0edf79426805cfb1cc08688aa95))


### Documentation

* **customization:** the harness carries no codec until a shell asks ([a9bf10c](https://github.com/elct9620/kobako/commit/a9bf10c20f27f52183932dd149768626d70f31bf))
* **spec:** separate what a name promises from what the wire promises ([545bfbd](https://github.com/elct9620/kobako/commit/545bfbd59834bab6d564850d9adafa892cbae005))
* **spec:** speak one word for the arm every envelope answers success on ([f4ef5f5](https://github.com/elct9620/kobako/commit/f4ef5f5c096cb2c5b0153f7a28f7feaf15a405d0))
* **wire:** move the Reply's fault arm onto the envelope ([3a56e89](https://github.com/elct9620/kobako/commit/3a56e892caea5b2024baeeeff0bcb8b0169e9b16))


### Code Refactoring

* **gem:** follow Ruby's own convention for what an error is called ([b1ce1fe](https://github.com/elct9620/kobako/commit/b1ce1fe994e5123a950ba9b9f64810387822bb46))
* **guest:** let the shell ask for the codec instead of inheriting it ([abc24d3](https://github.com/elct9620/kobako/commit/abc24d3321c614f36f8c01c932169083796a0915))
* **guest:** name the payload seam for what it is — a codec ([b5d90e2](https://github.com/elct9620/kobako/commit/b5d90e26cdea1e0048cb44e48c6543a6bad4a592))
* **guest:** route a dispatch through kobako-core without reading its payload ([62c5791](https://github.com/elct9620/kobako/commit/62c5791eb88b9021b3d60c8a3dd45d5907011214))
* **mruby:** name each codec method after the position it serves ([e2d4b53](https://github.com/elct9620/kobako/commit/e2d4b53dd2d165d4f6312c8e87a5dd936d2f7a2f))
* **runtime:** give the engine contract names an implementer can write ([0a41491](https://github.com/elct9620/kobako/commit/0a41491360cf17def8245c0758679e92572b990f))
* **sdk:** keep the root to what every build of this crate has ([7f93096](https://github.com/elct9620/kobako/commit/7f93096d4371e7e7f70f3b31301fad3a3198184a))
* **transport:** let every envelope spell its success arm the same way ([df595e0](https://github.com/elct9620/kobako/commit/df595e08097af9e3e0a0c5ed52a4a6f854eb21dc))
* **transport:** name the core envelope's types after what they carry ([b44de65](https://github.com/elct9620/kobako/commit/b44de6502953826c567d4ef8a594561479f50c1d))
* **transport:** split the invocation module along the line its doc draws ([4d3a2d3](https://github.com/elct9620/kobako/commit/4d3a2d3060167d71a807e203688186740fd1485b))
* **wasmtime:** put every cap in one struct, named the way the field is read ([3f57860](https://github.com/elct9620/kobako/commit/3f578608b044d1ade0ae35231266cf3c9e517c02))
* **wire:** give the fault concept one name on both sides of the boundary ([564798a](https://github.com/elct9620/kobako/commit/564798a9662f547f665530a75d99c73051a79d86))
* **wire:** keep a Fault to what its author can bound ([141209d](https://github.com/elct9620/kobako/commit/141209df0f5525853462fddcfaf3584ea530038b))
* **wire:** route every tier through the one envelope ([c5cd33a](https://github.com/elct9620/kobako/commit/c5cd33a5346f49857fa6e1f45c9cf9b9bea0ff77))

## [0.20.0](https://github.com/elct9620/kobako/compare/v0.19.0...v0.20.0) (2026-07-24)


### Features

* **bench:** mark a run in progress with a pid lock file ([3ca85fb](https://github.com/elct9620/kobako/commit/3ca85fbe9860ce32d58c1a5bf4ff85cbdc210780))
* **execution:** tell a nil-value success from a failure with #failed? ([2f3d382](https://github.com/elct9620/kobako/commit/2f3d382b24d65fabda7771429cd3adfc90a8c7e8))
* **extension:** declare a backend's kind by explicit keyword ([3f6c628](https://github.com/elct9620/kobako/commit/3f6c6283080ba4346ac8ef878e469dab8039e650))
* **sandbox:** add the gvl: hold/release scheduling option ([ca2a884](https://github.com/elct9620/kobako/commit/ca2a884415b3271c44b20d131536b3fe7c5a3077))
* **sandbox:** declare fillable Service paths defaulting to Kobako::Unresolved ([1d60f76](https://github.com/elct9620/kobako/commit/1d60f764ddff3b5b10206993e2b281c838ec0022))
* **sandbox:** fill and override declared paths per invocation with ctx.bind ([629ef7d](https://github.com/elct9620/kobako/commit/629ef7dfa35273c952685fefb4c5793b11886aee))
* **sandbox:** return a frozen Kobako::Invocation from #eval and #run ([e9f4634](https://github.com/elct9620/kobako/commit/e9f463403bea26fad32e52d560b979684f555ed1))
* **tasks:** gate the wasmtime driver against a magnus dependency ([268c3f6](https://github.com/elct9620/kobako/commit/268c3f65f53d64b465458bca5c0c9b0d0467df44))


### Bug Fixes

* **context:** raise ArgumentError for a spent ctx.bind ([2783bba](https://github.com/elct9620/kobako/commit/2783bba20f139554178389d4c860e0c280cab550))
* **extension:** re-assert dependencies after a failed seal ([72839ba](https://github.com/elct9620/kobako/commit/72839bac6186e81a1d4323bd3f1eb4f10abf3d64))

## [0.19.0](https://github.com/elct9620/kobako/compare/v0.18.0...v0.19.0) (2026-07-19)


### ⚠ BREAKING CHANGES

* **readme:** guest scripts using `class X < Kobako::Member` must switch to `extend Kobako::Proxy`; Kobako::Member no longer exists in the guest.

### Bug Fixes

* **readme:** switch the Extension File idiom off the removed Kobako::Member ([0d96b9e](https://github.com/elct9620/kobako/commit/0d96b9eafed11df6fa030c38f93b2a0e9b190ed8))

## [0.18.0](https://github.com/elct9620/kobako/compare/v0.17.0...v0.18.0) (2026-07-18)


### Features

* **bench:** add bench:all whole-round sweep ([6163cdf](https://github.com/elct9620/kobako/commit/6163cdffc6aa701a0306af40cc18121787b07e26))


### Bug Fixes

* **guest:** partition dispatch args by Ruby 3 call semantics (B-58) ([59a15a2](https://github.com/elct9620/kobako/commit/59a15a2d524b1ab902bc5e4a2763ffccb485e399))


### Performance Improvements

* **bench:** re-bless the anchor onto the codec-decomposition round ([74dca53](https://github.com/elct9620/kobako/commit/74dca5374a587242f8b1e00768dd33c330ff298c))

## [0.17.0](https://github.com/elct9620/kobako/compare/v0.16.0...v0.17.0) (2026-07-17)


### Features

* **examples:** add vfs, an overlay filesystem that protects the disk ([1c83d44](https://github.com/elct9620/kobako/commit/1c83d44de971bf76d3db84cc3021b23bfc363842))
* **tasks:** add a rake gate aggregate over every gate:* check ([c02e069](https://github.com/elct9620/kobako/commit/c02e06996134f124025538ba5c23f923606bc3d2))
* **tasks:** add KobakoReport, the shared static-analysis output template ([7854a61](https://github.com/elct9620/kobako/commit/7854a61d30b823534bcad869a4e4970beab80340))
* **tasks:** disclose the Ruby-only scope of the coverage report ([51cb291](https://github.com/elct9620/kobako/commit/51cb291bbc45671240a63e00a1461958694e4ee1))
* **tasks:** disclose the tail below the hotspots top-N cut ([d7584ee](https://github.com/elct9620/kobako/commit/d7584ee610e347dcef9cb2515680c97c911320e5))
* **tasks:** gate the pub-surface acknowledgement ledger for staleness ([5f97c77](https://github.com/elct9620/kobako/commit/5f97c773f300363e387ff8020523f141cdaaf88f))
* **tasks:** gate the RBS collection lock against Gemfile.lock drift ([8201ce0](https://github.com/elct9620/kobako/commit/8201ce03848d9710239c586321a6ffb75de1950d))
* **tasks:** measure Rust line coverage with cargo llvm-cov ([1f6bd9f](https://github.com/elct9620/kobako/commit/1f6bd9f2876f3ef6d8e60880c40198eb70327bf4))
* **tasks:** open the stats reports with a self-describing banner ([914d0cf](https://github.com/elct9620/kobako/commit/914d0cf74e338a0a7405cc6f981135defac534f1))


### Bug Fixes

* **catalog:** match Extension dependencies by Symbol form ([57f17b8](https://github.com/elct9620/kobako/commit/57f17b872e506f3935ebd4ca1f9d81c4bc34455f))
* **codec:** cap the host wrap-walk nesting depth (E-54) ([be67f37](https://github.com/elct9620/kobako/commit/be67f37108f24699354950f4e72293169da66917))
* **codec:** keep the guard id out of the wire-symmetry inventory ([e51998b](https://github.com/elct9620/kobako/commit/e51998bc7d54715aecb58f3b7817c337cd882c8b))
* **codec:** reject a non-representable #run argument Hash key cleanly ([dbabace](https://github.com/elct9620/kobako/commit/dbabaceecb6f32f37a26839b8162c0e94fe881bb))
* **codec:** reject non-wire values via a factory guard, not to_msgpack ([8e5c6b8](https://github.com/elct9620/kobako/commit/8e5c6b8cb67faa2eb7b82d6e63e3f8464b1126a0))
* **codec:** tighten map-decode pre-allocation to the true pair bound ([7094f91](https://github.com/elct9620/kobako/commit/7094f91898dae4c91c4e6863b09d25a6f34d096e))
* **examples:** contain overlay writes and prove the vfs traversal guard ([2fe7965](https://github.com/elct9620/kobako/commit/2fe7965b8f588b160a907771a14e51f80cd8d3a7))
* **examples:** contain vfs reads against symlink escape ([43317c8](https://github.com/elct9620/kobako/commit/43317c82c4a4171c08fdbf0c9fe7014cc249b926))
* **guest:** reject non-representable dispatch args instead of to_s (E-55) ([6b9ab56](https://github.com/elct9620/kobako/commit/6b9ab562753407cf6168a5baad34140afd75a86a))
* **tasks:** land the gate move for parity and wire:symmetry ([a0dddbc](https://github.com/elct9620/kobako/commit/a0dddbca9638418dbf3cd08e29806e05c5198cd3))
* **tasks:** resync the pub-surface ledger to the renamed install cluster ([c6a6c33](https://github.com/elct9620/kobako/commit/c6a6c33f5802f4536a4ebcc2df36acc130059d89))

## [0.16.0](https://github.com/elct9620/kobako/compare/v0.15.0...v0.16.0) (2026-07-12)


### Features

* **sandbox:** add the Extension install mechanism ([ad8e4da](https://github.com/elct9620/kobako/commit/ad8e4da703e4ceee85959663d77bb1e26c26791a))
* **sdk:** add the Extension install mechanism to the Rust host SDK ([4043f76](https://github.com/elct9620/kobako/commit/4043f764b7038619a30c16542ed38d566e4a72a9))
* **tasks:** break each module down by language in stats:&lt;slug&gt; ([b496e3c](https://github.com/elct9620/kobako/commit/b496e3cb23150f8f073cc1b972978cfbebfbb1e6))
* **tasks:** report code sizes per publishable module in stats:all ([f554930](https://github.com/elct9620/kobako/commit/f554930e669a82bed0c7305c5cbbab96c3ae79da))
* **tasks:** split impl vs inline test per module in stats:all ([cefa38d](https://github.com/elct9620/kobako/commit/cefa38d96ff79509b947269ea5c361ead0610bfa))


### Bug Fixes

* **tasks:** count Rust inline tests in the stats code-to-test ratio ([134c970](https://github.com/elct9620/kobako/commit/134c9704a5a9bb6fb01c1aa7968f907d1436e5f2))

## [0.15.0](https://github.com/elct9620/kobako/compare/v0.14.0...v0.15.0) (2026-07-11)


### Features

* **claude:** cover rake files in the post-edit rubocop hook ([416cd42](https://github.com/elct9620/kobako/commit/416cd42009e7888fb0662e91719f4d7d61713cf8))
* **examples:** add plugin-rs, a Rust SDK narrative example ([8263096](https://github.com/elct9620/kobako/commit/8263096876900aa2c3ffeebbd24f7cca3571b893))
* **examples:** add wire-rs, a low-level host without the SDK ([d9edea8](https://github.com/elct9620/kobako/commit/d9edea8ed025e4b7ffe58be8c376c7fb0a65ac04))
* **sandbox:** flatten Service registration to path-valued bind ([0876006](https://github.com/elct9620/kobako/commit/0876006455544fd82eb7555ee80c149d98843719))
* **tasks:** add grouped test:tasks / test:bench runs ([1153c43](https://github.com/elct9620/kobako/commit/1153c43416363d7cc03b696eb2762b7281a68e93))
* **tasks:** compare the wire-symmetric peer inventories mechanically ([50d4fe5](https://github.com/elct9620/kobako/commit/50d4fe523bf85406931fa9611b6528c3de1a3f50))
* **tasks:** flag stale ledger entries in the surface and symmetry instruments ([d18054f](https://github.com/elct9620/kobako/commit/d18054f5daa6ce277154c288d5c3085133f441b4))
* **tasks:** hold the pub-surface crate map to the repo's crate roster ([4f65e79](https://github.com/elct9620/kobako/commit/4f65e79c3aa37ed1fc47a5002c8a567c3df8cc84))
* **tasks:** hold the tier roster to the repo and share it across instruments ([9a75586](https://github.com/elct9620/kobako/commit/9a755866236c134ea7601006211338eefae0a348))
* **tasks:** inventory exported macros in the pub-surface scan ([e4457ea](https://github.com/elct9620/kobako/commit/e4457eafecfa24eb5fc9aade086f2be9b0862818))
* **tasks:** measure the tooling tiers in stats and hotspots ([8def9ff](https://github.com/elct9620/kobako/commit/8def9ff96d36c2020e04d7e9bb0d9cd3fdad3e43))
* **tasks:** pin the tier roster to the repo from both sides ([3b7a154](https://github.com/elct9620/kobako/commit/3b7a154ebbfe8629392a81599df37d136a0eec99))
* **tasks:** rank churn x size x fan-in hotspots since the last release ([73b3bc8](https://github.com/elct9620/kobako/commit/73b3bc8fdee19f8c09a91ccf96348688ea3ccd1c))
* **tasks:** read the anchor citation profile back as an instrument ([47961cb](https://github.com/elct9620/kobako/commit/47961cb689d9c681f5c697af7e6bca52a4c7817f))
* **tasks:** report pub items no in-repo downstream consumes ([3eb0481](https://github.com/elct9620/kobako/commit/3eb048199a0e2e41509513750bec4fcbc6b7cc69))
* **tasks:** resolve the SPEC-local F/J/N families in the anchors gate ([33d3118](https://github.com/elct9620/kobako/commit/33d31181be3a800a4cc3d4eb32324d840473401f))
* **tasks:** scan pub statics in the pub-surface instrument ([72cff5e](https://github.com/elct9620/kobako/commit/72cff5ef369a73c353ecdd25c1d4688ec8dd2f82))
* **tasks:** score hotspots on impl-only lines for Rust files ([704b419](https://github.com/elct9620/kobako/commit/704b41971eac9e284b570bd0ac2fdd9af656bbca))
* **tasks:** seat anchors:coverage and wire:symmetry in the release gate ([ab035bb](https://github.com/elct9620/kobako/commit/ab035bb3c4e049e6319d33cdaf1d715d4e83eedb))
* **tasks:** widen the fan-in and ext-code scans to their whole tiers ([43d2bad](https://github.com/elct9620/kobako/commit/43d2badfea3c13cb062e67d5ded8410a339862d3))


### Bug Fixes

* **codec:** reject ext 0x02 anywhere in the Panic frame, not only details ([062e29d](https://github.com/elct9620/kobako/commit/062e29d6ee15264e1bd942502b751cfe7610acad))
* **codec:** reject the Fault envelope in Rust host payload positions ([bdf2ed7](https://github.com/elct9620/kobako/commit/bdf2ed78fde2798bdc15f4e969bda228cf482f4b))
* **codec:** reject the reserved Handle id 0 on the Rust wire tier ([5f7e482](https://github.com/elct9620/kobako/commit/5f7e4821680e553da355d5257b0619e4a1cdce72))
* **tasks:** fail the anchors gate when no SPEC ceiling parses ([8d185f5](https://github.com/elct9620/kobako/commit/8d185f59afc28b5334d934f6916fd64e458e9359))
* **tasks:** inventory every codec-bearing class per transport file ([e553ae1](https://github.com/elct9620/kobako/commit/e553ae1578245d9bfca63cf4e8429666857dbb92))
* **tasks:** keep tooling-suite fixture tokens out of the anchor scans ([58a78b9](https://github.com/elct9620/kobako/commit/58a78b990684d4ad87d4db18b21eb8bd1c98713a))
* **tasks:** mark unmeasured fan-in as '-' in the hotspot report ([a4959fe](https://github.com/elct9620/kobako/commit/a4959fe0c93546711dd16002e38d993e350bcb8f))
* **tasks:** read pub fn qualifiers in the pub-surface scan ([ac0e7d3](https://github.com/elct9620/kobako/commit/ac0e7d3030729ad981b6a8de504c5837daf2038d))
* **tasks:** read the codec-bearing class in the wire-symmetry inventory ([85ce937](https://github.com/elct9620/kobako/commit/85ce937fdb35953b26fee5fa4ee55f53988147ea))
* **tasks:** scan the whole tier in every wire-symmetry inventory ([c2bba5c](https://github.com/elct9620/kobako/commit/c2bba5c02ca20dca14d061a03f8f4581d0995a66))
* **tasks:** truncate the pub-surface scan only at the test module ([9c6dc05](https://github.com/elct9620/kobako/commit/9c6dc054bfa1fe79c3410fa794290a1ce5b85f4d))
* **test:** flunk instead of skip when CI lacks a built guest prerequisite ([f7818f6](https://github.com/elct9620/kobako/commit/f7818f68c8114e5f9b0012a4dd4b069695bc3e32))
* **transport:** refuse the Fault envelope outside its legal position (E-50) ([58c5069](https://github.com/elct9620/kobako/commit/58c50691d32e245f41c2f8041dfb7e92b05b80e9))


### Performance Improvements

* **bench:** re-bless the anchor onto the wasmtime 46 round ([9225702](https://github.com/elct9620/kobako/commit/9225702106c0c4caf90425ac08c11452b6388b55))
* **dispatch:** skip the Handle walk when the request carried none ([cd63514](https://github.com/elct9620/kobako/commit/cd6351459c492084a401fd1b6a8e4293761de93f))
* **sandbox:** skip the Handle walk when the invocation result carried none ([d2c4947](https://github.com/elct9620/kobako/commit/d2c494782d316df3bbf5fc223a8beaa1f04f5718))
* **transport:** skip the Handle walk when the yield result carried none ([bca463b](https://github.com/elct9620/kobako/commit/bca463bce0b8913941b3e3ba11c31cb41b843545))

## [0.14.0](https://github.com/elct9620/kobako/compare/v0.13.0...v0.14.0) (2026-07-08)


### Features

* **codec:** add the Run invocation envelope to the wire tier ([dbdd760](https://github.com/elct9620/kobako/commit/dbdd760ddc258681669f7f620f63b75f36322687))
* **crates:** add the kobako host SDK skeleton ([8a99d09](https://github.com/elct9620/kobako/commit/8a99d09ef7068a6738d44f1a735d39516b24156b))
* **crates:** add the parity runner to the kobako SDK ([998f059](https://github.com/elct9620/kobako/commit/998f059abd308ef921c295658aaf8377febb44e2))
* **crates:** grow the SDK capability-Handle table ([f93fe8f](https://github.com/elct9620/kobako/commit/f93fe8f3dce2509cfa527229f8f593f4d816b940))
* **crates:** grow the SDK Member block-yield seam ([4404713](https://github.com/elct9620/kobako/commit/44047130f309a2c935198077fb4f7f86839355e7))
* **crates:** grow the SDK preload and run invocation seams ([d8d5fe2](https://github.com/elct9620/kobako/commit/d8d5fe268a56d45dad4f8b35a25e942a559dcd5f))
* **crates:** honor the respond_to_guest narrowing on the SDK Member seam ([0f5eff1](https://github.com/elct9620/kobako/commit/0f5eff16a1e9f2229ad9d9c9316bf94e92035301))
* **crates:** let a resolved Handle recover its concrete member type ([abd5502](https://github.com/elct9620/kobako/commit/abd55029a44a7631d323c3aec3b625d9692f9c5b))
* **crates:** mark the SDK Error taxonomy non_exhaustive ([001fc69](https://github.com/elct9620/kobako/commit/001fc69e637d2c046f55cb517f9d9cf931793715))
* **examples:** add the guest→host dispatch half to the Rust host ([5cdde68](https://github.com/elct9620/kobako/commit/5cdde68824352c5685aaa94ae464e909705a4648))
* **examples:** assemble a minimal Rust host on the published crates ([6b98680](https://github.com/elct9620/kobako/commit/6b98680bcb625f9790f44df839035427a576e266))
* **tasks:** add a rails-stats-style rake stats size report ([c02d530](https://github.com/elct9620/kobako/commit/c02d530d43a85594323b7801fdbe75aa95ae7f8c))
* **tasks:** gate parity coverage over the CORE anchor manifest ([d26972c](https://github.com/elct9620/kobako/commit/d26972c1ad51e05df951643e17d66a6c811ba862))


### Bug Fixes

* **crates:** give SetupError a Display so Error::Setup reads cleanly ([bc8b128](https://github.com/elct9620/kobako/commit/bc8b128c9e296319c7fef47441b412d2ce345dff))
* **crates:** keep the no-timeout epoch deadline within range ([a3255df](https://github.com/elct9620/kobako/commit/a3255df98a77825bb39b571a60fe6ff83d269d19))
* **crates:** reject trailing bytes on Request and Run decode ([8e4929b](https://github.com/elct9620/kobako/commit/8e4929b64f3ea690f38211888070c2511da84754))
* **lib:** close the Data #with seam on Handle construction ([c0b50ae](https://github.com/elct9620/kobako/commit/c0b50aec659e32a72c905aaf94c939ac009ad621))
* **release:** resume the gem push loop past already-live versions ([170ee9b](https://github.com/elct9620/kobako/commit/170ee9bae6da3a65b4016040259e31e4721dfcfb))
* **release:** treat a yanked-only version as unpublished when publishing ([3111cc0](https://github.com/elct9620/kobako/commit/3111cc072a7c9d18b129fd2762f267d855b48d55))
* **transport:** fold fault messages to UTF-8 before they ride the wire ([0be8d40](https://github.com/elct9620/kobako/commit/0be8d4068dc5647f86746e80b356b0b9d52051f7))

## [0.13.0](https://github.com/elct9620/kobako/compare/v0.12.2...v0.13.0) (2026-07-03)


### Features

* **crates:** build the requested isolation profile into the WASI context ([63c25d8](https://github.com/elct9620/kobako/commit/63c25d835d4d03010c1658217cee412318e6b5d8))
* enforce the isolation-profile floor at Sandbox construction ([73f0dfe](https://github.com/elct9620/kobako/commit/73f0dfe34a144045a559a28caec31468351de64a))
* forward the Sandbox profile request through the ext to the driver ([f47f906](https://github.com/elct9620/kobako/commit/f47f9063aa56462be023f5c76cbc73db6e4315ad))
* keep guest output readable after a trap ([464454c](https://github.com/elct9620/kobako/commit/464454cd774db96ad72b3787007f2ce015673587))
* **runtime:** runtimes declare their isolation profile ([f89717a](https://github.com/elct9620/kobako/commit/f89717a6bc9809f0de0df78f97da33a49a1474ac))

## [0.12.2](https://github.com/elct9620/kobako/compare/v0.12.1...v0.12.2) (2026-07-02)


### Bug Fixes

* **codec:** bound ext-envelope nesting to keep deep Fault chains off the native stack ([7bed2b2](https://github.com/elct9620/kobako/commit/7bed2b2f43a63538aa60610c82d2eb65bcce7b15))
* **guest:** size collection conversions by C array length, not #length ([90ecbd0](https://github.com/elct9620/kobako/commit/90ecbd0cb6a990b8c5a1e5deec3a10df4eaa37df))
* **io:** enforce the fd allowlist at the write syscall ([1b300df](https://github.com/elct9620/kobako/commit/1b300df7bee8f87b701f76b42300163a8899b93e))
* **release:** advance last-release-sha past the unparseable fork merge ([d06117d](https://github.com/elct9620/kobako/commit/d06117d462eea0ae5648e5bdd6886b735765f3b3))
* **sandbox:** honor nil to disable the output caps, and validate them ([51d1e90](https://github.com/elct9620/kobako/commit/51d1e900e3d7d659ffd432ff3d613786e9073b05))

## [0.12.1](https://github.com/elct9620/kobako/compare/v0.12.0...v0.12.1) (2026-06-27)


### Bug Fixes

* **spec:** resolve nested Handle dispatch arguments symmetric with B-37 ([bb4ca9a](https://github.com/elct9620/kobako/commit/bb4ca9a0fef0f17a6e97a63a3ee4a3784961fbe2))
* **transport:** resolve nested Handle dispatch arguments to host objects ([de5b233](https://github.com/elct9620/kobako/commit/de5b233a2750684ce1c6cceb3d718da1194eabc1))

## [0.12.0](https://github.com/elct9620/kobako/compare/v0.11.2...v0.12.0) (2026-06-26)


### Features

* **bench:** inject the Guest Binary into probes via KOBAKO_BENCH_WASM ([3408058](https://github.com/elct9620/kobako/commit/3408058f5a4319725863dd3bd1b305cc4609bbf8))
* **kobako-json:** classify generate values by native mruby type ([f8e5de3](https://github.com/elct9620/kobako/commit/f8e5de3a2bdc0234290101734f2cceff88058cd6))
* **spec:** specify the guest JSON capability (B-52/B-53, docs/json.md) ([b666d6f](https://github.com/elct9620/kobako/commit/b666d6fecc230eef0b01ae34cdb9eab2bbc6b153))
* **wasm:** compose the json and full Guest Binary variants ([002b16d](https://github.com/elct9620/kobako/commit/002b16d88ea7c9dbf0493185bbac757b782bc28d))


### Bug Fixes

* **bench:** correct results/baseline path depth after support dir move ([faf1d8a](https://github.com/elct9620/kobako/commit/faf1d8aaf185159edced2d421696c721da9ed15c))
* **spec:** classify Symbol as directly-encoded in JSON generate ([10a8671](https://github.com/elct9620/kobako/commit/10a867145ed8ccb0b0e2d8e61c0ae84ae0ef3399))
* **spec:** close the JSON Hash-key host-dispatch gap and refresh the anchor range ([aea1313](https://github.com/elct9620/kobako/commit/aea13133efc957c70f8ff3f77fd2164c634ebb86))
* **spec:** complete the JSON generate Hash-key partition and tighten wording ([b01a3f2](https://github.com/elct9620/kobako/commit/b01a3f26baf2e8364ff82a9d292b426444e0acd7))
* **spec:** keep B-52 from re-enumerating the JSON-carrying variants ([13a5723](https://github.com/elct9620/kobako/commit/13a57236e1b4b33c5e84caa8bb940a0b8560a6d0))
* **spec:** let pretty_generate own its layout instead of pinning CRuby ([bf78bf1](https://github.com/elct9620/kobako/commit/bf78bf1a8ab8e125f35eacf6e2151ec94f87d46b))
* **spec:** make the JSON depth bound consistent across parse and generate ([efdc535](https://github.com/elct9620/kobako/commit/efdc535f5e70f67efb8638abcd4b7b1881cedf35))
* **spec:** make variant pointers source-free and pin generate edge cases ([8aeeecd](https://github.com/elct9620/kobako/commit/8aeeecd674ba24f4caab3cc3ea4e905b182061b0))
* **spec:** note the full variant in regexp.md availability ([7e50f27](https://github.com/elct9620/kobako/commit/7e50f27a593ed8d8582f24961c8725fc252699b5))

## [0.11.2](https://github.com/elct9620/kobako/compare/v0.11.1...v0.11.2) (2026-06-24)


### Bug Fixes

* **codec:** encode guest Handle args/kwargs as ext 0x01 ([bd58538](https://github.com/elct9620/kobako/commit/bd58538f4dbbf91a0927d15fd37f47abc761f8a6))
* **codec:** refuse out-of-range inbound integers instead of saturating ([f9e9184](https://github.com/elct9620/kobako/commit/f9e91845e0f28fecbb0867d8b70c871cd1feafea))
* **dispatch:** keep short method names intact across kwarg unpacking ([c6e4a6f](https://github.com/elct9620/kobako/commit/c6e4a6f268970c0c2d2851d3a23e3bec153dc56d))
* **release:** drop the group PR title pattern that breaks tagging ([d797350](https://github.com/elct9620/kobako/commit/d797350953c2de82df592d3c88e44155d3f076dc))
* **release:** scope publish triggers to each release's owning tag ([58508a1](https://github.com/elct9620/kobako/commit/58508a1e967799522b2674a989233d8619cabbc9))

## [0.11.1](https://github.com/elct9620/kobako/compare/v0.11.0...v0.11.1) (2026-06-14)


### Bug Fixes

* **guest:** adopt beni 0.7.0 protected dispatch (B-51) ([c61655b](https://github.com/elct9620/kobako/commit/c61655bcead336d32a4b6ff7ff1b34c21cdfccd9))

## [0.11.0](https://github.com/elct9620/kobako/compare/v0.10.0...v0.11.0) (2026-06-13)


### Features

* **transport:** narrow guest-reachable methods via respond_to_guest? ([7a25fe3](https://github.com/elct9620/kobako/commit/7a25fe3b440b523b8a692b7601d08877b1305b0d))

## [0.10.0](https://github.com/elct9620/kobako/compare/v0.9.2...v0.10.0) (2026-06-12)


### Features

* **catalog:** reject member binding after the seal (E-45) ([5193ed6](https://github.com/elct9620/kobako/commit/5193ed64100fa8ac05a2ba18cfa00634b4f40e6f))
* **guest:** bake the canonical boot state and instantiate per invocation (B-49) ([ee9ae6e](https://github.com/elct9620/kobako/commit/ee9ae6e09eab30f54dba0eeec00a5a2c80da819f))
* **pool:** add Kobako::Pool warm-Sandbox checkout (B-46..B-48) ([abf9bf8](https://github.com/elct9620/kobako/commit/abf9bf8d3c725c0ca0b8f2ab8b2ddd6f71ee6de4))


### Bug Fixes

* **ext:** give the ABI probe a WASI context ([18e21ea](https://github.com/elct9620/kobako/commit/18e21eac8b160ade2724578aeacd86170403ee2c))
* **ext:** trust the artifact disk cache only in an exclusively writable directory ([17679cc](https://github.com/elct9620/kobako/commit/17679cc0d38d2a1b605e2faaeed762477a718c18))


### Performance Improvements

* **bench:** re-bless the anchor onto the post-0.9.2 performance round ([195224d](https://github.com/elct9620/kobako/commit/195224d5d48e53dc2be17752e6d6af6382a0c1ec))
* **catalog:** drop the alloc-path block iteration from the gadget refusal ([542fe59](https://github.com/elct9620/kobako/commit/542fe59464bde57283d8e91984b82e82592bc3ab))
* **ext:** amortise module compilation across processes via .cwasm cache ([2e688bc](https://github.com/elct9620/kobako/commit/2e688bc4a1cdf1d0d4d5a0bce2efb314a5b8d1f7))
* **ext:** bound and harden the compiled-artifact cache ([949f222](https://github.com/elct9620/kobako/commit/949f2227af7cdf7d1913dcae58df683912a7dbd5))
* **ext:** cache ABI export handles and per-path InstancePre ([47573d0](https://github.com/elct9620/kobako/commit/47573d022233c788ce94413d1a2901ee9d62fc2e))
* **lib:** cache sealed frame encodings and cut decode-walk allocations ([e599573](https://github.com/elct9620/kobako/commit/e599573e37531b363baca83a1aa5833930100320))

## [0.9.2](https://github.com/elct9620/kobako/compare/v0.9.1...v0.9.2) (2026-06-11)


### Bug Fixes

* **catalog:** never mint a Capability Handle for a reflective gadget ([6c2d29d](https://github.com/elct9620/kobako/commit/6c2d29d0fbcced5187df5538c2c6c437705fd6d8))
* **ext:** cap stdin frames at 16 MiB like the run envelope ([a94099a](https://github.com/elct9620/kobako/commit/a94099a03830929c55fcb266e227073db9c5a624))
* **ext:** deny guest ambient clock and entropy at the WASI layer ([1275b35](https://github.com/elct9620/kobako/commit/1275b35264813628a2aeb396a3546faf1f6d9d0c))
* **transport:** reject reflective gadget methods in guest dispatch ([948fb9e](https://github.com/elct9620/kobako/commit/948fb9ea7d6c0d6bd91f6e261d3263743974388b))
* **wasm:** mirror the reflection rejection in the guest proxy ([f6ead3b](https://github.com/elct9620/kobako/commit/f6ead3b91f1ac92c3c075397d177edb4b82cd15d))

## [0.9.1](https://github.com/elct9620/kobako/compare/v0.9.0...v0.9.1) (2026-06-11)


### Bug Fixes

* **transport:** block ambient reflection in guest dispatch (GHSA-7pwq-q9jf-539h) ([dd08166](https://github.com/elct9620/kobako/commit/dd081665f368f7ba54e476c3ad045ee1aa8ed703))

## [0.9.0](https://github.com/elct9620/kobako/compare/v0.8.0...v0.9.0) (2026-06-10)


### Features

* **regexp:** add Kernel#=~ fallback returning nil ([d461781](https://github.com/elct9620/kobako/commit/d4617815b8e888a09a548c7f4664819cdddc34c8))
* **regexp:** add regexp-aware String#[]= ([34807f5](https://github.com/elct9620/kobako/commit/34807f5ba5f6e17efff27af3c5c24ae42b0b651d))
* **regexp:** add Regexp.last_match and last_match= ([03649e8](https://github.com/elct9620/kobako/commit/03649e81cfda0c43ac22777f70ea38a0ac4a93c7))
* **regexp:** add Regexp#named_captures and #names ([7cf018d](https://github.com/elct9620/kobako/commit/7cf018d39529be1d1384297b1b38b9d1670523e7))
* **regexp:** add String#slice! ([2857e0e](https://github.com/elct9620/kobako/commit/2857e0ee55df9f6295a25391ff76613b8dd5d555))
* **regexp:** align Regexp#match position handling with MRI ([c448c94](https://github.com/elct9620/kobako/commit/c448c9402a5a78076b5a81be0e07b7e1c90b1014))
* **regexp:** align Regexp#to_s flag rendering with MRI ([67d0414](https://github.com/elct9620/kobako/commit/67d04145f116a72a0f84d0ddf6674559e97046e8))
* **regexp:** copy the compiled pattern on Regexp dup/clone ([be97ea1](https://github.com/elct9620/kobako/commit/be97ea1cbd9556196f06229cd17d0288c062f133))
* **regexp:** copy the match snapshot on MatchData dup/clone ([0719d99](https://github.com/elct9620/kobako/commit/0719d99c41df9ddc8905580d61b32f0e6d88b6ba))
* **regexp:** define RegexpError in the gem instead of borrowing it ([ca57ca6](https://github.com/elct9620/kobako/commit/ca57ca6effb93ad05a175f2641f4b15aa971e31c))
* **regexp:** escape the source in Regexp#inspect ([9142d6c](https://github.com/elct9620/kobako/commit/9142d6cd32e08271639548af7801284e5d198892))
* **regexp:** expand backreferences and Hash in gsub/sub replacements ([8a0bc2d](https://github.com/elct9620/kobako/commit/8a0bc2dda8fb46a91fb1a5ee1c7482d6da9dffee))
* **regexp:** forbid MatchData.new ([5e2b3f5](https://github.com/elct9620/kobako/commit/5e2b3f527ff68dd118c370bb1b0bd01bf3dc4f8f))
* **regexp:** honour MatchData#named_captures(symbolize_names:) ([2a754d3](https://github.com/elct9620/kobako/commit/2a754d3d2ca3d4159471c8f9d17cc71ac59e0543))
* **regexp:** honour the position argument in String#index ([4dfbb41](https://github.com/elct9620/kobako/commit/4dfbb41086b302eada56efea4cbbfd6579adbdab))
* **regexp:** memoize compiled patterns per invocation ([f764d66](https://github.com/elct9620/kobako/commit/f764d66a574da51b9e714db1ae6d917cce4cf611))
* **regexp:** raise IndexError for out-of-range MatchData#begin/#end/#offset ([85fc8d6](https://github.com/elct9620/kobako/commit/85fc8d67d0fcc137a7f43695ead34317d557ec1a))
* **regexp:** reproduce the C match-family operand handling ([9e30d2d](https://github.com/elct9620/kobako/commit/9e30d2d6d6ddd42c84d5e2fb55cc2c06076c4fd4))
* **regexp:** set the $+ last-group match global ([b65a424](https://github.com/elct9620/kobako/commit/b65a42434b2edd5b01ed879b09895d17ff778888))
* **regexp:** support length and Range forms of MatchData#[] ([7ac4dee](https://github.com/elct9620/kobako/commit/7ac4deec79a215b35fdc2786522145ce6d34263c))
* **regexp:** yield the MatchData to a block in Regexp#match / String#match ([f5a6e53](https://github.com/elct9620/kobako/commit/f5a6e53ec5993237805c2360fa70684f84acf6b8))
* **wasm:** split the Guest Binary into a pure default and regexp variants ([21695b1](https://github.com/elct9620/kobako/commit/21695b1cd527e334c68f9730f01f92fef057e52f))


### Bug Fixes

* **regexp:** align String#=~ with MRI semantics ([c8f3e70](https://github.com/elct9620/kobako/commit/c8f3e70c9f0797c614aab1639934d280fe20b90a))
* **regexp:** bound backtracking, clamp match positions, harden engine errors ([0177f71](https://github.com/elct9620/kobako/commit/0177f71cccf61c140912aab3c2e639286fd768d0))
* **regexp:** correct String#split group and zero-width handling ([c0150bc](https://github.com/elct9620/kobako/commit/c0150bc04c5dccdd430b173219c42c8f607112d1))
* **regexp:** honour capturing groups and the limit arg in String#split ([66e7398](https://github.com/elct9620/kobako/commit/66e73984f8318b582cc7aa0db48deacfb10e8671))
* **regexp:** make Regexp.last_match= refresh the numbered globals ([e47b257](https://github.com/elct9620/kobako/commit/e47b257715b73263ae5d1f9bae67442197330ee0))
* **regexp:** name the pattern in match-time errors and snap String#index pos ([5835f42](https://github.com/elct9620/kobako/commit/5835f42ae6b27e2a2a0d0bc5bf8023024a20642a))
* **regexp:** stop escaping the slash in Regexp.escape ([6c6f17a](https://github.com/elct9620/kobako/commit/6c6f17a63dbddf30ccdba19ddf3c9b7fbb7772cd))

## [0.8.0](https://github.com/elct9620/kobako/compare/v0.7.0...v0.8.0) (2026-06-05)


### Features

* validate the Guest Binary ABI version at Sandbox construction ([63f22de](https://github.com/elct9620/kobako/commit/63f22deb88dc8acfeae56dccdbf31a7b3650da0d))
* **wasm:** turn the Guest ABI into a trait + export_guest! macro ([3532dc2](https://github.com/elct9620/kobako/commit/3532dc20521ca8d9dd55bc39f01ff611d9df0d4b))


### Bug Fixes

* **build:** track every wasm workspace member in the rebuild check ([3f042a4](https://github.com/elct9620/kobako/commit/3f042a4fe28aa8d8b70bb313f6158e1865a2cbeb))

## [0.7.0](https://github.com/elct9620/kobako/compare/v0.6.2...v0.7.0) (2026-06-03)


### Features

* **examples/async-io:** demo single-thread I/O overlap across Sandboxes ([858a0f7](https://github.com/elct9620/kobako/commit/858a0f70bb0730e5e3ad3f49a5caadf948f6ed7d))
* **guest:** reject construction of Handle proxies (B-39) ([bda5e2b](https://github.com/elct9620/kobako/commit/bda5e2b5e48fe25adeefac19c47f1b93585091bf))
* **guest:** reject construction of Member proxies (B-38) ([885c281](https://github.com/elct9620/kobako/commit/885c2812da8627e4ec7c185d9e04e4056c94a7fd))


### Bug Fixes

* **ext:** surface the buried root cause on non-cap traps ([dbd1ce5](https://github.com/elct9620/kobako/commit/dbd1ce51f25ab8c83d39daee64278192d763d5ef))
* **guest:** bound the encoder walk so cycles and deep nesting fail cleanly ([90880ff](https://github.com/elct9620/kobako/commit/90880ffe6f0ee911b3c7c076ef6c86b9e08c62e1))
* **guest:** stop an embedded NUL in a returned value from hard-trapping ([14fbb97](https://github.com/elct9620/kobako/commit/14fbb97ecb47b4263585602754e92237bb951d46))
* **guest:** stop named-capture regexes from hard-trapping the sandbox ([a279ea1](https://github.com/elct9620/kobako/commit/a279ea1e2f196580b396342851e4e75ff9ea5cfa))

## [0.6.2](https://github.com/elct9620/kobako/compare/v0.6.1...v0.6.2) (2026-05-31)


### Bug Fixes

* **guest:** enable mruby-sprintf for printf and String#% ([1179227](https://github.com/elct9620/kobako/commit/1179227b85b861bccc82d2a258481769a13ed4d5))

## [0.6.1](https://github.com/elct9620/kobako/compare/v0.6.0...v0.6.1) (2026-05-28)


### Bug Fixes

* **loader:** try Ruby-ABI subdir before bare path ([51017eb](https://github.com/elct9620/kobako/commit/51017eb5ee40fa722ec962ce3b9a5d016b128d41))

## [0.6.0](https://github.com/elct9620/kobako/compare/v0.5.0...v0.6.0) (2026-05-28)


### Features

* **bench:** gate against a committed anchor baseline ([ed8b30e](https://github.com/elct9620/kobako/commit/ed8b30e0940736cbabcca18227590d07c3bf94d3))
* **handle:** restore guest-returned Capability Handles to host objects (B-37) ([092815d](https://github.com/elct9620/kobako/commit/092815d610d3595db82b406d4b67880c84f11900))


### Bug Fixes

* **bench:** harden the gate guards and split judgment from the runner ([d6eaae2](https://github.com/elct9620/kobako/commit/d6eaae2de44d14a4735fbb544da712c659144a86))
* **ci:** chain release.yml from release-please via workflow_call ([711665d](https://github.com/elct9620/kobako/commit/711665d29a8c8445b1e26ca08e4b0efc5b24982c))
* **handle:** don't restore a Handle broken out of a guest block (B-37) ([ea25ab9](https://github.com/elct9620/kobako/commit/ea25ab9793f376f15e8d668077ad58f8d67e5a63))

## [0.5.0](https://github.com/elct9620/kobako/compare/v0.4.0...v0.5.0) (2026-05-27)


### Features

* **abi:** add `__kobako_yield_to_block` skeleton + host re-entry channel ([555eb4b](https://github.com/elct9620/kobako/commit/555eb4bf578c3c4397ba2c0d105c0d3ca687e23c))
* **abi:** classify RBreak via ci_break_index for B-25 / E-21 ([32668a0](https://github.com/elct9620/kobako/commit/32668a033e2f959700acadadfbc41388ed72a2dd))
* **abi:** wire `__kobako_yield_to_block` to real `mrb_yield_argv` ([35aeac8](https://github.com/elct9620/kobako/commit/35aeac8700254d1500f5be837a72c56984a7ebfa))
* **bench:** add noise-aware release gate, report mean alongside median ([0cfaebc](https://github.com/elct9620/kobako/commit/0cfaebc2afadfae81e3d00441273da70e396d7a5))
* **bench:** add yield round-trip suite as gated benchmark [#6](https://github.com/elct9620/kobako/issues/6) ([315f923](https://github.com/elct9620/kobako/commit/315f923caa89bcd8752a611525da68ae53ae092f))
* **catalog:** introduce empty Kobako::Catalog namespace ([8af8c54](https://github.com/elct9620/kobako/commit/8af8c54c72e5e5193555bcc2e86072d4a4d8176d))
* **ext:** enforce the 16 MiB single-dispatch payload cap on host boundaries ([c80e281](https://github.com/elct9620/kobako/commit/c80e281e0810640c60d93174beddd49a31c34182))
* **guest:** capture guest blocks via `n*&` argspec + LIFO BLOCK_STACK ([aa55556](https://github.com/elct9620/kobako/commit/aa55556aab23c159078d0ba0ea47ed878b26e89d))
* **rpc:** build block proxy for guest-supplied yield blocks ([b6d6cf7](https://github.com/elct9620/kobako/commit/b6d6cf7f5ca857f55aafea62631b243f688c61a6))
* **rpc:** catch/throw + frame invalidator close B-25 / B-28 / E-23 ([3b21f25](https://github.com/elct9620/kobako/commit/3b21f252fafdd2070f3953460509e24a0e643d88))
* **transport:** introduce empty Kobako::Transport namespace ([85cda26](https://github.com/elct9620/kobako/commit/85cda268000490f521424339bec1664d0b33478b))
* **wire:** add `block_given` field to Request envelope ([30e004f](https://github.com/elct9620/kobako/commit/30e004fa8f00739e68883889c5225c98cf9521fe))
* **wire:** add YieldResponse envelope codec on both sides ([4592567](https://github.com/elct9620/kobako/commit/459256784af616d70738ffd0f56c3b15244b3e7c))


### Bug Fixes

* **bench:** restore renamed class references so rake bench runs ([76140cc](https://github.com/elct9620/kobako/commit/76140cc99922973fc305aab6ba727a832ddbe7ba))
* **ext:** GC-root the dispatch Proc via a pinning mark on Kobako::Runtime ([f31bd07](https://github.com/elct9620/kobako/commit/f31bd071201b5fed7376bd13b876f103d6c6a5d6))
* **ext:** raise SandboxError, not TrapError, when #run envelope alloc fails ([a1981fe](https://github.com/elct9620/kobako/commit/a1981fea7438090a76758147e7e84543e9d96968))
* **transport:** fill E-xx placeholder and drop BLOCK_RESEARCH citations ([816ff80](https://github.com/elct9620/kobako/commit/816ff804535196036bec01fcd980e25036211b80))
* **wasm:** reject unrepresentable guest return values instead of stringifying ([c3fd069](https://github.com/elct9620/kobako/commit/c3fd0698cb168b55502fb86065406caf9a7744e1))
