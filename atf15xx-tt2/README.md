# atf15xx-tt2

The CUPL `.tt2` format: the Berkeley PLA (espresso) file with CUPL `#$` headers that CUPL hands
to the ATF150x fitters. Specification: [F3](../docs/architecture/fitter/03-tt2-format.md).

* `Tt2::parse` / `Tt2::parse_bytes`: the reader (CRLF or LF, Latin-1). Every line of the header
  is kept in order (`Header`: `TOOL`, `TITLE`, `MODULE`, `JEDECFILE`, `DEVICE`, `PROPERTY`,
  `PINS`, `NODES`, comments, other keys); labels are typed (`Label { name, suffix, active_low }`,
  `Suffix`, `Role`); cubes are `Cube { inputs: Vec<Bit>, outputs: Vec<bool> }`. Syntax errors
  are `ParseError { line, message }`.
* `Tt2::to_bytes` / `Display`: the canonical writer, CUPL 5.0a's own layout (F3.6):
  `write(parse(f)) == f` for every CUPL-written file (checked on the 5 CUPL files of the user's
  designs) and `parse(write(t)) == t`.
* `Tt2::check`: the semantic rules (F3.5) as `Problem`s (errors and warnings).
* Building: `Tt2::new(device, title)`, `add_property`, `add_pin`, `add_node`, `add_input`,
  `add_output`, `add_product`; reading: `device`, `title`, `pins`, `nodes`, `properties`,
  `atmel_properties`, `cover`.

`atf15xx-fit` reads `.tt2` only through this crate (`Design::from_pla`, which refuses files with
F3.5 errors) and writes it through it (`tt2out::build`).

## CLI

* `atf15xx-tt2 check FILE...`: parse and apply the F3.5 rules, and report whether each file is in
  the canonical layout
  * `--canonical`: also fail on a file that is not canonical
  * exit 0 if every file is free of errors, 1 otherwise, 2 if a file cannot be read
* `atf15xx-tt2 fmt FILE [-o OUT]`: rewrite in the canonical layout (stdout by default)
* `atf15xx-tt2 info FILE`: device, properties, each pin and node with its functions

```
atf15xx-tt2 check design.tt2
atf15xx-tt2 fmt design.tt2 -o design.canonical.tt2
atf15xx-tt2 info design.tt2
```

## Tests

* `cargo test -p atf15xx-tt2`: round trip, lenient reading, error lines, rules, labels, builder
* the 95 committed vectors are canonical:

```
atf15xx-tt2 check --canonical atf15xx-fit/tests/vectors/*/*.tt2
```
