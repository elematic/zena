# Pull request descriptions written as documents

- Signal: a person asked why pull request titles and descriptions "got
  so incredibly long", and then said that a description does not have
  to explain itself in full to someone new to the project. The cause
  was the fix of
  [2026-12-10-prose-only-its-author-can-read.md](2026-12-10-prose-only-its-author-can-read.md):
  the `cold-read` skill told its author to run a reader with no context
  on a pull request's title and description. Each sentence that the
  reader could not follow was fixed by adding a definition or an
  example. In the two days after it, the descriptions of #1676, #1682
  and #1684 were 7,000 to 18,000 characters with titles of 98 to 129,
  where other pull requests of the same days had descriptions of 700 to
  2,900 and titles of 50 to 80. The descriptions repeated the design
  document that each pull request also changed.
  The person also said that a text a stranger can follow is the wrong
  goal. The goal is sentences that a person understands, and the
  author's habit of hanging clauses on "it", "that" and "which"
  survived every cold read. The person's parody of it: "the goal,
  which is name, by the thing, which wasn't".
- Fix: level 3. The `cold-read` skill is for design documents only, is
  a tool and no gate, answers a finding with a plainer sentence, and
  stops after two reads. `docs/writing-style.md`, "Clarity", has the
  goal, a rule and an example for stand-in words.
  "Commit messages and PR descriptions" says who a description is for,
  what it has, that it does not repeat a document, and how long it
  roughly is.
- Watch: the lengths of descriptions
  (`gh pr list --state all --json number,title,body --jq '.[] | "\(.number) \(.title|length) \(.body|length)"'`),
  and corrections about unclear prose, which the earlier fix was for
  and which this one must not bring back.
- Review: 2027-01-07
- Outcome:
