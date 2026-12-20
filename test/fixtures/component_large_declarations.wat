;; A component whose core module declares a 2 MiB memory and a table of
;; 262144 entries, 2 MiB on a 64-bit host, both past a 1 MiB memory cap: the
;; component counterpart of `minimal_large_declarations.wat`. Its run
;; answers nothing, so it fails past instantiation without a result.
;; The version is the one in the export name; update it by hand on a bump.
(component
  (core module $guest
    (memory (export "memory") 32)
    (table 262144 funcref)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 1024))
    ;; The answer at 0 names no bytes.
    (func (export "downcall") (param i32 i32) (result i32) (i32.const 0)))
  (core instance $guest (instantiate $guest))
  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $guest "memory")) (realloc (core func $guest "realloc"))))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
