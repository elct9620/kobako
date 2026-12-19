# frozen_string_literal: true

# Which build of the Guest Binaries the suite drives, for a scenario whose
# answer a WASI 0.2 build gives where a preview1 build answers otherwise.
module GuestBuild
  module_function

  # Whether the suite drives the Guest Binaries built for WASI 0.2.
  def wasip2?
    TestPaths::GUEST_DIR.last == "wasip2"
  end

  # The class a script rescues for an open past its open-file cap: EMFILE,
  # which a WASI 0.2 build reads as EIO, as WASI 0.2 names no code for it.
  def open_file_cap_refusal
    wasip2? ? Errno::EIO : Errno::EMFILE
  end
end
