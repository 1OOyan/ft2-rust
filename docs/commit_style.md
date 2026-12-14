# Commit and release message style

Commit messages and tag messages are read by humans first: a subject line
that states the change, then a body of short bullets when the change needs
explanation. No paragraph walls.

## Subject line

- One sentence, at most 72 characters, imperative or present tense:
  `the latency radios drive the cpal buffer`, not `wiring up the latency
  radios so that they now do something`.
- Name the observable effect, not the mechanism, when both fit.

## Body

- One blank line after the subject, then bullets of one line each where it
  helps. A one-line change needs no body.
- Bullets carry the why and the evidence (measured numbers, test names,
  C source references); the how lives in the diff.
- Never restate the subject in the body.

Example:

    the diskop file box accepts typing

    C's TB_DISKOP_FILENAME activates on left click like the song-name box;
    the port had no input path into st.filename at all.

    - kind-3 inline edit: click arms, caret, Enter ends the edit
    - the edit does not set song_modified
    - the file list now opens on release inside the list, like C

## Tag messages (release notes)

Release notes are the tag message, lines preserved verbatim into the release
body. Same rules as a commit body: a short title line, blank line, then
one-line bullets grouped under short headings. The release workflow escapes
each line for JSON and joins with real newlines, so markdown bullets render
as markdown.