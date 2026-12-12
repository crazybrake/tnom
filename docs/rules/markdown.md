# rules for project markdown documents

1. line length 75. do not wrap lines by hand: write the text, then format
   the file with `rumdl` (see below).
1. keep each code span (text in backticks) on one line. a line that is
   longer than 75 because of a code span is correct.
1. a reference to a file, a document, or a section is a link, not text in
   backticks: `[storage](docs/storage.md)`, or a code span inside the link
   text: ``[`vault.rs`](crates/im-core/src/vault.rs)``. a pattern of paths
   (`{a,b}.rs`) becomes one link for each file. backticks alone are for
   code: symbols, commands, options, codes, and paths that are not in the
   repository (`target/`, `~/.config/im`).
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

## check the documents

[`scripts/check-md.sh`](../../scripts/check-md.sh) checks each document of
the repository: the line breaks of rumdl and the links. `--fix` formats
each document first. CI runs it with the rumdl version of
[the workflow](../../.github/workflows/ci.yml).

```sh
scripts/check-md.sh
scripts/check-md.sh --fix
```

each relative link must point to a file that exists, and a link with a
fragment (`doc.md#part`) to a heading of that document. external links are
not checked.

## links and references

- [project instructions](../../AGENTS.md)
- [rumdl](https://github.com/rvben/rumdl)
