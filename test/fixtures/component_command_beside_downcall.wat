;; A component exporting `wasi:cli/run` beside its downcall. The downcall
;; answers a nil Result and the `run` traps, so what an invocation ends with
;; shows which one the host entered.
;; The version is the one in the export name; update it by hand on a bump,
;; same as `minimal_abi_ok.wat`.
(component
  (core module $guest
    (memory (export "memory") 1)
    ;; The nil Result, the ok tag 0x10 then nil 0xc0, and the return area at
    ;; 992 naming it.
    (data (i32.const 8) "\10\c0")
    (data (i32.const 992) "\08\00\00\00\02\00\00\00")
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 4096))
    (func (export "downcall") (param i32 i32) (result i32) (i32.const 992))
    (func (export "run") (result i32) (unreachable)))
  (core instance $guest (instantiate $guest))

  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $guest "memory")) (realloc (core func $guest "realloc"))))
  (func $run (result (result)) (canon lift (core func $guest "run")))
  (instance $abi (export "downcall" (func $downcall)))
  (instance $command (export "run" (func $run)))
  (export "kobako:abi/guest@0.6.0" (instance $abi))
  (export "wasi:cli/run@0.2.12" (instance $command)))
