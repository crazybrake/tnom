# rules for project markdown documents

1. line length 75. do not wrap lines by hand: write the text, then format
   the file with `rumdl` (see below).
1. keep each code span (text in backticks) on one line. a line that is
   longer than 75 because of a code span is correct.
1. the last section is "links and references".
1. start each sentence with a small letter. use capital letters only for I
   and for names.
1. README.md is for people: status, build, usage. rules and file maps for
   agents go in AGENTS.md and in `docs/`.

## format a document

```sh
rumdl fmt --no-config --enable MD013 \
  --config 'MD013.line-length = 75' \
  --config 'MD013.reflow = true' \
  --config 'MD013.reflow-mode = "normalize"' \
  document.md
```

## links and references

- [project instructions](../../AGENTS.md)
- [rumdl](https://github.com/rvben/rumdl)
