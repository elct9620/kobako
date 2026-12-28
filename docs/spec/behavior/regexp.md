# Regexp

The pattern object the guest compiles and matches with, and what it refuses to read.

### Purpose

The guest has no regexp support of its own. This capability gives it `Regexp`, `MatchData` and the pattern methods on `String` as ordinary Ruby. Guest code then matches, captures, substitutes and splits inside the sandbox.

A pattern and a match never cross to the host. What crosses is a result: a substring, an index, captures, a map, or `nil`. It crosses as any other return value does.

### CRuby fidelity

The surface is a chosen subset of CRuby's `Regexp` and `MatchData` and the `String` methods around them. It aims to answer common patterns as CRuby does. Within it, behavior is CRuby's unless a scenario states otherwise.

Security, mruby or the matching engine can force a difference. Such a difference stays, and a scenario states it. The matching engine itself stays outside this contract.

The matching engine's own answer stands where only an unusual pattern tells it from CRuby's. Two things matter more than closing that gap. A match finishes in proportion to its text, and the translation stays small enough to trust.

mruby stores the match global as a plain variable. Assigning it cannot refresh the globals that read through it. `Regexp.last_match=` stands in for that assignment, as the mruby regexp gems provide it.

The guest sees exactly these constructs, plus the `String` and `MatchData` members their own features list.

