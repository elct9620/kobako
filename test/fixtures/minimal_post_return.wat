;; `minimal_abi_ok.wat` with a `cabi_post_*` export beside its downcall, as a
;; WASI 0.2 toolchain emits one to free the answer once it is read.
(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) unreachable)
  (func (export "kobako:abi/guest@0.6.0#downcall") (param i32 i32) (result i32) (i32.const 0))
  (func (export "cabi_post_kobako:abi/guest@0.6.0#downcall") (param i32)))
