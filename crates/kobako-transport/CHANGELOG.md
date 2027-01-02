# Changelog

## [0.28.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.27.0...kobako-transport-v0.28.0) (2027-01-02)


### ⚠ BREAKING CHANGES

* `kobako_runtime::egress::Refused` is `RewriteError`, `kobako_runtime::snapshot::Snapshot::unstarted` is `from_outcome`, and `kobako_transport::envelope::preamble::Flag::unsupported` is `unsupported_panic`.

### Code Refactoring

* name the host's values for what they are ([#254](https://github.com/elct9620/kobako/issues/254)) ([afadf88](https://github.com/elct9620/kobako/commit/afadf886bf7c239ca796c657419a8690ff70cd94))

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.26.0...kobako-transport-v0.27.0) (2026-12-28)


### ⚠ BREAKING CHANGES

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

## [0.26.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.25.0...kobako-transport-v0.26.0) (2026-12-17)


### ⚠ BREAKING CHANGES

* Downcall and Run carry a lifetime and hold `&[u8]` and `&str` in place of `Vec<u8>` and `String`. Guest::eval and MrbGuest::eval take `source: &[u8]`, and Guest::run and MrbGuest::run take `run: Run<'_>`; a Guest of its own changes those signatures and reads the same fields.
* **transport:** Call::encode, Call::decode, Run::encode, and Run::decode are no longer public. Encode an `Upcall::Call(call)` or a
* **transport:** Call, Downcall, Upcall, CallReply, YieldReply, CompileReply, Outcome, Run, Unsupported, and Preamble `encode` now return `Result<Vec<u8>, EncodeError>` instead of `Vec<u8>`. A Frontend or Guest of its own propagates the error, or maps it to the failure it gives a message past the message cap.

### Bug Fixes