```
Regexp construction    /pattern/imx, Regexp.new(source[, options]), Regexp.compile
Regexp class methods   escape, quote, last_match, last_match=
Regexp instance        match, match?, =~, ===, source, options, casefold?,
                       named_captures, names, inspect, to_s, ==, dup, clone
Regexp constants       IGNORECASE, EXTENDED, MULTILINE
Symbol                 =~, match, match?, [], slice
nil                    =~
match globals          $~, $1..$9, $&, $`, $', $+
errors                 RegexpError
```

The capability comes in two builds. The ASCII build answers what CRuby defines over ASCII alone, such as `\d`, `\w` and `[[:xdigit:]]`. A construct whose CRuby answer reads Unicode data is refused there, not answered narrowed. Case-insensitive matching, a word boundary, a property and most POSIX brackets are such constructs.

The Unicode build follows CRuby's Unicode rules as well. It refuses only what neither the engine nor the translation can express.

The guest has no `Encoding` objects. `Regexp.version` and the switches that turn the match globals off stay out, so the globals are always on. The backtracking bound is sized for matches that are truly unbounded. It is not raised to cover a pattern CRuby still answers.

### Why these scenarios

Matching happens entirely inside the guest, so what is observable is what a pattern answers and what it refuses. Offsets are bytes throughout. The scenarios say so wherever a character count would read the same on ASCII but differ elsewhere.

Text that is not text is refused rather than read as empty. An empty subject reports no match for every pattern, and an empty pattern matches everywhere. So both failures would be silent, and both would be wrong.

The refusal is witnessed at each place such bytes can enter. It is witnessed once more where ordinary text still works. So the boundary is a boundary and not a regression.

Memoizing a compiled pattern is meant to be invisible, so its scenarios assert results rather than timings. They cover distinct objects, options as part of the identity, and correct matching past the memo's capacity.

## Includes

- `test/e2e/regexp/test_regexp*.rb`
- `test/e2e/regexp/test_match_operand.rb`
- `test/e2e/regexp/test_match_globals.rb`
- `test/e2e/regexp/test_match_position.rb`
- `test/e2e/regexp/test_match_block.rb`
- `test/e2e/regexp/test_match_operator.rb`
- `test/e2e/regexp/test_compile_cache.rb`
- `test/e2e/regexp/test_object_copy.rb`
- `test/e2e/regexp/test_pattern_errors.rb`
- `test/e2e/regexp/test_utf8.rb`
- `test/e2e/regexp/test_non_utf8.rb`
- `test/e2e/regexp/test_unicode_gate.rb`
- `test/e2e/regexp/test_carrier_class.rb`
- `wasm/kobako-regexp/src/translate.rs`
- `wasm/kobako-regexp/src/translate/pieces.rs`

## `RX-001` The match operator answers where the match starts

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern against a String with the match operator |
| Then | it answers the byte index of the first match |

## `RX-002` No match is nothing, not a sentinel number

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern that does not occur |
| Then | the match operator answers nothing |

## `RX-003` The predicate answers whether, not where

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a pattern whether it matches a String |
| Then | it answers true |

## `RX-004` Case equality matches for a case expression

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code tests a pattern against a String with case equality |
| Then | it answers true |

## `RX-005` Case equality is false where the pattern does not occur

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code tests a pattern that does not occur with case equality |
| Then | it answers false |

## `RX-006` A pattern remembers the text it was written as

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a pattern's source |
| Then | it answers the text the pattern was written as |

## `RX-007` A case-insensitive pattern says so

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a case-insensitive pattern whether it folds case |
| Then | it answers true |

## `RX-008` A pattern without the case flag says it does not fold case

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a pattern carrying no case flag whether it folds case |
| Then | it answers false |

## `RX-009` Escaping quotes what would otherwise be syntax

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code escapes a String holding pattern metacharacters |
| Then | each metacharacter comes back backslash-quoted |

## `RX-010` Escaping leaves alone what needs no quoting

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code escapes a String holding a slash and a vertical tab |
| Then | the slash stays as it was while the vertical tab is quoted |

## `RX-011` Compiling by name builds the same pattern as writing one

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern from a String and matches with it |
| Then | it answers the matched substring |

## `RX-012` A pattern built at run time captures like any other

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern with a group from a String and matches with it |
| Then | it answers the captured substring |

## `RX-013` An option given at construction takes effect

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern with the case-insensitive option and matches text of the other case |
| Then | it matches |

## `RX-014` The options a pattern reports are the language's bits

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a case-insensitive pattern's options |
| Then | it answers the case-insensitive bit |

## `RX-015` Several options report as their combination

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the options of a pattern carrying two flags |
| Then | it answers those two bits combined |

## `RX-016` A pattern maps each capture name to its group numbers

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the named captures of a pattern with two named groups |
| Then | each name maps to the group numbers carrying it |

## `RX-017` A pattern with no names maps nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the named captures of a pattern with unnamed groups |
| Then | the map is empty |

## `RX-018` A pattern lists its capture names as written

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the names of a pattern with two named groups |
| Then | they come back in declaration order |

## `RX-019` A pattern with no names lists nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the names of a pattern with unnamed groups |
| Then | the list is empty |

## `RX-020` The predicate refuses a subject that is not text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a pattern whether it matches an Integer |
| Then | a type error is raised |

## `RX-021` Matching refuses a subject that is not text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern against an Integer |
| Then | a type error is raised |

## `RX-022` The match operator refuses a subject that is not text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code applies the match operator to an Integer |
| Then | a type error is raised |

## `RX-023` Case equality answers false rather than raising

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code tests a pattern against an Integer with case equality |
| Then | it answers false |

## `RX-024` Nothing is no match, not an empty subject

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern that would match emptiness against nothing |
| Then | it answers nothing |

## `RX-025` The predicate reads nothing as no match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a pattern whether it matches nothing |
| Then | it answers false |

## `RX-026` A Symbol is text enough to match against

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code tests a pattern against a Symbol with case equality |
| Then | it matches that Symbol's name |

## `RX-027` A String matches against a pattern and answers its match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a String against a pattern with capture groups |
| Then | it answers a match carrying the whole match and each capture |

## `RX-029` A String does not match against a value that is no pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a String whether it matches an Integer |
| Then | a type error is raised |

## `RX-030` A numbered global holds its capture

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern with one group |
| When | it reads the first numbered global |
| Then | it holds that group's capture |

## `RX-031` The match global holds the match itself

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern |
| When | it reads the match global |
| Then | it holds that match |

## `RX-032` The whole-match global holds what was matched

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern |
| When | it reads the whole-match global |
| Then | it holds the matched substring |

## `RX-033` The surrounding globals hold what the match sat between

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern inside a longer String |
| When | it reads the before-match and after-match globals |
| Then | they hold the text on either side of the match |

## `RX-034` The last-group global holds the highest group that took part

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern with two groups |
| When | it reads the last-group global |
| Then | it holds the highest-numbered group that matched |

## `RX-035` A pattern with no groups leaves that global empty

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern with no groups |
| When | it reads the last-group global |
| Then | it holds nothing |

## `RX-036` A numbered global follows each iteration of a substitution block

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a block reading the first numbered global |
| Then | each iteration reads its own capture |

## `RX-037` The last match is readable as a value, not only as a global

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern |
| When | it asks the pattern class for the last match, then for a group of it by number and by name |
| Then | it answers that match, and then that group's capture |

## `RX-038` Before anything matched there is no last match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks for the last match before matching anything |
| Then | it answers nothing |

## `RX-039` A saved match can be put back

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that saved one match and then ran another |
| When | it assigns the saved match back and reads it |
| Then | it answers the saved match |

## `RX-040` Putting a match back brings its numbered globals with it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that saved one match and then ran another |
| When | it assigns the saved match back and reads the first numbered global |
| Then | it holds the saved match's capture |

## `RX-041` Clearing the match clears what reads through it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that matched a pattern with one group |
| When | it clears the last match and reads the first numbered global |
| Then | it holds nothing |

## `RX-042` A position starts the search where it says

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern from a byte position past an earlier occurrence |
| Then | it answers the occurrence at or after that position |

## `RX-043` A position past the end matches nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches from a position beyond the subject's end |
| Then | it answers nothing |

## `RX-044` A negative position counts back from the end

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches from a negative position |
| Then | the search starts that far back from the end |

## `RX-045` A negative position past the start matches nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches from a negative position further back than the subject is long |
| Then | it answers nothing |

## `RX-046` A position at the end can still match emptiness

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a zero-width pattern from the subject's length |
| Then | the match begins at that position |

## `RX-047` The predicate finds no match from a position past the end

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks whether a pattern matches from a position beyond the end |
| Then | it answers false |

## `RX-048` Matching hands the match to a block and answers what the block said

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a block |
| Then | the call answers what the block made of the match |

## `RX-049` A block that had nothing to receive is not run

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern that does not occur with a block |
| Then | it answers nothing without running the block |

## `RX-050` A String passes a block through to the pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a String against a pattern with a block |
| Then | the block receives the match |

## `RX-051` A receiver with no match operator refuses it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code applies the match operator with an Integer on the left |
| Then | it raises `NoMethodError` |

## `RX-052` A Symbol on the left matches as its name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a Symbol on the left |
| Then | it answers the byte offset of the match in the Symbol's name |

## `RX-053` A String on the left still matches

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code applies the match operator with a String on the left and a pattern on the right |
| Then | it answers the byte offset of the match |

## `RX-054` A String on the right of a String is not a pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code applies the match operator between two Strings |
| Then | a type error is raised |

## `RX-055` Anything else on the right is asked to match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code applies the match operator with a String on the left and an Integer on the right |
| Then | it raises `NoMethodError`, since the Integer has no match operator |

## `RX-056` Reusing a pattern's engine does not reuse the pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compares two evaluations of the same pattern literal for identity |
| Then | they are distinct objects |

## `RX-057` The same text under different options is a different pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches the same source with and without the case-insensitive option |
| Then | each matches on its own terms |

## `RX-058` More patterns than the memo holds still match correctly

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds and matches a hundred distinct patterns in turn |
| Then | each matches its own subject and no other |

## `RX-059` A pattern matched in a hot loop counts the same either way

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches one literal a thousand times |
| Then | it reports a thousand hits |

## `RX-060` Inspecting shows the source between slashes with its flags

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a case-insensitive pattern |
| Then | it renders the source between slashes followed by its flags |

## `RX-061` A slash in the source is escaped for the rendering

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a pattern whose source holds a slash, bare or escaped, or asks its string form |
| Then | the slash renders escaped once |

## `RX-062` A whitespace control renders as itself

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a pattern whose source holds a newline |
| Then | the newline renders literally |

## `RX-063` Any other control renders as its hexadecimal escape

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a pattern whose source holds an escape control byte |
| Then | it renders as an uppercase hexadecimal escape |

## `RX-064` Multibyte text renders as text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a pattern whose source holds multibyte characters |
| Then | they render unescaped |

## `RX-065` The string form spells out every flag, on or off

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern carrying no flags to a String |
| Then | every flag appears in the disabled block |

## `RX-066` A flag that is on appears on the enabled side

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a case-insensitive pattern to a String |
| Then | that flag appears enabled and the others disabled |

## `RX-067` With every flag on there is nothing to disable

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern carrying every flag to a String |
| Then | the disabled block is omitted |

## `RX-068` An inline group spanning the whole source is lifted into the flags

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern whose whole source is one inline-flag group to a String |
| Then | the inline flag appears in the outer flags |

## `RX-069` A flagless group spanning the whole source is dropped

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern whose whole source is one flagless group to a String |
| Then | the group is dropped and its body kept |

## `RX-070` A lifted flag joins the ones already there

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern with both an inline flag and an outer option to a String |
| Then | both appear in the outer flags |

## `RX-071` A group that does not span the source stays where it is

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern whose inline group covers only part of the source to a String |
| Then | the group renders verbatim inside the body |

## `RX-072` Only the outermost group is lifted

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern whose whole-span group contains another to a String |
| Then | the inner group remains as the body |

## `RX-073` A copied pattern is a working pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code duplicates a pattern and uses the copy |
| Then | the copy carries the source and options and matches |

## `RX-074` Cloning carries the same

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code clones a pattern and uses the clone |
| Then | the clone carries the source and options and matches |

## `RX-075` A copied match carries the whole snapshot

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code duplicates a match and reads the copy |
| Then | the copy carries the groups, the subject and the pattern it came from |

## `RX-076` A pattern that cannot compile fails the invocation

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern from unbalanced source and leaves the failure unrescued |
| Then | it fails as a Sandbox failure |

## `RX-077` A shape that costs dearly still answers over a short subject

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a nested-quantifier backreference against a short subject that does not match |
| Then | it answers nothing rather than failing |

## `RX-078` A match the bound stops fails the invocation

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code runs a match past the engine's bound and leaves the failure unrescued |
| Then | it fails as a Sandbox failure |

## `RX-079` The diagnostic names the pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code rescues a match-time engine failure and reads its message |
| Then | the message names the pattern source |

## `RX-080` The diagnostic does not quote the subject

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code rescues a match-time engine failure and reads its message |
| Then | the message does not carry the subject text |

## `RX-081` A pattern failure is an ordinary error the guest can rescue

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks whether the pattern error class descends from the standard error class |
| Then | it does |

## `RX-082` A multibyte pattern slices multibyte text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a String with a multibyte literal pattern |
| Then | it answers the matching substring |

## `RX-083` Offsets count bytes, not characters

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches inside a String holding multibyte characters |
| Then | it answers the byte offset |

## `RX-084` A multibyte capture survives the crossing to the host

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code returns a multibyte capture as an Array |
| Then | the host receives the substrings unchanged |

## `RX-085` A shorthand class outside a character class is the language's ASCII one

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a non-ASCII digit against a negated digit shorthand |
| Then | it matches |

## `RX-086` The same shorthand inside a character class is the same ASCII one

| Attribute | Value |
| --- | --- |
| relates | `RX-085` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a non-ASCII digit against a negated digit shorthand inside a character class |
| Then | it matches |

## `RX-087` A subject that is not text is refused, not read as empty

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches against a String whose bytes are not text |
| Then | an argument error is raised |

## `RX-088` Substitution refuses a subject that is not text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes within a String whose bytes are not text |
| Then | an argument error is raised |

## `RX-089` A pattern source that is not text is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern from a String whose bytes are not text |
| Then | an argument error is raised |

## `RX-090` A replacement that is not text is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement whose bytes are not text |
| Then | an argument error is raised |

## `RX-091` Escaping refuses a String that is not text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code escapes a String whose bytes are not text |
| Then | an argument error is raised |

## `RX-092` The refusal reaches no further than the bytes that caused it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches against an ordinary text subject |
| Then | it answers the byte offset of the match |

## `RX-093` Without the Unicode build a case-insensitive pattern is refused, not silently narrowed

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code compiles and uses a case-insensitive pattern |
| Then | a pattern error is raised |

## `RX-094` ASCII matching stands without the Unicode build

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code matches an ASCII digit shorthand |
| Then | it answers the matched substring |

## `RX-168` Every pattern is compiled with the anchors the language means

| Step | Statement |
| --- | --- |
| Given | a pattern carrying no options |
| When | it is compiled |
| Then | the line anchors mean what they mean in the language, not what they mean beneath it |

## `RX-169` Each option is carried into the compiled pattern

| Step | Statement |
| --- | --- |
| Given | a pattern carrying each option |
| When | it is compiled |
| Then | each becomes the form the engine beneath reads |

## `RX-170` A shorthand class outside a class is rewritten to its own characters

| Step | Statement |
| --- | --- |
| Given | a pattern carrying each shorthand class |
| When | it is compiled |
| Then | each stands for the characters the language means, not the wider set beneath |

## `RX-171` A shorthand class inside a character class is rewritten to its own characters

| Step | Statement |
| --- | --- |
| Given | a pattern carrying a shorthand class inside a character class |
| When | it is compiled |
| Then | it stands for the same characters it would outside one |

## `RX-172` A negated shorthand inside a character class is left as it was

| Step | Statement |
| --- | --- |
| Given | a pattern carrying a negated shorthand inside a character class |
| When | it is compiled |
| Then | it is left for the engine beneath to read |

## `RX-173` An escaped backslash stays a literal

| Step | Statement |
| --- | --- |
| Given | a pattern carrying an escaped backslash before a shorthand letter |
| When | it is compiled |
| Then | the letter stays a literal rather than becoming a class |

## `RX-174` An escape that is not a shorthand is left untouched

| Step | Statement |
| --- | --- |
| Given | a pattern carrying an escape the rewriting does not name |
| When | it is compiled |
| Then | it crosses unchanged |

## `RX-175` The string form writes its flags in the language's order

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a pattern carrying the multiline and case-insensitive flags to a String |
| Then | the flags are written in multiline, case-insensitive, extended order |

## `RX-176` A match the bound stops is a pattern error the guest can rescue

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code rescues the pattern error around a match past the engine's bound and returns a value |
| Then | the invocation answers that value |

## `RX-181` A Symbol's or nil's match operator takes one operand

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code sends the match operator to a Symbol and to nil with two operands |
| Then | each is refused for its argument count |

## `RX-182` A match's class is the one the capability registered

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code replaces the constant lookup that names classes, then takes a match |
| Then | the match's class is the one the capability registered |

## `RX-183` A name bound over the match class leaves the match alone

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that has bound a non-class value over the match class's name |
| When | guest code takes a match |
| Then | the invocation completes and the match's class is the one the capability registered |

## `RX-184` Inspecting keeps every whitespace control literal

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a pattern whose source holds a tab, vertical tab, form feed, carriage return and newline |
| Then | each renders literally, as the language renders it |

## `RX-185` A whole-source flag group lifts its disabled flags

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code renders a pattern whose whole source is a group enabling one flag and disabling another |
| Then | the outer flags carry both, as the language renders them |

## `RX-186` A pattern that cannot compile is rescuable in the guest

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern that cannot compile and rescues `RegexpError` |
| Then | the rescue receives it |

## `RX-187` A match that finds nothing clears the match global

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code takes a match that finds nothing after one that found something |
| Then | the match global holds nothing |

## `RX-188` A match that finds nothing clears the numbered and special globals

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code takes a match that finds nothing after one that found something |
| Then | the numbered globals and the whole, before and after globals hold nothing |

## `RX-189` A position inside a character starts at its boundary

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches from a byte position inside a multibyte character |
| Then | the search starts at that character's boundary |

## `RX-190` The match family reads a Symbol subject as its name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches, asks the predicate and uses the match operator on a Symbol subject |
| Then | each reads the Symbol as its name, as case equality does |

## `RX-191` The match operator answers nothing for a nil subject

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern against a nil subject |
| Then | it answers nil |

## `RX-192` Case equality answers false for a nil subject

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code uses case equality on nil |
| Then | it answers false |

## `RX-194` A String coerced into a pattern must be text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes using a String pattern whose bytes are not UTF-8 |
| Then | it raises `ArgumentError` |

## `RX-195` A substitution block's answer must be text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | a substitution block answers a String whose bytes are not UTF-8 |
| Then | it raises `ArgumentError` |

## `RX-196` A capture name must be text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match by a capture name whose bytes are not UTF-8 |
| Then | it raises `ArgumentError` |

## `RX-197` The extended flag reports its bit

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the options of a pattern carrying the extended flag |
| Then | they report 2 |

## `RX-198` Two patterns are equal when source and options are

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compares patterns differing in source, in options, or in neither |
| Then | only the pair differing in neither is equal |

## `RX-199` Quoting escapes as escaping does

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code quotes and escapes the same text |
| Then | both answer the same |

## `RX-214` The multiline flag lets the wildcard cross a line break

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | wildcard patterns with the multiline flag written, passed by constant, or absent |
| When | guest code matches each pattern across a line break |
| Then | only the flagged patterns match |

## `RX-215` Only a regexp-capable Guest Binary defines the surface

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary and one over the default Guest Binary |
| When | guest code looks for `Regexp` and `MatchData` on each |
| Then | only the regexp-capable one defines them |

## `RX-216` The variant composing JSON without Unicode refuses case-insensitive patterns

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the Guest Binary composing JSON beside the regexp capability without Unicode |
| When | guest code uses a case-insensitive pattern |
| Then | it raises `RegexpError` |

## `RX-217` A pattern with nothing to backtrack into never reaches the bound

| Attribute | Value |
| --- | --- |
| unverifiable | it holds for every subject, and a test reaches finitely many |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches characters, classes, groups, choices and repeats whose every pass takes text |
| Then | the match never reaches the engine's bound, whatever the subject |

## `RX-218` A deadline interrupts a match still running

| Attribute | Value |
| --- | --- |
| unverifiable | no match is known to outlast a deadline before it reaches the engine's bound |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary, under a deadline |
| When | guest code runs a match that outlasts the deadline without reaching the engine's bound |
| Then | the invocation ends as the deadline's own trap rather than a pattern error |

## `RX-219` A match answers as the language does or refuses

| Attribute | Value |
| --- | --- |
| unverifiable | it holds for every pattern the language answers, and a test reaches finitely many |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code runs a match the language reaches an answer for |
| Then | it answers what the language answers, or raises the pattern error |

## `RX-221` The capability's preserved String methods are not callable from guest code

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code calls one of the capability's `__kobako_`-prefixed String methods directly |
| Then | it raises `NoMethodError` |

## `RX-222` The compile cache is not reachable as a global variable

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code lists the global variables after a match |
| Then | none of them is named after the capability or its compile cache |

## `RX-227` A pattern is built only from a String or another pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern from an Integer, a Symbol and nil |
| Then | each raises `TypeError` under either construction name |

## `RX-228` A pattern built from another keeps its source and options

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern from a case-insensitive pattern, passing a different option alongside |
| Then | the new pattern carries the original's source and options and equals it |

## `RX-229` Escaping takes only a String or a Symbol

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code escapes and quotes an Integer and nil |
| Then | each raises `TypeError` |

## `RX-230` A truthy option that is neither a number nor text makes a pattern case-insensitive

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code passes true, a Float and a Symbol as the option |
| Then | each pattern is case-insensitive |

## `RX-231` A flag string names only the language's letters

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern from a flag string carrying a letter the language lacks |
| Then | it raises `ArgumentError` |

## `RX-233` A String is read as its own characters

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code redefines how a String renders, then matches, scans, builds, escapes and substitutes |
| Then | each reads the Strings it was handed, not their rendering |

## `RX-234` A Symbol is read as its own name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code redefines Symbol rendering, then matches, escapes and locates a group by a Symbol |
| Then | each reads the Symbol's own name, not its rendering |

## `RX-235` Nothing matches on either side of the match operator

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches with nil on the left, and a String against nil |
| Then | both answer nothing |

## `RX-236` A String on the right of a Symbol is not a pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code applies the match operator from a Symbol to a String |
| Then | a type error is raised |

## `RX-238` Escaping takes exactly one text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code escapes and quotes with two arguments |
| Then | each is refused for its argument count |

## `RX-239` The multiline constant carries the language's value

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the multiline flag's constant |
| Then | it is the value the language gives it |

## `RX-242` Escaping a Symbol escapes its name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code escapes and quotes a Symbol |
| Then | the Symbol is escaped by its name |

## `RX-243` A false or nil option leaves a pattern with no option

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code passes false and nil as the option |
| Then | each pattern carries no option |

## `RX-244` Each letter a flag string names becomes its own option

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds patterns from flag strings naming the language's letters |
| Then | each named letter becomes its own option |

## `RX-247` A pattern is built from at most a source and an option

| Attribute | Value |
| --- | --- |
| relates | `RX-238` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern from no argument or from three |
| Then | each is refused for its argument count |

## `RX-248` A pattern matches with a subject and at most a position

| Attribute | Value |
| --- | --- |
| relates | `RX-238`, `RX-181` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a pattern to match with no subject or with three arguments |
| Then | each is refused for its argument count |

## `RX-249` A match position reads as the language reads an Integer

| Attribute | Value |
| --- | --- |
| refines | `RX-042` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches from a Float position, a String position and a nil position |
| Then | the Float counts as its whole part, and the String and nil raise `TypeError` |

## `RX-252` Case equality refuses a subject that is not text

| Attribute | Value |
| --- | --- |
| refines | `RX-087` |
| relates | `RX-023` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code tests case equality against a String whose bytes are not text |
| Then | an argument error is raised |

## `RX-253` A Symbol matches, tests and slices by a pattern as its name does

| Attribute | Value |
| --- | --- |
| relates | `RX-052`, `RX-190` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches, tests and slices a Symbol by a pattern |
| Then | each answers what the Symbol's name answers as a String |

## `RX-254` A Symbol slices by an index as its name does

| Attribute | Value |
| --- | --- |
| relates | `RX-253` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a Symbol by an index and by a start and a length |
| Then | each answers what the Symbol's name answers as a String |

## `RX-255` A nil subject does not excuse a position that is no Integer

| Attribute | Value |
| --- | --- |
| refines | `RX-249` |
| relates | `RX-191` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches nil from a String position |
| Then | it raises `TypeError` |

## `RX-257` A shared name reads the last of its groups that took part

| Attribute | Value |
| --- | --- |
| refines | `RX-096`, `RX-097` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match by a name several groups share |
| Then | it answers the last of those groups that took part |

## `RX-258` Named captures read a shared name the same way

| Attribute | Value |
| --- | --- |
| refines | `RX-104` |
| relates | `RX-257` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the named captures of a match by a shared name |
| Then | that name maps to the last of its groups that took part |

## `RX-259` A match lists a shared name once

| Attribute | Value |
| --- | --- |
| refines | `RX-105` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the names of a match by a shared name |
| Then | each name comes back once, where it was first declared |

## `RX-260` A named backreference expands a shared name per match

| Attribute | Value |
| --- | --- |
| refines | `RX-144` |
| relates | `RX-257` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement naming a name several groups share |
| Then | each match expands the last of those groups that took part |

## `RX-261` A pattern maps a shared name to all its group numbers

| Attribute | Value |
| --- | --- |
| refines | `RX-016` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the named captures of a pattern where groups share a name |
| Then | that name maps to every group carrying it |

## `RX-262` A pattern lists a shared name once

| Attribute | Value |
| --- | --- |
| refines | `RX-018` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the names of a pattern where groups share a name |
| Then | each name comes back once, where it was first declared |

## `RX-263` The match global in a substitution block reads captures by name

| Attribute | Value |
| --- | --- |
| refines | `RX-036` |
| relates | `RX-096`, `RX-257` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a block reading the match global by a capture name |
| Then | each iteration reads its own capture |

## `RX-264` The match globals follow each iteration of a scan block

| Attribute | Value |
| --- | --- |
| relates | `RX-036`, `RX-136` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans with a block reading the match globals |
| Then | each iteration reads its own match |

## `RX-265` Scanning and global substitution leave the last match

| Attribute | Value |
| --- | --- |
| relates | `RX-031` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the match global after a scan or a global substitution |
| Then | it holds the last match found |

## `RX-266` A single substitution leaves the match it replaced

| Attribute | Value |
| --- | --- |
| relates | `RX-031`, `RX-265` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the match global after a single substitution |
| Then | it holds the match that was replaced |

## `RX-267` A scan or substitution that finds nothing clears the match global

| Attribute | Value |
| --- | --- |
| relates | `RX-187` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary, and an earlier match |
| When | guest code scans or substitutes with a pattern that finds nothing |
| Then | the match global is nil |

## `RX-268` A match inside a block stays only after a single substitution

| Attribute | Value |
| --- | --- |
| refines | `RX-265`, `RX-266` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches inside a scan or substitution block, then reads the match global afterwards |
| Then | a scan or global substitution holds its last match, and a single substitution holds the inner match |

## `RX-269` Splitting leaves what its last search found

| Attribute | Value |
| --- | --- |
| relates | `RX-265` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary, and an earlier match |
| When | guest code splits a String by a pattern, with a limit or without one |
| Then | the match global is nil, or the last split where the limit stopped the search. `//` and `/ /` leave it alone, as CRuby splits by neither as a pattern |

