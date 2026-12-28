# Regexp over String

What a String does when a pattern is handed to it — searching, splitting, substituting, and rewriting in place.

### Why these scenarios

A String handed a pattern searches, splits, substitutes or rewrites itself. Each of those takes the same pattern and answers differently, so each is witnessed separately. Where a String argument reaches the same method, the scenario says the ordinary behavior still stands. The pattern surface layers over the language's own rather than replacing it.

Splitting and scanning disagree deliberately about a group that did not take part: splitting drops it, scanning keeps the hole. Both are witnessed on the same pattern, because the contrast is the contract.

Replacement text is a small language of its own. Its scenarios cover what expands, what stays literal, and what is refused. The refused cases are a name no group carries and a name marker with no name behind it.

#### String Surface

These are the `String` methods that take a pattern.

```
matching                =~, match, match?
searching and slicing   index, [], slice, slice!
rewriting               scan, gsub, sub, split, []=
```

#### String Readings

A String handed where a pattern goes is read as the language reads it. A metacharacter is the one case where the two readings answer differently, so both are witnessed with one.

```
matching                 reads a String as a pattern
scanning, substituting   reads a String as literal characters
```

## Includes

- `test/e2e/regexp/test_string*.rb`
- `test/e2e/regexp/test_substitution_errors.rb`

## `RX-118` Matching a String answers a match with its captures

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a String against a pattern with groups |
| Then | it answers a match carrying those captures |

## `RX-119` Global substitution replaces every occurrence

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with a replacement String |
| Then | every match is replaced |

## `RX-120` A block decides each global replacement

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with a block |
| Then | each match is replaced by that iteration's block result |

## `RX-121` Single substitution replaces only the first

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes once with a replacement String |
| Then | only the first match is replaced |

## `RX-122` Scanning a group-less pattern collects the matches

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans with a pattern carrying no groups |
| Then | it collects each matched substring |

## `RX-123` Scanning a pattern with groups collects them per match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans with a pattern carrying groups |
| Then | it collects one group list per match |

## `RX-124` Splitting divides on each match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits a String on a pattern |
| Then | it answers the fields between the matches |

## `RX-125` A capturing group in the separator becomes a field

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits on a pattern carrying a group |
| Then | each captured substring is interleaved among the fields |

## `RX-126` A positive limit stops splitting and keeps the rest whole

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits with a positive limit |
| Then | the remainder stays as the last field |

## `RX-127` A negative limit keeps the trailing empty fields

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits with a negative limit on a String ending in separators |
| Then | the trailing empty fields are kept |

## `RX-128` Searching a String answers a byte offset

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches a String for a pattern |
| Then | it answers the byte offset of the first match |

## `RX-129` Searching can start from a position

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches for a pattern from a byte position |
| Then | it answers the first match at or after that position |

## `RX-130` A negative search position counts from the end

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches for a pattern from a negative position |
| Then | the search starts that far back from the end |

## `RX-131` A search that finds nothing from there answers nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches from a position past every occurrence |
| Then | it answers nothing |

## `RX-132` A position inside a character snaps to that character's start

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches from a byte position inside a multibyte character |
| Then | the search starts at that character's boundary |

## `RX-133` Slicing by a pattern answers what matched

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a String with a pattern |
| Then | it answers the matched substring |

## `RX-134` Slicing by a pattern and a group answers that capture

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a String with a pattern and a group index |
| Then | it answers that capture |

## `RX-135` A block decides the single replacement

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes once with a block |
| Then | the first match is replaced by the block's result |

## `RX-136` Scanning with a block hands each match over

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans with a block |
| Then | the block receives each match in turn |

## `RX-137` Splitting on a String is still the ordinary split

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits a String on another String |
| Then | it answers what the language's own split answers |

## `RX-138` Splitting drops a group that did not take part

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits on a pattern whose optional group did not match |
| Then | no empty placeholder appears among the fields |

## `RX-139` Scanning keeps the same group as nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans with a pattern whose optional group did not match |
| Then | that position in the group list holds nothing |

## `RX-140` A zero-width separator does not open with an empty field

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits a String on a zero-width pattern |
| Then | the fields are its characters with no leading empty one |

## `RX-141` A zero-width split counts real splits against the limit

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits on a zero-width pattern with a positive limit |
| Then | it stops after that many splits and keeps the remainder |

## `RX-142` An empty field between two separators is a field

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits a String holding two adjacent separators |
| Then | the empty field between them is kept |

## `RX-143` A numbered backreference in the replacement expands

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with a replacement naming a group by number |
| Then | each replacement carries that group's capture |

## `RX-144` A named backreference in the replacement expands

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with a replacement naming a group by name |
| Then | each replacement carries that group's capture |

