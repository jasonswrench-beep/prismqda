# Five ideas for coding with a model's help, and for finding text, 2026-12-16

What each idea is for, how it fits the rules PrismQDA already keeps, and where it stands. Four are built; one is designed here and not started. Of the further ideas below, ideas 6, 7, 8, 9 and 10 are built, and the first part of 11.

The rules that hold for all five:

- PrismQDA connects to no AI service (decisions 91, 166, 203). A model is reached only by a packet of text the person carries, and only what passes the check comes back.
- A model proposes and a person decides. Nothing is coded, recoded, split or renamed on a model's word or because several models agree.
- What is marked do not share stays out, the list of names to replace is applied, and AI switched off or the offline lock stops every packet.
- Every packet and answer is kept word for word and counted in the statement for a methods section.

| | Idea | Needs a model | Project format | Stands |
| --- | --- | --- | --- | --- |
| 1 | Several models' answers to one packet | Yes, by packet | No change | **Built** (decision 209) |
| 2 | A second look at codings already made | Yes, by packet | No change | **Built** (decision 210) |
| 3 | A check of the codebook | Yes, by packet | No change | **Built** (decision 214) |
| 4 | Find more like this | No | No change | **Built** (decision 212); measured on one real project |
| 5 | Phrases, and a dictionary of one's own | No | Three new tables (format 17) | **Built** (decisions 222 to 224, 2026-12-19) |

## 1. Several models' answers to one packet (built)

The same packet is taken to up to five models. Each answer is checked on its own and is a run of its own. *Compare answers* shows one row for each code on each passage, with the words each model quoted, and the person decides the row once.

How many models suggested a coding is hidden until the person has decided it. Models learned from much the same text and make the same mistakes, so their agreement is weak evidence, and a person who sees "3 of 3" tends to stop reading. A switch shows it for those who want it. No kappa is given between models: the Reliability page is the place for agreement between coders.

## 2. A second look at codings already made (built)

A packet holds codings with their codes, the passage round each, and what the codebook says. The model calls each a match, a mismatch, or questionable. *Check my coding* lists the doubted ones first; the person keeps, recodes or removes each.

## 3. A check of the codebook (built)

Built on 2026-12-18 as the *Check the codebook* tab (decision 214), as designed below, with two choices made in building: a code is named by a label (`C1`) or its unique name, and a finding that only repeats what rules found is refused. Splitting a code that has grown too broad was built after it as the *Split a code* tab (decision 217). In place of a table of rows, each proposed narrower code is shown with its passages, each with a tick, and is made under the broad code by one press that one Undo takes back.

**For:** finding codes whose definitions overlap, are too thin to apply, or do not say when *not* to use them, before a second coder finds out the hard way.

**The packet** holds the codes only (name, definition, when to use, when not to), never passages, so it can be used where the documents may not leave the computer. A tick adds up to three short coded examples for each code, under the same rules as any passage.

**The answer** is a list of findings: `{codes: [names], problem: overlap | thin | no_limits | unclear, why, suggestion}`. The check refuses a code not in the packet, an overlap that does not name two codes, and any other problem word.

**On screen:** a list on the Codebook page, each finding beside the codes it names, with *Open the code* and *Set aside*. A suggested wording is shown next to the present one and is never put in by itself; the person types or copies what they want, so the codebook's history says who wrote it.

**Build on:** `describe_codes`, the several-answers code, and the pattern of `theme_ai.rs` for decisions kept with the run. Coach mode (decision 199) already finds codes with no definition without a model; this page should show those first, so that a model is asked only what rules cannot answer.

**Splitting a code that has grown too broad** belongs here as a second step: the packet holds one code's codings, the answer sorts them into two to five proposed sub-codes, and each move is a row the person accepts. It needs the same table of rows as *Compare answers*.

## 4. Find more like this (built, measured)

Built on 2026-12-17 as a fourth way of finding passages in Auto Code, *Like coded passages* (decision 212). The test below is `crates/prismqda-engine/tests/similar_eval.rs`. On 2026-12-17 it was run on a real project coded by other people: the review of 33 published documents about auditing AI in the IA4AI replication package (Zenodo record 23666910, DOI 10.5281/zenodo.23666910, CC BY 4.0, coded in ATLAS.ti and brought in from its `.qdpx`: 618 codes and 1,907 codings, the documents split into sentences). Every code with six or more coded passages was tried three times, each time with a different third hidden: 267 tries in all. **548 of the 4,330 hidden sentences came back in the first 20, against 9.5 by picking at random and 102 by taking the 20 sentences nearest to what was still coded.** At least one came back in 215 of the 267 tries, and the ten best tries hold 74 of the 548, so a few codes do not make the result. It is one project of one kind (documents, not interviews), and the passages were single sentences. It passed. Running it on a coded interview project as well, when one can be had, would say more.

**For:** "I have coded twelve passages *Cost*. Where else does this come up?" Done on the computer, with no model and nothing sent.