## `RX-270` Beside a named group, an unnamed group captures nothing

| Attribute | Value |
| --- | --- |
| relates | `RX-016`, `RX-095` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern mixing named and unnamed groups |
| Then | only the named groups are captured and numbered |

## `RX-271` Beside a named group, a reference by number is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-270` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern with a named group and a reference by number |
| Then | a `RegexpError` is raised |

## `RX-272` A group option the language does not name is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern using an inline option or a `(?P` form outside the language's set |
| Then | a `RegexpError` is raised |

## `RX-273` Only what really opens a group counts as one

| Attribute | Value |
| --- | --- |
| refines | `RX-270` |

| Step | Statement |
| --- | --- |
| Given | a pattern whose comment, class or escape spells a group |
| When | the pattern's groups are counted |
| Then | that spelling counts as no group |

## `RX-274` A backreference by a shared name tries each of its groups

| Attribute | Value |
| --- | --- |
| relates | `RX-257` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a backreference by a name several groups share |
| Then | the text of any of those groups that took part satisfies it |

## `RX-275` A backreference by a shared name settles on the first text that fits

| Attribute | Value |
| --- | --- |
| refines | `RX-274` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | a later part of the pattern fails after that backreference matched |
| Then | the match does not return to try another group |

## `RX-276` A subexpression call by a shared name is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-274` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern calling a name several groups share |
| Then | a `RegexpError` is raised |

