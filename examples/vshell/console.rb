# frozen_string_literal: true

# What a person at a terminal sees: colours, the line as it is typed, and
# Tab completion.
module VshellHost
  # Colour, off when the output is no terminal or NO_COLOR is set, so piped
  # output carries no escape codes.
  module Paint
    CODES = { bold: 1, dim: 2, red: 31, green: 32, yellow: 33, blue: 34, magenta: 35, cyan: 36 }.freeze

    def self.call(text, *styles)
      return text unless enabled?

      "\e[#{styles.map { |style| CODES.fetch(style) }.join(";")}m#{text}\e[0m"
    end

    def self.enabled?
      $stdout.tty? && !ENV.key?("NO_COLOR")
    end
  end

  # Colours a command line as it is typed: a command the shell knows in
  # green and one it does not in red, operators in magenta, quoted text in
  # yellow. It splits as the guest's Lexer does, closely enough to colour.
  class Highlighter
    TOKEN = /'[^']*'?|"(?:\\.|[^"\\])*"?|&&|\|\||>>|[|;<>]|\s+|(?:\\.|[^\s'"|;<>&])+|./

    def initialize(commands)
      @commands = commands
    end

    # Reline also passes complete:, which colouring has no use for.
    def call(text, **)
      expect_command = true
      text.scan(TOKEN).map do |token|
        painted, expect_command = paint(token, expect_command)
        painted
      end.join
    end

    private

    # The token coloured, and whether the next word starts a command.
    def paint(token, expect_command)
      case token
      when /\A\s+\z/ then [token, expect_command]
      when /\A(?:&&|\|\||[|;])\z/ then [Paint.call(token, :magenta), true]
      when /\A(?:>>|[<>])\z/ then [Paint.call(token, :magenta), false]
      when /\A['"]/ then [Paint.call(token, :yellow), false]
      else [expect_command ? command(token) : token, false]
      end
    end

    def command(word)
      Paint.call(word, @commands.include?(word) || word == "exit" ? :green : :red)
    end
  end

  # Tab completion: a command's name where one is expected, a path
  # anywhere else. Paths come from the shell itself, so they include what
  # was written in memory and follow its working directory.
  class Completer
    def initialize(session, commands)
      @session = session
      @commands = commands
    end

    def call(target, preposing = "")
      return @commands.select { |name| name.start_with?(target) } if command_position?(preposing)

      # "src/li" looks in "src/" for names starting "li", and "li" in ".".
      dir, slash, prefix = target.rpartition("/")
      base = "#{dir}#{slash}"
      entries(base.empty? ? "." : base).select { |name| name.start_with?(prefix) }.map { |name| "#{base}#{name}" }
    end

    private

    def command_position?(preposing)
      preposing.strip.empty? || preposing.rstrip.end_with?("|", ";", "&&", "||")
    end

    # The names in +dir+, a directory's with a trailing slash, from ls -al.
    def entries(dir)
      listing = @session.run("ls -al '#{dir.delete("'")}'")
      return [] unless listing.exit_code.zero?

      listing.stdout.lines.filter_map { |line| line[/\A[d-]\s+\d+ (.*)$/, 1] }
    end
  end

  # The terminal: each line goes to the shell; Reline keeps the history,
  # completes on Tab, and colours the line.
  module Terminal
    def self.run(session)
      setup(session)
      puts "vshell — #{Paint.call("help", :bold)} lists the commands, Tab completes, #{Paint.call("exit", :bold)} quits"
      status = 0
      while (line = Reline.readline(prompt(session.cwd, status), true))
        break if line.strip == "exit"
        next if line.strip.empty?

        status = show(session.run(line))
      end
    end

    def self.setup(session)
      commands = session.run("help").stdout.lines.filter_map { |line| line[/\A[a-z]+(?= )/] }
      Reline.completion_proc = Completer.new(session, commands).method(:call)
      Reline.completion_append_character = nil
      Reline.autocompletion = Paint.enabled?
      Reline.output_modifier_proc = Highlighter.new(commands).method(:call) if Paint.enabled?
    end

    # The working directory in blue, and the last status in red when a
    # command failed.
    def self.prompt(cwd, status)
      mark = status.zero? ? "" : Paint.call("[#{status}] ", :red)
      "#{mark}#{Paint.call("vshell", :bold)}:#{Paint.call(cwd, :blue)}$ "
    end

    def self.show(result)
      $stdout.print(result.stdout)
      $stderr.print(Paint.call(result.stderr, :red)) unless result.stderr.empty?
      result.exit_code
    end
  end
end
