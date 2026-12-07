# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # The file and network operations a guest calls, as neither has a
      # counterpart to compare with: a table for what each operation costs,
      # and one for each size, count, or depth it grows with.
      FILES = { "4 KiB" => "4kib", "64 KiB" => "64kib", "1 MiB less 1 KiB" => "1mib-less-1kib" }.freeze
      FILESYSTEM = [
        list("The time of one read of a 4 KiB file.", "Filesystem", "Time per read",
             { "Bind" => "micro/file-read-k20",
               "Bind, each path checked by a policy block" => "micro/file-read-policy-k20",
               "Filesystem written in Ruby" => "micro/file-read-ruby-k20" }),
        grid("The time of one read or one write of a file on a Tmpfs.", "File size", FILES,
             { "Read" => "read", "Write" => "write" }) { |size, way| "micro/file-#{way}-tmpfs-#{size}-k20" },
        list("The time of one read of a 4 KiB file on an Overlay.", "Layers", "Time per read",
             { "1" => "micro/file-read-overlay-1-layer-k20", "4" => "micro/file-read-overlay-4-layers-k20",
               "16" => "micro/file-read-overlay-16-layers-k20" }),
        list("The time of one read of a 4 KiB file in nested directories.", "Path depth",
             "Time per read", [1, 8, 32].to_h { |depth| [depth.to_s, "micro/file-read-depth-#{depth}-k20"] }),
        list("The time of one call of each file operation.", "Operation", "Time per call",
             { "`File.stat` of a file" => "micro/file-stat-k20",
               "Open and close of a file" => "micro/file-open-close-k20" }),
        list("The time of one listing of a directory.", "Entries", "Time per listing",
             { "100" => "micro/dir-children-100-k20", "1000" => "micro/dir-children-1000-k5" })
      ].freeze
      NETWORK = [
        list("The time of one call of each network operation, to a server on the same machine.", "Operation",
             "Time per call",
             { "TCP connection through a network entry" => "micro/connect-k40",
               "UDP echo of one datagram" => "micro/udp-echo-k20",
               "HTTP GET of a small body, new connection" => "micro/http-get-k20",
               "Name lookup, `Network::Mock`" => "micro/lookup-k40" }),
        list("The time of one TCP echo on an open connection.", "Message size",
             "Time per echo",
             { "1 KiB" => "micro/tcp-echo-1kib-k20", "64 KiB" => "micro/tcp-echo-64kib-k20",
               "1 MiB less 1 KiB" => "micro/tcp-echo-1mib-less-1kib-k4" }),
        list("The time of one HTTP GET. kobako checks the request against each allow rule.", "Allow rules",
             "Time per request", [1, 10, 100].to_h { |count| [count.to_s, "micro/http-rules-#{count}-k20"] })
      ].freeze
    end
  end
end
