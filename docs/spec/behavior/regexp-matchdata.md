# MatchData

What a successful match hands the guest, and how it is read.

### Why these scenarios

A match is a snapshot the guest reads several ways. The guest reads it as a list, by number, by name, and as offsets into the subject. Each reading is witnessed on its own, because each is a separate accessor over one state. One of them drifting would not disturb the others.

The out-of-range readings are errors rather than absences. A group that was in range and simply did not participate answers nothing. Telling those two apart is what lets guest code branch on an optional group without rescuing.

A match cannot be constructed. It exists because a pattern matched. That is what makes the offsets it carries mean anything about the subject it names.

### Surface

A match answers exactly these members.

```
readers   [], begin, end, offset, captures, named_captures, names, size, length
context   pre_match, post_match, string, regexp, to_a, to_s, inspect, ==, dup, clone
```

## Includes

- `test/e2e/regexp/test_match_data*.rb`
- `test/e2e/regexp/test_regexp_methods.rb`

## `RX-095` A match lists the whole match before its captures

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a match to an Array |
| Then | the whole match comes first, then each capture |

## `RX-096` A named capture is reachable by its name as a Symbol

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match by a capture name written as a Symbol |
| Then | it answers that capture |

## `RX-097` A named capture is reachable by its name as a String

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match by a capture name written as a String |
| Then | it answers that capture |

## `RX-098` A match knows where it started

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's beginning |
| Then | it answers the byte offset where the match starts |

## `RX-099` A match knows where it ended

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's end |
| Then | it answers the byte offset just past the match |

## `RX-100` The two are readable as one pair

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's offset |
| Then | it answers the beginning and the end together |

## `RX-101` A match knows the text before it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's preceding text |
| Then | it answers the substring before the match |

## `RX-102` A match knows the text after it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's following text |
| Then | it answers the substring after the match |

## `RX-103` The captures alone are readable without the whole match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's captures |
| Then | it answers each group and not the whole match |

## `RX-104` Named captures map each name to what it caught

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's named captures |
| Then | each name maps to its captured substring |

## `RX-105` A match lists the names it carries

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's names |
| Then | they come back in order |

## `RX-106` Named captures can be keyed by Symbol on request

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's named captures asking for symbolized names |
| Then | the keys are Symbols |

## `RX-107` A match's size counts itself as well as its groups

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's size |
| Then | it counts the whole match plus each group |

## `RX-108` A match arises from matching and nowhere else

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code tries to construct a match directly |
| Then | a no-method error is raised |

## `RX-109` Indexing with a start and a length answers that slice

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match with a start and a length |
| Then | it answers that slice of the group list |

## `RX-110` Indexing with a range answers that slice

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match with a Range |
| Then | it answers that slice of the group list |

## `RX-111` A negative index counts from the end of the list

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match with a negative index |
| Then | it answers the group that far from the end, and nothing where that reaches the whole match, as CRuby does |

## `RX-112` A name the pattern never declared is an error, not nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match by a capture name the pattern does not declare |
| Then | an index error is raised |

## `RX-113` A beginning past the group count is an error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's beginning for an index past its group count |
| Then | an index error is raised |

## `RX-114` An end past the group count is an error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's end for an index past its group count |
| Then | an index error is raised |

## `RX-115` An offset past the group count is an error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's offset for an index past its group count |
| Then | an index error is raised |

## `RX-116` A group's beginning is reachable by the group's name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's beginning for a capture name |
| Then | it answers that group's byte offset |

## `RX-117` A group that did not take part has no beginning

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the beginning of a valid group that did not participate |
| Then | it answers nothing |

## `RX-177` A group is reachable by its number

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code indexes a match by a group number |
| Then | it answers that group's capture |

## `RX-200` A group that did not participate has no end or offset

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads the end and the offset of a group that did not participate |
| Then | both answer nothing, as its beginning does |

## `RX-201` An undeclared name is an index error

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's beginning, end or offset by a name the pattern never declared |
| Then | it raises `IndexError` |

## `RX-202` A match as a String is the whole match

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code converts a match to a String |
| Then | it answers the whole match |

## `RX-203` Length counts as size does

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match's length and size |
| Then | both answer the same |

## `RX-204` A match answers its subject

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a match for its String |
| Then | it answers the subject the pattern was matched against |

## `RX-205` A clone carries the same snapshot as a copy

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code clones a match and duplicates it |
| Then | both carry the same captures and offsets |

## `RX-213` A match answers the pattern that made it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code asks a match for its pattern |
| Then | it answers that pattern, its flags included |

## `RX-232` A group is asked for by a number or a name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code locates a group by nil and by an unrelated object |
| Then | each raises `TypeError` |

## `RX-245` A Float group reads as its whole part

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code locates a group by a Float |
| Then | it reads as the Float's whole part |

## `RX-256` A group number past 64 bits raises RangeError

| Attribute | Value |
| --- | --- |
| relates | `RX-245` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code reads a match and locates a group by a number past 64 bits |
| Then | each raises `RangeError` |

## `RX-354` A match keeps no copy of its subject

| Attribute | Value |
| --- | --- |
| relates | `RX-204`, `RX-328` |

| Step | Statement |
| --- | --- |
| Given | a regexp-capable guest under the default `memory_limit`, and a String of 1000 KB |
| When | guest code matches it several times, keeps every `MatchData`, then changes the String |
| Then | each match finishes, and each `MatchData` still reads the text it matched |

## `RX-362` A match keeps every group while memory is full of garbage

| Attribute | Value |
| --- | --- |
| refines | `S-263` |
| relates | `RX-354` |

| Step | Statement |
| --- | --- |
| Given | a regexp-capable guest under a 4 MiB `memory_limit` |
| When | a loop matches text of several KB with a group holding most of it, letting go of each match |
| Then | the loop finishes, and `$2` answers the text of each match, never `nil` |

## `RX-365` A match inspects as its groups

| Attribute | Value |
| --- | --- |
| relates | `RX-095` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code inspects a match, by numbered and by named captures |
| Then | it reads the whole match, then each capture beside its number or its name |

## `RX-366` Two matches are equal by what they matched

| Attribute | Value |
| --- | --- |
| relates | `RX-095`, `RX-213` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the regexp-capable Guest Binary |
| When | guest code compares two matches, or looks one up in a Hash keyed by the other |
| Then | they are equal, and one Hash key, when their patterns, texts and offsets are |
