;; A component whose downcall is exported under the current ABI version but
;; takes and answers nothing, so it passes the construction-time version
;; check and an invocation finds no downcall it can call.
;; The version is the one in the export name; update it by hand on a bump.
(component
  (core module $guest
    (func (export "downcall")))
  (core instance $guest (instantiate $guest))
  (func $downcall (canon lift (core func $guest "downcall")))
  (instance $abi (export "downcall" (func $downcall)))
  (export "kobako:abi/guest@0.6.0" (instance $abi)))
