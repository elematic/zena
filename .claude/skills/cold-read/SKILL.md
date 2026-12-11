---
name: cold-read
description: Have a reader with no context list the sentences of a design document it cannot follow. Use when a person says a design document is hard to read, or when you are unsure of a new one. Not for pull request descriptions or commit messages.
---

# Read a text cold

The author of a text knows what every word in it refers to, so rereading
it does not show which sentences leave that out. A reader who has only
the text does. `docs/writing-style.md`, "Clarity", has an example of
such a sentence.

The goal is sentences that a person understands the first time
(`docs/writing-style.md`, "Clarity"). A cold read is one way to find
the sentences that miss it. It is not the goal: a text does not have
to explain itself in full to a stranger, and a text that passes can
still be written in sentences nobody would say.

This is for a design document. A pull request's description and a
commit message are for a reviewer who knows the project and has the
diff. They are not read cold (`docs/writing-style.md`, "Commit
messages and PR descriptions").

1. Collect the document's new prose into a file: the document itself,
   or for a change to one, the added lines of
   `git diff <base> <branch> -- docs/design/`.
2. Start a new agent that has none of your conversation. Tell it:

   - who it is: a programmer who knows the language and the general
     area, and has not worked on this part of the project. Name the
     background it must not assume, such as proof systems or the
     compiler's intermediate representation;
   - to read only the files you name, and only the added prose of a
     diff, and to change nothing;
   - that it may look in the repository for what a named function or
     file is, and may not use it to work out what a vague sentence
     meant;
   - for each sentence, to restate who does what to what, and to report
     every sentence where it cannot or has to guess: the sentence, the
     word or phrase it could not resolve, the question that left it
     with, and its guess;
   - to list the terms that are used in several places and defined in
     none of them, and the passages that were clear at first reading.

   Do not tell it what the text is meant to say. A reader that knows
   reads the meaning in.

3. Rewrite each sentence it could not follow as you would say it to a
   colleague. A wrong guess is a sentence that says something else than
   you meant. Where one word is reported with two meanings, pick one
   meaning and use another word for the other, everywhere. Do not
   answer a finding by adding a definition, a glossary or background,
   unless the document is missing something its own readers need. A
   plainer or shorter sentence is the usual fix, and some findings need
   none.
4. When the fixes rewrote an argument, run it once more on the new text
   with a new agent. The first one now knows what the text means. Stop
   after the second read: fix what it reports and go on.