## `RX-277` Without the Unicode build a word boundary is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-093`, `RX-216` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code compiles and uses a pattern with a word boundary |
| Then | a pattern error is raised |

## `RX-278` A backspace class stands without the Unicode build

| Attribute | Value |
| --- | --- |
| refines | `RX-277` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code matches a character class holding the backspace escape |
| Then | it answers the backspace |

## `RX-279` The Unicode build answers a word boundary

| Attribute | Value |
| --- | --- |
| relates | `RX-277` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a pattern with a word boundary inside a look-behind |
| Then | it answers the match |

## `RX-280` An inline multiline option means what the multiline flag means

| Attribute | Value |
| --- | --- |
| refines | `RX-169` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern turning multiline on or off inline |
| Then | that option decides whether a dot crosses a newline, and anchors still match per line |

## `RX-281` An inline option holds through the alternatives that follow it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with an inline option before an alternation |
| Then | the option and the text before it hold for each following alternative, until the group closes |

## `RX-282` A condition can ask after a group by name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a condition naming a group |
| Then | the branch follows whether that group took part |

## `RX-283` A condition on a shared name asks only its first group

| Attribute | Value |
| --- | --- |
| refines | `RX-282` |
| relates | `RX-257` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a condition naming a name several groups share |
| Then | the branch follows whether the first of those groups took part |