* **transport:** refuse a length its u32 prefix cannot name, rather than cut it short ([a292517](https://github.com/elct9620/kobako/commit/a292517f79277ab39c6050d65afe25eb563c9bcb))


### Code Refactoring

* let a downcall borrow its body, as an upcall does ([beee380](https://github.com/elct9620/kobako/commit/beee38004f2a9f9de9a8a513e228219879645bca))
* **transport:** write a Call and a Run into the message that carries them ([7e6f9c0](https://github.com/elct9620/kobako/commit/7e6f9c0464844ad3d38d217e0ff293b7e775f83b))

## [0.25.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.24.0...kobako-transport-v0.25.0) (2026-12-11)


### Features

* **guest:** run the guest as a process through a main downcall ([832098b](https://github.com/elct9620/kobako/commit/832098bfbf668bef83064c3af8c4d4178ff592be))


### Bug Fixes

* **observability:** reserve only the keys the host writes on a guest's span ([caab97c](https://github.com/elct9620/kobako/commit/caab97cfc6e8f70cd8d5f99c3c6854276e551773))

## [0.24.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.23.1...kobako-transport-v0.24.0) (2026-12-08)


### Miscellaneous Chores

* **kobako-transport:** Synchronize kobako crates versions

## [0.23.1](https://github.com/elct9620/kobako/compare/kobako-transport-v0.23.0...kobako-transport-v0.23.1) (2026-12-07)


### Miscellaneous Chores

* **kobako-transport:** Synchronize kobako crates versions

## [0.23.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.22.0...kobako-transport-v0.23.0) (2026-12-06)


### Features

* **transport:** carry a guest's span entry and exit as upcalls ([61e5378](https://github.com/elct9620/kobako/commit/61e53788b77608d6588477edc8a6b30a3dc044ca))


### Bug Fixes

* **observability:** count a guest exit's left-out fields on its span ([c853c67](https://github.com/elct9620/kobako/commit/c853c67faa8e72e76dc5959c533e893f5bcce9fe))
* **observability:** keep each guest span field apart, counting the ones the guest cannot read ([a63cf8e](https://github.com/elct9620/kobako/commit/a63cf8e30cf6352d1fa632847fc59af9cb296632))
* **observability:** refuse the aborted key a guest's span would carry ([4b8cc33](https://github.com/elct9620/kobako/commit/4b8cc33e824a34b8626582c9027fd112dceaf559))

## [0.22.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.21.0...kobako-transport-v0.22.0) (2026-11-27)


### Miscellaneous Chores

* **kobako-transport:** Synchronize kobako crates versions

## [0.21.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.20.0...kobako-transport-v0.21.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **transport:** kobako_transport::envelope::Reply is CallReply.
* **transport:** call Driver::from_file in place of Driver::new; Origin::from_name answers `Option<Origin>`.
* **transport:** a Guest Binary built against ABI 5 is refused at construction. Rebuild it against kobako-core, whose export_guest! emits the new names. kobako-transport drops ABI_VERSION as a u32, FRAME_LEN_SIZE, MAX_FRAME_LEN, pack_ptr_len, and unpack_ptr_len, and names the ABI through ABI_VERSION ("0.6.0"), GUEST_INTERFACE, HOST_INTERFACE, DOWNCALL, UPCALL, and PREAMBLE. kobako-core drops alloc; answer returns the return area's address.
* **transport:** kobako_transport::abi::MAX_DISPATCH_PAYLOAD is renamed to MAX_MESSAGE_LEN; its value is unchanged.

### Features

* **transport:** carry the Guest ABI in the Canonical ABI's core shape ([34b9560](https://github.com/elct9620/kobako/commit/34b956001a05e15fe29febd7098b2ceb054e1bab))
* **transport:** expose the Capability Handle id bound the Envelope holds ([8a48012](https://github.com/elct9620/kobako/commit/8a48012cbac62c6a4a67c0c47664ee03a8089605))
* **transport:** spell once the form of a name a guest interns ([95c10bc](https://github.com/elct9620/kobako/commit/95c10bcf7180fc0e5ef432a9935ce3f856c75c9f))
* **transport:** spell once the names a Panic carries that a Frontend reads ([d1fb291](https://github.com/elct9620/kobako/commit/d1fb291082abcc376fc17d2f53b2e7d69dbf5da2))
* **transport:** spell once the Service and entrypoint names a Panic carries ([fd09028](https://github.com/elct9620/kobako/commit/fd09028dee973397c66eb2029f7fd75bf6e7ee26))


### Bug Fixes

* **guest:** say a guest supports no block, as the glossary words an Unsupported ([3aa9a78](https://github.com/elct9620/kobako/commit/3aa9a7844780ba095fa2d197c3ab1a163a33dce6))
* **transport:** refuse a Call target past the wire's Handle id range ([8a9b169](https://github.com/elct9620/kobako/commit/8a9b1694f96dc0769fff3251a76c3e1cb52a4866))


### Code Refactoring

* **transport:** load a Driver from its file, and read an origin as a lookup that may miss ([4ec8d79](https://github.com/elct9620/kobako/commit/4ec8d792ddf14bb21cfd36437b64b2389ee6df89))
* **transport:** name a Call's reply CallReply beside YieldReply and CompileReply ([f34063e](https://github.com/elct9620/kobako/commit/f34063ee94edb723800b4a0670cf912aa1a445e0))
* **transport:** name the message cap by what it bounds ([133e1c1](https://github.com/elct9620/kobako/commit/133e1c151506a1f41d5f2d17ac2678648c6ed262))

## [0.20.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.19.0...kobako-transport-v0.20.0) (2026-11-07)


### Bug Fixes

* **transport:** call the Envelope by its name when one fails to decode ([411c8d5](https://github.com/elct9620/kobako/commit/411c8d505e2d939b8014b5406b1a9625b865f02b))

## [0.19.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.18.0...kobako-transport-v0.19.0) (2026-10-26)


### ⚠ BREAKING CHANGES

* the Guest ABI is version 5, so a Guest Binary built against version 4 is refused at Sandbox construction until rebuilt. In kobako-transport, Reply gains a Break arm and YieldReply::Break carries no payload. The Yielder trait of kobako-runtime gains frame and takes the frame in yield_to_block; the Guest trait of kobako-core and the MrbGuest trait of kobako-mruby take the frame in yield_to_block; Downcall::Yield carries frame and args.

### Features

* let a block's break or return unwind a Service as a plain method ([4e9eca0](https://github.com/elct9620/kobako/commit/4e9eca05f1647c8b6409fc00d08317b431c0c648))


### Bug Fixes

* run a stored block as the block of the Call that carried it ([bf33dc1](https://github.com/elct9620/kobako/commit/bf33dc1fd40c83498c6c12b0be52b3a835a144cf))

## [0.18.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.17.0...kobako-transport-v0.18.0) (2026-10-13)


### ⚠ BREAKING CHANGES

* **transport:** the stdin layout a Guest Binary reads changed within ABI 4. kobako_transport::envelope::Frames is replaced by Preamble, which is #[non_exhaustive] and built from Default; Bindings and Snippets no longer have their own decode and encode. Guest::eval and Guest::run, MrbGuest::eval and MrbGuest::run, and Runtime::invoke take a Preamble in place of Frames. kobako_core re-exports Preamble and Flag in place of Frames.
* **mruby:** CodecError::Unsupported is renamed to CodecError::Unserved; a codec of one's own that refuses a position returns the new name.
* **transport:** the ABI version is 4, so a Guest Binary built for ABI 3 is refused at Sandbox construction. kobako_core::export_guest! emits __kobako_downcall in place of __kobako_eval, __kobako_run, __kobako_yield_to_block and __kobako_take_outcome, and the host import is __kobako_upcall. kobako_core::abi::{take_outcome, write_outcome, write_reply, decode_run} are replaced by serve and answer, and the frames module is no longer public. Reply, YieldReply and Outcome gain an Unsupported arm and take their tags from the shared registry, and kobako_core::DispatchError and kobako::YieldError gain an Unsupported arm. A yield to a guest without block support raises Kobako::UnsupportedError at the Service's yield instead of failing the invocation as a trap.

### Features

* **transport:** carry a compile request and its answer ([f30958e](https://github.com/elct9620/kobako/commit/f30958e7d61c95667c32cfee7d9b2d2f74550a8e)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* **transport:** carry each operation as a tag on one channel per direction ([c7d574b](https://github.com/elct9620/kobako/commit/c7d574b59a42e58632f2bdc46cc9a8e4c7ac6121)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** keep an unknown request's body, and refuse tag 0x00 ([edb64df](https://github.com/elct9620/kobako/commit/edb64df8f87694d17c5b6fd71ac63329023306ec)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** name the Frames a Sandbox is set up with ([52b25aa](https://github.com/elct9620/kobako/commit/52b25aa48d321ce8ea7dc9532cfade062118c64f)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** set an invocation up from a Preamble of tagged records ([84d4498](https://github.com/elct9620/kobako/commit/84d4498464f94d7312f26931ddd4ec43894a6654))


### Bug Fixes

* **transport:** read only an unassigned tag as an unknown request ([fcb81b5](https://github.com/elct9620/kobako/commit/fcb81b5c38d001b729a10287443c5012281b76b6)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** size a counted list by what its bytes can hold ([cfcc9fb](https://github.com/elct9620/kobako/commit/cfcc9fb6e79ec0bd1e6bf3a15659220aab0f6914))


### Code Refactoring

* **mruby:** name a codec's refused position Unserved ([91979f9](https://github.com/elct9620/kobako/commit/91979f9546a3fa2d2dec8c136ed6affc521ba6fb)), closes [#73](https://github.com/elct9620/kobako/issues/73)

## [0.17.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.16.0...kobako-transport-v0.17.0) (2026-09-20)


### Miscellaneous Chores

* **kobako-transport:** Synchronize kobako crates versions

## [0.16.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.15.0...kobako-transport-v0.16.0) (2026-09-15)


### Miscellaneous Chores

* **kobako-transport:** Synchronize kobako crates versions

## [0.15.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.14.0...kobako-transport-v0.15.0) (2026-09-13)


### Features

* **spec:** declare the bytes both sides must already agree on ([3875755](https://github.com/elct9620/kobako/commit/3875755999550511837808dcd24a25086bedc926))

## [0.14.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.13.1...kobako-transport-v0.14.0) (2026-08-06)


### Features

* **transport:** let a guest block's exception continue as itself ([c8b1de7](https://github.com/elct9620/kobako/commit/c8b1de7154336fab8fa20c0d7a5b3baaad11d551))
* **transport:** separate a failed exchange from a failed Service ([fb92515](https://github.com/elct9620/kobako/commit/fb92515fc76ffebbb8491b525d53b1725cf97dd0))


### Bug Fixes

* **wire:** let a Fault reader survive what it predates ([eeabfb7](https://github.com/elct9620/kobako/commit/eeabfb7aa4de3d08852ca1b41517b924d72a7312))

## [0.13.1](https://github.com/elct9620/kobako/compare/kobako-transport-v0.13.0...kobako-transport-v0.13.1) (2026-07-30)


### Miscellaneous Chores

* **kobako-transport:** Synchronize kobako crates versions

## [0.13.0](https://github.com/elct9620/kobako/compare/kobako-transport-v0.12.0...kobako-transport-v0.13.0) (2026-07-29)


### ⚠ BREAKING CHANGES

* **runtime:** mark the sets that grow, and say why the closed ones do not
* **transport:** let every envelope spell its success arm the same way
* **transport:** name the core envelope's types after what they carry
* **wire:** carry a Reply's fault arm on the envelope
* **transport:** split the invocation module along the line its doc draws

### Features

* **runtime:** mark the sets that grow, and say why the closed ones do not ([1be2449](https://github.com/elct9620/kobako/commit/1be24492961e2c2a3a317f784cc2f20ae584dcbf))
* **transport:** add kobako-transport, one implementation of the envelope ([23f2401](https://github.com/elct9620/kobako/commit/23f240111a4c59e8f521bec911f9cf1cd7287744))
* **transport:** give the ABI's fixed values one definition each ([94754ec](https://github.com/elct9620/kobako/commit/94754ecb538286077b6b58d90504b458ac0e4a2c))
* **wire:** carry a Reply's fault arm on the envelope ([0bce850](https://github.com/elct9620/kobako/commit/0bce850b3416696e92ae6ee12c353c4c21c8e583))


### Bug Fixes

* **wire:** keep the ABI at 3, which no release has shipped ([2b301b7](https://github.com/elct9620/kobako/commit/2b301b777384c0edf79426805cfb1cc08688aa95))


### Code Refactoring

* **transport:** let every envelope spell its success arm the same way ([df595e0](https://github.com/elct9620/kobako/commit/df595e08097af9e3e0a0c5ed52a4a6f854eb21dc))
* **transport:** name the core envelope's types after what they carry ([b44de65](https://github.com/elct9620/kobako/commit/b44de6502953826c567d4ef8a594561479f50c1d))
* **transport:** split the invocation module along the line its doc draws ([4d3a2d3](https://github.com/elct9620/kobako/commit/4d3a2d3060167d71a807e203688186740fd1485b))
