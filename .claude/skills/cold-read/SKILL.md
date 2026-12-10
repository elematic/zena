---
name: cold-read
description: Have a reader with no context list the sentences of a text it cannot follow. Use before opening a pull request whose description or documentation explains a design, before asking for review of a design document, and when a person says some prose is hard to read.
---

# Read a text cold

The author of a text knows what every word in it refers to, so rereading
it does not show which sentences leave that out. A reader who has only
the text does. `docs/writing-style.md`, "Clarity", has an example of
such a sentence.

1. Collect what a reviewer will read into files: the pull request's
   title and description, and the added prose of the diff
   (`git diff <base> <branch>` to a file). Prose is Markdown, comments,
   change files and test names.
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

3. Fix every sentence it reports. A wrong guess is a sentence that says
   something else than you meant. A right guess after three readings
   still counts. Where one word is reported with two meanings, pick one
   meaning and use another word for the other, everywhere.
4. When the fixes changed much, run it again on the new text with a new
   agent. The first one now knows what the text means.
