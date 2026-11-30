# frozen_string_literal: true

module Kobako
  module Bench
    module V2
      # This process's rusage_info_v4 as macOS's proc_pid_rusage answers it,
      # read one field at a time. Elsewhere, and where the call fails, every
      # field is +nil+.
      module Rusage
        # The flavor and its size in bytes, as <sys/resource.h> lays the struct
        # out, with the byte offset of each field read.
        FLAVOR = 4
        SIZE = 304
        RESIDENT_SIZE = 64
        INSTRUCTIONS = 248

        module_function

        # The unsigned 64-bit field at byte +offset+, or +nil+.
        def field(offset)
          return unless proc_pid_rusage

          buffer = Fiddle::Pointer.malloc(SIZE, Fiddle::RUBY_FREE)
          return unless proc_pid_rusage.call(Process.pid, FLAVOR, buffer).zero?

          buffer[offset, 8].unpack1("Q")
        end

        def proc_pid_rusage
          return @proc_pid_rusage if defined?(@proc_pid_rusage)

          @proc_pid_rusage = load_proc_pid_rusage
        end

        def load_proc_pid_rusage
          return unless RUBY_PLATFORM.include?("darwin")

          require "fiddle"
          Fiddle::Function.new(Fiddle.dlopen(nil)["proc_pid_rusage"],
                               [Fiddle::TYPE_INT, Fiddle::TYPE_INT, Fiddle::TYPE_VOIDP], Fiddle::TYPE_INT)
        end
      end
    end
  end
end
