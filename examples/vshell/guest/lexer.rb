# frozen_string_literal: true

module Vshell
  # Splits one command line into words and operators, as a POSIX shell's
  # token recognition does: single quotes keep everything, double quotes
  # and a backslash escape one character, and an unquoted operator ends the
  # word before it.
  class Lexer
    OPERATORS = ["&&", "||", ">>", "|", ";", ">", "<"].freeze

    def initialize(line)
      @line = line
      @pos = 0
      @tokens = []
      @word = nil
    end

    # An Array of [:word, String] and [:op, String] pairs.
    def tokens
      step while @pos < @line.size
      finish_word
      @tokens
    end

    private

    def step
      char = @line[@pos]
      if [" ", "\t"].include?(char) then advance_blank
      elsif char == "#" && @word.nil? then @pos = @line.size
      elsif (operator = operator_at) then push_operator(operator)
      else read_word_char(char)
      end
    end

    def advance_blank
      finish_word
      @pos += 1
    end

    def operator_at
      OPERATORS.find { |op| @line[@pos, op.size] == op }
    end

    def push_operator(operator)
      finish_word
      @tokens << [:op, operator]
      @pos += operator.size
    end

    def read_word_char(char)
      @word ||= String.new
      case char
      when "'" then read_single_quoted
      when '"' then read_double_quoted
      when "\\" then read_escape
      else
        @word << char
        @pos += 1
      end
    end

    def read_single_quoted
      close = @line.index("'", @pos + 1) || raise(ArgumentError, "unterminated single quote")
      @word << @line[(@pos + 1)...close]
      @pos = close + 1
    end

    def read_double_quoted
      @pos += 1
      while @pos < @line.size && @line[@pos] != '"'
        @word << (@line[@pos] == "\\" && @pos + 1 < @line.size ? @line[@pos += 1] : @line[@pos])
        @pos += 1
      end
      raise ArgumentError, "unterminated double quote" if @pos >= @line.size

      @pos += 1
    end

    def read_escape
      @word << @line[@pos + 1].to_s
      @pos += 2
    end

    def finish_word
      @tokens << [:word, @word] if @word
      @word = nil
    end
  end
end