## `RX-284` A quantifier after an interval repeats that interval

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern where a plus, a star or an interval follows an interval |
| Then | the second quantifier repeats the whole interval rather than modifying it |

## `RX-285` A question mark after a ranged interval makes it lazy

| Attribute | Value |
| --- | --- |
| relates | `RX-284` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern where a question mark follows an interval with two bounds |
| Then | the interval takes as little as it can |

## `RX-286` An interval with no lower bound starts at zero

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with an interval giving only its upper bound |
| Then | it repeats from zero up to that bound |

## `RX-287` A brace that opens no interval is literal

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a brace holding no bound |
| Then | the brace matches itself |

## `RX-288` A look-behind refuses what would need more than its text

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a look-behind holding a backreference, a look-ahead or an atomic group |
| Then | a `RegexpError` is raised |

## `RX-289` A negative look-behind refuses a capture

| Attribute | Value |
| --- | --- |
| relates | `RX-288`, `RX-270` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a negative look-behind holding a group that would capture |
| Then | a `RegexpError` is raised |

## `RX-290` A group name opening with a digit is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern naming a group with a leading digit |
| Then | a `RegexpError` is raised |

## `RX-291` An interval whose upper bound is below its lower is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-284` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern with an interval whose upper bound is below its lower |
| Then | a `RegexpError` is raised |

