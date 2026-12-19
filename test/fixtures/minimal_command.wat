;; A preview1 command: a core module exporting `_start` beside the downcall,
;; as wasi-libc's command entry builds one. Its `_start` writes `go` and its
;; every downcall `hi` to its standard output, and the downcall answers a nil
;; Result. The real Guest Binary is a component, so no script can build one.
;;
;; The version is the one in the export name; update it by hand on a bump,
;; same as `minimal_abi_ok.wat`.
(module
  (import "wasi_snapshot_preview1" "fd_write"
    (func $write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)

  ;; The nil Result: the ok tag 0x10, then nil 0xc0.
  (data (i32.const 8) "\10\c0")
  (data (i32.const 16) "hi")
  (data (i32.const 18) "go")
  ;; The iovecs at 24 and 40 naming the two bytes at 16 and at 18.
  (data (i32.const 24) "\10\00\00\00\02\00\00\00")
  (data (i32.const 40) "\12\00\00\00\02\00\00\00")
  ;; The return area at 992 naming the nil Result at 8.
  (data (i32.const 992) "\08\00\00\00\02\00\00\00")

  ;; Each reservation takes fresh room past the first page, so the preview1
  ;; adapter's state lands on nothing the module reads or writes.
  (global $next (mut i32) (i32.const 65536))
  (func (export "cabi_realloc") (param i32 i32) (param $align i32) (param $size i32) (result i32)
    (local $at i32)
    (local.set $at (i32.and
      (i32.add (global.get $next) (i32.sub (local.get $align) (i32.const 1)))
      (i32.sub (i32.const 0) (local.get $align))))
    (global.set $next (i32.add (local.get $at) (local.get $size)))
    (if (i32.gt_u (global.get $next) (i32.shl (memory.size) (i32.const 16)))
      (then (drop (memory.grow (i32.sub
        (i32.shr_u (i32.add (global.get $next) (i32.const 65535)) (i32.const 16))
        (memory.size))))))
    (local.get $at))

  (func (export "_start")
    (drop (call $write (i32.const 1) (i32.const 40) (i32.const 1) (i32.const 32))))

  (func (export "kobako:abi/guest@0.6.0#downcall") (param i32 i32) (result i32)
    (drop (call $write (i32.const 1) (i32.const 24) (i32.const 1) (i32.const 32)))
    (i32.const 992)))
