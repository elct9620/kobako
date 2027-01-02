# Changelog

## [0.28.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.27.0...kobako-runtime-v0.28.0) (2027-01-02)


### ⚠ BREAKING CHANGES

* `kobako_runtime::egress::Refused` is `RewriteError`, `kobako_runtime::snapshot::Snapshot::unstarted` is `from_outcome`, and `kobako_transport::envelope::preamble::Flag::unsupported` is `unsupported_panic`.
* **runtime:** on Windows, `ChildPipes`, `host_pipe_reader`, and `host_pipe_writer` refuse a guest's end opened for synchronous I/O alone, as `std::io::pipe` opens one. `filesystem::child_pipe` makes one they take. The gem and the Rust SDK make their own pipes and are unaffected.
* **runtime:** for the Rust SDK only, `kobako_runtime::vfs::Whence` gains `Data`, so a `match` over `Set`, `Cur`, and `End` needs an arm for it. A file without holes answers it through `generic_file_llseek`. Nothing changes in the Ruby API.

### Features

* record why a guest's network access was refused ([#234](https://github.com/elct9620/kobako/issues/234)) ([5cd437f](https://github.com/elct9620/kobako/commit/5cd437f7db2d9389a2a480feafc0183d54d3b1bf))
* **runtime:** keep the holes of a Tmpfs file out of its size ([#214](https://github.com/elct9620/kobako/issues/214)) ([4e9b064](https://github.com/elct9620/kobako/commit/4e9b064908bbb9aef76c01f8495ee2201ddfacb6))


### Bug Fixes

* glob and read headers at any depth, and read malformed responses as CRuby does ([#212](https://github.com/elct9620/kobako/issues/212)) ([b8e076f](https://github.com/elct9620/kobako/commit/b8e076fc65d2b76bf7a358f6492c9070fd41f987))
* **runtime:** wait on a host pipe through the reactor on Windows too ([#217](https://github.com/elct9620/kobako/issues/217)) ([1608689](https://github.com/elct9620/kobako/commit/16086899dd55b553f8491aa01b66edecc944f861))
* **trace:** keep a full span name from crowding out the others ([#236](https://github.com/elct9620/kobako/issues/236)) ([086ad00](https://github.com/elct9620/kobako/commit/086ad00c9c846e023af17bc1bcaba5de1bce0731))


### Performance Improvements

* **egress:** share an endpoint's rules with each request instead of copying them ([#210](https://github.com/elct9620/kobako/issues/210)) ([24c5cef](https://github.com/elct9620/kobako/commit/24c5cef66ae5015629140a358a1bf879e2cd780c))


### Code Refactoring

* name the host's values for what they are ([#254](https://github.com/elct9620/kobako/issues/254)) ([afadf88](https://github.com/elct9620/kobako/commit/afadf886bf7c239ca796c657419a8690ff70cd94))

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.26.0...kobako-runtime-v0.27.0) (2026-12-28)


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

## [0.26.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.25.0...kobako-runtime-v0.26.0) (2026-12-17)


### ⚠ BREAKING CHANGES

* **egress:** `CredentialSource` and `Credential::new` are gone; `Credential` is a trait and `egress::replace` builds the placeholder credential. `Entry::credentials` answers `Vec<Arc<dyn Credential>>`. `Request::header_names` is replaced by `Request::headers`, which holds each value. In Ruby, `Kobako::Egress::Credential` is a template whose own `call` raises `NotImplementedError`; the placeholder credential is `Credential::Replace`, which `Builder#credential` builds, and the `placement`, `placeholder` and `value` readers are gone. A credential answers `call` with a Hash of headers or nil. `Request#header_names` is replaced by `Request#headers` as `[name, value]` pairs, and the
* in kobako-runtime, GuestInstance::downcall takes `ptr: u32, len: u32`, endpoint::handle and endpoint::hand_preamble take their addresses as u32, and endpoint::write_request answers `(u32, u32)`. An engine of its own types its downcall export and its upcall and preamble imports with u32 parameters.
* Downcall and Run carry a lifetime and hold `&[u8]` and `&str` in place of `Vec<u8>` and `String`. Guest::eval and MrbGuest::eval take `source: &[u8]`, and Guest::run and MrbGuest::run take `run: Run<'_>`; a Guest of its own changes those signatures and reads the same fields.
* **transport:** Call, Downcall, Upcall, CallReply, YieldReply, CompileReply, Outcome, Run, Unsupported, and Preamble `encode` now return `Result<Vec<u8>, EncodeError>` instead of `Vec<u8>`. A Frontend or Guest of its own propagates the error, or maps it to the failure it gives a message past the message cap.

### Features

* **egress:** rewrite a bound request's headers and let a credential set them ([#167](https://github.com/elct9620/kobako/issues/167)) ([d93b6ac](https://github.com/elct9620/kobako/commit/d93b6ac468abb0d27617178a40f0fae90470f436))
* **trace:** keep a run's content when a sandbox asks for it ([be82a84](https://github.com/elct9620/kobako/commit/be82a84ff01b61c33f13f5edae67d132473ac14f))


### Bug Fixes

* **transport:** refuse a length its u32 prefix cannot name, rather than cut it short ([a292517](https://github.com/elct9620/kobako/commit/a292517f79277ab39c6050d65afe25eb563c9bcb))


### Code Refactoring

* let a downcall borrow its body, as an upcall does ([beee380](https://github.com/elct9620/kobako/commit/beee38004f2a9f9de9a8a513e228219879645bca))
* take a guest address as the u32 wasmtime reads a Wasm i32 into ([a70fbca](https://github.com/elct9620/kobako/commit/a70fbca99f716303684a61b6cf5dd8bc8fa281e5))

## [0.25.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.24.0...kobako-runtime-v0.25.0) (2026-12-11)


### ⚠ BREAKING CHANGES

* **sdk:** name a process stream's setting Stdio, as std does

### Features

* **runtime:** let a guest file stand on a host pipe ([37b616b](https://github.com/elct9620/kobako/commit/37b616bb028d0d9a1acb8bedab79d3b245998835))
* **runtime:** run the guest as a process through Entry::Main ([8e42e94](https://github.com/elct9620/kobako/commit/8e42e947b482603134764fe52f34dc452dcdb357))
* **sandbox:** answer a guest's own exit as its status ([ba4bfe4](https://github.com/elct9620/kobako/commit/ba4bfe4a2ee3645f8d8d99f54cefd0922ca81bf7))


### Bug Fixes

* **io:** raise EPIPE from a write to an output the host app stopped reading ([c4c111f](https://github.com/elct9620/kobako/commit/c4c111f4c6fab2f302ab4e2bbd39b68d2a327823))
* **observability:** reserve only the keys the host writes on a guest's span ([caab97c](https://github.com/elct9620/kobako/commit/caab97cfc6e8f70cd8d5f99c3c6854276e551773))
* **runtime:** answer a host pipe's writes and polls as a Linux pipe does ([0995e0f](https://github.com/elct9620/kobako/commit/0995e0f221d54e766dc302ff423817b1a6b11edb))
* **runtime:** answer a write past a capture's cap with EIO, as wasmtime-wasi does ([9e0fc79](https://github.com/elct9620/kobako/commit/9e0fc79a430f1622e10c97e7799263728cad90e5))
* **runtime:** cancel a Windows host pipe's read on a pipe opened overlapped ([cf6db1c](https://github.com/elct9620/kobako/commit/cf6db1c4a313ffe3cc839764100b5804883d411f))
* **runtime:** close a guest's host pipes in a forked child ([bc6cf6f](https://github.com/elct9620/kobako/commit/bc6cf6fd86fc6a23d1b3dd37cd915461eade3530))
* **runtime:** leave a forked child no unmarked end of a process's pipes ([013c103](https://github.com/elct9620/kobako/commit/013c1032e1641665491b2e829b2ed6898edf207b))
* **runtime:** let a ruleset bind a credential only to an https request ([1e82a54](https://github.com/elct9620/kobako/commit/1e82a540cf9fe65f573f4447017218b1e9c5f511))
* **runtime:** let a Windows host pipe go once the guest closes its read end ([078d28d](https://github.com/elct9620/kobako/commit/078d28de386c51b156778fdcff66316de17ce95b))
* **runtime:** let a Windows host pipe's write end learn its reader left ([f35ca42](https://github.com/elct9620/kobako/commit/f35ca426920be7dcb18b03509311dafc0007718f))
* **runtime:** report a host pipe writable only with room for a PIPE_BUF write ([eebb835](https://github.com/elct9620/kobako/commit/eebb835f9662f20ed2a24565623f7d20e4ace962))
* **runtime:** report a host pipe's write end failed once its reader closes ([8d33df2](https://github.com/elct9620/kobako/commit/8d33df2b08f38fd075c9db01c337bb9ae6b0901b))
* **wasmtime:** offer a preview2 write to a pipe only what fits without waiting ([a44471b](https://github.com/elct9620/kobako/commit/a44471b1c978843248e6bac6ae97a37891df1e2d))
* **wasmtime:** read a preview2 stream without waiting on a host pipe ([076dd94](https://github.com/elct9620/kobako/commit/076dd940f54ed1e52937f6561771893b26f4a980))


### Code Refactoring

* **sdk:** name a process stream's setting Stdio, as std does ([3e2584e](https://github.com/elct9620/kobako/commit/3e2584e6f9f8f65700b74e4048af4080f433e58a))

## [0.24.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.23.1...kobako-runtime-v0.24.0) (2026-12-08)


### ⚠ BREAKING CHANGES

* **runtime:** kobako_runtime::net::Backends is gone. Where a Host App set `config.network = Backends::new(stack, resolver)` on kobako_wasmtime::Config, or `options.network = …` on kobako::Options, it sets `config.stack = stack` and `config.resolver = resolver`. Backends' default is `Arc::new(HostInet)` in each field, which the defaults already hold.
* **runtime:** Namespace::new(networks, &backends, open_connections, connection_limit) is Namespace::new(endpoints, stack). net::resolve(net, name) is Nameserver::resolve(name, open_connections, budget), and Namespace::alloc_virtual_addresses moved to Nameserver. net::send(net, cred, request) is L7Proxy::send(cred, request, open_connections, budget). ProtoOps::connect and sys_connect take the open connections and the budget after the address.
* **network:** Mock::with_local_addresses is now Mock::with_interface_addrs, and Kobako::Network::Mock.new takes interface_addrs: in place of local_addresses:. Both take the same addresses, or none for a host that cannot say them.
* **runtime:** kobako_runtime::net::ProtocolFamily is now kobako_runtime::net::Stack. Its methods local_addresses, connect_datagram, and route_datagram are now interface_addrs, datagram_connect, and route_connect; connect is unchanged.
* **network:** the outbound grant is spelled egress, with no alias. kobako_runtime::network becomes kobako_runtime::egress and its Network becomes Egress; Grant::Network and GrantKind::Network become Grant::Egress and GrantKind::Egress.

### Features

* **network:** let a Mock answer a dial with a pair the test holds ([7268c48](https://github.com/elct9620/kobako/commit/7268c484b1e3a6c83ac594263b826609e10b7b9e))
* **network:** let a Mock trust a test's own CA for HTTPS ([42d8e60](https://github.com/elct9620/kobako/commit/42d8e6000f22c22dbd8e7b6e04c177b8c510df10))


### Bug Fixes

* **network:** close every pair a forked child inherited as it dials ([edda487](https://github.com/elct9620/kobako/commit/edda4876be6059e75e8fd4d985e0ccdeebfafe5f))
* **network:** let a denial refuse what any entry's endpoint allows ([168a460](https://github.com/elct9620/kobako/commit/168a4608e46c4fe5057ef60092a9e8709ffeac60))


### Code Refactoring

* **network:** name a Mock's own addresses as the stack it stands for names them ([9a8be26](https://github.com/elct9620/kobako/commit/9a8be26dc06618138f07fab713eb16bb98eb52f0))
* **network:** name the guest's outbound grant egress ([1f45462](https://github.com/elct9620/kobako/commit/1f45462167b77adead7474fe62a07dea4126dba4))
* **runtime:** name the replaceable network beneath the socket layer Stack ([d6de568](https://github.com/elct9620/kobako/commit/d6de568fae7311a9148fe31d0d142256ba2878ce))
* **runtime:** run a nameserver and an L7 proxy in the namespace, charging connections apart ([6f68749](https://github.com/elct9620/kobako/commit/6f687493302ec459067af015b876163460793443))
* **runtime:** take the network stack and the resolver as two fields, dropping Backends ([684ba4c](https://github.com/elct9620/kobako/commit/684ba4cf9ac4f94f3659827d5b19d55f450cfe9c))

## [0.23.1](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.23.0...kobako-runtime-v0.23.1) (2026-12-07)


### Bug Fixes

* **filesystem:** find a name an exclusive Bind's folding host made by another spelling ([678a46b](https://github.com/elct9620/kobako/commit/678a46b022a214759bdb38f610a2b2ca2656ec19))
* **filesystem:** reach a directory made through an exclusive mount ([eada1f6](https://github.com/elct9620/kobako/commit/eada1f651b6eb55a303c90b1c5f8b554b0c48ab1))
* **runtime:** stand a wait for room in a request body on its queue before moving the request ([38ab633](https://github.com/elct9620/kobako/commit/38ab6330b3cbfeec9a67fe6fd69e64ae1e1f5f09))

## [0.23.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.22.0...kobako-runtime-v0.23.0) (2026-12-06)


### ⚠ BREAKING CHANGES

* **runtime:** in the experimental `kobako_runtime::sched`, `Blocking` is `Parker`, registered with `register_parker` in place of `register_blocking`: it hands each thread a `ThreadParker` with `park` and `unpark` where `Blocking` ran a `wait`, says through `is_interruptible` whether any signal ends a wait, and has no `handle_signal`. `Current` is merged into `Task`: call `Task::current()` for `Current::get()`, and use the `Task` itself where `current.task()` was. `run_interruptible` is `run_syscall`, `pending_fatal_signal` is `fatal_signal`, and `exit_to_user_mode` is `exit_to_user_mode_loop`. `run_task` also takes the run's CPU timeout and a `trace::Recorder`, and returns the run's `Pauses` beside its value.

### Features

* **ext:** record each call into the Host App's Ruby as a span ([6cf6482](https://github.com/elct9620/kobako/commit/6cf648287e56119ac0a87c7112b7bfe316b25753))
* **otel:** have the subscriber's spans read as the semantic conventions name them ([ecac3d2](https://github.com/elct9620/kobako/commit/ecac3d27f8788b1443ee787205cd3ce170512bf3))
* **runtime:** count a run's cpu time and the delays it waited on ([ac0b1d9](https://github.com/elct9620/kobako/commit/ac0b1d9762bc5ce46bfeb87fbaef970e178deefa))
* **runtime:** give a guest's spans a room of their own in a run's record ([b7d3f9a](https://github.com/elct9620/kobako/commit/b7d3f9a217728acd6e324dfc8dd3c70e1499c571))
* **runtime:** give each run a Recorder its tracepoints write to ([5b3a73e](https://github.com/elct9620/kobako/commit/5b3a73ed2e8d78c69b619357116b15e09438d879))
* **runtime:** let a run's Usage be printed with Debug ([355bb59](https://github.com/elct9620/kobako/commit/355bb59b39aabf52cb31ff071f18b5456a1b86b6))
* **runtime:** record a guest's name lookups and TCP connects as spans ([41bbbd3](https://github.com/elct9620/kobako/commit/41bbbd3b8b7cc824d94e511c3d4e11383761d726))
* **runtime:** record a guest's span requests at the endpoint ([e325cad](https://github.com/elct9620/kobako/commit/e325cad32662a02866dc3317b69b765d9f2fe0b1))
* **runtime:** record each HTTP request a guest sends as a span ([842836d](https://github.com/elct9620/kobako/commit/842836d2317497289927436c22718c912f862d1b))
* **runtime:** record each Service call and its yields as spans ([34f09b6](https://github.com/elct9620/kobako/commit/34f09b6d5bd2e3bab2341192a6844fc1df299324))
* **sandbox:** cap the time a guest runs apart from its whole run ([311c453](https://github.com/elct9620/kobako/commit/311c4538918b7fa1282f9ddfb94525ea7775f367))


### Bug Fixes

* **ext:** make a nested run's task before taking the run's task list ([f00eafb](https://github.com/elct9620/kobako/commit/f00eafb4e8b3caa050c46c3c5a0070223a024ddd))
* **ext:** take what a real File::Stat and Dir.children answer on each host ([91f9696](https://github.com/elct9620/kobako/commit/91f969681970b7c62b6e4332475358b7d0bbfba7))
* **ext:** wait for a lock as a Ruby Mutex does when Ruby wakes the Thread ([8c0f815](https://github.com/elct9620/kobako/commit/8c0f8157bd62baab072e8a53ada69d0380596c5f))
* **net:** answer a refused connect as ECONNREFUSED on macOS too ([04d1f28](https://github.com/elct9620/kobako/commit/04d1f287bb8a06a416383854f9bef0bb6ce37266))
* **net:** end a request body once its request ends ([e76b7da](https://github.com/elct9620/kobako/commit/e76b7dabe31e35d8b79ad3b31da5c9fddb38af66))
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
* **observability:** count a guest span's exception within its exit's 4096 bytes ([22dc620](https://github.com/elct9620/kobako/commit/22dc6202153f51b81e1afa8f0c257a60e8a81143))
* **observability:** keep each guest span field apart, counting the ones the guest cannot read ([a63cf8e](https://github.com/elct9620/kobako/commit/a63cf8e30cf6352d1fa632847fc59af9cb296632))
* **observability:** name a connect's peer by the address it dialed ([ccdf37c](https://github.com/elct9620/kobako/commit/ccdf37c6e930c6aa5eba5d8efec584f6ec880631))
* **observability:** record a Filesystem failure with no errno as the EIO the guest rescues ([253f6c9](https://github.com/elct9620/kobako/commit/253f6c9ab4fe2d5229978aef029f9be820ca4efb))
* **observability:** record a yield's trap on a Rust Service's call only when the Service propagates it ([8a9b2bb](https://github.com/elct9620/kobako/commit/8a9b2bb9d6ceb72f29e8f0ae54ad4c8a0c8c81d5))
* **observability:** refuse the aborted key a guest's span would carry ([4b8cc33](https://github.com/elct9620/kobako/commit/4b8cc33e824a34b8626582c9027fd112dceaf559))
* **observability:** warn of a failing subscriber without naming a throw for a kill ([a1ace23](https://github.com/elct9620/kobako/commit/a1ace238d8e968b2be28b67bbe071ec4632788ae))
* **runtime:** ask what ends a wait for a name in lookup inside the wait ([608fa7e](https://github.com/elct9620/kobako/commit/608fa7e640369cb47a648160317f435b73e89ecb))
* **runtime:** close a span where the guest gives its call up ([9018c20](https://github.com/elct9620/kobako/commit/9018c20b7e3f4be6b7661834cc6d8a942824de95))
* **runtime:** count what a wait computes once it wakes as cpu time ([9b1d04b](https://github.com/elct9620/kobako/commit/9b1d04b7c565db9e41251dee26a3b58f3ed636c3))
* **runtime:** end a run its host gave up on with one reason, however the guest meets it ([73e0d1e](https://github.com/elct9620/kobako/commit/73e0d1e7f06d2decbf7e032fa5e3711c86eca25a))
* **runtime:** end the signals a run within another took as it ends ([2846ad4](https://github.com/elct9620/kobako/commit/2846ad4122ddf992d8aea0dceab0588c8385ded7))
* **runtime:** give each wait a parker of its own ([502e3a8](https://github.com/elct9620/kobako/commit/502e3a8664a968da628efb261271a1f68c35f8e1))
* **runtime:** have a Bind answer for what a Windows volume holds and names ([8ac04ef](https://github.com/elct9620/kobako/commit/8ac04ef24154ba9d7f52695d22e9b820938bca40))
* **runtime:** have a cpu timeout end a long call between its steps ([f61abe7](https://github.com/elct9620/kobako/commit/f61abe7958797061a9cd9a5ce8cc96ddfeaac3ad))
* **runtime:** have a span that outlives its call stand beside what follows it ([e0d1970](https://github.com/elct9620/kobako/commit/e0d1970333bb3ac9d6f511d62ac64aa8a9e6ffd5))
* **runtime:** have each field of a guest's span exit take room in its record ([1a71bc1](https://github.com/elct9620/kobako/commit/1a71bc1468d7b2b5843af0dee816e9aeb1f325cb))
* **runtime:** have every open of a Bind's directory hold one host directory ([2713f84](https://github.com/elct9620/kobako/commit/2713f84af69bec05bb38d5233a087a7351bf91cc))
* **runtime:** keep the host's reason for a run it ends ([2fc391c](https://github.com/elct9620/kobako/commit/2fc391c4fe49b0d318a837aece084ccda432f26a))
* **runtime:** keep the status a request received when the run closes it ([be3a02e](https://github.com/elct9620/kobako/commit/be3a02e6cdeaa924889e42a61b25de4eae2a4017))
* **runtime:** leave a signal handled inside a wait out of its delay ([6eed3fe](https://github.com/elct9620/kobako/commit/6eed3fe37b9c1b3509f5f83c013944593dd764ce))
* **runtime:** leave a wait inside a pause paused through its looks ([99dd402](https://github.com/elct9620/kobako/commit/99dd40237a25724ade82ad52b593ed98d48bbee0))
* **runtime:** read who is running from the frontend before the thread ([bc5db1e](https://github.com/elct9620/kobako/commit/bc5db1ed43b1448652e5202ef83f9383f1872baf))
* **runtime:** record a failed system call under the class Ruby raises for it ([23d929c](https://github.com/elct9620/kobako/commit/23d929c6190c9beadea09e9d415a069c598f700d))
* **runtime:** stop a run at a host call's return in one order ([09dabce](https://github.com/elct9620/kobako/commit/09dabcebd09fd6b1db80c5d8297159fc4b43c8dd))
* **sandbox:** keep the Host App's own cause on an error that names its verb ([a8da15c](https://github.com/elct9620/kobako/commit/a8da15c4f2793206d7f2c9bf61c5d06341a30b90))
* **wasmtime:** wait again when a preview2 poll's wait ends on a signal that is not fatal ([55a06d7](https://github.com/elct9620/kobako/commit/55a06d7894af3277399ab655e8ebeac0fb65aa51))


### Code Refactoring

* **observability:** name the record's parts as their precedents do ([b64da7b](https://github.com/elct9620/kobako/commit/b64da7b0ebfc5f04c3388dc81a2fbd670a303942))
* **runtime:** sleep a waiting thread through its parker ([38f08fe](https://github.com/elct9620/kobako/commit/38f08fe7a6f635c9930db4e841df4c32a132526e))

## [0.22.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.21.0...kobako-runtime-v0.22.0) (2026-11-27)


### ⚠ BREAKING CHANGES

* **runtime:** vfs::cp_new_stat returns Result<Kstat, Errno> and vfs::ino_of returns Result<u64, Errno> in place of Kstat and u64; a Wasm Driver passes their EOVERFLOW to the guest.
* **runtime:** Tmpfs::new() and Tmpfs::DEFAULT_SIZE hold 4 MiB and 1025 entries instead of 64 MiB and 16385. Call `Tmpfs::new().with_size(Some(64 << 20))` to keep the old room.
* **runtime:** a listing, a walk, or a copy up in a run past its deadline or interrupted now answers EINTR mid-way instead of finishing.
* **runtime:** a reader may now take a free directory ahead of a writer already waiting for it, and a trylock fails while any thread waits, so calls on a contended directory land in another order.
* **runtime:** connection_limit now also counts name lookups, failed dials, and each further address an HTTP request dials, so a run reaches the default 50 sooner; a socket to a new name spends two. Raise connection_limit for a script that needs more.
* **codec:** kobako-runtime drops Limits::value_budget; read kobako_codec::msgpack::codec::MAX_PAYLOAD_VALUES instead. A Sandbox whose memory_limit is above 4 MiB or None, or one built with_runtime, no longer accepts a guest payload of more than 262144 values.
* **runtime:** memory_limit measures the guest's own memory only; host buffers no longer answer ENOMEM or fail a request as internal.
* **memcg:** a run whose start function, global initializers, table growth, or request grow past memory_limit now raises Kobako::MemoryLimitError, growth of several memories and the GC heap adds up, and Usage#memory_peak includes them. Raise memory_limit by that growth to keep the earlier headroom.
* **net:** on Windows, a dropped lookup keeps its place against `open_connection_limit` until the host's query finishes.
* **runtime:** `Limits::default().open_file_limit` is `Some(16)` instead of `Some(1024)`; set `open_file_limit` for an invocation that holds more at once.
* **net:** a connection the guest closes with bytes the peer has not taken counts against `open_file_limit` until it closes, and resets when no open file is left for it.
* **filesystem:** an Overlay directory over N Bind Layers takes N of an invocation's `open_file_limit`; raise the limit by the Layers each held directory spans.
* **net:** TcpSock::send_room counts the Invocation's memory, and MemoryBudget::peak, and so Usage::memory_peak, can pass the limit by a permitted write as well as a forced read, at most 68 KiB more per open connection.
* **net:** net::send asks no CredentialSource for a TRACE and answers HttpError::Denied for one whose OutgoingRequest::body is not empty, where it swapped the value and sent the body.
* **net:** net::send answers HttpError::Denied for an OutgoingRequest whose method is CONNECT, where it sent one. A caller that needs a tunnel dials a TcpSock through an endpoint of Protocol::Tcp.
* **net:** MemoryBudget::peak, and so Usage::memory_peak, can pass the limit by one forced network read per open connection.
* **gvl:** a Service of a Sandbox releasing the GVL no longer takes interrupts the Host App's own Thread.handle_interrupt mask defers; it takes them as that mask allows, as under gvl: :hold. The warning a run releasing the GVL gave on the main Thread is gone.
* **vfs:** a FileOperations implementing iterate_shared must also return true from has_iterate_shared, or its listings answer NotADirectory.
* **vfs:** a guest now holds one preopen, `/`, at descriptor 3, instead of one per outermost Mount named by its path. A Guest Binary built on wasi-libc is unaffected; one that reads a Mount through descriptor 3 directly walks from `/` now, or the Host App mounts its Filesystem at `/`. `kobako_runtime::mount::outermost_of` is removed; a Wasm Driver opens `Cred::root` instead.
* **security:** a Sandbox whose nested mount path passes a host link, at its last name or above it, now fails each run with "stands nowhere: ELOOP" instead of standing where the link leads. Mount the directory the link leads to by its own path instead.

### Features

* **http:** stream a request body as the guest writes it ([ed2b571](https://github.com/elct9620/kobako/commit/ed2b571820d46b1fdfff577b3c8257fd7c63ce71))
* **runtime:** tell how many datagrams a UDP socket holds unread ([48df527](https://github.com/elct9620/kobako/commit/48df52794238e2c13e27cc45f78e31e24101d82e))
* **sandbox:** have a fork wait for the runs in progress, or raise where it cannot ([3c33928](https://github.com/elct9620/kobako/commit/3c3392818a0454cfd72fc720560afc32b0a04aa5))
* **vfs:** preopen the guest's root alone, beneath which every Mount stands ([2a6d18d](https://github.com/elct9620/kobako/commit/2a6d18d78814f0529b15e109bbcd50f8b372e51b))
* **wasmtime:** bound what one host call copies out of the guest by memory_limit ([044090e](https://github.com/elct9620/kobako/commit/044090eef9430584d970b0bd0a773fd37ce61ffc))


### Bug Fixes

* **codec:** hold every guest payload to the Codec's own 262144 values ([1eee6ec](https://github.com/elct9620/kobako/commit/1eee6ecaf578687e9785753afa475d269d3fa750))
* **filesystem:** charge each host directory an Overlay holds to the caller ([437ada0](https://github.com/elct9620/kobako/commit/437ada00b268cf793cee8e7fadee1067dd0a4bf7))
* **filesystem:** let a process drop every directory its Binds keep ([ecd9756](https://github.com/elct9620/kobako/commit/ecd9756bbfb828930864c658a969f80fc9bbbe3f))
* **filesystem:** make way for a Bind's root when the host is out of descriptors ([ed7edd4](https://github.com/elct9620/kobako/commit/ed7edd40ea87e7ada687732eb28e6631e28b19a7))
* **filesystem:** share one bound on the directories Binds keep ([e7f2ff2](https://github.com/elct9620/kobako/commit/e7f2ff26fc50ee36ef31ac025363986f2a7ee99b))
* **fork:** tell a descendant apart from the ancestor whose pid it reuses ([15f6540](https://github.com/elct9620/kobako/commit/15f6540488a1a44a817a7f0349ca767a01fd0829))
* **gvl:** have a run on a Fiber a callback starts hold locks as that run ([723db42](https://github.com/elct9620/kobako/commit/723db4236131c95f140bef07e583e014e2ac8168))
* **gvl:** run each guest on a thread of its own, served by its caller ([7710c21](https://github.com/elct9620/kobako/commit/7710c212552415eaa4dd683d54e20d5aad89de26))
* **memcg:** charge every growth from the run's Store past what the binary declares ([44c7a8b](https://github.com/elct9620/kobako/commit/44c7a8bdc444b96a5d34a137a72b4e2f3c292d80))
* **net:** charge what a socket and an exchange hold as it arrives ([8c44cb4](https://github.com/elct9620/kobako/commit/8c44cb42b0bb996294715bd8eebe204707ea4c87))
* **net:** declare close on every request the proxy sends ([0ef6aa1](https://github.com/elct9620/kobako/commit/0ef6aa12eb1c5497e098570cdaf51c6b7cf7495e))
* **net:** draw each DNS query ID from the kernel ([99548ed](https://github.com/elct9620/kobako/commit/99548ed51cb73123a529072f49926b887a6a30e4))
* **net:** give a dropped lookup's place back at once on every host ([a8f8c4a](https://github.com/elct9620/kobako/commit/a8f8c4a9d9188fa9132571a5b279bca0e4130c3b))
* **net:** hold an open file for a socket still sending after its release ([d309bff](https://github.com/elct9620/kobako/commit/d309bff11cd22a323eef0695c19ef6db96532d2e))
* **net:** keep a lookup's place in a Windows query until its routine runs ([537b7f5](https://github.com/elct9620/kobako/commit/537b7f566abb75b46b18ee958141bdd2e717262b))
* **net:** keep an output stream's permit whole once its memory fills ([2b641cc](https://github.com/elct9620/kobako/commit/2b641ccee300a160d39c5edf691487d05ac4e365))
* **net:** move each request on the thread that waits for it ([425f82a](https://github.com/elct9620/kobako/commit/425f82abc5fc0b78774d0ae4e448a13a547bac29))
* **net:** never let a Windows lookup's completion wait on its cancel ([020673b](https://github.com/elct9620/kobako/commit/020673baaaf438e3bf62655101d43a87c0ee4760))
* **net:** refuse CONNECT at the L7 proxy ([8c69128](https://github.com/elct9620/kobako/commit/8c69128e6548037c8c66f7cb444db85585a43a70))
* **net:** shut a connection down as its exchange lets it go ([054e70a](https://github.com/elct9620/kobako/commit/054e70a2f467688297a9c640efb55cbd27e0553b))
* **net:** swap nothing into a TRACE and refuse one with content ([2135449](https://github.com/elct9620/kobako/commit/21354496a920c073bdafdb738538e273bf60a49a))
* **runtime:** answer a name no DNS query carries before the lookup holds it ([6b50f3a](https://github.com/elct9620/kobako/commit/6b50f3ad92fc0557f9485cc517b4931e2ea0a11a))
* **runtime:** append through a Windows Bind in one step ([bcc692b](https://github.com/elct9620/kobako/commit/bcc692b788ea86e79af5416344c991c1ccc992f9))
* **runtime:** count only the guest's descriptors against the open-file cap ([b0deca2](https://github.com/elct9620/kobako/commit/b0deca26519684729f37bf288a6a40f28968f9d0))
* **runtime:** default an invocation's open files to 16 ([c091b90](https://github.com/elct9620/kobako/commit/c091b90f2590e4a4746e482cd6d8e8c45e58bc5d))
* **runtime:** hand a socket what its event reported, so Windows hears a reset ([67874f7](https://github.com/elct9620/kobako/commit/67874f7e7a67604ab35c1fe8c123e17ab4f6092e))
* **runtime:** hold 4 MiB in a Tmpfs given no size of its own ([23ad4fe](https://github.com/elct9620/kobako/commit/23ad4feaca61f0c320fffe6f29021ced42b5601e))
* **runtime:** hold what the host keeps for a run by counts, not memory ([5428293](https://github.com/elct9620/kobako/commit/54282932e5f8a523d3d9e79275b846265102a22f))
* **runtime:** keep the reactor's repolls through an interrupted wait ([5275c77](https://github.com/elct9620/kobako/commit/5275c777e56241597ca8a6d469b1fdfe69be2258))
* **runtime:** let a TCP socket hear a reset that follows its peer's FIN ([dac6ecb](https://github.com/elct9620/kobako/commit/dac6ecba588867e734e7797f4153e54a659edbe2))
* **runtime:** let a write trylock pass a line nobody was handed, as mutex_trylock ([de510f5](https://github.com/elct9620/kobako/commit/de510f53e3bb451c7f840aa6373ccf88dc7fcb4d))
* **runtime:** let the process's open connections start unbounded ([55c03c5](https://github.com/elct9620/kobako/commit/55c03c51e10ebab0415ace38640c8595f86a321f))
* **runtime:** number a hermetic invocation's entries in the order it meets them ([4e23399](https://github.com/elct9620/kobako/commit/4e23399eca979ae4526735c72e34133907dceeb3))
* **runtime:** promise a reset past the peer's FIN no sooner than a write ([5de137c](https://github.com/elct9620/kobako/commit/5de137c94efad7aa69f5486af099d2da5f72f699))
* **runtime:** reach a Windows Bind entry by any spelling its host folds ([0a38543](https://github.com/elct9620/kobako/commit/0a38543c42c73a8b0e9557f205ef663f925bf670))
* **runtime:** read a Windows Bind's link as a guest path ([f1f04f6](https://github.com/elct9620/kobako/commit/f1f04f689d2da83f148b741a2a4abdf232d161f1))
* **runtime:** remove a Windows Bind's link to a directory as itself ([f200e1e](https://github.com/elct9620/kobako/commit/f200e1ef157d1b12cc71c0f5efba42745a8e0738))
* **runtime:** report a Windows Bind entry's times ([8584c90](https://github.com/elct9620/kobako/commit/8584c90e2f406edfeeb54477a330fd2f9937b602))
* **runtime:** serve a directory lock's waiters in turn, as Linux's rwsem ([4ab9bd0](https://github.com/elct9620/kobako/commit/4ab9bd0e2e134ce10a1bd87f3d4924e2acc4c8e5))
* **runtime:** set a time through a Windows Bind's descriptor opened to read ([397e0b5](https://github.com/elct9620/kobako/commit/397e0b52feec1d29a41212dfeb4227a4be4d8352))
* **runtime:** spend a poll budget on each step an HTTP connection takes ([efea22b](https://github.com/elct9620/kobako/commit/efea22b06ede0b27e98a03d174cfc7b4b23ae5f4))
* **runtime:** spend connection_limit before each lookup and dial leaves the host ([f958a44](https://github.com/elct9620/kobako/commit/f958a44ad39b9b3870685fbe23d911f4c4c3fe33))
* **runtime:** stand a poll on each wait queue once ([ad9c2b5](https://github.com/elct9620/kobako/commit/ad9c2b503c56b604d2ea6ee16d5676f3d9bce312))
* **runtime:** stop a listing and a copy up between steps once the run is to stop ([b2aebca](https://github.com/elct9620/kobako/commit/b2aebca6a83499b4659c95be17a2f68202932d74))
* **runtime:** watch a socket for room only while a writer found none ([b7e1c4d](https://github.com/elct9620/kobako/commit/b7e1c4d9bcf53e8050dee44d7e68f726055a56ed))
* **sched:** let a wait go on through a wakeup that raises nothing ([cf7f484](https://github.com/elct9620/kobako/commit/cf7f484ca645be1a0c64b0f9530b6e39034d3db3))
* **security:** refuse a nested mount whose path passes a link ([71abead](https://github.com/elct9620/kobako/commit/71abead05818696ef9a2e2b9082bb871087cfa34))
* **vfs:** climb out of the walk's own Filesystem mounted again ([1cf46c2](https://github.com/elct9620/kobako/commit/1cf46c2ba61af87631208ae2aed0471b419bb531))
* **vfs:** keep each Filesystem's moves to the walks on it ([42062b9](https://github.com/elct9620/kobako/commit/42062b9c2f22e00f6317fa92ebd6abe2b3fd76b0))
* **vfs:** refuse a listing of a file without iterate_shared before locking it ([34eb327](https://github.com/elct9620/kobako/commit/34eb3273cd537ccbd2b7a3592ece38da79d60d2f))
* **vfs:** wake a name's waiters and a move's readers when a panic unwinds ([515343c](https://github.com/elct9620/kobako/commit/515343c71075517c7c4b9a05624df2ef733b62bc))
* **wasmtime:** stop a guest that only computes once its run takes a fatal signal ([32990b6](https://github.com/elct9620/kobako/commit/32990b63cd6ae16c5d8a0e473a218d46d29c8919))

## [0.21.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.20.0...kobako-runtime-v0.21.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **transport:** kobako_transport::envelope::Reply is CallReply.
* **runtime:** kobako_runtime::network::{Ruleset, AddressSet, address_set_of} and kobako_runtime::net::{Transport, Connector, new_platform_tls} are no longer public.
* **security:** call kobako_runtime::security::prepare_creds in place of prepare_creds_within.
* **vfs:** call Rdir::iterate_shared and File::is_readable, is_writable, is_append, is_nonblock, is_dsync, and is_sync in place of the bare names.
* **vfs:** call Iattr::for_size, Iattr::for_times, Kiocb::new, and get_anon_bdev in place of Iattr::size, Iattr::times, Kiocb::at, and Kstat::unique_device.
* **vfs:** call Inode::file_type and File::file_type in place of kind.
* **runtime:** match SetupError::GuestBinaryNotFound in place of SetupError::ModuleNotBuilt.
* **network:** open_connection_limit bounds what one invocation holds open at once, not what all of a Sandbox's invocations hold together.
* **network:** an Entry's Policies are built with with_request_policy, with_resolve_policy, and with_connect_policy in place of with_request, with_resolve, and with_connect.
* **transport:** a Guest Binary built against ABI 5 is refused at construction. Rebuild it against kobako-core, whose export_guest! emits the new names. kobako-transport drops ABI_VERSION as a u32, FRAME_LEN_SIZE, MAX_FRAME_LEN, pack_ptr_len, and unpack_ptr_len, and names the ABI through ABI_VERSION ("0.6.0"), GUEST_INTERFACE, HOST_INTERFACE, DOWNCALL, UPCALL, and PREAMBLE. kobako-core drops alloc; answer returns the return area's address.
* **sdk:** `kobako::Options` and `kobako_wasmtime::Config` read and set every cap through `limits`: write `options.limits.timeout = …` where `options.timeout = …` was written, and likewise for `setup_timeout`, `memory_limit`, `stdout_limit`, `stderr_limit`, `open_file_limit`, `open_connection_limit`, and `connection_limit`.
* **transport:** kobako_transport::abi::MAX_DISPATCH_PAYLOAD is renamed to MAX_MESSAGE_LEN; its value is unchanged.
* **runtime:** `memory_limit` now bounds the guest's `memory.grow` and what the host holds for the run together, where a Filesystem written in Ruby had its directory listings counted against a limit of their own. A run that grew close to `memory_limit` and listed a large directory may now raise `Errno::ENOMEM` in the guest or `Kobako::MemoryLimitError`, and `Usage#memory_peak` includes the listings. Raise `memory_limit` by what those listings hold to keep the earlier headroom.
* **runtime:** `kobako_runtime::FilesystemError`, `kobako_runtime::vfs::FilesystemError`, and `kobako_runtime::filesystem::FilesystemError` are now `kobako_runtime::Errno`, also reachable as `kobako::Errno`. Rename the type in a Filesystem or security module; its variants are unchanged.

### Features

* bound a guest's connections per Sandbox, per run, and per process ([7a4f869](https://github.com/elct9620/kobako/commit/7a4f8692cbc788a23c582b90112cd0275739d496))
* **filesystem:** let a Host App mark a Filesystem only the guest changes ([b7e0c81](https://github.com/elct9620/kobako/commit/b7e0c81b7338bd16243a9157de5c8194227b95c8))
* **network:** route and refuse a Mock's dials by protocol, UDP included ([9e8b44d](https://github.com/elct9620/kobako/commit/9e8b44d425db205fe0bb2faccca0782acf1e1b4e))
* **runtime:** answer the guest's network from a table a test writes ([b3aba65](https://github.com/elct9620/kobako/commit/b3aba650760b8cff3113341500fa414b17f4dd76))
* **runtime:** end a guest's HTTPS on the host, trusting the OS's own store ([5809be2](https://github.com/elct9620/kobako/commit/5809be20fb1127f29811e97062e68cfb11972b82))
* **runtime:** hold a socket's hop limit, and a UDP socket's buffer sizes ([8cf7385](https://github.com/elct9620/kobako/commit/8cf7385474c9ef569a4fee7d025cc5887fe8bb8a))
* **runtime:** hold a TCP socket's keepalive probes and buffer sizes ([a435964](https://github.com/elct9620/kobako/commit/a435964d9d61fcfec7435061b230367008a25fc9))
* **runtime:** hold a TCP socket's keepalive setting for its host socket ([4562f51](https://github.com/elct9620/kobako/commit/4562f510685a92ae02050674968679e15171b637))
* **runtime:** judge a guest's HTTP request by its endpoint's rules and the request policies ([69de0da](https://github.com/elct9620/kobako/commit/69de0dac95d0dfd2ce8f76c8dc39fdd1f92235ef))
* **runtime:** make a Filesystem from its kind without wrapping it first ([e7eb8a0](https://github.com/elct9620/kobako/commit/e7eb8a00a37794226edce2aa7f1bdcab2ef6790b))
* **runtime:** stream datagrams with one peer through a UDP socket file ([f72fd2e](https://github.com/elct9620/kobako/commit/f72fd2e80c8a85acdd66a07b394b723124a5c6ed))
* **runtime:** swap an entry's credential into a request bound to its own endpoints ([4b64ccb](https://github.com/elct9620/kobako/commit/4b64ccb61bcae18907bf424d2539052e9588875e))
* **transport:** carry the Guest ABI in the Canonical ABI's core shape ([34b9560](https://github.com/elct9620/kobako/commit/34b956001a05e15fe29febd7098b2ceb054e1bab))
* **wasmtime:** take the network's Protocol Family and Resolver from Config ([56cc53f](https://github.com/elct9620/kobako/commit/56cc53fa56cd987666f6b18b16e5264e314d8ef8))


### Bug Fixes

* answer an oversized datagram EMSGSIZE from the socket itself ([02317bc](https://github.com/elct9620/kobako/commit/02317bcc8e1ef86aa4b4a5e7a3b63b297cb6aeab))
* bound a guest's header list by size and charge it to its memory ([80c9ee2](https://github.com/elct9620/kobako/commit/80c9ee2523e0a3ad5de78e769a45136bcbcb6dc8))
* **filesystem:** answer a Bind's macOS stored name that is not UTF-8 as an illegal sequence ([6b68ede](https://github.com/elct9620/kobako/commit/6b68edee7f48797104fb9c14948ebd9a79548e63))
* **filesystem:** answer a Bind's stored name that is not UTF-8 as an illegal sequence ([ca755a6](https://github.com/elct9620/kobako/commit/ca755a65576698c17ade2da337956fb2ef187382))
* **filesystem:** open on Linux only the file a Bind judged ([8073129](https://github.com/elct9620/kobako/commit/8073129219ee49c6b6d4fe6a1199e316bf4bbfa5))
* **http:** answer a request whose name has no address with DNS-error ([295fe03](https://github.com/elct9620/kobako/commit/295fe036232e9256b2b3ce49f46168a51ce3f7e2))
* **http:** refuse an outgoing body finished with trailers ([c3c8f1b](https://github.com/elct9620/kobako/commit/c3c8f1b3b6277865f119c04065109a8cb4e1ab76))
* **http:** send the trailers an outgoing body finishes with ([7792bcc](https://github.com/elct9620/kobako/commit/7792bccbedff4758b2ec85bae344c45769997518))
* **io:** answer a script's socket addr at the guest's own virtual address ([6e8891a](https://github.com/elct9620/kobako/commit/6e8891a9b242849f1d1d9cea825ab47480b69b0e))
* judge a request's authority, path, and headers as wasmtime does ([903cc7b](https://github.com/elct9620/kobako/commit/903cc7b39217f3038de6bab5981ea37499f25e1c))
* make each guest socket and its file at creation, as socket() does ([fca4311](https://github.com/elct9620/kobako/commit/fca4311060be90df2ec79c1d21bb3a9a5b0b36ca))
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
* **net:** answer what the name server answered and sort as RFC 6724 does ([54fe183](https://github.com/elct9620/kobako/commit/54fe1838aadbbd9099298362944bdede7311be7b))
* **net:** ask a lost question again before taking half an answer ([0d8725e](https://github.com/elct9620/kobako/commit/0d8725efc9f8654f90ea6e9fc58000ac82d3fb5c))
* **net:** bound an HTTP request by the timeouts request-options sets ([b0e35d8](https://github.com/elct9620/kobako/commit/b0e35d80a275ecb33679ff1967e05f476f155ce7))
* **net:** bound each wait a request leaves without a timeout at 600 seconds ([bd0fb84](https://github.com/elct9620/kobako/commit/bd0fb848904a57fff6dbd8eff413915dc2eecc8c))
* **net:** cancel a name lookup nobody waits for ([bf8c668](https://github.com/elct9620/kobako/commit/bf8c6682055f8993060de7c79c2d4af51a0bd111))
* **net:** cancel a Windows name lookup through GetAddrInfoExW ([db42e04](https://github.com/elct9620/kobako/commit/db42e042859bbafc32fd929cc9c8b9ddb4226513))
* **net:** close a guest's TCP socket the way Linux closes one ([c0f95e0](https://github.com/elct9620/kobako/commit/c0f95e0410edd7498bb4a0cea0039cacef1253a4))
* **net:** dial an HTTP request's upstream through a TCP socket of the Invocation's own ([c4cb150](https://github.com/elct9620/kobako/commit/c4cb150f7cfe65db6cfa2cfc584002623b7b12cc))
* **net:** disarm a lookup's timer when the lookup is cancelled ([743a806](https://github.com/elct9620/kobako/commit/743a8065dfc98ce19d65f3a894ef1aecdc537b91))
* **net:** end a lookup whose socket cannot open, as res_send does ([f1c0869](https://github.com/elct9620/kobako/commit/f1c086972882f7fc112f217bba1ba1f075e34b0d))
* **net:** give a repeated real address one virtual address on every resolver ([c0d4666](https://github.com/elct9620/kobako/commit/c0d46667beff26588fba72e6b872ef0ed73c06af))
* **net:** hold a request's parts against memory while it is sent ([d1b642b](https://github.com/elct9620/kobako/commit/d1b642b1171d54b4c0d4cbc1ae6e8ff313b3dc89))
* **net:** hold a request's parts and a response's head against memory ([fbc93c5](https://github.com/elct9620/kobako/commit/fbc93c5d763396cb5b928801380ef3989ec931af))
* **net:** hold an HTTP request's place until its connection closes ([d6b9a14](https://github.com/elct9620/kobako/commit/d6b9a1404954f768caea6708eed045803651feec))
* **net:** hold one reactor timer per waiting task ([051b355](https://github.com/elct9620/kobako/commit/051b3559b19624f7c7d4e2f531574db1f77c8c6f))
* **net:** hold the seam's read buffer against the Invocation's memory ([b589454](https://github.com/elct9620/kobako/commit/b5894545e572e34e17cce06d59bfa08ea1688555))
* **net:** judge a request's method in the case the guest sends it ([d74784a](https://github.com/elct9620/kobako/commit/d74784a464aa60493e3b1718eb9fd5dd47468c8a))
* **net:** judge an unaskable name before asking, and move past a server that fails ([646d022](https://github.com/elct9620/kobako/commit/646d0222596ac1bbb352e87d9a1227e2bb271669))
* **net:** judge and reach a connected peer the way the outbound path promises ([8a2797b](https://github.com/elct9620/kobako/commit/8a2797b867c886cf03cd123b1efc3011d7819bac))
* **net:** keep a released response's head against the Invocation's memory ([c808ec2](https://github.com/elct9620/kobako/commit/c808ec2c9f7d2507e8e1ae381fc3e2e00f8ea747))
* **net:** keep one virtual address per name, and judge a UDP send's peer by it ([8cc7afe](https://github.com/elct9620/kobako/commit/8cc7afe97956a25489bccfa82bf7d1ec7e750818))
* **net:** let a Protocol Family say whether a UDP socket repoints ([d96b0dc](https://github.com/elct9620/kobako/commit/d96b0dcfa32b7f636a360f471d7e0bcb7bc9d453))
* **net:** name a host socket's failure from its errno where std names none ([dddffa4](https://github.com/elct9620/kobako/commit/dddffa4bdc22575e3af4b27809662b04127aafc6))
* **net:** never cancel a Windows lookup through a handle it already ended ([6fc0bd4](https://github.com/elct9620/kobako/commit/6fc0bd4bfca32bc166d26b7ca6feb2d5c21a24c1))
* **net:** poll a TCP socket writable once its room is half what it queued ([a1873ee](https://github.com/elct9620/kobako/commit/a1873eead26a9a69f24bfe2d4d17ed9806d758cc))
* **net:** read a host the guest names as wasmtime-wasi's lookup does ([2defe86](https://github.com/elct9620/kobako/commit/2defe8666e9046179dab4ff8b74057e69c9ab10a))
* **net:** read back the very failure an upstream socket answered ([2c5a158](https://github.com/elct9620/kobako/commit/2c5a1588d73c1d858008c99fd7cda7f41bb9fac3))
* **net:** read DNS replies and resolver files as glibc's stub does ([ca6ed41](https://github.com/elct9620/kobako/commit/ca6ed41d4bc5384f1b0a78eda49045971c5748d4))
* **net:** read EDESTADDRREQ and ENOPROTOOPT from a host socket's errno ([84f310e](https://github.com/elct9620/kobako/commit/84f310ee0e4102d6899d8144bc4b202ebe8b65cc))
* **net:** refuse a request whose target is not in origin form ([4d02252](https://github.com/elct9620/kobako/commit/4d02252ec6a5c4a714f99cc67f4f79bbab95558a))
* **net:** repoint a UDP socket within the family its route sends in ([a1d1696](https://github.com/elct9620/kobako/commit/a1d1696bad555b4af162f997ae0e47a32a495e1c))
* **net:** repoll a socket once, after the round that follows its request ([df2a0e2](https://github.com/elct9620/kobako/commit/df2a0e201442e3ebef4743fcc88e67597e1ead89))
* **net:** resolve names on Linux with a stub resolver that can be cancelled ([cd3e4eb](https://github.com/elct9620/kobako/commit/cd3e4eb0b6041c47ce01c29c844299cf0e90c745))
* **net:** send a request's Host as the endpoint judged it ([30cb26d](https://github.com/elct9620/kobako/commit/30cb26d4c66e00e3fffeff7d4824658c1c10bb61))
* **net:** start a request's name lookup on the thread that sends it ([20c0d8c](https://github.com/elct9620/kobako/commit/20c0d8c1df7752e79df1fc98132be9dd4a6373d1))
* **net:** start a TCP socket's send buffer at Linux's default until it connects ([ea560c8](https://github.com/elct9620/kobako/commit/ea560c8ecdb0af143f94581ed10147bdc3e0359a))
* **net:** take a UDP peer's datagrams in before repointing, and refuse an empty label ([a67fa20](https://github.com/elct9620/kobako/commit/a67fa200521fe16379c0db5afb556268a0f606a7))
* **net:** take a UDP socket's datagrams in bounded turns, counting what each holds ([3362df2](https://github.com/elct9620/kobako/commit/3362df24070231ecaa8aec4f556309a02e5b3949))
* **net:** take a UDP socket's turn again once it spends its bound ([2711e0d](https://github.com/elct9620/kobako/commit/2711e0dd45290758bea28031c1cde5c5797ff593))
* **net:** try the next address when a request's first one is refused at once ([ac04578](https://github.com/elct9620/kobako/commit/ac04578bd77cb666433fda285587451fc66d5692))
* **net:** wait on a socket by its own flag, and reset a released one sent to ([9dbac06](https://github.com/elct9620/kobako/commit/9dbac065500e78c84a2ae000f06064f6f21b17f1))
* **net:** wait on a socket whose non-blocking flag was cleared ([ad36e6c](https://github.com/elct9620/kobako/commit/ad36e6c41011f3cebe4f3b653a2bef8c05dbbf21))
* **network:** answer an endpoint the ruleset refuses as the Host App's argument ([1c6d710](https://github.com/elct9620/kobako/commit/1c6d710855495f874761eef1933f51c93a7a62b0))
* **network:** bind a credential a Basic pair carries encoded ([7b40467](https://github.com/elct9620/kobako/commit/7b40467218d347ca588a55d573a4457231782a5a))
* **network:** close a TCP socket once both ends sent their FIN, as tcp_done does ([db99d3b](https://github.com/elct9620/kobako/commit/db99d3b7128343fb307ef8f95e9fa97f03c8c275))
* **network:** compile a DNS endpoint like any other ([f47524b](https://github.com/elct9620/kobako/commit/f47524b888444314cd8762e45e4ef5ba4db92b64))
* **network:** count each invocation's open connections apart ([dc426f6](https://github.com/elct9620/kobako/commit/dc426f60595b2df4ff508e7534ae37b7afed502c))
* **network:** hand a request policy each header name in lower case ([fd8efae](https://github.com/elct9620/kobako/commit/fd8efaeb74340dcc9ba224020ffd596b21a7f4af))
* **network:** judge a path rule in work bounded by the path ([20f37fc](https://github.com/elct9620/kobako/commit/20f37fcece42d3aea0018c987948a0814448b38e))
* **network:** leave a refused hop limit out of a UDP connect's outcome ([0879854](https://github.com/elct9620/kobako/commit/087985403063cb1be453854f13d20e0822ba8fc8))
* **network:** never let an HTTP exchange go from inside its own task ([84b0ad9](https://github.com/elct9620/kobako/commit/84b0ad9ee5fca6be009e35cf7178503005d1b7f0))
* **network:** read a Mock's names with the URL host parser ([a170e19](https://github.com/elct9620/kobako/commit/a170e197a85a1f7ca1dd6d00d62cb7dfa33b39b7))
* **network:** read a socket's own end at a virtual port, not the host's ([1ef8486](https://github.com/elct9620/kobako/commit/1ef84864b6f8106e25eaa5fd0abf7310d56835c6))
* **network:** refuse a denied path in another case or with a trailing slash ([ff727bc](https://github.com/elct9620/kobako/commit/ff727bc5307f9739a54878d45e2359868877e4e8))
* **network:** refuse a Mock's dial with an errno that reads alike on every host ([3a7b705](https://github.com/elct9620/kobako/commit/3a7b705d82b195b4de1c54bc56fd04464dadba11))
* **network:** refuse a request carrying a credential's placeholder more than once ([03caf31](https://github.com/elct9620/kobako/commit/03caf319a318bbdec14273822dfcd612256a6b84))
* **network:** refuse a request whose credential cannot answer ([5b1f0c2](https://github.com/elct9620/kobako/commit/5b1f0c2abe8e2738aa3263ff3027245e7b654fb7))
* **network:** refuse a request whose method is not a token before any policy ([23a8e75](https://github.com/elct9620/kobako/commit/23a8e75d573b14610bdb048a0a3600017be0d69a))
* **network:** refuse an endpoint whose port was set to zero after it was built ([cac4605](https://github.com/elct9620/kobako/commit/cac46052eeffe272a7e5453e27aa8d97ff7e8409))
* **runtime:** answer a host refusal by the errno it holds, as Linux does ([637e02b](https://github.com/elct9620/kobako/commit/637e02b9a2a037b7d85e8216128c02c702d6c50a))
* **runtime:** answer a TCP socket's error, close, and shutdown as Linux does ([dd4c684](https://github.com/elct9620/kobako/commit/dd4c68478c431833d79073eda8de83fde020ba81))
* **runtime:** answer a UDP port unreachable as refused on Windows too ([32a94c3](https://github.com/elct9620/kobako/commit/32a94c3991265a6e967253d7d624c27282acc9c4))
* **runtime:** charge empty datagrams and virtual addresses ([9a4d9ba](https://github.com/elct9620/kobako/commit/9a4d9ba92cbd3ba5f7570f1693282202db43b6d9))
* **runtime:** charge the guest's growth and host-held memory to one budget ([f19659e](https://github.com/elct9620/kobako/commit/f19659ed93d0f5b0c1472dbc3bdbbb6815efbb4f))
* **runtime:** check a socket's state before its connect is translated or judged ([044f471](https://github.com/elct9620/kobako/commit/044f471f82aa5ac9edae39fae6dfae31be4e3dbf))
* **runtime:** class IPv6 addresses by IANA's special-purpose registry ([205ae65](https://github.com/elct9620/kobako/commit/205ae65e1924d65087e33472ba0074c840109932))
* **runtime:** connect a TCP socket again as Linux does ([7679d71](https://github.com/elct9620/kobako/commit/7679d71bd2bd71268b7da10a210be9522b032347))
* **runtime:** finish an Overlay's cut-short workdir cleanup before its next change ([5f04225](https://github.com/elct9620/kobako/commit/5f04225a4f584bff876d7ad059f61a67b376da86))
* **runtime:** follow Linux's inet socket through a connect that fails ([596febd](https://github.com/elct9620/kobako/commit/596febdbce08a45f5fc49b713977af5acc664702))
* **runtime:** give a socket its virtual port as Linux's inet layer does ([2c80c02](https://github.com/elct9620/kobako/commit/2c80c027801b5a00501fb8141e8ebde53879a855))
* **runtime:** give a Tmpfs whiteout an inode and times of its own ([34d8c31](https://github.com/elct9620/kobako/commit/34d8c312ba9864dd463af78a31589c93f5589cd0))
* **runtime:** give back a TCP socket's unnamed port once a connect fails ([03a5d7f](https://github.com/elct9620/kobako/commit/03a5d7fda454ba42a6a6798c1698b282be1c0f4e))
* **runtime:** give each Invocation's outbound seam its own TLS sessions ([75119d8](https://github.com/elct9620/kobako/commit/75119d88a49f546a2d827a9476c5067d99bc02dd))
* **runtime:** give each real address its own virtual address and dial one destination ([71c1b8d](https://github.com/elct9620/kobako/commit/71c1b8d7c3ee5ee34f57e5f1a48b43619176d129))
* **runtime:** hold a socket's buffers against the Invocation's memory ([5d629a7](https://github.com/elct9620/kobako/commit/5d629a71f1940222dac36a57502030025575ef70))
* **runtime:** hold a TCP socket's virtual port before it dials ([dff5cfe](https://github.com/elct9620/kobako/commit/dff5cfe788339146fda4ef3cb9b88c2cb6bd0302))
* **runtime:** judge a connect in Linux's order inside the runtime ([f5ede3a](https://github.com/elct9620/kobako/commit/f5ede3af5e8329c21f7630066c1ec539863ef433))
* **runtime:** judge IDN endpoints, Basic credentials, and request order as promised ([a1d4a35](https://github.com/elct9620/kobako/commit/a1d4a353f439cfa2fc5a9b11119f0bda622122ef))
* **runtime:** judge the guest's HTTP headers, binds, and peerless streams in the runtime ([bc3e024](https://github.com/elct9620/kobako/commit/bc3e024483e43d8b121cb67e661e06e99997f604))
* **runtime:** judge the request target the server reads ([9bc185e](https://github.com/elct9620/kobako/commit/9bc185e6f00375498f4d9119a34357e32d52279b))
* **runtime:** keep a deadline in a forked child with a ticker of its own ([030a3fa](https://github.com/elct9620/kobako/commit/030a3fa9360b93c0fcee4ba77c2f110ddf8d4b13))
* **runtime:** keep a failed growth in the memory peak ([2e2b986](https://github.com/elct9620/kobako/commit/2e2b986dfa47aff61f0c20ad9b63178bfccbd441))
* **runtime:** keep a name a Mock holds twice held until both holds drop ([26b362c](https://github.com/elct9620/kobako/commit/26b362cc9e61509f025ac6c5700bf3e95ed2b137))
* **runtime:** keep a refused connect's error when its options cannot be set ([258b51e](https://github.com/elct9620/kobako/commit/258b51e1d8398619da5cd6a1dcbd8e0ba42cf7d6))
* **runtime:** keep a socket's names for a host down to sockets ([6895bf9](https://github.com/elct9620/kobako/commit/6895bf97e7e1e2fa95d00e6602b39c16f3cb2f60))
* **runtime:** keep a TCP socket's options when its host socket refuses one ([53284a4](https://github.com/elct9620/kobako/commit/53284a4ad02da8dd23dd9402b070462f58b765aa))
* **runtime:** keep a UDP socket's port as it connects again ([070cf8a](https://github.com/elct9620/kobako/commit/070cf8a50c6b8cc93816b5a34711c3910d13333e))
* **runtime:** keep an interrupt to the run of the call it reached ([fa61002](https://github.com/elct9620/kobako/commit/fa610027b2d19fd746a4197340a1aa768964bc42))
* **runtime:** keep Nagle's algorithm on a guest's own TCP socket ([7db0695](https://github.com/elct9620/kobako/commit/7db06959f615300783b606a3cb7416c8b909980c))
* **runtime:** leave a parent watching a socket its forked child lets go ([25161bf](https://github.com/elct9620/kobako/commit/25161bfb079a3cee169bafbe11a5fafe7471adf5))
* **runtime:** let an HTTP exchange go once nothing holds it ([2d78df9](https://github.com/elct9620/kobako/commit/2d78df98d11cdd8671629b1da2a5ac4b0b1862e7))
* **runtime:** name a host failure the same way through a Bind as through a socket ([8d30507](https://github.com/elct9620/kobako/commit/8d30507987771fb94892c2388e19dcfb52f30d04))
* **runtime:** name a host failure through one table for files and sockets ([1490a1f](https://github.com/elct9620/kobako/commit/1490a1f7c5fdfa5a383a12bfb0e0b8a4fef3fcdd))
* **runtime:** name a host out of quota, links, or a busy program as Linux does ([6f5f816](https://github.com/elct9620/kobako/commit/6f5f816a6192dec2ea21c219a3a2f2497a6b2aac))
* **runtime:** name a local address another socket holds as EADDRINUSE ([6b39011](https://github.com/elct9620/kobako/commit/6b3901117e18568bd1c47d3f1a913df67f09ea35))
* **runtime:** read a UDP socket's own queue alone, leaving the rest to the reactor's next turn ([b1a9208](https://github.com/elct9620/kobako/commit/b1a92088e56c2f9f934aa4e7f6963f497d30c456))
* **runtime:** refuse a cap of zero in one place both frontends ask ([aef531e](https://github.com/elct9620/kobako/commit/aef531eda4f2b32bc4748b0d09b98058331af3b6))
* **runtime:** refuse a connect to an unmapped virtual address ([6a65311](https://github.com/elct9620/kobako/commit/6a653119a14d428df421157accf76ecb2ec04efb))
* **runtime:** refuse a connect when the host's addresses are unread ([47b1cd0](https://github.com/elct9620/kobako/commit/47b1cd0d168a6baa8c94bc5da85513bd3dc7e878))
* **runtime:** refuse a path servers normalize differently ([ba45e4f](https://github.com/elct9620/kobako/commit/ba45e4f5a48bf8f28e4e812465ad122bcbd8f72d))
* **runtime:** refuse a return area before the guest gives room for the answer ([8fe210c](https://github.com/elct9620/kobako/commit/8fe210ce77e4168a51842b57b05a076a65320a9f))
* **runtime:** refuse a second connect on a connecting or connected socket ([2949d40](https://github.com/elct9620/kobako/commit/2949d402303e11af2b4346a866fee754e1e00dbd))
* **runtime:** refuse an https request with no trust roots before dialing ([ba0995c](https://github.com/elct9620/kobako/commit/ba0995cd6dc3f5f9f6b0e74e8b0801348f35ebb5))
* **runtime:** report socket failures as Linux does and keep the reactor and resolver honest ([b7e9a0d](https://github.com/elct9620/kobako/commit/b7e9a0dfc55f32bbe2a844ff89c0bc4162429438))
* **runtime:** resolve a request's authority as a lookup holding its place ([fd62ff6](https://github.com/elct9620/kobako/commit/fd62ff6ba9a53ab66eb8a68037ae85bb95f01387))
* **runtime:** send a UDP datagram at once and answer its failures as Linux does ([6abbab0](https://github.com/elct9620/kobako/commit/6abbab0e0da88f4b05797396aa7c96b8e061b3ed))
* **runtime:** stop an Overlay copy up between chunks once its run must end ([855dfcc](https://github.com/elct9620/kobako/commit/855dfcc0a91d02730527b3219bc209c0231738a4))
* **runtime:** take a datagram past the receive buffer into an empty queue ([8f2f670](https://github.com/elct9620/kobako/commit/8f2f670619c7997e0c75a7869e1d5592b4c0e50a))
* **runtime:** take the reactor before a TCP socket dials ([e056522](https://github.com/elct9620/kobako/commit/e0565227c357d05bca12610cd26d4aaac85b604a))
* **runtime:** tell a Bind's entries apart by identity on Windows too ([7f42b5c](https://github.com/elct9620/kobako/commit/7f42b5c264ab095866beed471a433ed28e5830ea))
* **security:** fail the run when a nested mount's last name is missing ([757b654](https://github.com/elct9620/kobako/commit/757b654aa56336f72496f6b4f23de3635429849c))
* **security:** hold every name a nested mount's path leads through ([ae77f10](https://github.com/elct9620/kobako/commit/ae77f10589678601a1cd18807eff9d077938c86c))
* **security:** hold every name the walk placing a mount stepped onto ([ef9970e](https://github.com/elct9620/kobako/commit/ef9970ec6fa3b0b291a1fbd8873c4267b3465218))
* **security:** make no Cred for a Mount that stands nowhere ([c2c6190](https://github.com/elct9620/kobako/commit/c2c619095eb452d19be1aab65941b7cb86b339dd))
* **security:** refuse to move a directory above a nested mount ([e81193e](https://github.com/elct9620/kobako/commit/e81193e5259a296f71842053258cd78bf62487bf))
* **vfs:** ask a mount moved onto its name again as later mounts land ([515e944](https://github.com/elct9620/kobako/commit/515e944addca4b173cdd60b00949764e9f44e91e))
* **vfs:** ask a walk again when a move lands before a `..` out of a mount ([06b5bd8](https://github.com/elct9620/kobako/commit/06b5bd8e839dccde5dc25f4bd67df5f7058898ab))
* **vfs:** fail the run when a nested mount stands nowhere ([b6e44fa](https://github.com/elct9620/kobako/commit/b6e44fa43723831b2c7d37c64bbfea95f2086b83))
* **vfs:** find a directory's inode in use by its identity ([d817440](https://github.com/elct9620/kobako/commit/d817440b61ca50a192f0f8f1b3d1fd03fe80595d))
* **vfs:** find a mount point busy only once a removal or move may go ahead ([468e539](https://github.com/elct9620/kobako/commit/468e539513238a3235140f23b2b9a4f7703e1118))
* **vfs:** find a rename's source busy only when nothing stands at its name ([8a6416a](https://github.com/elct9620/kobako/commit/8a6416a69a48f7e6779be1ab53eff07d9d00ac0e))
* **vfs:** keep a dentry a move carried while its revalidation was asked ([cb20bb6](https://github.com/elct9620/kobako/commit/cb20bb6658d59e000d07fe6e9e299a0a0c5d3f35))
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
* **wasmtime:** give back the charge of a growth wasmtime then fails ([070c463](https://github.com/elct9620/kobako/commit/070c463e11428eb27465d6d9a9e7ba38b738249f))
* **wasmtime:** judge a TCP socket's pollable by the connect under way as it is polled ([b89bccd](https://github.com/elct9620/kobako/commit/b89bccdba789d69dc7b69ad07a7176b0d310b963))
* **wasmtime:** refuse a short socket write whole, before any byte leaves ([5be1ec0](https://github.com/elct9620/kobako/commit/5be1ec027474376ecfcadce6d280891efe1a0afa))


### Performance Improvements

* **vfs:** keep a walk's trail only where a mount is placed ([ab34a1a](https://github.com/elct9620/kobako/commit/ab34a1a373fceb54167545aeb0a9aea7ebd98af2))


### Code Refactoring

* **network:** name each Policies setter after the policy it sets ([299bfe1](https://github.com/elct9620/kobako/commit/299bfe114dae25fe82de8d10a27db6b7de14f018))
* **runtime:** keep the ruleset and the L7 transport inside the runtime ([18db50b](https://github.com/elct9620/kobako/commit/18db50b68c11fa0d8e7764fc40523453b1032852))
* **runtime:** name the errno type Errno at the crate root ([f608e31](https://github.com/elct9620/kobako/commit/f608e31e81d1be9ddc6bb2fc8f6a26e5acafced4))
* **runtime:** name the missing Guest Binary's setup failure after what is missing ([732b8be](https://github.com/elct9620/kobako/commit/732b8bece8e796bd36d5e350b623c5ab8db28349))
* **sdk:** hold a Sandbox's caps as the runtime's Limits ([9730d6a](https://github.com/elct9620/kobako/commit/9730d6a73fec595c2b75ac8981aeb655937045df))
* **security:** prepare an invocation's Cred as Linux's prepare_creds does ([e4f8f86](https://github.com/elct9620/kobako/commit/e4f8f86f3b25fd468f54dcc332e5767ac4ac9c32))
* **transport:** name a Call's reply CallReply beside YieldReply and CompileReply ([f34063e](https://github.com/elct9620/kobako/commit/f34063ee94edb723800b4a0670cf912aa1a445e0))
* **transport:** name the message cap by what it bounds ([133e1c1](https://github.com/elct9620/kobako/commit/133e1c151506a1f41d5f2d17ac2678648c6ed262))
* **vfs:** build a change, a call, and a device number by the names Rust and Linux use ([f5710f8](https://github.com/elct9620/kobako/commit/f5710f82f0452d8aeb7dd8ee7cc2b822ae7c14fe))
* **vfs:** read an inode's or a file's type as file_type ([48150f7](https://github.com/elct9620/kobako/commit/48150f75263e9c195a8751ba8a9654c029162aa6))
* **vfs:** spell a rename, a listing, and an open file's flags as Linux and Rust do ([5bc0175](https://github.com/elct9620/kobako/commit/5bc01757679c2b68c77e22dd86e3dac9f001f4b5))

## [0.20.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.19.0...kobako-runtime-v0.20.0) (2026-11-07)


### ⚠ BREAKING CHANGES

* **runtime:** Mount::filesystem is removed; read mount.mnt().sb() in its place.
* **runtime:** Policy::allows is asked Access::ReadWrite before an open that may create finds what stands, so an open of an existing file asking to create is asked ReadWrite and then the access it opens for, where it was asked that access alone.
* **runtime:** Kstat's len, accessed, modified, and changed fields are now size, atime, mtime, and ctime, and Profile::guest_metadata is now Profile::guest_kstat.
* **runtime:** spell each file type as Linux's FT_* names it
* **runtime:** name what a path reports Kstat, as Linux's struct kstat
* **runtime:** build an open's flags once and hand them to do_file_open
* **runtime:** answer EAGAIN to a `..` a move landed before
* **runtime:** judge a path through a link where the link leads
* **runtime:** kobako_runtime::Denial is gone. A Denial::ReadOnly is now FilesystemError::ReadOnlyFilesystem and a Denial::Refused is FilesystemError::PermissionDenied.
* **runtime:** name a Filesystem's make-and-open atomic_open
* **runtime:** Overlay::with_blocking is gone, and kobako_runtime::filesystem::Blocking moved to kobako_runtime::sched::Blocking. Call kobako_runtime::sched::register_blocking once at startup instead.
* **runtime:** Mount::allows_writes is gone. Ask mount.mnt().is_readonly() for what the VFS checks.
* **runtime:** kobako_runtime::filesystem::Access moved to kobako_runtime::mount::Access. kobako::Access and kobako_runtime::Access are unchanged.
* **runtime:** a mount's block or Policy no longer allows writing beneath a read-only Mount, and access defaults to read. Pass access: :read_write in Ruby, or Access::ReadWrite in Rust, where the block should decide about changes. A change beneath a read-only Mount answers EROFS without asking it.
* **runtime:** File::metadata and File::set_len are gone from what an open file answers. Implement InodeOperations::getattr and setattr, answering from what the file holds where the entry must still answer once its name is gone.
* **runtime:** File::read_at is FileOperations::read_iter, and File::write_at and File::append are FileOperations::write_iter, which take a Kiocb for the offset. A write finding Kiocb::append set lands at the end and answers Unsupported if it cannot take that as one step; each moves Kiocb::pos past what it took.
* **runtime:** File::close is FileOperations::flush and takes &mut self. Move what a close reports there, and what a file lets go of to Drop.
* **runtime:** File::sync is FileOperations::fsync, and a file that does not implement it now answers EINVAL instead of success. Implement fsync returning Ok where a file has nothing to flush.
* **runtime:** the File trait is FileOperations. Rename it where a Filesystem implements it.
* **runtime:** the Filesystem trait is InodeOperations, whatever earlier notes call it. Each entry answers through its own: a lookup returns a Lookup, whose Inode holds them, and an operation an entry lacks answers None.
* Inode::stored_name is replaced by Inode::lookup, which the runtime asks before keeping a name's dentry. A rename that changes only a name's case on a host folding case leaves it as it was, as a rename of an entry onto itself does.
* Inode::rename takes the source, the target directory, and the target, without a Rename; Rename and Rename::check are removed. A Filesystem written in Ruby answers rename(from, to) instead of rename(from, to, directory:).
* **runtime:** a read through an Overlay from inside one of its own reads now answers instead of raising EDEADLK; only a change does.
* **runtime:** an Overlay's upper Tmpfs keeps its changes beneath upper/ and work/, whiteouts are devices rather than .wh. files, and names starting with .wh. are ordinary names.
* **runtime:** Overlay::new and Overlay.new refuse an Overlay over an Overlay over an Overlay, and more than 500 lower Layers.
* Overlay::new() and Overlay::layer are replaced by Overlay::new(lower, upper), which refuses an upper that is no Tmpfs. In Ruby, Overlay.new.layer(fs, access:) is replaced by Overlay.new(lower: [...], upper: tmpfs).
* **runtime:** the nofollow field of OpenOptions is removed, and Inode::open refuses a link standing at the name as FilesystemLoop. A Filesystem of your own drops the field and refuses a link there; a caller that relied on an open following one walks to the target first, as the runtime does.
* a Filesystem is the instance a Mount places, made with Filesystem::new from its root Inode. Mount::new, the Rust Sandbox's and Context's mount and mount_with_policy, and Overlay::layer take one, and Mount::filesystem returns it.
* Kobako::Filesystem::Memory is Kobako::Filesystem::Tmpfs with size: and nr_inodes: in place of limit: and inodes:, and Kobako::Filesystem::Directory is Kobako::Filesystem::Bind. In Rust, Memory is Tmpfs with with_size, with_nr_inodes, and DEFAULT_SIZE; Directory is Bind; and the Filesystem trait is Inode.
* Overlay::layer takes the instance a Filesystem is mounted by instead of the Filesystem itself.
* the Filesystem trait's open, open_dir, symlink_metadata, stored_name, read_link, create_dir, remove_dir, remove_file, and rename take a &Dentry instead of a name; open_dir_nofollow is now open_dir, and metadata() has no default. The kobako crate re-exports Dentry.
* the Filesystem trait's metadata(path) is removed; metadata() reports the directory itself and defaults to what symlink_metadata answers for the empty path.
* the Filesystem trait's open_dir is removed; open_dir_nofollow opens a directory by name and refuses a link.
* Mount::new, and the Rust Sandbox's and Context's mount and mount_with_policy, take a shared instance made from the Filesystem instead of the Filesystem itself.
* Mount's check, guest_path, moves_directories, and follows_links are no longer public; an engine calls the vfs operations, which ask the Mount itself.
* the Filesystem trait's canonicalize_beneath and for_policy are removed and read_link is added; a Filesystem holding no links answers read_link with InvalidInput. The Mount's for_invocation is removed, and a Directory no longer has a mode following no link.
* the Filesystem trait's hold_directory and the Hold type are removed; a directory a Filesystem opens holds what it needs open itself. Beneath a Policy, a directory opened on a Filesystem that reports no inode number now answers ENOENT.
* **runtime:** a Filesystem implementation answers open_dir, open_dir_nofollow, entries and stored_name in place of read_dir and stored_path, and its rename takes the target directory before the target path.
* Kobako::Filesystem::Temporary and the Rust Temporary are removed; mount a Memory, and mount a new one through the Context where each run should start empty. A Filesystem implementation drops its for_invocation method.

### Features

* answer every path call from the runtime's VFS ([39d0292](https://github.com/elct9620/kobako/commit/39d0292c3b5d3ec8ea563fe4720c8449e92ae86a))
* ask a Filesystem about a directory itself, never through a link ([5881b87](https://github.com/elct9620/kobako/commit/5881b87d8e06cdabd12fe958c65f5bc67b24375d))
* check what a rename moves in the VFS, as Linux does ([dd5e267](https://github.com/elct9620/kobako/commit/dd5e267b7d3f09591864575ce8b16aaf2f703a07))
* hand a Filesystem the dentry the VFS made for each name ([5a2f85a](https://github.com/elct9620/kobako/commit/5a2f85a030918f329b98874af843385ea5ba12a8))
* hand every invocation the Filesystem its Mount holds ([17bb576](https://github.com/elct9620/kobako/commit/17bb576803f8366a073993efa17df788949f8a69))
* key each dentry by the name its directory stores, as Linux's d_add_ci ([fc0267b](https://github.com/elct9620/kobako/commit/fc0267b9df310482842e0695d0350b7dc7f3a65f))
* layer an Overlay over the instance its Filesystem is mounted by ([c321548](https://github.com/elct9620/kobako/commit/c321548d294698d4b8f16336c0b035f0ee909511))
* let no Filesystem follow a link to open a directory ([79a6a0b](https://github.com/elct9620/kobako/commit/79a6a0bbec78e273f218e863e2c22a3bb960b4de))
* mount a Filesystem instance whose Mounts share what moves ([bead3f8](https://github.com/elct9620/kobako/commit/bead3f84ebd9f4a8b240afc52aa7e0967a3a400a))
* name the Filesystems kobako ships after the Linux ones they mirror ([4fb367b](https://github.com/elct9620/kobako/commit/4fb367beefedf89ee424ff32b33837c000760f4b))
* name the instance a Mount places a Filesystem ([50ca78e](https://github.com/elct9620/kobako/commit/50ca78e405e3cd567095b49c77d3b26b2d104c57))
* report a file's link count and times to the guest ([5e95113](https://github.com/elct9620/kobako/commit/5e95113a056bd676bd5736f6ffa79f210a036647))
* **runtime:** answer every Filesystem call from a directory handle ([5a4376c](https://github.com/elct9620/kobako/commit/5a4376c6a8d3ede3272f8d6393ab27589f733eeb))
* **runtime:** ask a Filesystem whether a held dentry still names its entry ([13f56a4](https://github.com/elct9620/kobako/commit/13f56a40bd9622ba15ee6b34dc93393c92b3e270))
* **runtime:** ask a Filesystem's permission where Linux's VFS does ([2786574](https://github.com/elct9620/kobako/commit/2786574efe2401f98fa8650848ee09c4be0335aa))
* **runtime:** bound how many Layers an Overlay stacks, as Linux does ([1c88f06](https://github.com/elct9620/kobako/commit/1c88f063d7664c9a020083df863b33b66df737c8))
* **runtime:** find where a walk starts once its name is taken ([2a61459](https://github.com/elct9620/kobako/commit/2a6145916dd2dfda0a8ee09baebd3a6dfa0069e8))
* **runtime:** follow an Overlay directory through its moves ([858d5d7](https://github.com/elct9620/kobako/commit/858d5d75dbb2246475a0f3938b527a0555cc3ab9))
* **runtime:** judge a path through a link where the link leads ([7407a71](https://github.com/elct9620/kobako/commit/7407a71cfbcb9c4f5faa3ef954c592d0687174cc))
* **runtime:** keep the times a caller sets on a Tmpfs, a Bind, and an Overlay ([d53d547](https://github.com/elct9620/kobako/commit/d53d5479c48e4d423addf02b7d373784409d1604))
* **runtime:** let a caller ask an open file what kind it is ([9ab1182](https://github.com/elct9620/kobako/commit/9ab1182608eab829c778efa531ce0f316583b4fd))
* **runtime:** let a file answer its own seek ([fee742a](https://github.com/elct9620/kobako/commit/fee742addc2cbcd04e4cca387b399b419a2eab5d))
* **runtime:** let a Filesystem hand one inode for many names ([fc34fc6](https://github.com/elct9620/kobako/commit/fc34fc6ff7dfb33daa492cb5df390b9615ca4d04))
* **runtime:** let a Filesystem make a file through create ([58ab067](https://github.com/elct9620/kobako/commit/58ab06766daa6d173e730941efcd11acc21ed9d5))
* **runtime:** let an ABI check a path's name and an open's flags first ([482e9aa](https://github.com/elct9620/kobako/commit/482e9aaa2181e78cce091d7a546f6f5484270eb9))
* **runtime:** lock an Overlay as Linux locks overlayfs, so its calls run at once ([b547dcd](https://github.com/elct9620/kobako/commit/b547dcd1abb3c33b74b0359692443e812fcb06ec))
* **runtime:** lock each directory a call changes, as Linux does ([126694b](https://github.com/elct9620/kobako/commit/126694b826c430a4b62079ddc4872873e743ef12))
* **runtime:** mark a file a stream from what its Filesystem opened ([7704fa8](https://github.com/elct9620/kobako/commit/7704fa8df9bccb29a32b36304a537904af5226d9))
* **runtime:** mark and copy up an Overlay's changes as overlayfs does ([4ea3f5f](https://github.com/elct9620/kobako/commit/4ea3f5f319d79314e1e4a80df32e6ff094bad377))
* stack an Overlay as overlayfs does, under an upper Tmpfs ([2b59780](https://github.com/elct9620/kobako/commit/2b597806809d7a810d29265e9e377d7d648d77f9))
* walk a guest path one name at a time and follow links there ([2e57fdc](https://github.com/elct9620/kobako/commit/2e57fdc11c5cbeb00697e9b287f59c15f0c91e2d))
* **wasmtime:** judge every invocation by the security modules a Driver is built with ([ba42b85](https://github.com/elct9620/kobako/commit/ba42b85f43ba8eb4bacba807a4c5af1788a614ae))


### Bug Fixes

* keep an opened directory's identity through the directory itself ([28ee9e0](https://github.com/elct9620/kobako/commit/28ee9e003a30fb9159ff3f6c47dce2da25586eb2))
* **ruby:** list what a Ruby Filesystem still holds and show its links as links ([b1097e7](https://github.com/elct9620/kobako/commit/b1097e7ebec3905224135775f96c0cf8c134daa8))
* **runtime:** align an Overlay's answers with overlayfs's order ([ccfb7d4](https://github.com/elct9620/kobako/commit/ccfb7d46c2d4889cc837746f3a82345f27dde8b1))
* **runtime:** answer a Bind dentry stale once its host moved what it named ([cb94c51](https://github.com/elct9620/kobako/commit/cb94c514f8568d619fc3e8d97efb798a6649568c))
* **runtime:** answer a dot path or a slash create through a link as Linux ([8aafe42](https://github.com/elct9620/kobako/commit/8aafe42cd517cdc9730ac41b092000570c065511))
* **runtime:** answer a link call by what stands, as filename_linkat does ([5a0ac25](https://github.com/elct9620/kobako/commit/5a0ac257a260f8638caf794df50d95ad11fb139d))
* **runtime:** answer a move's flags and a link's source where Linux does ([be7af48](https://github.com/elct9620/kobako/commit/be7af48aa4dce202f9a2d1342a3cd0e314240cd4))
* **runtime:** answer about a name through DentryOperations ([ae6ca8a](https://github.com/elct9620/kobako/commit/ae6ca8abaebdbfd289378ba9299a6446bb611e02))
* **runtime:** answer an Overlay file from where its data stands now ([024f274](https://github.com/elct9620/kobako/commit/024f274904b9fb0a9c09a05a4b5d40e1558b65a3))
* **runtime:** answer an Overlay's merged directory and long names as overlayfs does ([57b04dd](https://github.com/elct9620/kobako/commit/57b04dd210fa56fb9478e6568ca992d55c4d1a8a))
* **runtime:** answer each path call in Linux's order ([85d0407](https://github.com/elct9620/kobako/commit/85d040761699ca72d3a1e2ec5737d9f9ccfcbd47))
* **runtime:** answer EAGAIN to a `..` a move landed before ([1aa66dd](https://github.com/elct9620/kobako/commit/1aa66dda78bd63aff91a78bfe8d6bff6306a9c19))
* **runtime:** answer ENODEV to an allocation on a device ([0ba099b](https://github.com/elct9620/kobako/commit/0ba099b474890179e3c4c4e8a13837b9be5b5ead))
* **runtime:** answer ENOENT for a missing last name before the walk's bounds ([db47ae3](https://github.com/elct9620/kobako/commit/db47ae349bda70b365fade60af55edd237ba16b3))
* **runtime:** answer what a Filesystem says when a directory will not open ([5ef653c](https://github.com/elct9620/kobako/commit/5ef653c35f222fbd0e78c906551b2880b4d62f7d))
* **runtime:** ask a directory moving to another parent whether it may change ([138dcb0](https://github.com/elct9620/kobako/commit/138dcb0836074771ce83d58248fe7b0f7ebf5b99))
* **runtime:** ask a Filesystem once for a name walks reach at once ([565c6db](https://github.com/elct9620/kobako/commit/565c6dbed81681e142531cfb19a1c8a47f82aee6))
* **runtime:** ask a walk's start whether it still stands under its directory's lock ([4b14e4e](https://github.com/elct9620/kobako/commit/4b14e4e91aaf1a91d2815789ed41c2da9c50e97d))
* **runtime:** ask an entry about itself however a guest reached it, as fstat and ftruncate do ([1166426](https://github.com/elct9620/kobako/commit/1166426d3f4bc27d9c2d0d3a8f2b7f1a6a23f59e))
* **runtime:** ask atomic_open for a directory where a name ends in a slash ([667c4a8](https://github.com/elct9620/kobako/commit/667c4a8b302a53af3876377cabf5ed8454673be7))
* **runtime:** ask atomic_open for an open's last name no walk looked up ([9860ae9](https://github.com/elct9620/kobako/commit/9860ae9391874cf27bf63345b4672458f696a8a8))
* **runtime:** ask each Layer's permission before an Overlay reaches into it ([e7bc739](https://github.com/elct9620/kobako/commit/e7bc7396ae8b0b584c44e592213755788053af61))
* **runtime:** ask only the dentries an Overlay's entry keeps, and name each helper for what it does ([bb5613c](https://github.com/elct9620/kobako/commit/bb5613c33d1d4e20640fba3c4a1a605fd82cade1))
* **runtime:** ask sb_permission before a Filesystem's permission ([a2b3fd8](https://github.com/elct9620/kobako/commit/a2b3fd8a86a7af39be37751936ec36f061fcb7d6))
* **runtime:** ask the readlink hook only of a link ([d584cbb](https://github.com/elct9620/kobako/commit/d584cbb66d34672f49cb44a0226071277a029275))
* **runtime:** ask to make a file before an open finds what stands ([0b3ecf5](https://github.com/elct9620/kobako/commit/0b3ecf54c6975576dee13decb1904ccb371f30be))
* **runtime:** begin a walk once a move under way lands ([92efa17](https://github.com/elct9620/kobako/commit/92efa17539b39985fca03a0b74235670d597eb73))
* **runtime:** bind an Overlay entry's Layers as its lookup finds them ([b76c5a2](https://github.com/elct9620/kobako/commit/b76c5a226059299f97bf607b7d4e0796e4b232ec))
* **runtime:** bound the host directories a Bind keeps open ([531cf3a](https://github.com/elct9620/kobako/commit/531cf3a6f84bc706d00a9eb91bdafb4f76962f6e))
* **runtime:** build a security hook's name from the dentry it is about ([f9c901a](https://github.com/elct9620/kobako/commit/f9c901abf9168d49de8aa405265a65519c047631))
* **runtime:** build an open's flags once and hand them to do_file_open ([6672734](https://github.com/elct9620/kobako/commit/6672734fc42af8c2040402c8ed2b14d562c31328))
* **runtime:** carry a call's link count into the walk made again for ESTALE ([229846d](https://github.com/elct9620/kobako/commit/229846df50f509dca5a03d41601b8e92a620994a))
* **runtime:** charge a listing's snapshot when it is read, before any entry ([a5eb698](https://github.com/elct9620/kobako/commit/a5eb69823265729683949b569271507e6a5329a1))
* **runtime:** climb an Overlay's directories in a loop ([70706f3](https://github.com/elct9620/kobako/commit/70706f34d121e335d64cc05fe255cd67f67af614))
* **runtime:** copy a file up before setting its times through an Overlay ([1a20b59](https://github.com/elct9620/kobako/commit/1a20b59c0db975ebe2bc36f7d5a051b64f325940))
* **runtime:** copy up from what an Overlay file's inode keeps ([ce9abb5](https://github.com/elct9620/kobako/commit/ce9abb52e1a6402305dad5214a3a321bdc615bd9))
* **runtime:** count a held listing by what it holds on the heap ([8425dab](https://github.com/elct9620/kobako/commit/8425dabd1cdf19450d3fff0510850972e3868633))
* **runtime:** count no name for a Tmpfs directory that was removed ([bccbd99](https://github.com/elct9620/kobako/commit/bccbd992f2de8e23496a2cf81a33e4653d18ce31))
* **runtime:** count no names for a Tmpfs file nothing holds any more ([20c96be](https://github.com/elct9620/kobako/commit/20c96bec2534d005b84e931025ded3cf6be69c08))
* **runtime:** decide what stands beneath a directory before taking the LRU ([7d6da0d](https://github.com/elct9620/kobako/commit/7d6da0df3cffbd29138a65e0e3adc7031c8386e1))
* **runtime:** derive an open's directory and append asks in build_open_flags ([a23e33e](https://github.com/elct9620/kobako/commit/a23e33e82114fb317314149950809be0d99b510f))
* **runtime:** empty a file an open truncates through setattr ([0ee006f](https://github.com/elct9620/kobako/commit/0ee006f4683ed3059a9f3251d450bf3de0eb365d))
* **runtime:** end a wait for a lock once its run is to stop ([4cfba33](https://github.com/elct9620/kobako/commit/4cfba3308008cdf23ecb368620e78619f9691fa7))
* **runtime:** find a move's names once both directories are held ([4803a12](https://github.com/elct9620/kobako/commit/4803a12216770e6e348ed33dc6711334aeb6ca9b))
* **runtime:** find and create an O_CREAT open's file under one directory lock ([a3684d4](https://github.com/elct9620/kobako/commit/a3684d4ca79e7b8ae518118adf9ec965ba46ba9a))
* **runtime:** free a Tmpfs directory's inode when its last reference goes ([3a0d970](https://github.com/elct9620/kobako/commit/3a0d970fb238ea9a56d36c176ac78fda586b411e))
* **runtime:** hand a listed entry where it stands, as dir_emit does ([804f8b2](https://github.com/elct9620/kobako/commit/804f8b2ce93a8d5b935d400d295ba5f2ce7c5a32))
* **runtime:** hand a stream's read and write no position and keep none ([a878d51](https://github.com/elct9620/kobako/commit/a878d51539a062e48faf7811b884d1320cc772d1))
* **runtime:** hand atomic_open no truncation an open cannot carry out ([70c8ad7](https://github.com/elct9620/kobako/commit/70c8ad741b04905259cf11327cab3a6043293d53))
* **runtime:** have an open asking O_SYNC carry O_DSYNC as Linux does ([035be21](https://github.com/elct9620/kobako/commit/035be21b633b469825faa69ce764347a68ca0358))
* **runtime:** hide a name as an Overlay's upper holds it when the removal lands ([14a84c6](https://github.com/elct9620/kobako/commit/14a84c62fde74c7347cf16bc2002104022e64ad0))
* **runtime:** hold a Bind's directory descriptor to what its dentry recorded ([f9e7fc9](https://github.com/elct9620/kobako/commit/f9e7fc99ab37a7f41eb67661bbf7c8c1466ff090))
* **runtime:** hold a directory the guest opens from the moment it opens ([1dcca08](https://github.com/elct9620/kobako/commit/1dcca089ffc5ce8459940565999ca09b20bee44a))
* **runtime:** hold an Overlay directory's Layers instead of reaching them again ([85d5539](https://github.com/elct9620/kobako/commit/85d5539ee0ad6c98e0b20e376f540fcaf704ac16))
* **runtime:** hold what a guest's listings keep within its memory limit ([e4d74a5](https://github.com/elct9620/kobako/commit/e4d74a5ad2d5554e1b509ee606c1911811f66be8))
* **runtime:** judge a time set through a descriptor where it stands ([e1e5147](https://github.com/elct9620/kobako/commit/e1e51475c63ea20593b28b86fdc59fce7e51e019))
* **runtime:** judge a truncate by what the security module kept at the open ([754fb8d](https://github.com/elct9620/kobako/commit/754fb8d8a467ae1e7802deee48735693cf9eaa0d))
* **runtime:** judge an allocation or advice by what the file is ([76f9b87](https://github.com/elct9620/kobako/commit/76f9b87c6bf66294009fb2cef9ebb7a9dc50f9b7))
* **runtime:** keep a Bind directory's host descriptor on its dentry, walked as 9p walks ([8ce61ef](https://github.com/elct9620/kobako/commit/8ce61ef074d194db0e250e88c98a5afceab27152))
* **runtime:** keep a Bind's walk and allocation answers true under a race ([cce1a2a](https://github.com/elct9620/kobako/commit/cce1a2a0e64bf44648e01caf14e901f1cb04fad3))
* **runtime:** keep a Cred without kobako's rules inside the runtime ([775bb5c](https://github.com/elct9620/kobako/commit/775bb5c09c1fb8ce4412208df8113e26260e89c9))
* **runtime:** keep a lower Layer's hard links two entries of an Overlay ([0444467](https://github.com/elct9620/kobako/commit/04444670df2d708d6b227ed35a04e80ed8607d3d))
* **runtime:** keep a moved Tmpfs entry's names through the move ([fe42277](https://github.com/elct9620/kobako/commit/fe422775bcca9ae09e262855ea27f535368ce5e1))
* **runtime:** keep a name nothing stands at, as each Filesystem decides ([8ecee7e](https://github.com/elct9620/kobako/commit/8ecee7ebbed65fa3c7415e98043d3b130af5971a))
* **runtime:** keep an Overlay's copy up to what it made itself ([d16f9e4](https://github.com/elct9620/kobako/commit/d16f9e4efae77289701d5976c947f7626674bf73))
* **runtime:** keep an Overlay's view of a directory it emptied ([e869247](https://github.com/elct9620/kobako/commit/e8692472ed50690882ee85cc41816cd60f6003be))
* **runtime:** keep both files of a Tmpfs exchange named ([fa50c7c](https://github.com/elct9620/kobako/commit/fa50c7c6fde0c4e0cd382d358457e53212eab9d4))
* **runtime:** keep no dentry a walk let go of for the next walk ([ed4e723](https://github.com/elct9620/kobako/commit/ed4e7239a3ccde2ada757427368a8ec282a21745))
* **runtime:** keep one dentry for a directory a Filesystem names twice ([9541b7a](https://github.com/elct9620/kobako/commit/9541b7a79a15362bb3254b093ea76dd17ad0bcc4))
* **runtime:** keep one dentry for a directory two walks find at once ([18d9b26](https://github.com/elct9620/kobako/commit/18d9b26d72490cf2bec007839be1eabfe074f933))
* **runtime:** keep pipes among the Filesystems, reading nothing into no room ([79a2240](https://github.com/elct9620/kobako/commit/79a22401f9c8ab3c8fe777955a4b39e880418686))
* **runtime:** keep the flags a directory was opened with ([e328aa4](https://github.com/elct9620/kobako/commit/e328aa4d6ef59aaef970d3b9e162f5edeb9d6222))
* **runtime:** keep what preview1's rights mean out of the VFS open ([fd78dce](https://github.com/elct9620/kobako/commit/fd78dce168149cb439f65ab0db74f0b655b9e35f))
* **runtime:** key the inode number a permissive guest reads ([1d2b8b2](https://github.com/elct9620/kobako/commit/1d2b8b276c805aba557b336bae6cca31fd330570))
* **runtime:** learn what every looked-up name names, so a moved Bind directory is never reached by its old path ([773498a](https://github.com/elct9620/kobako/commit/773498a0b7dac76b30d482d48d82cc5a1da5e811))
* **runtime:** leave a file where it stands after a write of nothing ([ca36bb4](https://github.com/elct9620/kobako/commit/ca36bb463240ccfbf5bad114c4060f90f92f7a29))
* **runtime:** leave a move between two names of one entry alone ([717d321](https://github.com/elct9620/kobako/commit/717d3214ffc7a0a11527898a1b0c067f6d53b42d))
* **runtime:** leave a moved start's retry to the caller ([8faf08e](https://github.com/elct9620/kobako/commit/8faf08e5af9c7be0ce6cf3314be7afc8e9a482d9))
* **runtime:** leave a walk where it stands at a link pointing nowhere ([3f98a6f](https://github.com/elct9620/kobako/commit/3f98a6f52cd6e4f04415d4860bbcd3ddcb38255e))
* **runtime:** leave a walk's ESTALE to the walk that made it ([4aee35e](https://github.com/elct9620/kobako/commit/4aee35e2468a8be2b252b2a0da17d562b908cd14))
* **runtime:** leave the descriptor table to the Driver, as FD_ADD reserves first ([12e6b65](https://github.com/elct9620/kobako/commit/12e6b65b4b47bdd4e73465f904c9cef92c27e1bd))
* **runtime:** let a descriptor's stat and listing ask no hook ([48d265a](https://github.com/elct9620/kobako/commit/48d265ab83773e1ee436f06d4f822bf57f372ba2))
* **runtime:** let a directory answer as one open to read does ([3919be4](https://github.com/elct9620/kobako/commit/3919be4a542fc0d63fcc18422c3465b06fd6c6d1))
* **runtime:** let a file open to read follow its copy up in an Overlay ([10b55f5](https://github.com/elct9620/kobako/commit/10b55f5ba95bfec2de62749917b9ab933836581c))
* **runtime:** let a link leading out escape as a `..` does ([47d7ec7](https://github.com/elct9620/kobako/commit/47d7ec7dfa97bd1d3d1a9bfee0c536372e42108d))
* **runtime:** let a listing hand its own dots and answer for a removed directory ([88a3fc7](https://github.com/elct9620/kobako/commit/88a3fc7e491206b23a3eab2b4c91bf9aa0f00786))
* **runtime:** let a permissive guest tell entries apart by inode number ([e651562](https://github.com/elct9620/kobako/commit/e651562d40fd55028415975f4305f6f3f512ca28))
* **runtime:** let a Policy only refuse more than a Mount's access allows ([f1502b5](https://github.com/elct9620/kobako/commit/f1502b522bcb9d8fc8fffd29a7714b5d777bb793))
* **runtime:** let a Ruby file open report the entry it stands for ([a7bc682](https://github.com/elct9620/kobako/commit/a7bc6821b7d2286079e7b6a1262bfa7a539f3771))
* **runtime:** let a Tmpfs file cut short give its memory back ([ab72b2e](https://github.com/elct9620/kobako/commit/ab72b2ee17cf2f35a12c59b0754233642ee634ea))
* **runtime:** let an entry's setattr decide whether it keeps a time the guest sets ([fdfa3fb](https://github.com/elct9620/kobako/commit/fdfa3fb197909c1f027db5e5c540bc5cbfd5f013))
* **runtime:** let an open file answer for its mode and the largest offset ([a737685](https://github.com/elct9620/kobako/commit/a7376851ba17aa5e9c84a5158424d2ce5d367eaf))
* **runtime:** let atomic_open open a file found under another spelling ([8028d61](https://github.com/elct9620/kobako/commit/8028d616c518eba957aed2d86c51e9c727999f51))
* **runtime:** let go of a deep Tmpfs or dentry in a loop ([13456e3](https://github.com/elct9620/kobako/commit/13456e368580f31a451bfc78be59b631c56569c2))
* **runtime:** let go of the names kept beneath a directory no longer standing ([b1d1468](https://github.com/elct9620/kobako/commit/b1d14682b7afc8c976b0bfe6dd2a1a93ea317091))
* **runtime:** let no Filesystem open follow a link ([09166ac](https://github.com/elct9620/kobako/commit/09166ac45f2b447f9c7e203794163ebed6c991e4))
* **runtime:** let only build_open_flags make an open's flags ([d1ba0ca](https://github.com/elct9620/kobako/commit/d1ba0ca306d59b533abced2eb8927de12afbb85d))
* **runtime:** list a directory as its Filesystem says, through dir_emit ([c7447a1](https://github.com/elct9620/kobako/commit/c7447a137a5237b2e071ba6500fddd736abe5092))
* **runtime:** list a directory from where it stands, as iterate_dir does ([8820933](https://github.com/elct9620/kobako/commit/88209334fc52a162f4bb95a0cd9a5700d5b12459))
* **runtime:** merge only directory over directory in an Overlay ([6473956](https://github.com/elct9620/kobako/commit/6473956fd773a858ea34880b6a1d7b8e60018f3f))
* **runtime:** move a Tmpfs entry's changed time when a name of it changes ([ec97156](https://github.com/elct9620/kobako/commit/ec9715633d319d53d207bf38c2342de9b3ff320d))
* **runtime:** move seeking, flags, hints, allocation and readiness into File ([5d1cd6b](https://github.com/elct9620/kobako/commit/5d1cd6b1d1d626945b5f5c70a5342a8576a017f8))
* **runtime:** name a listing's dots as Linux's drivers do ([ef26d61](https://github.com/elct9620/kobako/commit/ef26d61318ad3f489f5d1379db690854d46a2900))
* **runtime:** name in filesystem every type a Filesystem's operations take ([0cd4a9d](https://github.com/elct9620/kobako/commit/0cd4a9d9c90fd24ad40bd58448c57c8444111e30))
* **runtime:** name the modification time a truncate moves, and set times as one change ([7208428](https://github.com/elct9620/kobako/commit/72084285bdc26eeb840d760ab565ab7c82e65ea3))
* **runtime:** open a Bind's directory for its path alone on Linux ([0de62c1](https://github.com/elct9620/kobako/commit/0de62c10e05ff89d6907d53db5247be6afa6952e))
* **runtime:** open a file for neither reading nor writing as FMODE_PATH ([8827a89](https://github.com/elct9620/kobako/commit/8827a89597955d693b5a8f66e9850c30cdd2da8d))
* **runtime:** open a file made by create alone after the security modules ([5f8d30c](https://github.com/elct9620/kobako/commit/5f8d30c48e08450fa3b1065954fad8ea8e8e5a26))
* **runtime:** open a made file once its directory is unlocked ([1a61088](https://github.com/elct9620/kobako/commit/1a61088b4adbbeaef052e83ad6d8ac19b79d7523))
* **runtime:** open a pseudo file at no position as alloc_file does ([284e15e](https://github.com/elct9620/kobako/commit/284e15e19df1249674d90fd99e0e76f8f61c6c21))
* **runtime:** open a standard stream as a pipe's end, as create_pipe_files does ([58b3f68](https://github.com/elct9620/kobako/commit/58b3f686db485bd39f44e69bca25675acdad215a))
* **runtime:** open as Linux's lookup_open and do_open do ([9109f72](https://github.com/elct9620/kobako/commit/9109f726bb1cab23a9a2729bef8155a2821421e8))
* **runtime:** open each Mount's root before its Policy applies ([4580697](https://github.com/elct9620/kobako/commit/45806973ab0b99f977b7d90253f8dafa9b1f8e8b))
* **runtime:** open only the entry a call judged on a Filesystem reached by path ([6a650e5](https://github.com/elct9620/kobako/commit/6a650e5f92a4ca06234e613b5dac8f3714de5e89))
* **runtime:** read `..` from where a directory stands, and end a walk beneath its start ([f43e34d](https://github.com/elct9620/kobako/commit/f43e34d7f4d80a0b24ced69e50058995148760a0))
* **runtime:** read a call's flags and path before where it starts ([70bce0f](https://github.com/elct9620/kobako/commit/70bce0f0d5b282e1324ab042d5c29b2e523cb0ae))
* **runtime:** read a dentry's parent and name together when asking if it was removed ([4548d8e](https://github.com/elct9620/kobako/commit/4548d8eac4ba5af76e0c5d29d092bf1cea29be0c))
* **runtime:** read a dentry's parent and name together where a Bind asks the host ([d91f7a3](https://github.com/elct9620/kobako/commit/d91f7a3e3f7d8398ddfb13c5a7bfb1537e9722ad))
* **runtime:** read a link at an empty path from the descriptor itself ([c59f6c2](https://github.com/elct9620/kobako/commit/c59f6c2a9c69d40ec08afd961bc6f71ea66cc020))
* **runtime:** read the clock once for a change setting times ([473d32e](https://github.com/elct9620/kobako/commit/473d32ec7ee987bfc30490f39bd031051a924ee2))
* **runtime:** record what a name names in the Filesystem's own lookup, as -&gt;lookup calls d_add ([fab0cfd](https://github.com/elct9620/kobako/commit/fab0cfd24f3eab1d4b52a8a547fda3518644b34d))
* **runtime:** refuse a Bind of a directory the host lets no one read ([6e9730c](https://github.com/elct9620/kobako/commit/6e9730c98dd699109a1cd7eee6fdea2abe1e3b44))
* **runtime:** refuse a change at an Overlay's super block when it has no upper ([7f4c31e](https://github.com/elct9620/kobako/commit/7f4c31e8db91d09fc6a133708e14f28a26d60675))
* **runtime:** refuse a listed name no directory can hold ([e6f4232](https://github.com/elct9620/kobako/commit/e6f4232f3df014b2f49cbff2b9756222d0bdf8ff))
* **runtime:** refuse a name no Layer holds before an Overlay changes anything ([f7ed6da](https://github.com/elct9620/kobako/commit/f7ed6da700c2f8b8c6f91b43421b7721ecd648e4))
* **runtime:** refuse a name Windows reads as another on a Bind ([f8ca1bb](https://github.com/elct9620/kobako/commit/f8ca1bbe6c199cdc39e185ba70229d4976d85822))
* **runtime:** refuse a path no call can take in the VFS ([e752648](https://github.com/elct9620/kobako/commit/e7526485f91ca2acbfe59ad4431d2385c91caa19))
* **runtime:** refuse a seek of a file whose Filesystem names none ([7c827ae](https://github.com/elct9620/kobako/commit/7c827ae78e9797f9ffc36c73e27f31cfc54b8220))
* **runtime:** refuse a spelling a Bind's host lists under no name as EACCES ([bc053d4](https://github.com/elct9620/kobako/commit/bc053d401be0fe409be0dbb00d6ecbef7f33db27))
* **runtime:** refuse a sync of a file without one, as vfs_fsync_range does ([0f26730](https://github.com/elct9620/kobako/commit/0f267304ef9966fb797194817ccfc21134389570))
* **runtime:** refuse an advice from past the largest signed offset ([3ff54a2](https://github.com/elct9620/kobako/commit/3ff54a2f0859c694f012a2ab228295050a500e76))
* **runtime:** refuse one instance as two Layers of an Overlay ([b2c2206](https://github.com/elct9620/kobako/commit/b2c22060f9eceefb2e6a6048bde3960aa4d11dc9))
* **runtime:** refuse removing a path ending in .. as ENOTEMPTY, as Linux does ([a02bac9](https://github.com/elct9620/kobako/commit/a02bac9e9ea300013e90ab396226fe03fbf45f1d))
* **runtime:** refuse to open a directory the host lets no one read ([8dcf10b](https://github.com/elct9620/kobako/commit/8dcf10ba91fdbf196d80ab9dc587eb381091b283))
* **runtime:** refuse to open a link before its Filesystem is asked ([54b0349](https://github.com/elct9620/kobako/commit/54b03493790711056dd051e4492800e444a7d997))
* **runtime:** remove and move through an Overlay's upper as Linux's VFS helpers do ([7973488](https://github.com/elct9620/kobako/commit/79734884adc44c840376b10a0f3dcbec146f6830))
* **runtime:** report the kind a host gives a special file ([b421805](https://github.com/elct9620/kobako/commit/b421805dc4b76cc76f541d1b9e0579329e72a502))
* **runtime:** reserve the room a guest allocates in a Tmpfs and a Bind ([dd94317](https://github.com/elct9620/kobako/commit/dd94317257c3bbbbfd2a2a170a9d5a3783801f43))
* **runtime:** settle a path's last name only after the walk steps into a directory ([7616d08](https://github.com/elct9620/kobako/commit/7616d0800a51f4ac76d39911c9c0ff4c5e83422b))
* **runtime:** size a Tmpfs or Bind directory as Linux does instead of zero ([ed84e7f](https://github.com/elct9620/kobako/commit/ed84e7fdec91e4c10b683b9a75ff2ebc9eaa8c66))
* **runtime:** stand for a path without opening it, as do_o_path ([683383a](https://github.com/elct9620/kobako/commit/683383ac813cf8b716329a6d75b0ce22654f9cfa))
* **runtime:** stop asking where a call starts once moves meet every pass ([6990a1c](https://github.com/elct9620/kobako/commit/6990a1c7a33dd9e9e30a7c83398ebf8ed89e8f5b))
* **runtime:** swap the two dentries an exchange swaps, as Linux does ([b0ca503](https://github.com/elct9620/kobako/commit/b0ca503b74c3d8d659dddb8bfeac471af19e1b89))
* **runtime:** sync a Bind's root and a Ruby Filesystem's directory ([08be1b5](https://github.com/elct9620/kobako/commit/08be1b5975b50e20ca3872649775f92bf617794f))
* **runtime:** sync only as far as asked, cap one call, and let a writer through ([5e2902f](https://github.com/elct9620/kobako/commit/5e2902f95312c985f78053cacf6374db893e174f))
* **runtime:** take a mount's write access in do_dentry_open alone ([32a66a6](https://github.com/elct9620/kobako/commit/32a66a6d97bab6588ea439a84abec01001af3d1a))
* **runtime:** take a name a lookup answered without its directory's lock ([f52ba15](https://github.com/elct9620/kobako/commit/f52ba15f0b151912ab4bf8b9556a67f1a0074d19))
* **runtime:** take a stored spelling's dentry as it stands ([0beebee](https://github.com/elct9620/kobako/commit/0beebee5d12fffeeb9300a75cd5f8e38609e83a4))
* **runtime:** take O_SYNC and O_DIRECTORY's other flags as Linux does ([ba6bc57](https://github.com/elct9620/kobako/commit/ba6bc57e1ad8264e9035d9808098efe5b846f32f))
* **runtime:** walk a dentry's parents under the rename seqlock, as Linux does ([8df90f0](https://github.com/elct9620/kobako/commit/8df90f08bcbf80d59a3c2075bc97f6cad40c69f4))
* **runtime:** walk a path once more where a call is answered ESTALE ([9e4bd0c](https://github.com/elct9620/kobako/commit/9e4bd0cee60e50083ea0e125fa5fdd22187b3c3b))
* **runtime:** walk a path's last name as Linux's namei does ([591435b](https://github.com/elct9620/kobako/commit/591435b5abedf30c62c00fc634bbafe7f1dc68fc))
* **runtime:** walk out of a link and create through one as Linux does ([c6e4054](https://github.com/elct9620/kobako/commit/c6e40547e52421bb7f8a1f86e549c40f365002ad))


### Performance Improvements

* **runtime:** ask a Filesystem once for the name a change makes ([5a490a4](https://github.com/elct9620/kobako/commit/5a490a4c392659842477a2d14a0925dbae066879))
* **runtime:** ask an Overlay's Layers about each name once ([2528559](https://github.com/elct9620/kobako/commit/25285596d8f2a64bca18f16d6a5f7bfaea6e4d0d))
* **runtime:** ask an Overlay's lowest Layer for no markers ([e101335](https://github.com/elct9620/kobako/commit/e101335e53be004359c2851d7723a2bdd9155d5d))
* **runtime:** ask each Layer once for a name an Overlay looks up ([a17f601](https://github.com/elct9620/kobako/commit/a17f601300f52f7d8d6d4d928c9e3fcf682879e0))
* **runtime:** keep names found standing for the next walk ([51dfee4](https://github.com/elct9620/kobako/commit/51dfee488898f130cb0efdb7cb59d1b7a0a38957))
* **runtime:** open the directories a path walks through in one call ([453ad84](https://github.com/elct9620/kobako/commit/453ad84fed5f84b9f16fcf6148482e90c3280844))
* **runtime:** skip the whiteout lookups an Overlay already answered ([69aaefc](https://github.com/elct9620/kobako/commit/69aaefcc74bcf039a65abcbc6c6e113d29098eb1))
* **runtime:** spell an exactly matching Linux name without asking for it ([b499a8c](https://github.com/elct9620/kobako/commit/b499a8cbe145f6e7504fa55a389be181e188763c))
* **runtime:** spell exactly matching Linux names without listing ([3cb8172](https://github.com/elct9620/kobako/commit/3cb81720daa48a90844afad3168070338a43d0e3))
* **runtime:** walk a directory one Overlay Layer shows as that Layer does ([e93dd53](https://github.com/elct9620/kobako/commit/e93dd53a42404d304a94da9b6ea89a5b5f06f009))


### Code Refactoring

* **runtime:** answer a close through flush, as close(2) reads f_op-&gt;flush ([c34eb58](https://github.com/elct9620/kobako/commit/c34eb58b297e5be6ef249af03c6d7655cfd94729))
* **runtime:** answer every VFS call with an errno ([84a0a38](https://github.com/elct9620/kobako/commit/84a0a385149f5a9194fcab9598849cf7c92c46ae))
* **runtime:** drop Mount::filesystem for the mount's own super block ([ac95e32](https://github.com/elct9620/kobako/commit/ac95e32d38372c8e70c57d6656dac4ad3365b708))
* **runtime:** drop the question a Mount no longer has anyone asking ([6cc6249](https://github.com/elct9620/kobako/commit/6cc6249c0b1e47d3aa9f0f86168c991650c38ea2))
* **runtime:** hang each entry's operations on its inode, as Linux does ([e21470b](https://github.com/elct9620/kobako/commit/e21470b625255eb85b4b5ff868872f2db5a7967e))
* **runtime:** land each read and write through a Kiocb, as read_iter and write_iter ([bc35dfd](https://github.com/elct9620/kobako/commit/bc35dfd13085b6aee517748996647bd7083cdbc8))
* **runtime:** let the mount layer own what a Guest may do beneath a Mount ([0dcde21](https://github.com/elct9620/kobako/commit/0dcde2143d7935a8e4b205bb03d664974af7edfb))
* **runtime:** move how a thread waits for a lock beneath the VFS ([616f1c8](https://github.com/elct9620/kobako/commit/616f1c82bd946c3501727e6e5e17d842f5b20ae7))
* **runtime:** name a Filesystem's make-and-open atomic_open ([57a6e10](https://github.com/elct9620/kobako/commit/57a6e10cb14e7a7f6ff02d2a7a88b5e18e459165))
* **runtime:** name what a path reports Kstat, as Linux's struct kstat ([0f43bed](https://github.com/elct9620/kobako/commit/0f43bed4242c2236e02c88d00470d1d31180219e))
* **runtime:** name what an open file answers as Linux's file_operations ([ca835e9](https://github.com/elct9620/kobako/commit/ca835e99b821845bcfa56648ff7336c67242bbd7))
* **runtime:** spell a Kstat's fields as Linux's struct kstat does ([ec73cac](https://github.com/elct9620/kobako/commit/ec73cac38e9b7e8b9162ea59ebc35de7e9394c8d))
* **runtime:** spell each file type as Linux's FT_* names it ([796fac4](https://github.com/elct9620/kobako/commit/796fac412cae9c70b6f80e7f33946fe960ed520e))

## [0.19.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.18.0...kobako-runtime-v0.19.0) (2026-10-26)


### ⚠ BREAKING CHANGES

* **runtime:** a struct literal no longer builds OpenOptions, Metadata, DirEntry, Snapshot, Capture, or Usage outside kobako-runtime; use their `new` or `Default` and assign each field.
* the Guest ABI is version 5, so a Guest Binary built against version 4 is refused at Sandbox construction until rebuilt. In kobako-transport, Reply gains a Break arm and YieldReply::Break carries no payload. The Yielder trait of kobako-runtime gains frame and takes the frame in yield_to_block; the Guest trait of kobako-core and the MrbGuest trait of kobako-mruby take the frame in yield_to_block; Downcall::Yield carries frame and args.
* **runtime:** the Runtime trait's invoke takes the invocation's Grants as a fourth argument, so every engine implementing it must accept them.

### Features

* check what a rename moves as it moves, refusing a directory beneath a Policy ([23794bf](https://github.com/elct9620/kobako/commit/23794bfcb54e148126e29873fa9b52d9e3de8d8c))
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
* **runtime:** name a file grown past what a Filesystem keeps ([7bac3e6](https://github.com/elct9620/kobako/commit/7bac3e65534097b85d93f5967b6c73a979869a78))
* **runtime:** name each code a Filesystem may fail with ([1d980fa](https://github.com/elct9620/kobako/commit/1d980fa4328bad42e8a8665adfec9fc844690e97))
* **runtime:** name the POSIX error each FilesystemError stands for ([01c301b](https://github.com/elct9620/kobako/commit/01c301b4af9f489594eb7a98ab48c508e5b61ca4))
* **runtime:** refuse a Memory seed path through `..` ([b31434d](https://github.com/elct9620/kobako/commit/b31434d386ebde838c15755619c67da95311ecf6))
* **runtime:** refuse a Mount at a path that is no absolute guest path ([a525758](https://github.com/elct9620/kobako/commit/a5257589f9d831b9a3b6d1952df6e5c8469630e1))
* **runtime:** report a link a lookup does not follow as a link ([8c1e0b3](https://github.com/elct9620/kobako/commit/8c1e0b3e63fbc91b10f11cd91817ce94de24c7e6))
* **runtime:** report the identity of what a path holds ([392bc0e](https://github.com/elct9620/kobako/commit/392bc0e9f2fb935934a0031bf7d64dec0b27df6a))
* **runtime:** say whether a path beneath a Mount may pass a link ([7706a25](https://github.com/elct9620/kobako/commit/7706a2537bf8e5975b2b227bef0c05cb48c09f4b))
* **runtime:** seed a Memory from a list that may not hold, answering why ([8ac2dfd](https://github.com/elct9620/kobako/commit/8ac2dfdf73b84fe2e53405a653d861ddca9ea98c))
* **runtime:** ship the Memory, Temporary, Directory, and Overlay filesystems ([c60c453](https://github.com/elct9620/kobako/commit/c60c4535e966ffd501e03d7be7fef0a44d860b0b)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** stack an Overlay from Layers, each read-only or writable ([6c88188](https://github.com/elct9620/kobako/commit/6c88188cd7992c218f8c5a3be30981e685804078)), closes [#78](https://github.com/elct9620/kobako/issues/78)


### Bug Fixes

* append through a Filesystem's file only in one step ([0509ca7](https://github.com/elct9620/kobako/commit/0509ca70d2d5a832303973ba0f7280be0731fd3d))
* ask a mount's block once for a read ([f89bd16](https://github.com/elct9620/kobako/commit/f89bd16c1a71ed1d385ab9d3ac5974ac3f0a9103))
* follow no link swapped in after a Policy judges a path ([ed93213](https://github.com/elct9620/kobako/commit/ed9321303dd45e113fc413e99e1240118cc4bbe4))
* hold an Overlay's lock across each call, waiting without the GVL ([b8e7342](https://github.com/elct9620/kobako/commit/b8e734273fdc577a40be97c43c46d9548d66c625))
* keep a link within the directory a descriptor opened ([952dd05](https://github.com/elct9620/kobako/commit/952dd0556969683f44798da94f9fc7a17c1f6d55))
* run a stored block as the block of the Call that carried it ([bf33dc1](https://github.com/elct9620/kobako/commit/bf33dc1fd40c83498c6c12b0be52b3a835a144cf))
* **runtime:** answer a host failure as the error naming it ([effd43a](https://github.com/elct9620/kobako/commit/effd43a85a3ba69aaa068d2c384c3b5cb466161c))
* **runtime:** append to a Directory file in one host write ([4a5450a](https://github.com/elct9620/kobako/commit/4a5450a67e202e45299175c4fe7528cf50489f0e))
* **runtime:** copy a file up whole when its Layer writes in parts ([89d87f7](https://github.com/elct9620/kobako/commit/89d87f7225611786467968ec34eba5a8223b5fc5))
* **runtime:** fail an Overlay call a Layer cannot answer instead of guessing ([5ba0db3](https://github.com/elct9620/kobako/commit/5ba0db33c56ed837401bcb62345f81b4b50c317a))
* **runtime:** hold each Memory entry under its own name ([8f1ba8a](https://github.com/elct9620/kobako/commit/8f1ba8a50d3d8ca3a695115d51b605be1f18e29e))
* **runtime:** judge a link an Overlay's Layer holds as the link itself ([959c1f3](https://github.com/elct9620/kobako/commit/959c1f3dab6f6948baabbd914bbb86dfff090f7b))
* **runtime:** keep an Overlay rename to one Layer and answer a landed change as done ([e3405b7](https://github.com/elct9620/kobako/commit/e3405b7139809ada202ffdb0d6bf1eef3dcbf056))
* **runtime:** leave a Memory file as it was on a write of no bytes ([9f8fd23](https://github.com/elct9620/kobako/commit/9f8fd237b9b0042590b149f9b2051e0773d8b9af))
* **runtime:** leave an Overlay unchanged when a removal or rename is refused ([a7bee4b](https://github.com/elct9620/kobako/commit/a7bee4b2a465a0ef0ad2e376c281dca82a0df0e1))
* **runtime:** let a file or link in a Layer hide what lies below it ([fd579f6](https://github.com/elct9620/kobako/commit/fd579f679cfa8a83ec7d139066bc1a4570af398b))
* **runtime:** make every Filesystem answer the methods that keep a guarantee ([00f5af6](https://github.com/elct9620/kobako/commit/00f5af63f34ac7722249746d0b0eb566da618803))
* **runtime:** move a directory made again as the writable Layer's own ([ac3e864](https://github.com/elct9620/kobako/commit/ac3e864bbb0ce5d61def45e0403239be405481d3))
* **runtime:** move a directory onto one that holds only markers ([934f0c3](https://github.com/elct9620/kobako/commit/934f0c39e0ad1189bdb1cb0461671245dea32f93))
* **runtime:** open a Directory file the runtime neither reads nor writes ([6b30858](https://github.com/elct9620/kobako/commit/6b308583383d6803894b2c7af1a9ef05d72b0e7d)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** open a file already there without writing to create it ([7f76a1a](https://github.com/elct9620/kobako/commit/7f76a1af575739ae16c5daeb1df8268af44cea63))
* **runtime:** panic on files a Memory cannot be seeded with ([cf5c835](https://github.com/elct9620/kobako/commit/cf5c835d7df8bf82972487280c6a6c79be955a68))
* **runtime:** put an Overlay's markers back when the change fails ([78ddeed](https://github.com/elct9620/kobako/commit/78ddeeddda8b9f797a80ec3796b28e04cf99ffc9))
* **runtime:** refuse a backslash in a Directory path on Windows ([88b5719](https://github.com/elct9620/kobako/commit/88b57195325b168395248a82b94a5ebf7e5f4142))
* **runtime:** refuse a Directory append on Windows rather than take two steps ([a528cc9](https://github.com/elct9620/kobako/commit/a528cc9577f1b2e1359699e2400be93c1f3a9be7))
* **runtime:** refuse a file moved beneath itself as no directory ([bfabb52](https://github.com/elct9620/kobako/commit/bfabb52b27080ee9e5000bd5524ea201a7e33d80))
* **runtime:** refuse a host name that is not UTF-8 as an illegal sequence ([c4ff030](https://github.com/elct9620/kobako/commit/c4ff030ffa8e29fa1b10df4aaf6af65162c76353))
* **runtime:** refuse a Memory file grown past what can be allocated ([302e2d4](https://github.com/elct9620/kobako/commit/302e2d4fcd5b31fee4e953e8993bb47d9a2a673a))
* **runtime:** refuse an Overlay change landing beneath a read-only Layer ([e7b2f19](https://github.com/elct9620/kobako/commit/e7b2f19156df9773f669cbe8a7aaefc17591cca3))
* **runtime:** refuse to open a FIFO, socket, or device beneath a Directory ([bdcaf78](https://github.com/elct9620/kobako/commit/bdcaf78bf131998648c65ac51ced4a588a79211f))
* **runtime:** remove no directory as a file on any host ([c9c0820](https://github.com/elct9620/kobako/commit/c9c0820fd39c0744b9d9c367b977f6587d1f9589))
* **runtime:** rename and copy up through an Overlay as overlayfs does ([ada5a86](https://github.com/elct9620/kobako/commit/ada5a86a8647d89666e9de808eb13ba638882e51))
* **runtime:** replace neither a FIFO nor a directory with the other through an Overlay ([8fed062](https://github.com/elct9620/kobako/commit/8fed062438e105c6a784bf4bde1582fda9e3c9c2))
* **runtime:** report a merged directory's identity alike through an Overlay's lstat ([ded3b4a](https://github.com/elct9620/kobako/commit/ded3b4aba78efa678318c38b139b5c9c76b5d3fd))
* **runtime:** require cap-std 4.0.3 for the trailing-slash lookup fix ([549cfe0](https://github.com/elct9620/kobako/commit/549cfe07fc8b9affdc8a1765a9e4bc5963ef546e))
* **runtime:** reserve an Overlay's marker name in any case ([ef39923](https://github.com/elct9620/kobako/commit/ef399230eabe01ad6eed632b2753880ae1fc322c))
* **runtime:** reserve exactly what a Memory file grows by ([96f8141](https://github.com/elct9620/kobako/commit/96f8141442cac2170a8bf8a76055d4f4659b1100))
* **runtime:** spell a Directory path's last name without following a link there ([c5e5ae7](https://github.com/elct9620/kobako/commit/c5e5ae74ec1f6ee07e24da08d7b097fb6a882961))
* **runtime:** spell a path on XFS by listing rather than trusting exact names ([f89495d](https://github.com/elct9620/kobako/commit/f89495dcfd7c6d05d46ebc5dbae0039856cc15c6))
* **wasmtime:** hold the whole invocation to its deadline ([231e325](https://github.com/elct9620/kobako/commit/231e32592699008adf3105050bee8b5528ea27a8))
* **wasmtime:** place an append at the end as the file stands when it lands ([d7291c4](https://github.com/elct9620/kobako/commit/d7291c4f32fb1f5f2494c69c76796476bbcf4d43))
* **wasmtime:** refuse a link an open asks not to follow ([123a01b](https://github.com/elct9620/kobako/commit/123a01b01f59cc69c0e3a23f9aeb01aa89132c07))


### Performance Improvements

* **runtime:** list an Overlay directory in time linear to its entries ([be3f446](https://github.com/elct9620/kobako/commit/be3f446f782cbd72b114f7b6072e3b50c391f093))
* **runtime:** stop an Overlay's marker lookup at a directory a Layer lacks ([494fa09](https://github.com/elct9620/kobako/commit/494fa090e90806c50e4e8baaa4f1001efc388b45))

## [0.18.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.17.0...kobako-runtime-v0.18.0) (2026-10-13)


### ⚠ BREAKING CHANGES

* **transport:** the stdin layout a Guest Binary reads changed within ABI 4. kobako_transport::envelope::Frames is replaced by Preamble, which is #[non_exhaustive] and built from Default; Bindings and Snippets no longer have their own decode and encode. Guest::eval and Guest::run, MrbGuest::eval and MrbGuest::run, and Runtime::invoke take a Preamble in place of Frames. kobako_core re-exports Preamble and Flag in place of Frames.
* **transport:** the ABI version is 4, so a Guest Binary built for ABI 3 is refused at Sandbox construction. kobako_core::export_guest! emits __kobako_downcall in place of __kobako_eval, __kobako_run, __kobako_yield_to_block and __kobako_take_outcome, and the host import is __kobako_upcall. kobako_core::abi::{take_outcome, write_outcome, write_reply, decode_run} are replaced by serve and answer, and the frames module is no longer public. Reply, YieldReply and Outcome gain an Unsupported arm and take their tags from the shared registry, and kobako_core::DispatchError and kobako::YieldError gain an Unsupported arm. A yield to a guest without block support raises Kobako::UnsupportedError at the Service's yield instead of failing the invocation as a trap.
* **runtime:** Runtime::invoke takes &kobako_transport::envelope::Frames in place of kobako_runtime::Frames, whose byte fields are gone. Guest::eval and Guest::run (and their MrbGuest flows) receive the decoded Frames, eval also its source; kobako_core::frames::read_frame is replaced by read_eval_frames and read_frames.
* **runtime:** kobako_runtime::snapshot::Completion::Outcome holds a decoded kobako_transport::envelope::Outcome instead of Vec<u8>; an engine decodes the result itself and reports an unframed one as Completion::Trap.
* **runtime:** kobako_runtime::runtime::Entry::Run holds { entrypoint: &str, payload: Vec<u8> } instead of { envelope: &[u8] }; a frontend passes the fields, and an engine encodes the Run envelope itself.
* **runtime:** kobako_runtime::yielder::Yielder::yield_to_block returns Result<YieldReply, Trap> instead of the encoded bytes; an engine implementing it decodes the reply itself.

### Features

* **runtime:** compile a Preamble's snippets on an instance of their own ([303432d](https://github.com/elct9620/kobako/commit/303432dd90ed62dc378391515e68e784e1b473a4)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* **transport:** carry each operation as a tag on one channel per direction ([c7d574b](https://github.com/elct9620/kobako/commit/c7d574b59a42e58632f2bdc46cc9a8e4c7ac6121)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** set an invocation up from a Preamble of tagged records ([84d4498](https://github.com/elct9620/kobako/commit/84d4498464f94d7312f26931ddd4ec43894a6654))


### Bug Fixes

* keep a compile's bytecode only when the Preamble still fits it ([765db08](https://github.com/elct9620/kobako/commit/765db08ad31c8f5163794c7e144355f3237af93b))


### Code Refactoring

* **runtime:** hand a frontend the decoded Outcome ([0da6aac](https://github.com/elct9620/kobako/commit/0da6aac0f7943d694a5a4ab9439b2d6c527ae1b0)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** hand a frontend the decoded Yield Reply ([e80ab54](https://github.com/elct9620/kobako/commit/e80ab54e36c2a80b0f746c675f85bd1238fd4331)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** let the ABI endpoints frame and read the Frames ([dea069a](https://github.com/elct9620/kobako/commit/dea069ac49a59c12a6f7102ed3cf2925f316cbff)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** let the engine frame a run's entrypoint and payload ([62f9c94](https://github.com/elct9620/kobako/commit/62f9c9407ff3ce690723625bea075fa49d2dda47)), closes [#73](https://github.com/elct9620/kobako/issues/73)

## [0.17.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.16.0...kobako-runtime-v0.17.0) (2026-09-20)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.16.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.15.0...kobako-runtime-v0.16.0) (2026-09-15)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.15.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.14.0...kobako-runtime-v0.15.0) (2026-09-13)


### Features

* **spec:** declare what the guest answers when a value will not cross ([886a16f](https://github.com/elct9620/kobako/commit/886a16f173efe44766dd9884ac8bfed61113728a))

## [0.14.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.13.1...kobako-runtime-v0.14.0) (2026-08-06)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.13.1](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.13.0...kobako-runtime-v0.13.1) (2026-07-30)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.13.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.12.0...kobako-runtime-v0.13.0) (2026-07-29)


### ⚠ BREAKING CHANGES

* **runtime:** mark the sets that grow, and say why the closed ones do not
* **spec:** separate what a name promises from what the wire promises
* **runtime:** give the engine contract names an implementer can write
* **sdk:** attribute an invocation without reading its payload
* **wire:** route every tier through the one envelope
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been
* **wire:** carry dispatch over the core envelope with an opaque payload

### Features

* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been ([05b4125](https://github.com/elct9620/kobako/commit/05b41257ca8d4bcb90d6759c6cc7b20582af0661))
* **runtime:** mark the sets that grow, and say why the closed ones do not ([1be2449](https://github.com/elct9620/kobako/commit/1be24492961e2c2a3a317f784cc2f20ae584dcbf))
* **wire:** add the core envelope, implemented independently on both peers ([e6c41d1](https://github.com/elct9620/kobako/commit/e6c41d179e5bf619d43d94160dd597c8ae3bc9bf))
* **wire:** carry dispatch over the core envelope with an opaque payload ([556104b](https://github.com/elct9620/kobako/commit/556104bf86fdf481b5368b70af83eb0add4b2708))


### Bug Fixes

* **sig:** declare the dispatch seam the shape the ext actually calls ([f0de465](https://github.com/elct9620/kobako/commit/f0de46500eda366d3edd7869edcc39d843f4b687))


### Documentation

* **spec:** separate what a name promises from what the wire promises ([545bfbd](https://github.com/elct9620/kobako/commit/545bfbd59834bab6d564850d9adafa892cbae005))


### Code Refactoring

* **runtime:** give the engine contract names an implementer can write ([0a41491](https://github.com/elct9620/kobako/commit/0a41491360cf17def8245c0758679e92572b990f))
* **sdk:** attribute an invocation without reading its payload ([70d22d0](https://github.com/elct9620/kobako/commit/70d22d01c79034d3d3011e95af5839d6eea654c8))
* **wire:** route every tier through the one envelope ([c5cd33a](https://github.com/elct9620/kobako/commit/c5cd33a5346f49857fa6e1f45c9cf9b9bea0ff77))

## [0.12.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.11.0...kobako-runtime-v0.12.0) (2026-07-24)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.11.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.10.2...kobako-runtime-v0.11.0) (2026-07-19)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.10.2](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.10.1...kobako-runtime-v0.10.2) (2026-07-18)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.10.1](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.10.0...kobako-runtime-v0.10.1) (2026-07-17)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.10.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.9.0...kobako-runtime-v0.10.0) (2026-07-12)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.9.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.8.0...kobako-runtime-v0.9.0) (2026-07-11)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions

## [0.8.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.7.0...kobako-runtime-v0.8.0) (2026-07-08)


### Bug Fixes

* **crates:** give SetupError a Display so Error::Setup reads cleanly ([bc8b128](https://github.com/elct9620/kobako/commit/bc8b128c9e296319c7fef47441b412d2ce345dff))

## [0.7.0](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.6.1...kobako-runtime-v0.7.0) (2026-07-03)


### Features

* **crates:** build the requested isolation profile into the WASI context ([63c25d8](https://github.com/elct9620/kobako/commit/63c25d835d4d03010c1658217cee412318e6b5d8))
* **runtime:** runtimes declare their isolation profile ([f89717a](https://github.com/elct9620/kobako/commit/f89717a6bc9809f0de0df78f97da33a49a1474ac))

## [0.6.1](https://github.com/elct9620/kobako/compare/kobako-runtime-v0.6.0...kobako-runtime-v0.6.1) (2026-07-02)


### Miscellaneous Chores

* **kobako-runtime:** Synchronize kobako crates versions
