# frozen_string_literal: true

require_relative "error"

module Kobako
  module Codec
    # Counts the values a payload holds before the decoder builds any, so a
    # short payload cannot make the host build a large value. Every value
    # takes at least one byte, so a payload no longer than the budget, and
    # holding too few NaNs to charge past it, needs no full count.
    #
    # A payload of a few kilobytes is too short to frame that many NaN
    # keys, so its size alone proves it and none of its bytes is read.
    #
    # A longer one is proven by a scan of every byte for NaNs, while a
    # count costs by value, so a payload of a few long strings is cheaper
    # to count. Which one a payload is stays unknown until it is read, so
    # the choice is a ski rental: count, as renting, until the count has
    # cost what the scan would, then scan, as buying. No such payload then
    # costs more than twice the cheaper of the two.
    #
    # A map key holding a NaN costs one more value for each such key the
    # map already holds, as a Ruby Hash compares it with each: every NaN
    # hashes alike and none is +eql?+ to another.
    #
    # The count stops at the first byte it cannot frame and leaves that
    # payload for the decoder to refuse in its own words.
    module ValueBudget # :nodoc:
      # Marker to the body width of a scalar with no length field.
      SCALARS = {
        0xc0 => 0, 0xc2 => 0, 0xc3 => 0, 0xca => 4, 0xcb => 8,
        0xcc => 1, 0xcd => 2, 0xce => 4, 0xcf => 8,
        0xd0 => 1, 0xd1 => 2, 0xd2 => 4, 0xd3 => 8,
        0xd4 => 2, 0xd5 => 3, 0xd6 => 5, 0xd7 => 9, 0xd8 => 17
      }.freeze
      # Marker to a container's count width and the values each entry holds:
      # two for a map's key and value.
      COUNTS = { 0xdc => [2, 1], 0xdd => [4, 1], 0xde => [2, 2], 0xdf => [4, 2] }.freeze
      # Marker to a str, bin, or ext's length width and type tag width.
      LENGTHS = {
        0xc4 => [1, 0], 0xc5 => [2, 0], 0xc6 => [4, 0],
        0xd9 => [1, 0], 0xda => [2, 0], 0xdb => [4, 0],
        0xc7 => [1, 1], 0xc8 => [2, 1], 0xc9 => [4, 1]
      }.freeze
      UINT = { 1 => "C", 2 => "n", 4 => "N" }.freeze
      private_constant :SCALARS, :COUNTS, :LENGTHS, :UINT

      # A float frame's marker to how its body unpacks.
      FLOAT_FORMATS = { 0xca => "g", 0xcb => "G" }.freeze
      # The start of a float frame whose exponent is all ones, as every NaN's
      # is. A match spans fewer bytes than a float frame, so one that
      # swallows a NaN's marker swallows no other: no payload holds more NaNs
      # than it has matches.
      NAN_PATTERN = /\xca[\x7f\xff][\x80-\xff]|\xcb[\x7f\xff][\xf0-\xff]/n
      # The fewest bytes a NaN key and its value take: a float 32 frame and
      # a one-byte value.
      NAN_ENTRY = 1 + SCALARS.fetch(0xca) + 1
      # The rental's break-even: the bytes the scan reads in the time the
      # count takes for one value, about 230 on CRuby without YJIT. YJIT
      # makes the count cheaper and leaves the scan, a regexp, as it is, so
      # the bound only tightens there.
      SCANNED_BYTES_PER_COUNTED_VALUE = 256
      private_constant :FLOAT_FORMATS, :NAN_PATTERN, :NAN_ENTRY, :SCANNED_BYTES_PER_COUNTED_VALUE

      def self.assert_within(bytes, budget)
        size = bytes.bytesize
        return if size_bounds_within?(size, budget)

        count = Count.new(bytes, budget)
        return if size <= budget &&
                  (count.ends_within?(size / SCANNED_BYTES_PER_COUNTED_VALUE) || scan_bounds_within?(bytes, budget))

        count.run
      end

      # Every value takes at least one byte, so a payload of +size+ bytes
      # holds no more values than that, and each of its NaN keys adds one
      # value for each before it. Its bytes frame no more NaN keys than
      # +nan_keys+.
      def self.size_bounds_within?(size, budget, nan_keys = size / NAN_ENTRY)
        size + (nan_keys * (nan_keys - 1) / 2) <= budget
      end

      # A payload holds no more NaNs than its bytes have NaN-shaped runs,
      # which bounds its NaN keys closer than its size does.
      def self.scan_bounds_within?(bytes, budget)
        size = bytes.bytesize
        size_bounds_within?(size, budget, [size / NAN_ENTRY, bytes.scan(NAN_PATTERN).size].min)
      end

      # One count through +bytes+, walked without recursion so a payload
      # nested past what the decoder allows cannot exhaust the stack first.
      # A count stopped at a limit resumes where it stopped.
      class Count
        # A container still being read: the values it holds directly,
        # whether it is keyed (a map), how many of them were read, how many
        # of its keys held a NaN, and whether anything in it did.
        OpenContainer = Struct.new(:held, :keyed, :read, :nan_keys, :holds_nan)

        # Marker to how a value opening with it is framed: its kind, then a
        # width and what the kind reads beside it.
        STEPS = Array.new(256) do |marker|
          case marker
          when 0x00..0x7f, 0xe0..0xff then [:scalar, 0, 0].freeze
          when 0x80..0x8f then [:fixed, 0, 2].freeze
          when 0x90..0x9f then [:fixed, 0, 1].freeze
          when 0xa0..0xbf then [:scalar, marker & 0x1f, 0].freeze
          when *FLOAT_FORMATS.keys then [:float, SCALARS.fetch(marker), 0].freeze
          when *SCALARS.keys then [:scalar, SCALARS.fetch(marker), 0].freeze
          when *COUNTS.keys then [:counted, *COUNTS.fetch(marker)].freeze
          when *LENGTHS.keys then [:framed, *LENGTHS.fetch(marker)].freeze
          else [:unframable, 0, 0].freeze
          end
        end.freeze
        # The one marker MessagePack never assigns.
        NEVER_USED = 0xc1

        def initialize(bytes, budget)
          @bytes = bytes
          @budget = budget
          @remaining = budget
          @pos = 0
          @open = [] # : Array[OpenContainer]
          @ended = false
        end

        def run
          count_value(@pos) until @ended
        end

        # Count on, stopping once more than +limit+ further values were
        # counted; whether the payload ended first.
        def ends_within?(limit)
          floor = @remaining - limit
          until @ended
            return false if @remaining < floor

            count_value(@pos)
          end
          true
        end

        private

        # Count the value at +pos+ and move past its frame. A value the
        # payload cannot frame, or no value at all, ends the count, left for
        # the decoder to refuse.
        def count_value(pos)
          marker = @bytes.getbyte(pos) || NEVER_USED
          kind, width, beside = STEPS[marker]
          children = step(kind, pos + 1, marker, width, beside) or return @ended = true

          spend(1)
          return close_value(kind == :float && nan?(pos)) unless children.positive?

          @open << OpenContainer.new(children, beside == 2, 0, 0, false)
        end

        # Count a value that ended, and each container it ends, noting once
        # the outermost one did.
        def close_value(holds_nan)
          until @open.empty?
            container = @open.last # : OpenContainer
            charge_key(container) if holds_nan && container.keyed && container.read.even?
            container.holds_nan ||= holds_nan
            container.read += 1
            return unless container.read == container.held

            @open.pop
            holds_nan = container.holds_nan
          end
          @ended = true
        end

        def charge_key(map)
          spend(map.nan_keys)
          map.nan_keys += 1
        end

        def spend(values)
          @remaining -= values
          raise InvalidTypeError, "payload holds more than #{@budget} values" if @remaining.negative?
        end

        def nan?(pos)
          marker = @bytes.getbyte(pos) || 0
          float = @bytes.byteslice(pos + 1, SCALARS.fetch(marker)).to_s.unpack1(FLOAT_FORMATS.fetch(marker))
          float.is_a?(Float) && float.nan?
        end

        # Move past the frame of a value of +kind+ whose body starts at
        # +pos+; the values it holds directly, or nil for a kind the payload
        # cannot frame. A container holds +beside+ values per entry, and a
        # str, bin, or ext has a type tag +beside+ bytes wide.
        def step(kind, pos, marker, width, beside)
          case kind
          when :scalar, :float then @pos = pos + width
          when :framed then @pos = pos + width + beside + uint(pos, width)
          else return step_container(kind, pos, marker, width, beside)
          end
          0
        end

        def step_container(kind, pos, marker, width, per)
          @pos = pos + width
          case kind
          when :fixed then (marker & 0x0f) * per
          when :counted then uint(pos, width) * per
          end
        end

        # A length cut short reads as zero, so the count runs off the end and
        # stops there.
        def uint(pos, width)
          slice = @bytes.byteslice(pos, width).to_s
          return 0 if slice.bytesize < width

          slice.unpack1(UINT.fetch(width)) # : Integer
        end
      end
      private_constant :Count

      private_class_method :size_bounds_within?, :scan_bounds_within?
    end
  end
end