## `RX-145` Single substitution expands a backreference in the replacement

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes once with a replacement carrying a backreference |
| Then | the replacement carries that group's capture |

## `RX-146` A Hash replacement looks each whole match up

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with a Hash replacement |
| Then | each match is replaced by the value it maps to |

## `RX-147` An escape nobody defined stays as it was written

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement carrying an unrecognised escape |
| Then | it appears as its two literal characters |

## `RX-148` A named backreference to a group that does not exist is an error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement naming a capture the pattern does not declare |
| Then | an index error is raised |

## `RX-149` A named backreference never closed is an error

| Attribute | Value |
| --- | --- |
| relates | `RX-147` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement carrying `\k<` and no `>`, or `\k` alone |
| Then | the first raises `RuntimeError`, and the second stays as it was written, as in CRuby |

## `RX-150` The zeroth backreference is the whole match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement naming group zero |
| Then | each replacement carries the whole match |

## `RX-151` A replacement argument outranks a block

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with both a replacement String and a block |
| Then | the replacement String is used |

## `RX-152` Assigning through a pattern overwrites what matched

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code assigns into a String through a pattern |
| Then | the matched region is replaced in place |

## `RX-153` Assigning through a pattern and a group overwrites that group

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code assigns into a String through a pattern and a group index |
| Then | that group's region is replaced in place |

## `RX-154` Assigning through a String is still the ordinary assignment

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code assigns into a String through another String |
| Then | it behaves as the language's own assignment does |

## `RX-155` Assigning through indices is still the ordinary assignment

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code assigns into a String through Integer arguments |
| Then | it behaves as the language's own assignment does |

## `RX-156` Assigning through a pattern that does not match is an error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code assigns into a String through a pattern that does not occur |
| Then | an index error is raised |

## `RX-157` Cutting by a pattern answers what was cut and removes it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts a match out of a String |
| Then | it answers the matched substring |

## `RX-158` Cutting a pattern that does not match answers nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts by a pattern that does not occur |
| Then | it answers nothing |

## `RX-159` Cutting leaves the last match as its own

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the last match after cutting by a pattern |
| Then | it holds the cut's own match |

## `RX-160` Cutting by an index is still the ordinary cut

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts a String by an Integer index |
| Then | that character is removed |

## `RX-161` Cutting by a start and a length is still the ordinary cut

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts a String by an Integer start and length |
| Then | that range is removed |

## `RX-162` Cutting by a String is still the ordinary cut

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts a String by another String |
| Then | its first occurrence is removed |

## `RX-163` A raise inside a scan block reaches the caller

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans with a block that raises and rescues around the call |
| Then | the block's exception is what it rescues |

## `RX-164` A raise inside a substitution block reaches the caller

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a block that raises and rescues around the call |
| Then | the block's exception is what it rescues |

## `RX-165` Global substitution with nothing to substitute asks for an enumerator

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes globally with neither a block nor a replacement |
| Then | the invocation fails naming the enumerator it could not build |

## `RX-166` Single substitution with nothing to substitute is an error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes once with neither a block nor a replacement |
| Then | an argument error is raised |

## `RX-178` Searching for a String is still the ordinary search

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches a String for another String |
| Then | it answers what the language's own search answers |

## `RX-179` Slicing by a String is still the ordinary slice

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a String with another String |
| Then | it answers what the language's own slice answers |

## `RX-180` Slicing by a start and a length is still the ordinary slice

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a String with a start and a length |
| Then | it answers what the language's own slice answers |

## `RX-206` Single substitution with a Hash replaces the first match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes once with a Hash replacement |
| Then | the first match is replaced with the value it maps to |

## `RX-207` A doubled backslash writes one backslash

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement holding a doubled backslash |
| Then | one literal backslash is written |

## `RX-208` Splitting without a limit drops trailing empty fields

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits on a pattern with no limit, or a limit of zero |
| Then | the trailing empty fields are dropped |

## `RX-209` Scanning never overlaps its matches

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans a String where matches could overlap |
| Then | scanning resumes after each match |

## `RX-210` Scanning with a block answers the String

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans a String with a block |
| Then | it answers the String it scanned |

## `RX-211` A String's match predicate answers true or false

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a String whether it matches a pattern |
| Then | it answers true or false, as the pattern's predicate does |

## `RX-212` Slicing by a pattern answers as indexing does

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code slices a String by a pattern that matches and by one that does not |
| Then | each answers what indexing by that pattern answers |

## `RX-220` Global substitution with nothing to substitute enumerates where the guest can

| Attribute | Value |
| --- | --- |
| unverifiable | no shipped Guest Binary composes Enumerator support |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over a Guest Binary composing both the regexp capability and Enumerator support |
| When | guest code substitutes globally with neither a block nor a replacement |
| Then | it answers an Enumerator over the matches |

