;; A guest whose every downcall opens `dir` beneath the first preopen as a
;; directory, renames `dir` to `moved`, makes another `dir`, then stats
;; `inner` through the descriptor it opened, and answers that stat's
;; errno. The real Guest Binary holds no directory open, so no script can
;; look up through one.
;;
;; The version is the one in the export name; update it by hand on a bump,
;; same as `minimal_abi_ok.wat`.
(module
  (import "wasi_snapshot_preview1" "path_open"
    (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_rename"
    (func $rename (param i32 i32 i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_create_directory"
    (func $mkdir (param i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_filestat_get"
    (func $stat (param i32 i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)

  (data (i32.const 700) "dir")
  (data (i32.const 710) "moved")
  (data (i32.const 720) "inner")

  ;; The return area at 992 naming the two-byte answer at 8.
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

  ;; The answer at 8: the ok tag 0x10, then the errno as a positive fixint.
  (func (export "kobako:abi/guest@0.6.0#downcall") (param i32 i32) (result i32)
    (local $errno i32)
    ;; O_DIRECTORY, every right but none a directory refuses.
    (local.set $errno (call $open (i32.const 3) (i32.const 0) (i32.const 700) (i32.const 3)
      (i32.const 2) (i64.const 0) (i64.const 0x1FFFFFFF) (i32.const 0) (i32.const 128)))
    (if (i32.eqz (local.get $errno))
      (then (local.set $errno (call $rename (i32.const 3) (i32.const 700) (i32.const 3)
        (i32.const 3) (i32.const 710) (i32.const 5)))))
    (if (i32.eqz (local.get $errno))
      (then (local.set $errno (call $mkdir (i32.const 3) (i32.const 700) (i32.const 3)))))
    (if (i32.eqz (local.get $errno))
      (then (local.set $errno (call $stat (i32.load (i32.const 128)) (i32.const 0)
        (i32.const 720) (i32.const 5) (i32.const 256)))))
    (i32.store8 (i32.const 8) (i32.const 0x10))
    (i32.store8 (i32.const 9) (local.get $errno))
    (i32.const 992)))