## `RX-292` Assigning the match global directly leaves its numbered globals behind

| Attribute | Value |
| --- | --- |
| relates | `RX-040` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| Given | guest code that saved one match and then ran another |
| When | it assigns the saved match to the match global and reads the first numbered global |
| Then | it holds the later match's capture |

## `RX-293` A POSIX bracket reads Unicode in the Unicode build

| Attribute | Value |
| --- | --- |
| relates | `RX-085` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a non-ASCII letter against the alphabetic POSIX bracket |
| Then | it matches |

## `RX-294` The Unicode option widens the shorthand classes

| Attribute | Value |
| --- | --- |
| refines | `RX-085` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a non-ASCII letter against the word shorthand under the Unicode option |
| Then | it matches |

## `RX-295` The ASCII option narrows a POSIX bracket to ASCII

| Attribute | Value |
| --- | --- |
| refines | `RX-293` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a non-ASCII letter against the alphabetic POSIX bracket under the ASCII option |
| Then | it does not match |

## `RX-296` The ASCII option reads a word boundary by ASCII word characters

| Attribute | Value |
| --- | --- |
| relates | `RX-279` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a word boundary under the ASCII option between a non-ASCII letter and an ASCII one |
| Then | it matches there |

## `RX-297` Without the Unicode build a class that reads Unicode is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-093`, `RX-277` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code compiles a pattern with an alphabetic POSIX bracket or a shorthand under the Unicode option |
| Then | a pattern error is raised |

## `RX-298` Without the Unicode build an ASCII class still answers

| Attribute | Value |
| --- | --- |
| refines | `RX-297` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code matches a hex digit POSIX bracket, an ASCII-option POSIX bracket and an ASCII-option word boundary |
| Then | each answers the matched substring |

## `RX-299` A property reads the set CRuby gives its name

| Attribute | Value |
| --- | --- |
| relates | `RX-293` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a format character against the graphic property and a dollar sign against the POSIX punctuation property |
| Then | each matches |

## `RX-300` Without the Unicode build an ASCII property still answers

| Attribute | Value |
| --- | --- |
| refines | `RX-298` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built without Unicode support |
| When | guest code matches a hex digit property |
| Then | it answers the matched substring |

## `RX-301` A hex escape in braces is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-272` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern holding a hex escape in braces, in or out of a class |
| Then | a `RegexpError` is raised |

## `RX-302` The absence operator is refused, not answered differently

| Attribute | Value |
| --- | --- |
| relates | `RX-272` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern holding the absence operator in any of its forms |
| Then | a `RegexpError` is raised |

## `RX-303` An octal escape names a character unless the number names a group

| Attribute | Value |
| --- | --- |
| relates | `RX-301` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches octal escapes in and out of a class, and a two-digit escape around that many groups |
| Then | each octal escape names its character, and the escape after that many groups refers to the group |

## `RX-304` A control escape names a control character

| Attribute | Value |
| --- | --- |
| relates | `RX-303` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches control escapes in and out of a class |
| Then | each names the low five bits of its character |

## `RX-305` An escaped letter without a meaning reads as the letter

| Attribute | Value |
| --- | --- |
| relates | `RX-303` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches escaped letters the language gives no meaning, in and out of a class |
| Then | each reads as its letter |

## `RX-306` A braced Unicode escape may name several characters

| Attribute | Value |
| --- | --- |
| relates | `RX-301` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a braced Unicode escape naming two code points, in and out of a class |
| Then | it names both characters |

## `RX-307` A meta escape is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-304` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern holding a meta escape |
| Then | a `RegexpError` is raised |

## `RX-308` A question mark after an exact interval makes it optional

| Attribute | Value |
| --- | --- |
| refines | `RX-285` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern where a question mark follows an interval with one count |
| Then | the interval takes its count or nothing |

## `RX-309` A quantifier on a quantifier folds as the language folds it

| Attribute | Value |
| --- | --- |
| relates | `RX-284` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches patterns that stack two or three quantifiers on one unit |
| Then | each answers what the language folds the stack to |

## `RX-310` A quantified look-around is tried as the quantifier allows

| Attribute | Value |
| --- | --- |
| relates | `RX-309` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches patterns that quantify a look-around |
| Then | each look-around is tried once, or skipped when the quantifier may skip it |

## `RX-311` A backreference level reads one level when nothing recurses

| Attribute | Value |
| --- | --- |
| relates | `RX-271` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches backreferences with a level in a pattern that calls no subexpression |
| Then | level zero reads its group, and any other level matches nothing |

