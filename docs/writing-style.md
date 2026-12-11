# Writing Style

How to write prose in this project: design documents, commit messages, PR
descriptions, and code comments. Much of this text is written by AI agents,
and several rules here exist to counter habits common in AI writing.

## Voice

Write plain technical prose, like a note to a colleague. Be brief: if a
sentence can be cut without losing information, cut it.

Avoid marketing language ("powerful", "seamless", "robust", "blazing fast").
Describe what a thing does and let the reader judge it.

Avoid rhetorical flourishes that emphasize through contrast or cadence
rather than content:

- "Not X. Y." / "This isn't X — it's Y."
- "No X, no Y, no Z — just W."
- Aphorisms and slogans ("Recovering is not excusing.")
- One-word verdict sentences ("Simple.", "Done.")

Say the thing directly instead. "This is not a workaround, it's the real
fix" becomes "This fixes the root cause."

Skip intensifiers that signal importance without adding information:
"critically", "importantly", "the key insight", "load-bearing". If a fact
matters, lead with it.

Do not correct a belief you have not given the reader. "Not merely
imprecise", "contrary to what you might expect", "it is not, actually"
and "this is more than just X" all presuppose the reader arrived holding
a wrong view, and the reader usually did not. State what is true and
stop:

- "Both directions were wrong, not merely imprecise." → "Parsing and
  printing both returned incorrect results."
- "This is not just a size win — it is also faster." → "It is smaller
  and faster."

Anticipating a misreading is worth doing when the misreading is likely
and specific, but say so plainly and say why: "Writing `2^(e-1)` gives
the width in units of the lower binade's ulp" beats "the natural
misreading".

