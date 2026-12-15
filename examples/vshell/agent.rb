# frozen_string_literal: true

require "ruby_llm"

module VshellHost
  # The model's side: a chat whose one tool is the shell, as just-bash's
  # bash-tool hands a model its shell. Each line you type is a request to
  # the model; each command it runs goes through the same Session.
  module Agent
    # The shell's own help follows, so the model reads the same command
    # list a person does.
    INSTRUCTIONS = <<~PROMPT
      You explore a project through the bash tool. It runs one command line
      in a shell over /workspace, with no variables or globs. The working
      directory carries over between calls. Answer from what the commands
      show. The shell answers these:

    PROMPT

    # The most of a stream handed back to the model, so one large file
    # cannot fill its context.
    OUTPUT_LIMIT = 16_000

    # The shell as a RubyLLM tool.
    class Bash < RubyLLM::Tool
      description "Run one bash-like command line in the sandboxed shell; answers stdout, stderr, and exit_code."
      parameter :command, type: :string, description: "The command line, e.g. grep -rn TODO . | head"

      def self.tool_name = "bash"

      def initialize(session)
        super()
        @session = session
      end

      def execute(command:)
        result = @session.run(command)
        warn(Paint.call("$ #{command}  # exit #{result.exit_code}", :dim))
        { stdout: clip(result.stdout), stderr: clip(result.stderr), exit_code: result.exit_code }
      end

      private

      def clip(text)
        text.size > OUTPUT_LIMIT ? "#{text[0, OUTPUT_LIMIT]}\n[truncated #{text.size - OUTPUT_LIMIT} chars]" : text
      end
    end

    def self.run(session)
      chat = build_chat(session)
      puts "vshell agent — model=#{chat.model.id}; #{Paint.call("exit", :bold)} quits"
      while (line = Reline.readline(Paint.call("you> ", :bold, :green), true))
        break if line.strip == "exit"
        next if line.strip.empty?

        puts "#{Paint.call("assistant>", :bold, :cyan)} #{chat.ask(line).content}"
      end
    end

    def self.build_chat(session)
      RubyLLM.configure do |config|
        config.openai_api_key = ENV.fetch("OPENAI_API_KEY", "dummy")
        base = ENV.fetch("OPENAI_BASE_URL", nil)
        config.openai_api_base = base if base && !base.empty?
        config.log_level = Logger::WARN
      end
      RubyLLM.chat(model: ENV.fetch("OPENAI_DEFAULT_MODEL", "gpt-5.4-mini"), provider: :openai,
                   protocol: :chat_completions, assume_model_exists: true)
             .with_instructions(INSTRUCTIONS + session.run("help").stdout)
             .with_tools(Bash.new(session))
    end
  end
end
