;; A Guest Binary built as a component whose downcall is lifted with a
;; post-return, the component's own form of `minimal_post_return.wat`.
(component
  (core module $guest
    (memory (export "memory") 1)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) unreachable)
    (func (export "downcall") (param i32 i32) (result i32) (i32.const 0))
    (func (export "free") (param i32)))
  (core instance $guest (instantiate $guest))
  (func $downcall (param "request" (list u8)) (result (list u8))
    (canon lift (core func $guest "downcall")
      (memory (core memory $guest "memory")) (realloc (core func $guest "realloc"))
      (post-return (core func $guest "free"))))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