Do not coin a phrase and then explain what it means ("consumption is
the release", "the flip", "the honest version"). State the rule or fact
in plain words the first time. Introduce a new term only when it will
be used repeatedly afterward, and define it where it first appears. The
same goes for figurative verbs standing in for plain ones: "what the
annotation purchases" is "what the annotation allows".

Speak plainly. Do not reach for a cute or figurative phrasing where a
literal one is shorter and clearer — "the two loops differ only in the
Pending case", not "the two loops are one arm apart"; "that is the only
difference", not "that single arm is the whole design". Invented
phrasings like these read as filler and make the reader decode a
metaphor to recover a plain fact. If a sentence would survive the
metaphor being deleted, delete it.

Argue only against positions someone could actually hold. "Requiring
the await is sounder and cheaper than synthesizing release glue" sets
up a comparison the reader never proposed; if no alternative is on the
table, state what the design does and why it works. When a real
alternative was considered and rejected, name it as such.

Do not make values act. A result or a value does not "decide", "want",
or "demand" anything — some actor decides something based on it. Write
"when the failure matters, catch it yourself", not "when the failure
should decide anything". The same goes for external forces: code is
not "forced" or "punished" by a design; the design has a consequence,
so state the consequence.

## Clarity

A compressed sentence states a conclusion and leaves the reader to
reconstruct the reasoning behind it:

> Inlining the same callee at two sites folds at one and not the other.

To follow that, a reader has to know what "folds" means, imagine two
call sites, and work out why they would differ. Write the concrete case
first, in ordinary words, and then the general point:

> Suppose `map` is called in two places. At the first call the argument
> is a closure written right there, so after inlining, the loop calls
> that closure directly. At the second call the argument came in as a
> parameter, so nothing simplifies. Whether inlining pays depends on the
> arguments at the call.

A sentence can also be short because its words point at things it does
not say:

> A proof that the facts of two classes each give alone names neither.

"The facts" are which facts? "Give" what? "Names neither" what, and
where? The author knew: the verifier's report, the two classes'
constructors, and a clause that each constructor is enough to prove. The
sentence has none of the three. Written out, with the case first:

> Suppose a function ensures `table.rows >= 0 || span.width > 0`.
> `Table`'s constructor requires `rows >= 0`, which proves the clause.
> `Span`'s constructor requires `width > 0`, which also proves it. The
> report then says "is proved" and lists neither constructor. If someone
> edits one of the two constructors, the other still proves the clause.

A sentence can name everything and still be hard, because it hangs one
clause off another and leaves the reader to sort out what each "that",
"which" and "it" points back to:

> It also proposes that the variable is not above each value that no
> turn changes and that the loop compares the variable with.

Nobody would say that aloud. Said the way one would say it to a
colleague:

> Suppose the loop tests `i < limit`, and no turn changes `limit`. The
> verifier then also proposes `i <= limit`.

The rules that follow:

- Write what you would say to a colleague across the table. The goal is
  a sentence that a person understands the first time, and no more than
  that: not a sentence that defines every word for a stranger.
- Go easy on "it", "that", "which", "this" and "the thing" as stand-ins
  for something said earlier. Each one sends the reader back to look
  for a noun. When a sentence has two of them, or a "which" inside a
  "that", say the noun again or make two sentences.
- One idea per sentence. If a sentence needs a second reading, split it.
- Give every verb its subject and its object, and write each as the
  thing it is: "names neither" → "the report lists neither
  constructor". Read each sentence as someone who has not seen the code
  and ask "who does this, and to what?" of every verb.
- Give a concrete example before the general claim.
- Say what happens in plain words. "The call becomes a direct call and
  the closure's fields are read as ordinary values" is clearer than "the
  call devirtualizes and the environment scalar-replaces". If a term of
  art will be used repeatedly, define it once where it first appears.
- Avoid contrast framing — "X, not Y", "rather than Y", "by A, not by B" —
  as a habit. It makes the reader hold two ideas to get one. State the
  one you mean: "the decision depends on the arguments" instead of
  "argument-dependent, not callee-dependent".

This applies to review comments and discussion as much as to documents.

Rereading your own text often misses these sentences, because you
know what each word refers to. Reading the text aloud, or imagining
saying it, finds most of them. For a new or much changed design
document there is also the `cold-read` skill
(`.claude/skills/cold-read/SKILL.md`): a reader with no context lists
the sentences it cannot follow. Use it when a person says a document is
hard to follow, or when you are unsure of one. Its findings are a way
to find hard sentences, and the fix is a plainer sentence, not more
explanation. A pull request's description is not read that way: it is
short and written for a reviewer who knows the project ("Commit
messages and PR descriptions").

## Self-contained documents

A document should make sense to someone who has only the repository — not
the conversation, plan, or working context it was written in. Phrases like
"as discussed", "per the plan", or "the previous approach" usually mean
context is missing.

- Define terms before using them.
- If a document depends on a plan, milestone, or alternative described
  elsewhere, either summarize it inline or link the document that defines
  it. Never assume the reader knows internal shorthand or roadmap labels.
- Name the thing. A general word standing in for something specific —
  "both directions", "the mechanism", "the one gap", "this behaviour" —
  reads as precise to the author, who knows the referent, and as vague
  to everyone else. Write the referent out at least once per section,
  even when it makes the sentence longer:
  - "the `p` range both directions index" → "printing indexes `p` over
    `[-292, 324]` and parsing over `[-344, 309]`"
  - "the mechanism was general" → "`mv_get` already worked for any
    producer"
  - "which is what says the flag is the only thing that decides" →
    "a lowering that ignored the flag fails one of the two"

  This applies hardest to the first sentence of a section, where the
  reader has the least context to resolve a pronoun or a category noun
  against.

## Design documents

- Headings are noun phrases: "Overview", "Detailed design", "Alternatives
  considered". Avoid full sentences and questions as headings. Deeply
  nested sections (h3–h5) can be more specific ("Erasure of generic
  function values") but stay noun phrases.
- Avoid Q&A framing (posing a question as a heading and answering it below).
- A surprising claim needs evidence in the document: a measurement, a
  reproduction, a link to an upstream issue. An assertion alone is not
  enough.
- Cut findings that were never in doubt; report what a reader would not
  have predicted.
- A design document says what is true now, so it does not say when a
  sentence was written: no "decided 2026-12-04", "as of November" or
  "added last week". Git history has the dates. Write the state itself,
  "decided", "not decided" or "not built", and change the sentence when
  the state changes. A date belongs in a document as data: the day a
  measurement was taken, a release, a deadline, a timestamp in an
  example.

## Commit messages and PR descriptions

- Say what was done, concisely. A short title (scope tags like
  `[compiler]` are fine), then a body only if the change needs
  explanation beyond the diff.
- Write for the reviewer, who knows the project and has the diff. A
  description has what the reviewer cannot get from the diff: what
  changes for a user, in a sentence or one example; what the reviewer
  has to decide; and what was measured, if anything was. It defines no
  terms and explains no background.
- Do not repeat a document. When the change adds or edits a design
  document, a README or a `CONTEXT.md`, the description points to the
  section and says in two or three sentences what it holds. How the
  change works, why it is correct and what each test covers belong in
  those files and in the tests.
- As a guide, a title fits in about 70 characters and a description in
  about 2,500. A description several times that long is a document:
  move the text to where documents go.
- Describe the change, not the process. Leave out how the work unfolded
  ("after investigating...", "first tried...").
- Refer to work by what it does, never by plan step or roadmap label —
  plan documents change, commits are permanent. Write "waits on move
  checking", not "(O2)".

## Code comments

A comment states what the code cannot: a constraint, an invariant, the
reason for a non-obvious choice. Comments that restate the next line, or
that describe the change relative to an old version ("now handles X"),
belong in the commit message or nowhere. Formatting conventions for
comments are in `AGENTS.md` under Coding Standards.
