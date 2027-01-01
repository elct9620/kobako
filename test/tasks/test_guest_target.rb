# frozen_string_literal: true

require "test_helper"

require_relative "../../tasks/support/wasm"

# A Guest Binary build aborts when what it baked is no Guest Binary: a
# component that names no preview1 import, the preview1 adapter's included.
class TestGuestTarget < Minitest::Test
  MODULE = "\0asm\x01\0\0\0#{KobakoWasm::PREVIEW1_MODULE}".b
  COMPONENT = "#{KobakoWasm::COMPONENT_PREAMBLE}kobako:abi/guest".b

  def test_a_build_takes_a_component_and_refuses_a_core_module
    assert_nil KobakoWasm.mismatch(COMPONENT), "a Guest Binary is a component"
    assert_match(/component/, KobakoWasm.mismatch(MODULE), "a build that answers a core module must abort")
  end

  def test_a_build_refuses_a_component_still_importing_preview1
    component = "#{COMPONENT}#{KobakoWasm::PREVIEW1_MODULE}".b

    assert_match(/#{KobakoWasm::PREVIEW1_MODULE}/o, KobakoWasm.mismatch(component),
                 "a build whose component still imports preview1 must abort")
  end
end