## `RX-312` A backreference level beside a call or a shared name is refused

| Attribute | Value |
| --- | --- |
| refines | `RX-311` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a level backreference in a pattern with a subexpression call, or to a shared name |
| Then | a `RegexpError` is raised |

## `RX-313` An isolated extended option ends with its group, comments included, where CRuby keeps reading comments

| Attribute | Value |
| --- | --- |
| relates | `RX-273`, `RX-281` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern whose group holds an isolated extended option, with a hash sign after the group |
| Then | the hash sign and the text after it read as literal text |

## `RX-314` Case-insensitive text matches across a multi-character fold

| Attribute | Value |
| --- | --- |
| relates | `RX-093` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches case-insensitive text against a character that folds to that text, and the reverse |
| Then | each matches |

## `RX-315` A quantifier takes only the last character of case-insensitive text

| Attribute | Value |
| --- | --- |
| refines | `RX-314` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches case-insensitive text with a quantifier after it against one character folding to that text |
| Then | it does not match |

## `RX-316` A case-insensitive class adds the fold of a character it writes

| Attribute | Value |
| --- | --- |
| refines | `RX-314` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches the text a character folds to against case-insensitive classes holding that character |
| Then | a class writing the character, alone or within a range, matches the whole text. A negated class does not |

## `RX-317` Read case-insensitively, an ASCII class stays within ASCII

| Attribute | Value |
| --- | --- |
| relates | `RX-085`, `RX-316` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a non-ASCII letter that folds to an ASCII one against a case-insensitive ASCII class |
| Then | it does not match |

## `RX-318` Read case-insensitively, a negated case bracket negates before it folds

| Attribute | Value |
| --- | --- |
| relates | `RX-293` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a letter against the case-insensitive negation of the case bracket it belongs to |
| Then | it matches |

## `RX-319` Case-insensitive case brackets fold Latin-1 letters, where CRuby leaves them out

| Attribute | Value |
| --- | --- |
| refines | `RX-318` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a Latin-1 letter against the case-insensitive case bracket of its other case |
| Then | it matches |

## `RX-320` A quantifier on a group holding one quantified unit folds with it

| Attribute | Value |
| --- | --- |
| refines | `RX-309` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches patterns that quantify a non-capturing group holding one quantified unit |
| Then | each answers what the language folds the quantifiers to |

## `RX-321` A case-insensitive negated class refuses every case it names, where CRuby lets one through

| Attribute | Value |
| --- | --- |
| relates | `RX-316` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a lowercase letter against a case-insensitive negated class naming its uppercase form |
| Then | it does not match |

## `RX-322` Case-insensitive text keeps its characters in order, where CRuby matches some reorderings

| Attribute | Value |
| --- | --- |
| refines | `RX-314` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches text whose folds hold the pattern's folds in another order |
| Then | it does not match |

## `RX-323` A case-insensitive look-behind matches the character it names, where CRuby does not

| Attribute | Value |
| --- | --- |
| refines | `RX-314` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches text after a character folding to several, behind a case-insensitive look-behind naming it |
| Then | it matches |

## `RX-324` A word boundary reads Latin-1 numbers as no word characters, where CRuby reads them as word characters

| Attribute | Value |
| --- | --- |
| relates | `RX-279` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches a word boundary between a letter and a superscript digit |
| Then | it matches there |

## `RX-325` A backreference name is read whole, whatever its first character

| Attribute | Value |
| --- | --- |
| refines | `RX-311` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a named backreference whose name is empty or starts with a multibyte character |
| Then | an empty name raises `RegexpError`, and a multibyte one reads its group, with or without a level, as CRuby's does |

## `RX-326` Each quantified unit keeps its own count beside an optional one

| Attribute | Value |
| --- | --- |
| relates | `RX-309` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern that quantifies units on either side of an optional one, as `a+b?a+` or `^.?a?.?$` |
| Then | each unit matches its own count, as CRuby's does. `a+b?a+` does not match `"a"`, and `^.?a?.?$` does not match `"aba"` |

## `RX-327` A lazy unit between two runs of one unit still prefers fewer

| Attribute | Value |
| --- | --- |
| relates | `RX-326` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a pattern with a lazy unit between two greedy runs of one unit, as `a*b*?a*` or `b*a??b*` |
| Then | the lazy unit takes as little as the match allows, as CRuby's does. `a*b*?a*` matches `"a"` in `"ab"`, and `b*a??b*` matches the empty string in `"a"` |

## `RX-328` A block over many matches holds what one takes

| Attribute | Value |
| --- | --- |
| relates | `RX-263`, `RX-264` |

| Step | Statement |
| --- | --- |
| Given | a regexp-capable guest under the default `memory_limit`, and 100 KB of short words |
| When | guest code substitutes and scans it with a block that keeps nothing. Then a block raises partway |
| Then | each finishes, as the text is held once and each match goes with its turn. The exception reaches the script whole |

## `RX-334` No line starts after a final newline

| Attribute | Value |
| --- | --- |
| refines | `RX-168` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches, scans, and substitutes a line start in texts that end in a newline |
| Then | the line start matches before each line and in an empty text, and never at the end of the others |

## `RX-335` The end anchor passes over one final newline

| Attribute | Value |
| --- | --- |
| refines | `RX-168` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches `\Z` against texts ending in no newline, one, and two |
| Then | it matches at the end or before the last newline alone |

## `RX-336` An escaped angle bracket is the bracket

| Attribute | Value |
| --- | --- |
| refines | `RX-305` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches `\<` and `\>` against text with and without the brackets |
| Then | each matches its bracket and no word boundary |

## `RX-337` A case-insensitive class folds what it finally holds

| Attribute | Value |
| --- | --- |
| relates | `RX-316`, `RX-317` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches letters against case-insensitive classes that intersect or nest others |
| Then | a letter matches when either of its cases is in the resulting set |

## `RX-338` A case-insensitive class names no text for a set, where CRuby does for some texts

| Attribute | Value |
| --- | --- |
| relates | `RX-316` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches the text a character folds to against a case-insensitive class holding it through `\W` |
| Then | it does not match |

## `RX-339` A hyphen, a tilde, or an ampersand in a class reads as the language reads it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches classes holding a hyphen at an edge, a doubled hyphen or tilde, or an ampersand |
| Then | a hyphen between two characters spans them, and every other one is itself |

