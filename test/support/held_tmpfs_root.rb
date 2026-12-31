# frozen_string_literal: true

# A +Tmpfs+ whose root one sandbox's run holds, from its mount's block, until
# the test fills +@release+, so another run or build waits on it.
module HeldTmpfsRoot
  def setup
    super
    @tmpfs = Kobako::Filesystem::Tmpfs.new
    @release = Thread::Queue.new
  end

  # A thread whose run holds the +Tmpfs+'s root from its mount's block until
  # the release is filled, started once the block holds it.
  def hold_root
    entered = Thread::Queue.new
    holder = Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, gvl: :release)
    holder.mount("/data", @tmpfs, access: :read_write) do |_path, access|
      (entered << true) && @release.pop if access == :read_write
      true
    end
    Thread.new { holder.eval('File.write("/data/a", "1")') }.tap { entered.pop }
  end
end
