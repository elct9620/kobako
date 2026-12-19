;; Minimal wasm32 module whose run opens `data` beneath the first preopen
;; once, so a mount there hears the flood begin, then fills its 64 MiB memory
;; with entropy over and over, never answering; only a deadline ends it.
;; The version is the one in the export name; update it by hand on a bump.
(module
  (import "wasi_snapshot_preview1" "path_open"
    (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "random_get" (func $random (param i32 i32) (result i32)))
  (memory (export "memory") 1024)
  (data (i32.const 700) "data")
  ;; Each reservation takes fresh room past the 64 MiB the flood fills, so
  ;; the preview1 adapter's state lands on nothing the module writes.
  (global $next (mut i32) (i32.const 67108864))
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
  (func (export "kobako:abi/guest@0.6.0#downcall") (param i32 i32) (result i32)
    ;; O_DIRECTORY with fd_read; what it answers plays no part.
    (drop (call $open (i32.const 3) (i32.const 0) (i32.const 700) (i32.const 4)
      (i32.const 2) (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 128)))
    (loop $again
      (drop (call $random (i32.const 0) (i32.const 67108864)))
      (br $again))
    (i32.const 0)))
