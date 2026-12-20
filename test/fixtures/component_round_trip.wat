;; A Guest Binary built as a component whose one dispatch calls `S#each` with
;; a block and answers with what came back. Its yield answers 7 while an
;; `eval` runs and traps while a `run` does, so the host's answer, its
;; re-entry for the yield, and a yield that fails each cross the component
;; boundary. It also asks for the Preamble and traps when it arrives empty,
;; since a test always binds `S`.
;;
;; The memory and the allocator live in their own core module, so the host
;; functions lowered into the guest can name them before the guest exists.
;; The version is the one in the import and export names; update it by
;; hand on a bump, same as `minimal_abi_ok.wat`.
(component
  (import "kobako:abi/host@0.6.0" (instance $host
    (export "upcall" (func (param "request" (list u8)) (result (list u8))))
    (export "preamble" (func (result (list u8))))))

  (core module $libc
    (memory (export "memory") 1)
    ;; A bump allocator above the guest's fixed data.
    (global $next (mut i32) (i32.const 4096))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (global.get $next)
      (global.set $next (i32.add (global.get $next) (local.get 3)))))
  (core instance $libc (instantiate $libc))

  (core func $upcall (canon lower (func $host "upcall")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core func $preamble (canon lower (func $host "preamble")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core instance $host_core
    (export "upcall" (func $upcall))
    (export "preamble" (func $preamble)))

  (core module $guest
    (import "libc" "memory" (memory 1))
    (import "host" "upcall" (func $upcall (param i32 i32 i32)))
    (import "host" "preamble" (func $preamble (param i32)))

    ;; A call upcall to `S#each` with a block and no arguments: tag 0x04, then
    ;; kind 0, target "S", method "each", block flag 1, and the payload `[[], {}]`.
    (data (i32.const 64) "\04\00\00\00\00\01S\00\00\00\04each\01\92\90\80")

    ;; The Yield Reply: the registry's ok tag 0x10, then msgpack 7.
    (data (i32.const 128) "\10\07")

    ;; The return area at 992 naming that Yield Reply.
    (data (i32.const 992) "\80\00\00\00\02\00\00\00")

    ;; 0 while an eval runs (the yield answers), 1 while a run does (it traps).
    (global $yield_traps (mut i32) (i32.const 0))

    ;; The request's first byte is its tag: 0x01 eval, 0x02 run, 0x03 yield.
    (func (export "downcall") (param $ptr i32) (param $len i32) (result i32)
      (local $tag i32)
      (local.set $tag (i32.load8_u (local.get $ptr)))
      (if (i32.eq (local.get $tag) (i32.const 0x03))
        (then
          (if (global.get $yield_traps) (then (unreachable)))
          (return (i32.const 992))))
      (global.set $yield_traps (i32.eq (local.get $tag) (i32.const 0x02)))
      ;; The host names the Preamble in the return area at 976.
      (call $preamble (i32.const 976))
      (if (i32.eqz (i32.load (i32.const 980))) (then (unreachable)))
      ;; The host names its Reply in the return area at 984, and a Reply's ok
      ;; arm is an Outcome's, so that area answers the dispatch as it is.
      (call $upcall (i32.const 64) (i32.const 19) (i32.const 984))
      (i32.const 984)))
  (core instance $guest (instantiate $guest
    (with "libc" (instance $libc))
    (with "host" (instance $host_core))))

  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
