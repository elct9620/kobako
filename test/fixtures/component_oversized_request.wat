;; A component whose dispatch sends the host an upcall one byte past the
;; 16 MiB message cap, which the host refuses from its length, before
;; copying it out, and answers with the Fault's message. The real Guest
;; Binary bounds what it sends below the cap.
;; The version is the one in the import and export names; update it by
;; hand on a bump, same as `minimal_abi_ok.wat`.
(component
  (import "kobako:abi/host@0.6.0" (instance $host
    (export "upcall" (func (param "request" (list u8)) (result (list u8))))))

  ;; 257 pages hold the 16 MiB + 1 request at 4096.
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
    (func (export "downcall") (param i32 i32) (result i32)
      (local $reply i32)
      ;; The host names its Reply in the return area at 984.
      (call $upcall (i32.const 4096) (i32.const 0x01000001) (i32.const 984))
      ;; A Fault is tag 0x11, a kind byte, then its message as a u32
      ;; big-endian length and the text. Overwriting the first two bytes
      ;; with the ok tag 0x10 and msgpack's str 32 marker 0xdb turns it into
      ;; a Result whose value is that message.
      (local.set $reply (i32.load (i32.const 984)))
      (i32.store8 (local.get $reply) (i32.const 0x10))
      (i32.store8 (i32.add (local.get $reply) (i32.const 1)) (i32.const 0xdb))
      (i32.const 984)))
  (core instance $guest (instantiate $guest
    (with "libc" (instance $libc))
    (with "host" (instance $host_core))))

  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
