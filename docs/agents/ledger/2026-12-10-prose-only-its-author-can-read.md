# Prose that only its author can read, and dates in design documents

- Signal: a person's review of three pull requests found the prose hard
  to follow: #1313 and #1318 ("a listener keeps the pointer": "Do you
  mean pointer capture? Call it that."), and #1649, where the
  description had "A proof that the facts of two classes each give
  alone names neither" ("Names neither what? I thought the writing
  guide was supposed to help avoid this kind of language."). The guide
  already had the rules: "Clarity", and "Name the thing". The author
  then rewrote the text of #1647 and #1649 with those rules in hand,
  and a reader agent with no context still listed 30 sentences it could
  not restate, and one word, "declaration", used with two opposite
  meanings. The same review asked why design documents carry dates such
  as "(decided 2026-12-04)": four documents of the verifier had them,
  and about forty design documents have a date somewhere.
- Fix: for the prose, level 3, the `cold-read` skill, since the
  instruction existed and was broken; and level 4, the sentence from
  #1649 as a second example in the guide's "Clarity". For the dates,
  level 2, a warning from `scripts/check.js` on a date in an added line
  under `docs/design/`, and the rule in the guide's "Design documents".
- Watch: corrections about unclear prose in the weekly signals (three
  pull requests before the fix), and the dates in `docs/design/`
  (`rg -c '20\d\d-\d\d-\d\d' docs/design`), which should only fall.
- Review: 2027-01-07
- Outcome:
