;; A component that answers one byte past the 16 MiB message cap. An `eval`
;; answers its dispatch that way; a `run` calls `S#each` with a block and
;; answers the yield that way, then ends with a nil Result. The host refuses
;; each answer from its length, before copying it out.
;; The version is the one in the import and export names; update it by
;; hand on a bump, same as `minimal_abi_ok.wat`.
(component
  (import "kobako:abi/host@0.6.0" (instance $host
    (export "upcall" (func (param "request" (list u8)) (result (list u8))))))

  ;; 257 pages hold the 16 MiB + 1 answer at 4096.
  (core module $libc
    (memory (export "memory") 257)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 2048)))
  (core instance $libc (instantiate $libc))

  (core func $upcall (canon lower (func $host "upcall")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core instance $host_core (export "upcall" (func $upcall)))

  (core module $guest
    (import "libc" "memory" (memory 257))
    (import "host" "upcall" (func $upcall (param i32 i32 i32)))

    ;; The nil Result: the registry's ok tag 0x10, then nil 0xc0.
    (data (i32.const 8) "\10\c0")

    ;; A call upcall to `S#each` with a block and no arguments: tag 0x04, then
    ;; kind 0, target "S", method "each", block flag 1, and the payload `[[], {}]`.
    (data (i32.const 64) "\04\00\00\00\00\01S\00\00\00\04each\01\92\90\80")

    ;; Return areas: at 992 the nil Result, at 1000 16 MiB + 1 bytes at 4096.
    (data (i32.const 992) "\08\00\00\00\02\00\00\00")
    (data (i32.const 1000) "\00\10\00\00\01\00\00\01")

    ;; The request's first byte is its tag: 0x01 eval, 0x02 run, 0x03 yield.
    (func (export "downcall") (param $ptr i32) (param $len i32) (result i32)
      (local $tag i32)
      (local.set $tag (i32.load8_u (local.get $ptr)))
      (if (i32.eq (local.get $tag) (i32.const 0x02))
        (then
          (call $upcall (i32.const 64) (i32.const 19) (i32.const 984))
          (return (i32.const 992))))
      (i32.const 1000)))
  (core instance $guest (instantiate $guest
    (with "libc" (instance $libc))
    (with "host" (instance $host_core))))

  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
