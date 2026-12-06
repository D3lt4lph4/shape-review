# Brief: a better representation of code for merge request review

## Background

I dislike merge requests (MRs) as they are today: they are too dense to review. When I review, I care about code architecture, file naming and organisation, and algorithms, not line-by-line edits. I want to build something that eases review. I have a few ideas of my own, not written down yet.

A later topic (a constellation of autonomous agents doing and managing work, in `F:\Projects\autonomous-agents`) will build on what is decided here, so the representation should also suit reviewing agent-produced code.

## First view already given by Claude

1. A diff is ordered by file and line, while a reviewer thinks by intent, so architecture, naming and algorithm changes are buried under mechanical edits.
2. A layered review: a structural summary first (files added, moved, renamed; new dependencies between modules; changed public interfaces), then the algorithms, with the line diff only on demand.
3. Classify each change as mechanical (rename, move, formatting, generated code) or real logic.
4. Generate per-MR artifacts, such as a before/after architecture diagram and a plain-language description of each new or changed algorithm.

## What the session should do

The first turn is a discussion, not a build: no code or files yet.

1. Restate the view above in a few lines, sharpened with anything worth adding or challenging (for example what existing tools already do and where they fall short, if known reliably).
2. Ask me for my own ideas, and for the practical facts: which platform I use for MRs, which languages my code is in, and a typical MR size.

Then converge with me on a concrete design and a small first prototype in this folder, and record the agreed plan in `PLAN.md` here.

## Done

An agreed written plan in `PLAN.md` and, if I want it, a first working prototype.

## Constraints

- I often follow from my phone, so keep replies compact.
- This folder is an empty git repository. Commit only when I ask.