## `RX-223` A String pattern matches its own characters

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans and substitutes with a String holding a pattern metacharacter |
| Then | each matches only those literal characters |

## `RX-224` Only a pattern or a String is taken as a pattern

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code scans and substitutes with an Integer, then a Symbol, as the pattern |
| Then | each raises `TypeError` |

## `RX-225` Matching reads a String as the pattern it spells

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches a String against another holding a pattern metacharacter, in both forms |
| Then | the other String is compiled as a pattern rather than read as literal text |

## `RX-226` A replacement must be a String or a Hash

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes into an unmatched String with an Integer or nil replacement |
| Then | each raises `TypeError` before any match is sought |

## `RX-237` A replacement that renders as no text is described instead

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | a substitution block or Hash answers a value whose rendering is not text |
| Then | each match becomes that value's default description |

## `RX-240` Cutting by a pattern removes the match from the String

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts a match out of a String |
| Then | the String no longer holds it |

## `RX-241` Cutting a pattern that does not match leaves the String unchanged

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code cuts by a pattern that does not occur |
| Then | the String is unchanged |

## `RX-246` Matching, scanning and substituting take the language's argument counts

| Attribute | Value |
| --- | --- |
| relates | `RX-238`, `RX-166` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code matches, scans, or substitutes with no pattern or with a trailing extra argument |
| Then | each is refused for its argument count |

## `RX-250` A search position or split limit reads as the language reads an Integer

| Attribute | Value |
| --- | --- |
| refines | `RX-129`, `RX-126` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches from, and splits up to, a Float, a String and nil |
| Then | the Float counts as its whole part, and the String and nil raise `TypeError` |

## `RX-251` Searching and splitting by a pattern take at most two arguments

| Attribute | Value |
| --- | --- |
| relates | `RX-246` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches or splits by a pattern with a third argument |
| Then | each is refused for its argument count |

## `RX-329` A method searches no further than the matches it needs

| Attribute | Value |
| --- | --- |
| refines | `RX-121` |
| relates | `RX-126`, `RX-328` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary, and a text past whose first match the pattern exceeds its backtracking limit |
| When | guest code substitutes once, splits in two, and leaves a scan's block at the first match |
| Then | each answers, as CRuby's stops there. A loop of single substitutions over many matches so holds one match at a time |

## `RX-330` Splitting with a block hands each field over

| Attribute | Value |
| --- | --- |
| refines | `RX-124` |
| relates | `RX-208`, `RX-210`, `RX-137` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits a String with a block, by a pattern, by a String, and by nothing |
| Then | the block takes the fields the array would hold, in order, and the String itself is the answer |

## `RX-331` A search from a position still reads what stands before it

| Attribute | Value |
| --- | --- |
| refines | `RX-129` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code searches from a position with a line anchor, a text anchor, and a look-behind |
| Then | each reads the whole String, as CRuby does. The last match's offsets and text before it do too |

## `RX-332` A replacement can write the match and the text around it

| Attribute | Value |
| --- | --- |
| relates | `RX-147`, `RX-150` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement carrying `\&`, a backslash and backquote, and `\'` |
| Then | they expand to the match, the text before it, and the text after it |

## `RX-333` An empty String splits into no field

| Attribute | Value |
| --- | --- |
| refines | `RX-124` |
| relates | `RX-127` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits an empty String by a pattern with a positive, a zero and a negative limit |
| Then | each answers an empty list |

## `RX-347` A numbered backreference beside a named group inserts nothing

| Attribute | Value |
| --- | --- |
| refines | `RX-143` |
| relates | `RX-270` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes by a pattern naming a group, with a replacement naming one by number |
| Then | nothing stands where the number was, as CRuby numbers no group there |

## `RX-348` The last-group backreference expands

| Attribute | Value |
| --- | --- |
| relates | `RX-143` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code substitutes with a replacement carrying `\+` |
| Then | each replacement carries the last group that took part, or nothing when none did |

## `RX-349` A split takes a zero-width match right after another

| Attribute | Value |
| --- | --- |
| refines | `RX-140` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code splits on a pattern that keeps what it matched, as `/a\K/` |
| Then | each separator ends a field, adjacent ones included |

## `RX-359` Assigning through a pattern counts a negative group from the last

| Attribute | Value |
| --- | --- |
| refines | `RX-153` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code assigns to, then cuts, the group a negative number counts back to |
| Then | that group is overwritten, then removed. A number reaching the whole match or past it raises `IndexError` |

## `RX-368` A substitution answers up to the longest String

| Attribute | Value |
| --- | --- |
| relates | `RX-237` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary, under the default `memory_limit` |
| When | guest code calls `gsub` or `sub` for an answer longer than half of what mruby lets a String hold |
| Then | it answers the String. One past the longest raises mruby's `ArgumentError` |