## `RX-340` A set at the end of a range is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-219`, `RX-339` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a class whose range ends in a shorthand or in a nested class |
| Then | it raises `RegexpError`, though CRuby reads a nested one and drops the character before it |

## `RX-341` A blank parts a quantifier from the mark after it, and a comment does not

| Attribute | Value |
| --- | --- |
| relates | `RX-309` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches extended patterns with a blank or a comment between a quantifier and `?` |
| Then | past a blank the mark repeats the quantified unit, and past a comment it makes the quantifier lazy |

## `RX-342` A repeated group keeps its last pass that took text, where CRuby keeps an empty one

| Attribute | Value |
| --- | --- |
| relates | `RX-219` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a repeated group whose own content may be empty, as `(a*)*` |
| Then | the match is what CRuby answers, and the capture is the last text the group took |

## `RX-343` A group that calls itself is refused, not answered differently

| Attribute | Value |
| --- | --- |
| refines | `RX-219` |
| relates | `RX-302`, `RX-311` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a pattern whose group calls itself, directly or through another, or that calls the whole pattern |
| Then | a `RegexpError` is raised, and a call that never comes back to its own group still matches |

## `RX-344` Each field of a split block reads the match that ended it

| Attribute | Value |
| --- | --- |
| relates | `RX-264`, `RX-269` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits by a pattern with a block reading the match global |
| Then | each field sees the match after it, and the last field sees nil |

## `RX-345` A match with nothing to search clears the match globals

| Attribute | Value |
| --- | --- |
| refines | `RX-187`, `RX-188` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary, and an earlier match |
| When | guest code matches `nil`, tests a case against no text, or starts past the end |
| Then | the match, numbered, and special globals hold nothing, as after any miss |

## `RX-346` Substituting in place finds its matches once

| Attribute | Value |
| --- | --- |
| relates | `RX-265`, `RX-266` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code calls `gsub!` or `sub!` with a pattern |
| Then | the String changes and is answered, or `nil` where nothing matched. The match global holds what the method replaced |

## `RX-350` Byte escapes join into the character they spell

| Attribute | Value |
| --- | --- |
| relates | `RX-301`, `RX-303` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches hex or octal escapes that spell a UTF-8 character, in and out of a class |
| Then | they read as that character, and a quantifier repeats it whole. Bytes that spell none raise `RegexpError` |

## `RX-351` A repeat may go on past a pass that takes nothing, where CRuby ends it

| Attribute | Value |
| --- | --- |
| refines | `RX-219` |
| relates | `RX-342` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code repeats a group whose earlier choice may take nothing, as `(?:a?\|b)+` |
| Then | the repeat takes the later choice where it matches, so the match may hold more text than CRuby's. A pattern that backtracks may end as CRuby's does |

## `RX-352` An open interval counts its passes where CRuby may not

| Attribute | Value |
| --- | --- |
| relates | `RX-351` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a group whose first choice takes nothing, repeated `{2,}` |
| Then | the count is met. CRuby drops the count at an empty pass once the group is long |

## `RX-353` A bracket right after an intersection closes the class

| Attribute | Value |
| --- | --- |
| relates | `RX-272` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches `[a&&]` followed by a bracket |
| Then | the class ends at the first bracket and holds nothing |

## `RX-355` Equal patterns name one Hash entry

| Attribute | Value |
| --- | --- |
| relates | `RX-198` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code keys a Hash by a pattern, then reads an equal one and one differing in options |
| Then | the first answers the value and the second answers nothing |

## `RX-356` An option bit the language does not name is dropped

| Attribute | Value |
| --- | --- |
| relates | `RX-014`, `RX-198` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern with such a bit, alone and beside the case flag |
| Then | the pattern reports and compares by the bits the language names |

## `RX-357` A group, condition, or reference the language cannot read is refused

| Attribute | Value |
| --- | --- |
| relates | `RX-219`, `RX-272`, `RX-282` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compiles a condition on a pattern or of three choices, an unclosed name, or a group opening with `*` |
| Then | each raises `RegexpError` |

## `RX-358` A quantifier repeats what takes no text

| Attribute | Value |
| --- | --- |
| relates | `RX-310`, `RX-351` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code repeats an empty group, `\G`, and `\K`, and a look-around holding a group by `{0}` |
| Then | each matches as though written once, and the last captures nothing |

## `RX-360` An exact interval over case-insensitive text folds no several characters

| Attribute | Value |
| --- | --- |
| relates | `RX-314`, `RX-315` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp Guest Binary built with Unicode support |
| When | guest code matches `s{2}` case-insensitively against `ß` |
| Then | it does not match, where CRuby reads the interval as `ss` and matches |

## `RX-361` A hyphen after a nested class is a hyphen

| Attribute | Value |
| --- | --- |
| relates | `RX-339`, `RX-340` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches `[A[x]-Z]` against `-` and against `B` |
| Then | the hyphen alone matches, where CRuby ranges from the character before the nested class |

## `RX-363` A repeat over what may take nothing is matched without backtracking

| Attribute | Value |
| --- | --- |
| refines | `RX-351` |
| relates | `RX-217` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code repeats a group whose earlier choice may take nothing, over text it matches or does not |
| Then | it never reaches the engine's bound, unless the pattern holds what always backtracks |

## `RX-364` Lines matched to a final newline are matched without backtracking

| Attribute | Value |
| --- | --- |
| refines | `RX-334` |
| relates | `RX-217` |

| Step | Statement |
| --- | --- |
| Given | a regexp-capable guest under the default `memory_limit`, and 150 KB of lines ending in a newline |
| When | guest code matches them all by a repeated line, each a line start with text after it |
| Then | the match holds every line and fits the memory |

## `RX-367` A long match may start a line after the final newline

| Attribute | Value |
| --- | --- |
| refines | `RX-334` |
| relates | `RX-364` |

| Step | Statement |
| --- | --- |
| Given | a regexp-capable guest under the default `memory_limit` |
| When | guest code matches more than 8 KiB up to a line start after the text's final newline |
| Then | the match stands as found without backtracking, rather than exhaust the memory. A shorter one starts no line there, as CRuby's does |

## `RX-369` A pattern takes no keyword

| Attribute | Value |
| --- | --- |
| relates | `RX-230` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code builds a pattern with `timeout:`, or a keyword CRuby lacks too |
| Then | it raises `ArgumentError` naming the keyword. CRuby takes `timeout:`; here the invocation's own limits bound a match |

