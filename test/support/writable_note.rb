# frozen_string_literal: true

# A sandbox whose guest reads and writes an empty +/data/note.txt+, for the
# e2e tests of what an +IO+ it opens on a file answers.
module WritableNote
  def sandbox
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM)
                   .mount("/data", Kobako::Filesystem::Tmpfs.new("note.txt" => ""), access: :read_write)
  end
end
