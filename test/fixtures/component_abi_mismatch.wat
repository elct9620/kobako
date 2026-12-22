;; A component exporting its downcall under ABI version 9999.0.0, the
;; component counterpart of `minimal_abi_mismatch.wat`: it links, but the
;; host finds no downcall it can call under its own version. The command's
;; `run` beside it is one the host could call, so only the version it states
;; keeps it from running.
(component
  (core module $guest
    (memory (export "memory") 1)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 1024))
    (func (export "downcall") (param i32 i32) (result i32) (i32.const 0))
    (func (export "run") (result i32) (i32.const 0)))
  (core instance $guest (instantiate $guest))
  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $guest "memory")) (realloc (core func $guest "realloc"))))
  (instance $abi (export "downcall" (func $downcall)))
  (func $run (result (result)) (canon lift (core func $guest "run")))
  (instance $command (export "run" (func $run)))
  (export "kobako:abi/guest@9999.0.0" (instance $abi))
  (export "wasi:cli/run@0.2.12" (instance $command)))
