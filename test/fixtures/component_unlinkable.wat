;; A component that imports a function no host provides beside the ABI's
;; own, the component counterpart of `minimal_unlinkable.wat`. Its downcall
;; is otherwise complete, so the link step is the one that refuses it.
;; The version is the one in the export name; update it by hand on a bump.
(component
  (import "kobako-absent" (func))
  (core module $guest
    (memory (export "memory") 1)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 1024))
    (func (export "downcall") (param i32 i32) (result i32) (i32.const 0)))
  (core instance $guest (instantiate $guest))
  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $guest "memory")) (realloc (core func $guest "realloc"))))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
