;; Minimal wasm32 module that compiles but imports a function neither WASI
;; nor the ABI provides, so it cannot be linked as a component. The ABI
;; surface is otherwise complete, so the link step is the one that refuses it.
(module
  (import "env" "kobako_absent" (func))
  (func (export "kobako:abi/guest@0.6.0#downcall") (param i32 i32) (result i32) (i32.const 0)))