**How:** each passage is told by its words, as stems, weighted by how few passages use each (the weighting the topics of decision 202 already use). The passages coded with a code make one profile; uncoded passages are ranked by how close they are to it (cosine). Passages the person rejected for that code count against the profile.

**On screen:** a way to start from a code (*Find more like these*) and from a coded passage, a ranked list, and for each passage the words that brought it up, so the reason can be checked by eye. *Suggest* sends the ticked ones to the review queue as an Auto Code run, which already remembers what was rejected (decision 208).

**Be plain about:** it finds the same *words*, not the same meaning; a passage that says the same in other words is missed, and the page must say so. No score is shown as a percent or a probability, only the order and the words. Below about five coded passages the profile is too thin, and the page should say that too.

**Test before shipping:** hide a third of a code's passages in the sample projects and report how many come back in the first 20, against picking at random. If it is not clearly better, do not ship it.

**Size:** one engine module on top of `text_models.rs` and `stem.rs`, one command, one panel. No change to the project format. English gets stems; other languages get whole words.

## 5. Phrases, and a dictionary of one's own

**For:** counting ideas rather than single words: *cost of living* as one thing, and a category such as *Money* that gathers *fare, price, can't afford*.

Three parts, each useful alone:

1. **Phrases.** Runs of two to five words that come up in at least a chosen number of passages, with those that only ever appear inside a longer one left out. A tab of Text Analytics; no change to the project format.
2. **Dictionary.** Categories holding words, phrases and `word*` patterns, and words that rule a match out. Kept with the project, so a new table, a step in the format version, export and import as CSV, and a place in the codebook report.
3. **Use.** Counts of categories by document and case; *suggest codings* from a category through Auto Code; categories as variables in the case table.

**Built** (decisions 222 to 224, 2026-12-19). Decided: a category is never tied to a code (Auto Code takes its words as a search and the person chooses the code); a dictionary is shared by CSV, and SKOS vocabularies in Turtle can be added; PrismQDA 1.1 opens a format-17 project read only.

**Decide before starting:** whether a category can be tied to a code (it makes auto coding simple and blurs what a person coded with what a word list matched), and how a dictionary is shared between projects. The format change has to be read and refused properly by version 1.1, which is why this is a project of its own.

## Also worth doing, not designed yet

Added 2026-12-17, after the feature list was gone through a second time. In the order they would be built, after idea 4. None is started, and each needs its own design first. The rules at the top hold for all of them.

| | Idea | Needs a model | What it would be |
| --- | --- | --- | --- |
| 6 | Summaries of coded passages or search results | Yes, by packet | **Built** (decisions 213 and 218, 2026-12-18): a summary of one code's passages or of what a search finds, which can compare the groups a variable makes; every quotation is checked word for word and opens at its place, a point with none found is refused, and in a comparison a point is kept only when each group it names is quoted. |
| 7 | Related words in search | No | **Built** (decision 215, 2026-12-18) in Auto Code's *Words to find*: for each plain word, its other forms the search misses, then the words used near the same words (positive PMI over a window of five, cosine), each with its counts and the words both are near, added only when ticked. Also beside the search box (Ctrl+K), where ticked words are added the same way, and in Keywords in context, where a word is pressed to look it up; both follow the working set. |
| 8 | Pasting a block of cells into the Data editor | No | **Built** (decision 216, 2026-12-18): Ctrl+V on a cell, or a box to paste into; each change and each refused value is shown before anything is saved, a heading row is left out, a pasted label becomes its value, and one Undo takes the paste back. |
| 9 | Codebooks suggested by several models | Yes, by packet | **Built** (decision 219, 2026-12-19) on the *Propose codes* tab: one packet of passages, answered by up to five models; each code's quotations are checked word for word, names that read alike are shown together, and a code is made only when the person settles it, with no codings. |
| 10 | Whole-document coding | Yes, by packet | **Built** (decision 220, 2026-12-19) on the *Prompt packet* tab: one document's passages in order, coded or not, so the model reads a whole interview before it suggests codings, checked as any packet is. A long document goes in parts of about 60,000 characters (5,000 to 300,000), each a packet that says it is part *k* of *n*; no summary of earlier parts is carried forward, since nothing could check it. |
| 11 | Smaller items | No | **Readability figures built** (decision 221, 2026-12-19): a *Readability* tab in Text Analytics with each document's counts, the Flesch reading ease and the Flesch–Kincaid grade level, and all documents counted together. **The other two built with idea 5** (decisions 223 and 224): a list of words and phrases to leave out kept with the project, and SKOS vocabularies in Turtle read into the dictionary. |

**Transcription** is not on this list. PrismQDA does not turn speech into text (decision 99); opening the `.prismtx` files of Prism Transcribe, already in `TODO.md`, meets the need.

## What was looked at and left out

- Connections to AI services, with keys, model settings, time and running costs, local model servers, and questions asked of a model inside the program: decisions 91 and 166 stand.
- Scores from a model, whether for how sure it is of its own answers or for the confidence, bias or emotion of a text: they read as measurements and are not.
- Accepting by majority vote (the list's *Autofill*): models often make the same mistakes.
