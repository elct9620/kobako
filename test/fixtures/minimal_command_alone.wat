;; A preview1 command: a core module exporting `_start` and no downcall, as a
;; preview1 toolchain builds a program. It copies `note.txt`, opened beneath
;; the first preopen, to its standard output, and exits with the errno of an
;; open the host refuses. It imports no `preamble` and states no ABI version.
(module
  (import "wasi_snapshot_preview1" "path_open"
    (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_read"
    (func $read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write"
    (func $write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
  (memory (export "memory") 1)

  (data (i32.const 8) "note.txt")
  ;; The iovec at 16 naming the 64 bytes at 128.
  (data (i32.const 16) "\80\00\00\00\40\00\00\00")

  ;; The opened descriptor lands at 32, and each count at 36.
  (func (export "_start")
    (local $errno i32)
    (local.set $errno (call $open
      (i32.const 3) (i32.const 0) (i32.const 8) (i32.const 8)
      (i32.const 0) (i64.const 2) (i64.const 2) (i32.const 0) (i32.const 32)))
    (if (local.get $errno) (then (call $exit (local.get $errno))))
    (drop (call $read (i32.load (i32.const 32)) (i32.const 16) (i32.const 1) (i32.const 36)))
    (i32.store (i32.const 20) (i32.load (i32.const 36)))
    (drop (call $write (i32.const 1) (i32.const 16) (i32.const 1) (i32.const 36)))))
