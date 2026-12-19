# frozen_string_literal: true

require "test_helper"

require_relative "../../tasks/support/wasm"

# A Guest Binary build aborts when what it baked is no binary of the WASI
# target it built for: a preview1 build answers a core module, and a WASI
# 0.2 build a component that names no preview1 import, the preview1
# adapter's included.
class TestGuestTarget < Minitest::Test
  MODULE = "#{KobakoWasm::MODULE_PREAMBLE}#{KobakoWasm::PREVIEW1_MODULE}".b
  COMPONENT = "#{KobakoWasm::COMPONENT_PREAMBLE}kobako:abi/guest".b

  def test_a_preview1_build_takes_a_core_module_and_refuses_a_component
    assert_nil KobakoWasm::WASIP1.mismatch(MODULE), "a preview1 Guest Binary is a core module importing preview1"
    assert_match(/preamble/, KobakoWasm::WASIP1.mismatch(COMPONENT),
                 "a preview1 build that answers a component must abort")
  end

  def test_a_wasi_0_2_build_takes_a_component_and_refuses_a_core_module
    assert_nil KobakoWasm::WASIP2.mismatch(COMPONENT), "a WASI 0.2 Guest Binary is a component"
    assert_match(/preamble/, KobakoWasm::WASIP2.mismatch(MODULE),
                 "a WASI 0.2 build that answers a core module must abort")
  end

  def test_a_wasi_0_2_build_refuses_a_component_still_importing_preview1
    wrapped = "#{COMPONENT}#{KobakoWasm::PREVIEW1_MODULE}".b

    assert_match(/#{KobakoWasm::PREVIEW1_MODULE}/o, KobakoWasm::WASIP2.mismatch(wrapped),
                 "a WASI 0.2 build whose component still imports preview1 must abort")
  end
end
