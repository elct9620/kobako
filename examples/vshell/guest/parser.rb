# frozen_string_literal: true

module Vshell
  # Builds a command list from the Lexer's tokens, as a POSIX shell's
  # grammar nests them:
  #
  #   list     = pipeline { ("&&" | "||" | ";") pipeline }
  #   pipeline = command { "|" command }
  #   command  = word { word | ("<" | ">" | ">>") word }
  #
  # A list is an Array of [connector, pipeline], the first connector ";".
  # A command is a Hash of :argv and :redirects, each redirect [op, path].
  class Parser
    CONNECTORS = ["&&", "||", ";"].freeze
    REDIRECTS = ["<", ">", ">>"].freeze

    def initialize(tokens)
      @tokens = tokens
      @pos = 0
    end

    def list
      entries = []
      connector = ";"
      until done?
        entries << [connector, pipeline]
        connector = take_connector
      end
      entries
    end

    private

    def done?
      @pos >= @tokens.size
    end

    def peek
      @tokens[@pos]
    end

    # Whether +token+ ends the command before it: a connector or a pipe.
    def boundary?(token)
      token[0] == :op && (token[1] == "|" || CONNECTORS.include?(token[1]))
    end

    def take_connector
      return ";" if done?

      kind, value = @tokens[@pos]
      raise ArgumentError, "syntax error near '#{value}'" unless kind == :op && CONNECTORS.include?(value)

      @pos += 1
      value
    end

    def pipeline
      commands = [command]
      while peek == [:op, "|"]
        @pos += 1
        commands << command
      end
      commands
    end

    def command
      argv = []
      redirects = []
      while (token = peek) && !boundary?(token)
        @pos += 1
        token[0] == :word ? argv << token[1] : redirects << [token[1], redirect_target(token[1])]
      end
      raise ArgumentError, "syntax error: a command is missing" if argv.empty?

      { argv: argv, redirects: redirects }
    end

    def redirect_target(operator)
      raise ArgumentError, "syntax error near '#{operator}'" unless REDIRECTS.include?(operator)

      kind, value = peek
      raise ArgumentError, "syntax error: '#{operator}' needs a file" unless kind == :word

      @pos += 1
      value
    end
  end
end
