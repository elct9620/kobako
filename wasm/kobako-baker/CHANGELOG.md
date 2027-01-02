# Changelog

## [0.28.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.27.0...kobako-baker-v0.28.0) (2027-01-02)


### Bug Fixes

* **deps:** bump the rust-deps group across 2 directories with 3 updates ([#226](https://github.com/elct9620/kobako/issues/226)) ([e20fc88](https://github.com/elct9620/kobako/commit/e20fc8825827146a53a00545207cc421d91f1d7c))

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.26.0...kobako-baker-v0.27.0) (2026-12-28)


### ⚠ BREAKING CHANGES

* every crate needs Rust 1.100 or later.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))


### Bug Fixes

* **deps:** take wasmtime 51.0.2 ([#181](https://github.com/elct9620/kobako/issues/181)) ([dac8a76](https://github.com/elct9620/kobako/commit/dac8a766d24b565d40a1162dfd37dc2bfe036ffe))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))

## [0.26.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.25.0...kobako-baker-v0.26.0) (2026-12-17)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.25.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.24.0...kobako-baker-v0.25.0) (2026-12-11)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.24.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.23.1...kobako-baker-v0.24.0) (2026-12-08)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.23.1](https://github.com/elct9620/kobako/compare/kobako-baker-v0.23.0...kobako-baker-v0.23.1) (2026-12-07)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.23.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.22.0...kobako-baker-v0.23.0) (2026-12-06)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.22.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.21.0...kobako-baker-v0.22.0) (2026-11-27)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.21.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.20.0...kobako-baker-v0.21.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **transport:** a Guest Binary built against ABI 5 is refused at construction. Rebuild it against kobako-core, whose export_guest! emits the new names. kobako-transport drops ABI_VERSION as a u32, FRAME_LEN_SIZE, MAX_FRAME_LEN, pack_ptr_len, and unpack_ptr_len, and names the ABI through ABI_VERSION ("0.6.0"), GUEST_INTERFACE, HOST_INTERFACE, DOWNCALL, UPCALL, and PREAMBLE. kobako-core drops alloc; answer returns the return area's address.

### Features

* **transport:** carry the Guest ABI in the Canonical ABI's core shape ([34b9560](https://github.com/elct9620/kobako/commit/34b956001a05e15fe29febd7098b2ceb054e1bab))

## [0.20.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.19.0...kobako-baker-v0.20.0) (2026-11-07)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.19.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.18.0...kobako-baker-v0.19.0) (2026-10-26)


### Bug Fixes

* **wasmtime:** require wasmtime 49.0.4 for the aarch64 br_table fix ([390e30b](https://github.com/elct9620/kobako/commit/390e30ba51ed4175820f2bb230e3ad5b0ad1e9a5))
* **wasmtime:** take wasmtime 49.0.3 for its sandbox advisories ([7672592](https://github.com/elct9620/kobako/commit/76725923cac50473c7e3a21cc5121e3cbba0cba5))

## [0.18.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.17.0...kobako-baker-v0.18.0) (2026-10-13)


### ⚠ BREAKING CHANGES

* **transport:** the ABI version is 4, so a Guest Binary built for ABI 3 is refused at Sandbox construction. kobako_core::export_guest! emits __kobako_downcall in place of __kobako_eval, __kobako_run, __kobako_yield_to_block and __kobako_take_outcome, and the host import is __kobako_upcall. kobako_core::abi::{take_outcome, write_outcome, write_reply, decode_run} are replaced by serve and answer, and the frames module is no longer public. Reply, YieldReply and Outcome gain an Unsupported arm and take their tags from the shared registry, and kobako_core::DispatchError and kobako::YieldError gain an Unsupported arm. A yield to a guest without block support raises Kobako::UnsupportedError at the Service's yield instead of failing the invocation as a trap.

### Features

* **transport:** carry each operation as a tag on one channel per direction ([c7d574b](https://github.com/elct9620/kobako/commit/c7d574b59a42e58632f2bdc46cc9a8e4c7ac6121)), closes [#73](https://github.com/elct9620/kobako/issues/73)

## [0.17.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.16.0...kobako-baker-v0.17.0) (2026-09-20)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.16.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.15.0...kobako-baker-v0.16.0) (2026-09-15)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.15.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.14.0...kobako-baker-v0.15.0) (2026-09-13)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.14.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.13.1...kobako-baker-v0.14.0) (2026-08-06)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.13.1](https://github.com/elct9620/kobako/compare/kobako-baker-v0.13.0...kobako-baker-v0.13.1) (2026-07-30)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.13.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.12.0...kobako-baker-v0.13.0) (2026-07-29)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.12.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.11.0...kobako-baker-v0.12.0) (2026-07-24)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.11.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.10.2...kobako-baker-v0.11.0) (2026-07-19)


### Miscellaneous Chores

* release the guest crates at 0.11.0 ([83391c1](https://github.com/elct9620/kobako/commit/83391c15a2bd7b162495e851ad1603a047b0cf0e))

## [0.10.2](https://github.com/elct9620/kobako/compare/kobako-baker-v0.10.1...kobako-baker-v0.10.2) (2026-07-18)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.10.1](https://github.com/elct9620/kobako/compare/kobako-baker-v0.10.0...kobako-baker-v0.10.1) (2026-07-17)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.10.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.9.0...kobako-baker-v0.10.0) (2026-07-12)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.9.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.8.0...kobako-baker-v0.9.0) (2026-07-11)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.8.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.7.0...kobako-baker-v0.8.0) (2026-07-08)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.7.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.6.1...kobako-baker-v0.7.0) (2026-07-03)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.6.1](https://github.com/elct9620/kobako/compare/kobako-baker-v0.6.0...kobako-baker-v0.6.1) (2026-07-02)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako crates versions

## [0.6.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.5.2...kobako-baker-v0.6.0) (2026-06-26)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako guest crates versions

## [0.5.2](https://github.com/elct9620/kobako/compare/kobako-baker-v0.5.1...kobako-baker-v0.5.2) (2026-06-24)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako guest crates versions

## [0.5.1](https://github.com/elct9620/kobako/compare/kobako-baker-v0.5.0...kobako-baker-v0.5.1) (2026-06-14)


### Miscellaneous Chores

* **kobako-baker:** Synchronize kobako guest crates versions

## [0.5.0](https://github.com/elct9620/kobako/compare/kobako-baker-v0.4.1...kobako-baker-v0.5.0) (2026-06-12)


### Features

* **guest:** bake the canonical boot state and instantiate per invocation (B-49) ([ee9ae6e](https://github.com/elct9620/kobako/commit/ee9ae6e09eab30f54dba0eeec00a5a2c80da819f))
