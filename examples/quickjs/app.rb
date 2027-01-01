#!/usr/bin/env ruby
# frozen_string_literal: true

# QuickJS demo: the Ruby gem driving a Guest Binary that runs JavaScript.
#
# The lesson this example encodes
# -------------------------------
# The gem drives any artifact that speaks the kobako ABI, so the guest's
# language is the guest's choice. `guest/` replaces the whole mruby guest
# with QuickJS, and everything the host registers reaches it unchanged:
#
#   sandbox.bind("Shop::Catalog", catalog)  ->  Shop.Catalog.find("apple")
#   a returned Product (a Handle)           ->  product.price()
#   a Service taking &blk                   ->  Shop.Catalog.each(p => ...)
#   a Service taking keywords               ->  Shop.Catalog.names.callKwargs({ price_over: 40 })
#   a Service that raises                   ->  catch (e) { e instanceof Kobako.ServiceError }
#   preload + run + ctx.bind                ->  function Quote(...) {...}, per-run Shop.Buyer
#   a Mount                                 ->  fs.readFileSync / fs.writeFileSync
#   console.log                             ->  Execution#stdout
#
# Build the guest first (see README.md), then:
#
#   ruby examples/quickjs/app.rb [path/to/kobako_quickjs.wasm]

require "bundler/inline"

gemfile do
  source "https://rubygems.org"
  gem "kobako", "~> 0.37.0"
end

require "kobako"

# Host objects and the scripts that reach them, nested under Shop so the file
# carries a single top-level constant and reads top-down.
module Shop
  WASM = ARGV.fetch(0) { File.join(__dir__, "guest", "target", "wasm32-wasip2", "release", "kobako_quickjs.wasm") }

  # A host object the wire cannot carry, so the guest holds it as a Handle.
  class Product
    attr_reader :name, :price

    def initialize(name, price)
      @name = name
      @price = price
    end
  end

  # The Service the guest reaches as Shop.Catalog.
  class Catalog
    def initialize(products) = @products = products.to_h { |product| [product.name, product] }
    def find(name) = @products.fetch(name) { raise KeyError, "no product named #{name}" }
    # A block receives wire values only: a Handle crosses as a Service's
    # return value, never as a yield argument.
    def each = @products.each_value.map { |product| yield product.name, product.price }

    # The names of the products whose price is over +price_over+, a keyword
    # the guest passes through callKwargs.
    def names(price_over: 0) = @products.values.select { |product| product.price > price_over }.map(&:name)
  end

  # Who a run acts for, filled per invocation through ctx.bind.
  class Buyer
    attr_reader :name, :member

    def initialize(name, member:)
      @name = name
      @member = member
    end
  end

  # One-shot script: a Handle, a block, keywords, a caught Service error,
  # and console.
  BROWSE = <<~JS
    const apple = Shop.Catalog.find("apple");
    console.log("found", apple.name(), "at", apple.price());

    const prices = Shop.Catalog.each((name, price) => `${name}: ${price}`);
    const pricey = Shop.Catalog.names.callKwargs({ price_over: 40 });

    let missing;
    try {
      Shop.Catalog.find("durian");
    } catch (e) {
      missing = [e.name, e.message, e instanceof Kobako.ServiceError];
    }
    ({ prices, pricey, missing });
  JS

  # Preloaded once, then entered by name with #run. It reads the pricing
  # rules from the mounted directory and writes a receipt beside them.
  QUOTE = <<~JS
    function Quote(item, quantity) {
      const rules = JSON.parse(fs.readFileSync("/data/sample.json", "utf8"));
      const buyer = Shop.Buyer.name();
      const unit = Shop.Catalog.find(item).price();
      const rate = Shop.Buyer.member() ? 1 - rules.discount : 1;
      const total = Math.round(unit * quantity * rate);
      fs.writeFileSync("/data/receipt.txt", `${buyer}: ${quantity} x ${item} = ${total} ${rules.currency}\\n`);
      return { buyer, total, receipt: fs.readFileSync("/data/receipt.txt", "utf8") };
    }
  JS

  # A writable Tmpfs, new for each run, over the host directory, read-only.
  def self.overlay(bind)
    Kobako::Filesystem::Overlay.new(lower: [bind], upper: Kobako::Filesystem::Tmpfs.new)
  end
end

abort "#{Shop::WASM} is missing; build the guest first (see README.md)" unless File.exist?(Shop::WASM)

data = Kobako::Filesystem::Bind.new(__dir__)
catalog = Shop::Catalog.new([Shop::Product.new("apple", 30), Shop::Product.new("pear", 45)])

sandbox = Kobako::Sandbox.new(wasm_path: Shop::WASM)
sandbox.bind("Shop::Catalog", catalog)
sandbox.bind("Shop::Buyer") # filled per run
sandbox.mount("/data", data, &->(path, access) { access == :read || path == "/data/receipt.txt" })
sandbox.preload(code: Shop::QUOTE, name: "Quote")

browse = sandbox.eval(Shop::BROWSE)

puts "quickjs demo — JavaScript in the kobako sandbox, Services from Ruby"
puts
puts "eval — Services, a Handle, a block, keywords, a caught Service error:"
puts "  stdout  : #{browse.stdout.inspect}"
puts "  prices  : #{browse.value["prices"].inspect}"
puts "  over 40 : #{browse.value["pricey"].inspect}"
puts "  missing : #{browse.value["missing"].inspect}"
puts
puts "run — a preloaded Quote, one buyer per invocation, files through a Mount:"
[Shop::Buyer.new("alice", member: true), Shop::Buyer.new("bob", member: false)].each do |buyer|
  quote = sandbox.run(:Quote, "pear", 3) do |ctx|
    ctx.bind("Shop::Buyer", buyer)
    ctx.mount("/data", Shop.overlay(data), access: :read_write)
  end
  puts "  #{buyer.name.ljust(5)} : #{quote.value.inspect}"
end
puts "  receipt.txt on the host: #{File.exist?(File.join(__dir__, "receipt.txt")) ? "written" : "never written"}"
puts
puts "an uncaught error — attributed to the script, not the Service:"
begin
  sandbox.eval("JSON.parse('{')")
rescue Kobako::SandboxError => e
  puts "  #{e.class}: #{e.message}"
end
